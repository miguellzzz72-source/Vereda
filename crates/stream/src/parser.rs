//! Interface pública: recebe pedaços, aplica os limites de bytes e guarda o primeiro erro.

use std::fmt;

use crate::assembler::Assembler;
use crate::lexer::{Lexer, Token};
use crate::structure::Structure;
use crate::{Limits, StreamError, StreamErrorKind, StreamEvent};

/// Parser de uma única resposta do modelo.
pub struct StreamParser {
    limits: Limits,
    lexer: Lexer,
    structure: Structure,
    assembler: Assembler,
    /// Bytes já aceitos.
    offset: usize,
    /// Bytes do passo aberto.
    step_bytes: usize,
    error: Option<StreamError>,
}

impl fmt::Debug for StreamParser {
    /// O que está guardado veio do modelo: só o andamento aparece.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamParser")
            .field("limits", &self.limits)
            .field("offset", &self.offset)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl StreamParser {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            lexer: Lexer::new(),
            structure: Structure::new(),
            assembler: Assembler::new(&limits),
            offset: 0,
            step_bytes: 0,
            error: None,
        }
    }

    /// Processa um pedaço, que pode começar e terminar em qualquer byte, e acrescenta a
    /// `events` o que ele completou.
    ///
    /// O resultado não depende da divisão em pedaços. Por isso, quando há erro, `events`
    /// ainda recebe o que fechou antes dele no mesmo pedaço. Depois do primeiro erro, toda
    /// chamada devolve esse mesmo erro e não entrega nada.
    pub fn push(&mut self, chunk: &[u8], events: &mut Vec<StreamEvent>) -> Result<(), StreamError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        for &byte in chunk {
            if let Err(kind) = self.feed(byte, events) {
                return Err(self.fail(kind));
            }
            self.offset += 1;
        }
        Ok(())
    }

    /// Declara o fim da resposta e confere que nada ficou aberto.
    ///
    /// No formato de linhas, um corte exatamente entre duas linhas não é detectável aqui.
    pub fn finish(mut self) -> Result<(), StreamError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if !self.lexer.is_idle() || !self.structure.at_root() {
            return Err(self.fail(StreamErrorKind::Truncated));
        }
        if self.assembler.is_untouched() {
            return Err(self.fail(StreamErrorKind::Empty));
        }
        Ok(())
    }

    fn fail(&mut self, kind: StreamErrorKind) -> StreamError {
        let error = StreamError {
            kind,
            offset: self.offset,
        };
        self.error = Some(error);
        error
    }

    fn feed(&mut self, byte: u8, events: &mut Vec<StreamEvent>) -> Result<(), StreamErrorKind> {
        if self.offset >= self.limits.max_total_bytes {
            return Err(StreamErrorKind::TooManyBytes);
        }
        let was_in_step = self.assembler.in_step();
        if was_in_step {
            if self.step_bytes >= self.limits.max_step_bytes {
                return Err(StreamErrorKind::StepTooLarge);
            }
            self.step_bytes += 1;
        }
        if self.lexer.is_idle() && self.structure.at_root() {
            self.check_between_documents(byte)?;
        }
        for token in self.lexer.feed(byte)?.into_iter().flatten() {
            if matches!(token, Token::Newline) {
                self.assembler.newline()?;
            }
            if let Some(node) = self.structure.accept(token)?
                && let Some(event) = self.assembler.accept(node)?
            {
                events.push(event);
            }
        }
        if !was_in_step && self.assembler.in_step() {
            self.step_bytes = 1;
        }
        Ok(())
    }

    fn check_between_documents(&self, byte: u8) -> Result<(), StreamErrorKind> {
        if byte == b'`' {
            return Err(StreamErrorKind::CodeFence);
        }
        if self.assembler.is_closed() && !matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
            return Err(StreamErrorKind::TrailingData);
        }
        Ok(())
    }
}

//! Significado dos elementos JSON: formato, envelope, passos e argumentos.

use std::mem;

use serde_json::Value;
use vereda_domain::{RawStep, ToolName};

use crate::structure::Node;
use crate::{Field, Limits, StreamErrorKind, StreamEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Undecided,
    Lines,
    Envelope,
}

#[derive(Clone, Copy)]
enum EnvelopeKey {
    Say,
    Steps,
    Done,
}

#[derive(Clone, Copy)]
enum StepKey {
    Tool,
    Args,
}

/// Onde o próximo elemento cai. As chaves opcionais são as que aguardam valor.
#[derive(Clone, Copy)]
enum Place {
    /// Fora de qualquer objeto.
    Root,
    /// Primeiro objeto aberto, formato ainda desconhecido.
    Opening,
    Envelope(Option<EnvelopeKey>),
    /// Dentro da lista `steps`, entre passos.
    Steps,
    Step(Option<StepKey>),
    Args,
}

pub(crate) struct Assembler {
    max_depth: usize,
    max_steps: usize,
    format: Format,
    place: Place,
    /// Houve quebra de linha desde o último passo (ou desde a abertura do primeiro objeto).
    newline: bool,
    /// Passos abertos até agora.
    steps: usize,
    saw_steps: bool,
    done: Option<String>,
    tool: Option<ToolName>,
    args: ArgsWriter,
}

impl Assembler {
    pub(crate) fn new(limits: &Limits) -> Self {
        Self {
            max_depth: limits.max_depth,
            max_steps: limits.max_steps,
            format: Format::Undecided,
            place: Place::Root,
            newline: false,
            steps: 0,
            saw_steps: false,
            done: None,
            tool: None,
            args: ArgsWriter::default(),
        }
    }

    /// Nenhum objeto foi aberto ainda.
    pub(crate) fn is_untouched(&self) -> bool {
        self.format == Format::Undecided && matches!(self.place, Place::Root)
    }

    /// O envelope fechou: só espaços podem vir depois.
    pub(crate) fn is_closed(&self) -> bool {
        self.format == Format::Envelope && matches!(self.place, Place::Root)
    }

    /// Os bytes atuais contam para o limite por passo.
    pub(crate) fn in_step(&self) -> bool {
        matches!(self.place, Place::Opening | Place::Step(_) | Place::Args)
    }

    pub(crate) fn newline(&mut self) -> Result<(), StreamErrorKind> {
        if self.format == Format::Lines && self.in_step() {
            return Err(StreamErrorKind::NewlineInStep);
        }
        self.newline = true;
        Ok(())
    }

    pub(crate) fn accept(&mut self, node: Node) -> Result<Option<StreamEvent>, StreamErrorKind> {
        match self.place {
            Place::Root => self.root(&node).map(|()| None),
            Place::Opening => self.opening(node).map(|()| None),
            Place::Envelope(key) => self.envelope(key, node),
            Place::Steps => self.list(&node).map(|()| None),
            Place::Step(key) => self.step(key, node),
            Place::Args => self.args(&node).map(|()| None),
        }
    }

    fn root(&mut self, node: &Node) -> Result<(), StreamErrorKind> {
        match (self.format, node) {
            (Format::Envelope, _) => Err(StreamErrorKind::TrailingData),
            (Format::Lines, _) if !self.newline => Err(StreamErrorKind::MissingNewline),
            (Format::Lines, Node::ObjectStart) => self.begin_step(),
            (Format::Undecided, Node::ObjectStart) => {
                self.newline = false;
                self.place = Place::Opening;
                Ok(())
            }
            _ => Err(StreamErrorKind::RootNotObject),
        }
    }

    /// A primeira chave decide o formato do documento inteiro.
    fn opening(&mut self, node: Node) -> Result<(), StreamErrorKind> {
        let Node::Key(key) = node else {
            return Err(StreamErrorKind::EmptyObject);
        };
        if let Some(key) = envelope_key(&key) {
            self.format = Format::Envelope;
            self.place = Place::Envelope(Some(key));
            return Ok(());
        }
        let key = step_key(&key).ok_or(StreamErrorKind::UnknownKey)?;
        if self.newline {
            return Err(StreamErrorKind::NewlineInStep);
        }
        self.format = Format::Lines;
        self.begin_step()?;
        self.place = Place::Step(Some(key));
        Ok(())
    }

    fn envelope(
        &mut self,
        key: Option<EnvelopeKey>,
        node: Node,
    ) -> Result<Option<StreamEvent>, StreamErrorKind> {
        self.place = Place::Envelope(None);
        match (key, node) {
            (None, Node::Key(key)) => {
                let key = envelope_key(&key).ok_or(StreamErrorKind::UnknownKey)?;
                self.place = Place::Envelope(Some(key));
                Ok(None)
            }
            (None, Node::ObjectEnd) => {
                if !self.saw_steps {
                    return Err(StreamErrorKind::MissingField(Field::Steps));
                }
                self.place = Place::Root;
                Ok(self.done.take().map(StreamEvent::Done))
            }
            (None, _) => Err(StreamErrorKind::UnexpectedToken),
            (Some(EnvelopeKey::Say), Node::Text(text)) => Ok(Some(StreamEvent::Say(text))),
            (Some(EnvelopeKey::Say), _) => Err(StreamErrorKind::WrongType(Field::Say)),
            (Some(EnvelopeKey::Done), Node::Text(text)) => {
                self.done = Some(text);
                Ok(None)
            }
            (Some(EnvelopeKey::Done), _) => Err(StreamErrorKind::WrongType(Field::Done)),
            (Some(EnvelopeKey::Steps), Node::ArrayStart) => {
                self.saw_steps = true;
                self.place = Place::Steps;
                Ok(None)
            }
            (Some(EnvelopeKey::Steps), _) => Err(StreamErrorKind::WrongType(Field::Steps)),
        }
    }

    fn list(&mut self, node: &Node) -> Result<(), StreamErrorKind> {
        match node {
            Node::ObjectStart => self.begin_step(),
            Node::ArrayEnd => {
                self.place = Place::Envelope(None);
                Ok(())
            }
            _ => Err(StreamErrorKind::WrongType(Field::Step)),
        }
    }

    fn begin_step(&mut self) -> Result<(), StreamErrorKind> {
        if self.steps >= self.max_steps {
            return Err(StreamErrorKind::TooManySteps);
        }
        if self.max_depth < 1 {
            return Err(StreamErrorKind::TooDeep);
        }
        self.steps += 1;
        self.tool = None;
        self.args = ArgsWriter::default();
        self.place = Place::Step(None);
        Ok(())
    }

    fn step(
        &mut self,
        key: Option<StepKey>,
        node: Node,
    ) -> Result<Option<StreamEvent>, StreamErrorKind> {
        self.place = Place::Step(None);
        match (key, node) {
            (None, Node::Key(key)) => {
                let key = step_key(&key).ok_or(StreamErrorKind::UnknownKey)?;
                self.place = Place::Step(Some(key));
                Ok(None)
            }
            (None, Node::ObjectEnd) => self.end_step().map(Some),
            (None, _) => Err(StreamErrorKind::UnexpectedToken),
            (Some(StepKey::Tool), Node::Text(name)) => {
                let tool = name.parse().map_err(|_| StreamErrorKind::UnknownTool)?;
                self.tool = Some(tool);
                Ok(None)
            }
            (Some(StepKey::Tool), _) => Err(StreamErrorKind::WrongType(Field::Tool)),
            (Some(StepKey::Args), node @ Node::ObjectStart) => {
                self.args(&node)?;
                Ok(None)
            }
            (Some(StepKey::Args), _) => Err(StreamErrorKind::WrongType(Field::Args)),
        }
    }

    fn end_step(&mut self) -> Result<StreamEvent, StreamErrorKind> {
        let tool = self
            .tool
            .take()
            .ok_or(StreamErrorKind::MissingField(Field::Tool))?;
        let mut args = mem::take(&mut self.args).text;
        if args.is_empty() {
            args.push_str("{}");
        }
        self.newline = false;
        self.place = match self.format {
            Format::Envelope => Place::Steps,
            Format::Lines | Format::Undecided => Place::Root,
        };
        Ok(StreamEvent::Step(RawStep { tool, args }))
    }

    fn args(&mut self, node: &Node) -> Result<(), StreamErrorKind> {
        self.args.write(node);
        // O objeto do passo é o nível 1.
        if self.args.depth >= self.max_depth {
            return Err(StreamErrorKind::TooDeep);
        }
        self.place = if self.args.depth == 0 {
            Place::Step(None)
        } else {
            Place::Args
        };
        Ok(())
    }
}

fn envelope_key(key: &str) -> Option<EnvelopeKey> {
    match key {
        "say" => Some(EnvelopeKey::Say),
        "steps" => Some(EnvelopeKey::Steps),
        "done" => Some(EnvelopeKey::Done),
        _ => None,
    }
}

fn step_key(key: &str) -> Option<StepKey> {
    match key {
        "tool" => Some(StepKey::Tool),
        "args" => Some(StepKey::Args),
        _ => None,
    }
}

/// Reescreve `args` sem espaços e com escapes canônicos. Nunca fica maior que o original,
/// então o limite de bytes por passo também limita este texto.
#[derive(Default)]
struct ArgsWriter {
    text: String,
    depth: usize,
    /// Já há um elemento antes do próximo, no mesmo objeto ou lista.
    needs_comma: bool,
}

impl ArgsWriter {
    fn write(&mut self, node: &Node) {
        let closing = matches!(node, Node::ObjectEnd | Node::ArrayEnd);
        if self.needs_comma && !closing {
            self.text.push(',');
        }
        self.needs_comma = true;
        match node {
            Node::ObjectStart => self.open('{'),
            Node::ArrayStart => self.open('['),
            Node::ObjectEnd => self.close('}'),
            Node::ArrayEnd => self.close(']'),
            Node::Key(key) => {
                self.quote(key);
                self.text.push(':');
                self.needs_comma = false;
            }
            Node::Text(text) => self.quote(text),
            Node::Raw(raw) => self.text.push_str(raw),
        }
    }

    fn open(&mut self, bracket: char) {
        self.text.push(bracket);
        self.depth += 1;
        self.needs_comma = false;
    }

    fn close(&mut self, bracket: char) {
        self.text.push(bracket);
        self.depth = self.depth.saturating_sub(1);
    }

    fn quote(&mut self, text: &str) {
        self.text.push_str(&Value::from(text).to_string());
    }
}

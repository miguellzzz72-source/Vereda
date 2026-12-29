//! Gramática JSON sobre os tokens: ordem dos elementos e chaves repetidas.

use std::collections::HashSet;

use crate::StreamErrorKind;
use crate::lexer::Token;

/// Elemento JSON em posição válida. Vírgulas e dois-pontos já foram consumidos.
pub(crate) enum Node {
    ObjectStart,
    ObjectEnd,
    ArrayStart,
    ArrayEnd,
    Key(String),
    Text(String),
    Raw(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObjectNext {
    KeyOrEnd,
    Key,
    Colon,
    Value,
    CommaOrEnd,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArrayNext {
    ValueOrEnd,
    Value,
    CommaOrEnd,
}

enum Frame {
    Object {
        /// Chaves já vistas, sem escapes: `"a"` e `"\u0061"` são a mesma.
        keys: HashSet<String>,
        next: ObjectNext,
    },
    Array {
        next: ArrayNext,
    },
}

/// Pilha de objetos e listas abertos. Aceita vários valores na raiz; quem limita a
/// profundidade e decide o que a raiz pode ter é a camada de cima.
pub(crate) struct Structure {
    stack: Vec<Frame>,
}

impl Structure {
    pub(crate) fn new() -> Self {
        Self { stack: Vec::new() }
    }

    pub(crate) fn at_root(&self) -> bool {
        self.stack.is_empty()
    }

    pub(crate) fn accept(&mut self, token: Token) -> Result<Option<Node>, StreamErrorKind> {
        let node = match token {
            Token::Newline => return Ok(None),
            Token::Colon => {
                self.colon()?;
                return Ok(None);
            }
            Token::Comma => {
                self.comma()?;
                return Ok(None);
            }
            Token::ObjectEnd => {
                self.close_object()?;
                Node::ObjectEnd
            }
            Token::ArrayEnd => {
                self.close_array()?;
                Node::ArrayEnd
            }
            Token::ObjectStart => {
                self.value()?;
                self.stack.push(Frame::Object {
                    keys: HashSet::new(),
                    next: ObjectNext::KeyOrEnd,
                });
                Node::ObjectStart
            }
            Token::ArrayStart => {
                self.value()?;
                self.stack.push(Frame::Array {
                    next: ArrayNext::ValueOrEnd,
                });
                Node::ArrayStart
            }
            Token::Text(text) => {
                if let Some(Frame::Object { keys, next }) = self.stack.last_mut()
                    && matches!(next, ObjectNext::KeyOrEnd | ObjectNext::Key)
                {
                    if !keys.insert(text.clone()) {
                        return Err(StreamErrorKind::DuplicateKey);
                    }
                    *next = ObjectNext::Colon;
                    Node::Key(text)
                } else {
                    self.value()?;
                    Node::Text(text)
                }
            }
            Token::Raw(text) => {
                self.value()?;
                Node::Raw(text)
            }
        };
        Ok(Some(node))
    }

    /// Confere que cabe um valor aqui e já espera o que vem depois dele.
    fn value(&mut self) -> Result<(), StreamErrorKind> {
        match self.stack.last_mut() {
            None => Ok(()),
            Some(Frame::Object { next, .. }) if *next == ObjectNext::Value => {
                *next = ObjectNext::CommaOrEnd;
                Ok(())
            }
            Some(Frame::Array { next }) if *next != ArrayNext::CommaOrEnd => {
                *next = ArrayNext::CommaOrEnd;
                Ok(())
            }
            Some(_) => Err(StreamErrorKind::UnexpectedToken),
        }
    }

    fn colon(&mut self) -> Result<(), StreamErrorKind> {
        match self.stack.last_mut() {
            Some(Frame::Object { next, .. }) if *next == ObjectNext::Colon => {
                *next = ObjectNext::Value;
                Ok(())
            }
            _ => Err(StreamErrorKind::UnexpectedToken),
        }
    }

    fn comma(&mut self) -> Result<(), StreamErrorKind> {
        match self.stack.last_mut() {
            Some(Frame::Object { next, .. }) if *next == ObjectNext::CommaOrEnd => {
                *next = ObjectNext::Key;
                Ok(())
            }
            Some(Frame::Array { next }) if *next == ArrayNext::CommaOrEnd => {
                *next = ArrayNext::Value;
                Ok(())
            }
            _ => Err(StreamErrorKind::UnexpectedToken),
        }
    }

    fn close_object(&mut self) -> Result<(), StreamErrorKind> {
        match self.stack.last() {
            Some(Frame::Object {
                next: ObjectNext::KeyOrEnd | ObjectNext::CommaOrEnd,
                ..
            }) => {
                self.stack.pop();
                Ok(())
            }
            _ => Err(StreamErrorKind::UnexpectedToken),
        }
    }

    fn close_array(&mut self) -> Result<(), StreamErrorKind> {
        match self.stack.last() {
            Some(Frame::Array {
                next: ArrayNext::ValueOrEnd | ArrayNext::CommaOrEnd,
            }) => {
                self.stack.pop();
                Ok(())
            }
            _ => Err(StreamErrorKind::UnexpectedToken),
        }
    }
}

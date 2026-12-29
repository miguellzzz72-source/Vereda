//! Bytes em tokens JSON, um byte por vez.

use std::mem;

use crate::StreamErrorKind;

pub(crate) enum Token {
    ObjectStart,
    ObjectEnd,
    ArrayStart,
    ArrayEnd,
    Colon,
    Comma,
    /// Quebra de linha fora de texto. Não é JSON, mas o formato de linhas depende dela.
    Newline,
    /// Texto já sem aspas nem escapes.
    Text(String),
    /// Número, `true`, `false` ou `null`, como foi escrito.
    Raw(String),
}

/// Um byte pode terminar um número e ainda ser um token por conta própria.
pub(crate) type Tokens = [Option<Token>; 2];

enum State {
    Idle,
    Text(TextState),
    Number(NumberState),
    Word { word: &'static str, matched: usize },
}

#[derive(Clone, Copy)]
enum TextState {
    Plain,
    /// Dentro de um caractere de vários bytes.
    Multibyte,
    /// Depois de `\`.
    Escape,
    /// Lendo os quatro dígitos de `\u`; `high` é a primeira metade de um par.
    Hex {
        high: Option<u32>,
        value: u32,
        digits: u8,
    },
    /// Primeira metade lida: só `\` serve.
    PairSlash(u32),
    /// Primeira metade e `\` lidos: só `u` serve.
    PairLetter(u32),
}

#[derive(Clone, Copy)]
enum NumberState {
    Minus,
    Zero,
    Integer,
    Point,
    Fraction,
    Exponent,
    ExponentSign,
    ExponentDigits,
}

pub(crate) struct Lexer {
    state: State,
    buffer: String,
    /// Bytes já recebidos do caractere atual e quantos ele deve ter.
    partial: [u8; 4],
    partial_len: usize,
    partial_need: usize,
}

impl Lexer {
    pub(crate) fn new() -> Self {
        Self {
            state: State::Idle,
            buffer: String::new(),
            partial: [0; 4],
            partial_len: 0,
            partial_need: 0,
        }
    }

    /// Verdadeiro quando não há token pela metade.
    pub(crate) fn is_idle(&self) -> bool {
        matches!(self.state, State::Idle)
    }

    pub(crate) fn feed(&mut self, byte: u8) -> Result<Tokens, StreamErrorKind> {
        match self.state {
            State::Idle => Ok([self.start(byte)?, None]),
            State::Text(state) => Ok([self.text(state, byte)?, None]),
            State::Word { word, matched } => Ok([self.word(word, matched, byte)?, None]),
            State::Number(state) => self.number(state, byte),
        }
    }

    fn start(&mut self, byte: u8) -> Result<Option<Token>, StreamErrorKind> {
        let token = match byte {
            b' ' | b'\t' | b'\r' => return Ok(None),
            b'\n' => Token::Newline,
            b'{' => Token::ObjectStart,
            b'}' => Token::ObjectEnd,
            b'[' => Token::ArrayStart,
            b']' => Token::ArrayEnd,
            b':' => Token::Colon,
            b',' => Token::Comma,
            b'"' => {
                self.state = State::Text(TextState::Plain);
                return Ok(None);
            }
            b'-' => return Ok(self.start_number(NumberState::Minus, byte)),
            b'0' => return Ok(self.start_number(NumberState::Zero, byte)),
            b'1'..=b'9' => return Ok(self.start_number(NumberState::Integer, byte)),
            b't' => return Ok(self.start_word("true")),
            b'f' => return Ok(self.start_word("false")),
            b'n' => return Ok(self.start_word("null")),
            _ => return Err(StreamErrorKind::UnexpectedByte),
        };
        Ok(Some(token))
    }

    fn start_number(&mut self, state: NumberState, byte: u8) -> Option<Token> {
        self.buffer.push(char::from(byte));
        self.state = State::Number(state);
        None
    }

    fn start_word(&mut self, word: &'static str) -> Option<Token> {
        self.state = State::Word { word, matched: 1 };
        None
    }

    fn word(
        &mut self,
        word: &'static str,
        matched: usize,
        byte: u8,
    ) -> Result<Option<Token>, StreamErrorKind> {
        if word.as_bytes().get(matched) != Some(&byte) {
            return Err(StreamErrorKind::UnexpectedByte);
        }
        let matched = matched + 1;
        if matched < word.len() {
            self.state = State::Word { word, matched };
            return Ok(None);
        }
        self.state = State::Idle;
        Ok(Some(Token::Raw(word.to_owned())))
    }

    fn number(&mut self, state: NumberState, byte: u8) -> Result<Tokens, StreamErrorKind> {
        use NumberState::*;
        let next = match (state, byte) {
            (Minus, b'0') => Zero,
            (Minus, b'1'..=b'9') | (Integer, b'0'..=b'9') => Integer,
            (Zero | Integer, b'.') => Point,
            (Point | Fraction, b'0'..=b'9') => Fraction,
            (Zero | Integer | Fraction, b'e' | b'E') => Exponent,
            (Exponent, b'+' | b'-') => ExponentSign,
            (Exponent | ExponentSign | ExponentDigits, b'0'..=b'9') => ExponentDigits,
            (
                Zero | Integer | Fraction | ExponentDigits,
                b' ' | b'\t' | b'\r' | b'\n' | b',' | b':' | b'}' | b']',
            ) => {
                let text = mem::take(&mut self.buffer);
                self.state = State::Idle;
                if !text.parse::<f64>().is_ok_and(f64::is_finite) {
                    return Err(StreamErrorKind::NumberOutOfRange);
                }
                return Ok([Some(Token::Raw(text)), self.start(byte)?]);
            }
            _ => return Err(StreamErrorKind::MalformedNumber),
        };
        self.buffer.push(char::from(byte));
        self.state = State::Number(next);
        Ok([None, None])
    }

    fn text(&mut self, state: TextState, byte: u8) -> Result<Option<Token>, StreamErrorKind> {
        let next = match state {
            TextState::Plain => match byte {
                b'"' => {
                    self.state = State::Idle;
                    return Ok(Some(Token::Text(mem::take(&mut self.buffer))));
                }
                b'\\' => TextState::Escape,
                0..0x20 => return Err(StreamErrorKind::ControlCharacter),
                0x20..0x80 => {
                    self.buffer.push(char::from(byte));
                    TextState::Plain
                }
                _ => self.start_multibyte(byte)?,
            },
            TextState::Multibyte => self.continue_multibyte(byte)?,
            TextState::Escape => self.escape(byte)?,
            TextState::Hex {
                high,
                value,
                digits,
            } => {
                let digit = char::from(byte)
                    .to_digit(16)
                    .ok_or(StreamErrorKind::InvalidEscape)?;
                let value = value * 16 + digit;
                if digits < 3 {
                    TextState::Hex {
                        high,
                        value,
                        digits: digits + 1,
                    }
                } else {
                    self.unicode_unit(high, value)?
                }
            }
            TextState::PairSlash(high) if byte == b'\\' => TextState::PairLetter(high),
            TextState::PairLetter(high) if byte == b'u' => TextState::Hex {
                high: Some(high),
                value: 0,
                digits: 0,
            },
            TextState::PairSlash(_) | TextState::PairLetter(_) => {
                return Err(StreamErrorKind::LoneSurrogate);
            }
        };
        self.state = State::Text(next);
        Ok(None)
    }

    fn escape(&mut self, byte: u8) -> Result<TextState, StreamErrorKind> {
        let character = match byte {
            b'"' | b'\\' | b'/' => char::from(byte),
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                return Ok(TextState::Hex {
                    high: None,
                    value: 0,
                    digits: 0,
                });
            }
            _ => return Err(StreamErrorKind::InvalidEscape),
        };
        self.buffer.push(character);
        Ok(TextState::Plain)
    }

    /// Trata uma unidade UTF-16 completa, sozinha ou como segunda metade de um par.
    fn unicode_unit(&mut self, high: Option<u32>, unit: u32) -> Result<TextState, StreamErrorKind> {
        let code = match (high, unit) {
            (None, 0xD800..=0xDBFF) => return Ok(TextState::PairSlash(unit)),
            (Some(high), 0xDC00..=0xDFFF) => 0x10000 + ((high - 0xD800) << 10) + (unit - 0xDC00),
            (Some(_), _) => return Err(StreamErrorKind::LoneSurrogate),
            (None, _) => unit,
        };
        // Uma segunda metade sozinha não é um `char`.
        let character = char::from_u32(code).ok_or(StreamErrorKind::LoneSurrogate)?;
        self.buffer.push(character);
        Ok(TextState::Plain)
    }

    fn start_multibyte(&mut self, byte: u8) -> Result<TextState, StreamErrorKind> {
        self.partial_need = match byte {
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => return Err(StreamErrorKind::InvalidUtf8),
        };
        self.partial = [byte, 0, 0, 0];
        self.partial_len = 1;
        Ok(TextState::Multibyte)
    }

    fn continue_multibyte(&mut self, byte: u8) -> Result<TextState, StreamErrorKind> {
        let slot = self
            .partial
            .get_mut(self.partial_len)
            .filter(|_| matches!(byte, 0x80..=0xBF))
            .ok_or(StreamErrorKind::InvalidUtf8)?;
        *slot = byte;
        self.partial_len += 1;
        if self.partial_len < self.partial_need {
            return Ok(TextState::Multibyte);
        }
        // Recusa também formas longas demais, substitutos e valores acima de U+10FFFF.
        let text = std::str::from_utf8(&self.partial[..self.partial_need])
            .map_err(|_| StreamErrorKind::InvalidUtf8)?;
        self.buffer.push_str(text);
        Ok(TextState::Plain)
    }
}

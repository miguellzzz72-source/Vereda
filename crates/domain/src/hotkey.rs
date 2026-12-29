//! Atalhos de teclado validados, com forma canônica `ctrl+alt+shift+meta+tecla`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

const PUNCTUATION: &str = "-=[];',./\\`";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

impl Modifiers {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    fn slot(&mut self, modifier: Modifier) -> &mut bool {
        match modifier {
            Modifier::Ctrl => &mut self.ctrl,
            Modifier::Alt => &mut self.alt,
            Modifier::Shift => &mut self.shift,
            Modifier::Meta => &mut self.meta,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// Letra minúscula, dígito ou pontuação sem Shift.
    Char(char),
    /// F1 a F24.
    Function(u8),
    Enter,
    Escape,
    Tab,
    Space,
    Backspace,
    Delete,
    Insert,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

const NAMED_KEYS: &[(&str, Key)] = &[
    ("enter", Key::Enter),
    ("escape", Key::Escape),
    ("esc", Key::Escape),
    ("tab", Key::Tab),
    ("space", Key::Space),
    ("backspace", Key::Backspace),
    ("delete", Key::Delete),
    ("insert", Key::Insert),
    ("up", Key::Up),
    ("down", Key::Down),
    ("left", Key::Left),
    ("right", Key::Right),
    ("home", Key::Home),
    ("end", Key::End),
    ("pageup", Key::PageUp),
    ("pagedown", Key::PageDown),
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyError {
    #[error("atalho vazio ou com parte vazia")]
    EmptyPart,
    #[error("modificador repetido")]
    DuplicateModifier,
    #[error("um atalho tem exatamente uma tecla além dos modificadores")]
    MultipleKeys,
    #[error("falta a tecla: só há modificadores")]
    MissingKey,
    #[error("tecla desconhecida")]
    UnknownKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Hotkey {
    modifiers: Modifiers,
    key: Key,
}

impl Hotkey {
    /// `escape`, sem modificadores.
    pub const ESCAPE: Self = Self {
        modifiers: Modifiers {
            ctrl: false,
            alt: false,
            shift: false,
            meta: false,
        },
        key: Key::Escape,
    };

    /// `ctrl+alt+space`.
    pub const CTRL_ALT_SPACE: Self = Self {
        modifiers: Modifiers {
            ctrl: true,
            alt: true,
            shift: false,
            meta: false,
        },
        key: Key::Space,
    };

    pub fn new(modifiers: Modifiers, key: Key) -> Result<Self, HotkeyError> {
        let known = match key {
            Key::Char(c) => c.is_ascii_lowercase() || c.is_ascii_digit() || PUNCTUATION.contains(c),
            Key::Function(n) => (1..=24).contains(&n),
            _ => true,
        };
        known
            .then_some(Self { modifiers, key })
            .ok_or(HotkeyError::UnknownKey)
    }

    pub fn modifiers(self) -> Modifiers {
        self.modifiers
    }

    pub fn key(self) -> Key {
        self.key
    }
}

fn parse_modifier(part: &str) -> Option<Modifier> {
    match part {
        "ctrl" | "control" => Some(Modifier::Ctrl),
        "alt" | "option" => Some(Modifier::Alt),
        "shift" => Some(Modifier::Shift),
        "meta" | "cmd" | "win" | "super" => Some(Modifier::Meta),
        _ => None,
    }
}

fn parse_key(part: &str) -> Result<Key, HotkeyError> {
    if let Some((_, key)) = NAMED_KEYS.iter().find(|(name, _)| *name == part) {
        return Ok(*key);
    }
    let mut chars = part.chars();
    match (chars.next(), chars.next()) {
        (Some(single), None) => Ok(Key::Char(single)),
        (Some('f'), Some(_)) => part[1..]
            .parse()
            .map(Key::Function)
            .map_err(|_| HotkeyError::UnknownKey),
        _ => Err(HotkeyError::UnknownKey),
    }
}

impl FromStr for Hotkey {
    type Err = HotkeyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut modifiers = Modifiers::default();
        let mut key = None;
        for raw in text.split('+') {
            let part = raw.trim().to_ascii_lowercase();
            if part.is_empty() {
                return Err(HotkeyError::EmptyPart);
            }
            if let Some(modifier) = parse_modifier(&part) {
                let slot = modifiers.slot(modifier);
                if std::mem::replace(slot, true) {
                    return Err(HotkeyError::DuplicateModifier);
                }
            } else if key.replace(parse_key(&part)?).is_some() {
                return Err(HotkeyError::MultipleKeys);
            }
        }
        Self::new(modifiers, key.ok_or(HotkeyError::MissingKey)?)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Modifiers {
            ctrl,
            alt,
            shift,
            meta,
        } = self.modifiers;
        for (on, name) in [
            (ctrl, "ctrl"),
            (alt, "alt"),
            (shift, "shift"),
            (meta, "meta"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        match self.key {
            Key::Char(c) => write!(f, "{c}"),
            Key::Function(n) => write!(f, "f{n}"),
            named => {
                let name = NAMED_KEYS.iter().find(|(_, key)| *key == named);
                f.write_str(name.map_or("", |(name, _)| name))
            }
        }
    }
}

impl From<Hotkey> for String {
    fn from(hotkey: Hotkey) -> Self {
        hotkey.to_string()
    }
}

impl TryFrom<String> for Hotkey {
    type Error = HotkeyError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

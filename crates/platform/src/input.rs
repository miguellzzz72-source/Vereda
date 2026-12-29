//! Os pedidos que a plataforma aceita, todos tipados.

use std::fmt;
use std::path::PathBuf;

use vereda_domain::{Hotkey, Key, Modifier, Point, Rect, TypedText, WebUrl, WindowId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeldKey {
    Modifier(Modifier),
    Key(Key),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputAction {
    MovePointer {
        to: Point,
    },
    Click {
        at: Point,
        button: MouseButton,
        count: u8,
    },
    Scroll {
        at: Point,
        dx: i32,
        dy: i32,
    },
    Drag {
        from: Point,
        to: Point,
        button: MouseButton,
    },
    ButtonDown {
        at: Point,
        button: MouseButton,
    },
    ButtonUp {
        at: Point,
        button: MouseButton,
    },
    TypeText(TypedText),
    Press(Hotkey),
    KeyDown(HeldKey),
    KeyUp(HeldKey),
}

impl InputAction {
    /// Soltar tecla ou botão nunca é bloqueado: senão algo ficaria preso.
    pub(crate) fn is_release(&self) -> bool {
        matches!(self, Self::KeyUp(_) | Self::ButtonUp { .. })
    }

    /// Os pontos da tela que a ação toca.
    pub fn points(&self) -> Vec<Point> {
        match self {
            Self::MovePointer { to } => vec![*to],
            Self::Click { at, .. }
            | Self::Scroll { at, .. }
            | Self::ButtonDown { at, .. }
            | Self::ButtonUp { at, .. } => vec![*at],
            Self::Drag { from, to, .. } => vec![*from, *to],
            Self::TypeText(_) | Self::Press(_) | Self::KeyDown(_) | Self::KeyUp(_) => Vec::new(),
        }
    }

    /// Onde a ação pode soltar ou colar conteúdo com o ponteiro.
    pub(crate) fn drops_at(&self) -> Option<Point> {
        match self {
            Self::Drag { to, .. } => Some(*to),
            // No Linux, o botão do meio cola o texto selecionado.
            Self::Click { at, button, .. } | Self::ButtonDown { at, button }
                if *button == MouseButton::Middle =>
            {
                Some(*at)
            }
            _ => None,
        }
    }

    /// Texto com Tab, Escape e outros: mudaria o foco no meio da digitação.
    pub(crate) fn has_control_character(&self) -> bool {
        let refused = |c: char| c.is_control() && c != '\n';
        matches!(self, Self::TypeText(text) if text.as_str().contains(refused))
    }

    /// Digitar ou colar sem saber em que campo. Teclas de jogo e de navegação
    /// passam, porque muitos apps não informam o foco.
    pub(crate) fn needs_known_focus(&self) -> bool {
        match self {
            Self::TypeText(_) => true,
            Self::Press(hotkey) => {
                let held = hotkey.modifiers();
                match hotkey.key() {
                    Key::Char('v') => held.ctrl || held.meta,
                    Key::Insert => held.shift,
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// `true` se a ação pode escrever no campo com foco ou enviar o que há nele.
    /// Num campo de senha só passam Tab e Escape, que servem para sair dele.
    pub(crate) fn writes_to_focus(&self) -> bool {
        let leaves_field = |key| matches!(key, Key::Tab | Key::Escape);
        match self {
            Self::TypeText(_) => true,
            Self::Press(hotkey) => {
                let held = hotkey.modifiers();
                !leaves_field(hotkey.key()) || held.ctrl || held.alt || held.meta
            }
            Self::KeyDown(HeldKey::Key(key)) => !leaves_field(*key),
            Self::KeyDown(HeldKey::Modifier(modifier)) => *modifier != Modifier::Shift,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureTarget {
    Screen,
    Window(WindowId),
    Region(Rect),
}

/// Imagem RGBA capturada.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Frame({}x{})", self.width, self.height)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum LaunchTarget {
    App(String),
    Url(WebUrl),
    Path(PathBuf),
}

impl fmt::Debug for LaunchTarget {
    /// Caminho, endereço e nome podem ter dados do usuário.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::App(_) => "App(<oculto>)",
            Self::Url(_) => "Url(<oculto>)",
            Self::Path(_) => "Path(<oculto>)",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    Accessibility,
    ScreenCapture,
    Input,
    Microphone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionReport {
    pub accessibility: bool,
    pub screen_capture: bool,
    pub input: bool,
    pub microphone: bool,
}

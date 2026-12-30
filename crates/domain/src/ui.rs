//! Retrato da interface: janelas, elementos e sua forma compacta para o modelo.

use std::fmt::{self, Write};

use crate::ids::{ElementId, SnapshotGeneration, WindowId};
use crate::secret::TypedText;

const MAX_TEXT_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, point: Point) -> bool {
        let inside = |value: i32, start: i32, len: u32| {
            let offset = i64::from(value) - i64::from(start);
            (0..i64::from(len)).contains(&offset)
        };
        inside(point.x, self.x, self.width) && inside(point.y, self.y, self.height)
    }

    pub fn center(&self) -> Point {
        let middle =
            |start: i32, len: u32| start.saturating_add(i32::try_from(len / 2).unwrap_or(i32::MAX));
        Point {
            x: middle(self.x, self.width),
            y: middle(self.y, self.height),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Window,
    Button,
    CheckBox,
    RadioButton,
    TextField,
    ComboBox,
    ListItem,
    MenuItem,
    Tab,
    Link,
    Image,
    Text,
    Group,
    Other,
}

impl Role {
    fn label(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Button => "button",
            Self::CheckBox => "checkbox",
            Self::RadioButton => "radio",
            Self::TextField => "text_field",
            Self::ComboBox => "combo_box",
            Self::ListItem => "list_item",
            Self::MenuItem => "menu_item",
            Self::Tab => "tab",
            Self::Link => "link",
            Self::Image => "image",
            Self::Text => "text",
            Self::Group => "group",
            Self::Other => "other",
        }
    }
}

/// O que um elemento aceita pela API de acessibilidade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Press,
    Toggle,
    SetValue,
    Select,
}

/// Uma ação pedida à API de acessibilidade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementAction {
    Press,
    SetToggle(bool),
    SetValue(TypedText),
    Select,
    /// Põe o cursor de texto no elemento, sem usar o ponteiro.
    Focus,
}

impl ElementAction {
    /// O que o elemento precisa oferecer. Receber o foco não é anunciado por todos:
    /// quem pede confere depois se ele chegou.
    pub fn requires(&self) -> Option<Capability> {
        match self {
            Self::Press => Some(Capability::Press),
            Self::SetToggle(_) => Some(Capability::Toggle),
            Self::SetValue(_) => Some(Capability::SetValue),
            Self::Select => Some(Capability::Select),
            Self::Focus => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ElementState {
    pub enabled: bool,
    pub focused: bool,
    /// Campo de senha ou equivalente: o valor nunca sai da máquina.
    pub protected: bool,
    pub offscreen: bool,
    pub checked: Option<bool>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct UiNode {
    pub id: ElementId,
    pub role: Role,
    pub name: String,
    pub value: Option<String>,
    pub bounds: Rect,
    pub state: ElementState,
    pub capabilities: Vec<Capability>,
}

impl UiNode {
    pub fn accepts(&self, action: &ElementAction) -> bool {
        let needed = action.requires();
        needed.is_none_or(|capability| self.capabilities.contains(&capability))
    }
}

impl fmt::Debug for UiNode {
    /// Nome e valor vêm da tela e podem ser privados: só o tamanho aparece.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UiNode")
            .field("id", &self.id)
            .field("role", &self.role)
            .field("name_chars", &self.name.chars().count())
            .field(
                "value_chars",
                &self.value.as_ref().map(|v| v.chars().count()),
            )
            .field("bounds", &self.bounds)
            .field("state", &self.state)
            .field("capabilities", &self.capabilities)
            .finish()
    }
}

/// Identidade verificável de uma janela: o handle sozinho pode ser reutilizado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowIdentity {
    pub id: WindowId,
    pub process_id: u32,
    pub process_name: String,
}

impl WindowIdentity {
    /// Falha fechado: processo desconhecido nunca confere.
    pub fn is_same_window(&self, other: &Self) -> bool {
        !self.process_name.is_empty() && self == other
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub identity: WindowIdentity,
    pub title: String,
    pub bounds: Rect,
    pub minimized: bool,
}

impl fmt::Debug for WindowInfo {
    /// O título pode ter texto do usuário.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WindowInfo")
            .field("identity", &self.identity)
            .field("bounds", &self.bounds)
            .field("minimized", &self.minimized)
            .finish_non_exhaustive()
    }
}

/// Referência a um elemento de um retrato específico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElementHandle {
    pub window: WindowId,
    pub generation: SnapshotGeneration,
    pub id: ElementId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiSnapshot {
    pub generation: SnapshotGeneration,
    pub window: WindowInfo,
    pub nodes: Vec<UiNode>,
}

impl UiSnapshot {
    /// Uma linha por elemento. Texto vindo da tela é saneado para não forjar linhas.
    pub fn render_compact(&self) -> String {
        let mut out = format!(
            "window \"{}\" [{}]\n",
            sanitize(&self.window.title),
            sanitize(&self.window.identity.process_name)
        );
        for node in &self.nodes {
            render_node(&mut out, node);
        }
        out
    }
}

fn render_node(out: &mut String, node: &UiNode) {
    let Rect {
        x,
        y,
        width,
        height,
    } = node.bounds;
    // Escrever em `String` não falha.
    let _ = write!(
        out,
        "{} {} \"{}\" @{x},{y} {width}x{height}",
        node.id,
        node.role.label(),
        sanitize(&node.name)
    );
    if let Some(value) = node.value.as_deref().filter(|_| !node.state.protected) {
        let _ = write!(out, " value=\"{}\"", sanitize(value));
    }
    let state = node.state;
    let flags: Vec<&str> = [
        (state.focused, "focused"),
        (state.checked == Some(true), "checked"),
        (state.checked == Some(false), "unchecked"),
        (!state.enabled, "disabled"),
        (state.protected, "protected"),
        (state.offscreen, "offscreen"),
    ]
    .into_iter()
    .filter_map(|(on, label)| on.then_some(label))
    .collect();
    if !flags.is_empty() {
        let _ = write!(out, " {{{}}}", flags.join(","));
    }
    out.push('\n');
}

fn sanitize(text: &str) -> String {
    text.chars()
        .take(MAX_TEXT_CHARS)
        .map(|c| match c {
            '"' => '\'',
            '\u{2028}' | '\u{2029}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

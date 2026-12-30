//! Uma tarefa gravada: a tela, o roteiro do modelo e o que deve acontecer.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::num::{NonZeroU16, NonZeroU32};

use serde::Deserialize;
use vereda_domain::{
    Capability, ElementAction, ElementId, ElementState, Rect, Role, UiNode, WindowId,
    WindowIdentity, WindowInfo,
};
use vereda_platform::WindowOp;
use vereda_platform::fake::{FakeCall, FakeDesktop};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    pub request: String,
    /// A primeira começa na frente.
    windows: Vec<Window>,
    /// Uma resposta do modelo por turno.
    pub turns: Vec<String>,
    /// O que a pessoa responde a cada confirmação, em ordem.
    #[serde(default)]
    pub approvals: Vec<bool>,
    /// Como a tela reage a cada efeito, escrito como em `effects`.
    #[serde(default)]
    reactions: BTreeMap<String, Reaction>,
    pub expect: Expect,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    pub outcome: Ending,
    /// Tudo o que chegou ao sistema, em ordem: `press e2`, `set e1 = oi`.
    pub effects: Vec<String>,
    #[serde(default)]
    pub asked: usize,
    #[serde(default)]
    pub refused: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    Completed,
    NeedsUser,
    Stalled,
    StepLimit,
    Failed,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    id: u64,
    process: String,
    title: String,
    elements: Vec<Element>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Element {
    id: NonZeroU16,
    role: Kind,
    name: String,
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    protected: bool,
    #[serde(default)]
    checked: Option<bool>,
}

/// Os tipos de elemento que as gravações usam.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Button,
    CheckBox,
    TextField,
    ListItem,
    Link,
    Text,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reaction {
    /// Entram na tela, ou trocam o elemento de mesmo número.
    #[serde(default)]
    show: Vec<Element>,
    #[serde(default)]
    hide: Vec<ElementId>,
}

impl Element {
    /// Cada elemento fica em uma linha, na ordem dos números.
    fn node(&self) -> UiNode {
        let row = i32::from(self.id.get());
        let (role, capabilities) = match self.role {
            Kind::Button => (Role::Button, vec![Capability::Press]),
            Kind::CheckBox => (Role::CheckBox, vec![Capability::Toggle]),
            Kind::TextField => (Role::TextField, vec![Capability::SetValue]),
            Kind::ListItem => (Role::ListItem, vec![Capability::Select]),
            Kind::Link => (Role::Link, vec![Capability::Press]),
            Kind::Text => (Role::Text, Vec::new()),
        };
        UiNode {
            id: number(self.id),
            role,
            name: self.name.clone(),
            value: self.value.clone(),
            bounds: Rect::new(10, row * 32, 200, 28),
            state: ElementState {
                enabled: true,
                focused: self.focused,
                protected: self.protected,
                offscreen: false,
                checked: self.checked,
            },
            capabilities,
        }
    }
}

impl Window {
    fn info(&self) -> WindowInfo {
        WindowInfo {
            identity: WindowIdentity {
                id: WindowId(self.id),
                process_id: 100 + u32::try_from(self.id).unwrap_or(0),
                process_name: self.process.clone(),
            },
            title: self.title.clone(),
            bounds: Rect::new(0, 0, 1000, 900),
            minimized: false,
        }
    }
}

impl Scenario {
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// A tela do começo, que reage como a gravação manda.
    pub fn desktop(&self) -> FakeDesktop {
        let desktop = self.windows.iter().fold(FakeDesktop::new(), |all, window| {
            let nodes = window.elements.iter().map(Element::node).collect();
            all.with_window(window.info(), nodes)
        });
        let reactions = self.reactions.clone();
        desktop.after_each(move |desktop, call| {
            let effect = describe(call);
            let reaction = effect.and_then(|effect| reactions.get(&effect));
            if let (Some(reaction), Some(window)) = (reaction, front(desktop)) {
                desktop.edit_nodes(window, |nodes| reaction.apply(nodes));
            }
            Ok(())
        });
        desktop
    }
}

impl Reaction {
    fn apply(&self, nodes: &mut Vec<UiNode>) {
        let gone = |id: ElementId| {
            self.hide.contains(&id) || self.show.iter().any(|element| number(element.id) == id)
        };
        nodes.retain(|node| !gone(node.id));
        nodes.extend(self.show.iter().map(Element::node));
        nodes.sort_by_key(|node| node.id);
    }
}

fn number(id: NonZeroU16) -> ElementId {
    ElementId::from(NonZeroU32::from(id))
}

fn front(desktop: &FakeDesktop) -> Option<WindowId> {
    use vereda_platform::WindowManager;
    let window = desktop.foreground_window().ok().flatten()?;
    Some(window.identity.id)
}

/// O efeito em uma linha. `None` para o que não muda nada: mover o ponteiro, soltar
/// teclas, tirar uma captura.
pub fn describe(call: &FakeCall) -> Option<String> {
    use vereda_platform::InputAction as Input;
    Some(match call {
        FakeCall::Invoke(target, action) => match action {
            ElementAction::Press => format!("press {}", target.id),
            ElementAction::Focus => format!("focus {}", target.id),
            ElementAction::Select => format!("select {}", target.id),
            ElementAction::SetToggle(on) => format!("toggle {} {on}", target.id),
            ElementAction::SetValue(text) => format!("set {} = {}", target.id, text.as_str()),
        },
        FakeCall::Input(Input::TypeText(text)) => format!("type {}", text.as_str()),
        FakeCall::Input(Input::Press(keys)) => format!("keys {keys}"),
        FakeCall::Input(Input::Click { at, count, .. }) => {
            format!("click {},{} x{count}", at.x, at.y)
        }
        FakeCall::Input(Input::Scroll { dx, dy, .. }) => format!("scroll {dx},{dy}"),
        FakeCall::Input(Input::Drag { from, to, .. }) => {
            format!("drag {},{} {},{}", from.x, from.y, to.x, to.y)
        }
        FakeCall::Focus(window) => format!("focus {}", window.0),
        FakeCall::Control(window, op) => format!("{} {}", operation(*op), window.0),
        FakeCall::ClipboardWrite(text) => format!("copy {}", text.as_str()),
        FakeCall::ClipboardFiles(paths) => {
            let mut out = String::from("copy files");
            for path in paths {
                // Escrever em `String` não falha.
                let _ = write!(out, " {}", path.display());
            }
            out
        }
        FakeCall::Launch(target) => format!("launch {target:?}"),
        FakeCall::FocusTab(tab) => format!("tab {tab}"),
        FakeCall::Input(_) | FakeCall::Capture(_) | FakeCall::ReleaseAll => return None,
    })
}

fn operation(op: WindowOp) -> &'static str {
    match op {
        WindowOp::Minimize => "minimize",
        WindowOp::Maximize => "maximize",
        WindowOp::Restore => "restore",
        WindowOp::Close => "close",
    }
}

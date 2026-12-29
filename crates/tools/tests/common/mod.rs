//! Um editor falso e o caminho completo, do JSON do modelo até o desktop.

#![allow(clippy::unwrap_used, dead_code)]

use std::cell::Cell;
use std::time::Duration;

use vereda_domain::{
    Capability, ElementId, ElementState, Exclusions, RawStep, Rect, Role, ToolName, UiNode,
    WindowId, WindowIdentity, WindowInfo,
};
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_platform::{Accessibility, InputAction, Shielded, WindowManager};
use vereda_tools::{ToolCall, ToolContext, ToolError, ToolHost};

pub const APP: WindowId = WindowId(1);

pub fn node(number: u32, role: Role, name: &str, capabilities: &[Capability]) -> UiNode {
    UiNode {
        id: ElementId::new(number).unwrap(),
        role,
        name: name.into(),
        value: None,
        bounds: Rect::new(10, i32::try_from(number).unwrap() * 40, 100, 30),
        state: ElementState {
            enabled: true,
            checked: (role == Role::CheckBox).then_some(false),
            ..ElementState::default()
        },
        capabilities: capabilities.to_vec(),
    }
}

pub fn desktop() -> FakeDesktop {
    let info = WindowInfo {
        identity: WindowIdentity {
            id: APP,
            process_id: 7,
            process_name: "editor.exe".into(),
        },
        title: "Editor".into(),
        bounds: Rect::new(0, 0, 400, 400),
        minimized: false,
    };
    let nodes = vec![
        node(
            1,
            Role::TextField,
            "Assunto",
            &[Capability::Press, Capability::SetValue],
        ),
        node(
            2,
            Role::CheckBox,
            "Lembrar",
            &[Capability::Press, Capability::Toggle],
        ),
        node(3, Role::Button, "Salvar", &[Capability::Press]),
        node(4, Role::Image, "Foto", &[]),
    ];
    FakeDesktop::new().with_window(info, nodes)
}

pub struct Host {
    pub screenshots: bool,
    pub send_tree: bool,
    pub cancel_after: Option<u32>,
    pub pauses: Cell<u32>,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            screenshots: true,
            send_tree: true,
            cancel_after: None,
            pauses: Cell::new(0),
        }
    }
}

impl ToolHost for Host {
    fn pause(&self, _: Duration) {
        self.pauses.set(self.pauses.get() + 1);
    }

    fn cancelled(&self) -> bool {
        self.cancel_after.is_some_and(|n| self.pauses.get() >= n)
    }

    fn may_send_screenshots(&self) -> bool {
        self.screenshots
    }

    fn may_send_ui_tree(&self) -> bool {
        self.send_tree
    }
}

pub fn call(tool: ToolName, args: &str) -> Result<ToolCall, ToolError> {
    ToolCall::parse(&RawStep {
        tool,
        args: args.into(),
    })
}

pub fn run_with(
    raw: &FakeDesktop,
    host: &Host,
    tool: ToolName,
    args: &str,
) -> vereda_tools::ObservedAction {
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    let snapshot = platform.ui_tree(APP).unwrap();
    let window = platform.windows().unwrap()[0].clone();
    let context = ToolContext::new(&platform, host, window, Some(snapshot)).unwrap();
    call(tool, args).unwrap().execute(&context)
}

pub fn run(raw: &FakeDesktop, tool: ToolName, args: &str) -> vereda_tools::ObservedAction {
    run_with(raw, &Host::default(), tool, args)
}

pub fn inputs(raw: &FakeDesktop) -> Vec<InputAction> {
    raw.calls()
        .into_iter()
        .filter_map(|c| match c {
            FakeCall::Input(action) => Some(action),
            _ => None,
        })
        .collect()
}

//! Peças de tela usadas pelos testes da política.

#![allow(clippy::unwrap_used, dead_code)]

use vereda_domain::{
    Capability, ElementHandle, ElementId, ElementState, Rect, RiskTier, Role, SnapshotGeneration,
    ToolName, UiNode, UiSnapshot, WindowId, WindowIdentity, WindowInfo,
};
use vereda_policy::{ActionArgs, ActionContext, CallDetails, LiveDesktop, TargetSpec, classify};

pub fn id(number: u32) -> ElementId {
    ElementId::new(number).unwrap()
}

pub fn node(number: u32, role: Role, name: &str) -> UiNode {
    let row = i32::try_from(number).unwrap() * 40;
    UiNode {
        id: id(number),
        role,
        name: name.into(),
        value: None,
        bounds: Rect::new(10, row, 100, 30),
        state: ElementState {
            enabled: true,
            ..ElementState::default()
        },
        capabilities: match role {
            Role::TextField => vec![Capability::Press, Capability::SetValue],
            Role::Window | Role::Group | Role::Text => vec![],
            _ => vec![Capability::Press],
        },
    }
}

pub fn window(process: &str) -> WindowInfo {
    WindowInfo {
        identity: WindowIdentity {
            id: WindowId(1),
            process_id: 101,
            process_name: process.into(),
        },
        title: "Janela".into(),
        bounds: Rect::new(0, 0, 800, 600),
        minimized: false,
    }
}

pub fn snapshot(generation: u64, nodes: Vec<UiNode>) -> UiSnapshot {
    UiSnapshot {
        generation: SnapshotGeneration(generation),
        window: window("chat.exe"),
        nodes,
    }
}

pub fn live() -> LiveDesktop {
    let window = window("chat.exe");
    LiveDesktop {
        foreground: Some(window.identity.clone()),
        windows: vec![window],
        focus: None,
        generation: Some(SnapshotGeneration(5)),
    }
}

pub fn element(generation: u64, number: u32) -> TargetSpec {
    let window = window("chat.exe").identity;
    TargetSpec::Element {
        handle: ElementHandle {
            window: window.id,
            generation: SnapshotGeneration(generation),
            id: id(number),
        },
        window,
    }
}

pub fn details(tool: ToolName, args: &str) -> CallDetails {
    CallDetails::read(tool, &ActionArgs::parse(args).unwrap()).unwrap()
}

pub fn with_args(tool: ToolName, args: &str) -> RiskTier {
    classify(&ActionContext {
        details: Some(&details(tool, args)),
        ..ActionContext::new(tool)
    })
}

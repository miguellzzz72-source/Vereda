//! Área de trabalho falsa usada pelos testes: um editor, um formulário de login
//! e um gerenciador de senhas.

#![allow(clippy::unwrap_used, dead_code)]

use vereda_domain::{
    Capability, ElementId, ElementState, Point, Rect, Role, UiNode, WindowId, WindowIdentity,
    WindowInfo,
};
use vereda_platform::fake::FakeDesktop;

pub const EDITOR: WindowId = WindowId(1);
pub const VAULT: WindowId = WindowId(2);

pub const SUBJECT: u32 = 1;
pub const PASSWORD: u32 = 2;
pub const REMEMBER: u32 = 3;

pub fn id(number: u32) -> ElementId {
    ElementId::new(number).unwrap()
}

fn window(window: WindowId, process: &str, title: &str, bounds: Rect) -> WindowInfo {
    WindowInfo {
        identity: WindowIdentity {
            id: window,
            process_id: 100 + u32::try_from(window.0).unwrap(),
            process_name: process.into(),
        },
        title: title.into(),
        bounds,
        minimized: false,
    }
}

fn node(number: u32, role: Role, name: &str, bounds: Rect, protected: bool) -> UiNode {
    UiNode {
        id: id(number),
        role,
        name: name.into(),
        value: protected.then(|| "hunter2".to_string()),
        bounds,
        state: ElementState {
            enabled: true,
            protected,
            checked: (role == Role::CheckBox).then_some(false),
            ..ElementState::default()
        },
        capabilities: match role {
            Role::CheckBox => vec![Capability::Press, Capability::Toggle],
            Role::TextField => vec![Capability::Press, Capability::SetValue],
            _ => vec![Capability::Press],
        },
    }
}

pub fn center_of(number: u32) -> Point {
    Point {
        x: 50,
        y: i32::try_from(number).unwrap() * 40 + 10,
    }
}

fn row(number: u32) -> Rect {
    Rect::new(10, i32::try_from(number).unwrap() * 40, 200, 30)
}

/// O editor está na frente; o cofre fica ao lado, sem sobrepor.
pub fn desktop() -> FakeDesktop {
    FakeDesktop::new()
        .with_window(
            window(EDITOR, "editor.exe", "Entrar", Rect::new(0, 0, 400, 300)),
            vec![
                node(SUBJECT, Role::TextField, "Usuário", row(SUBJECT), false),
                node(PASSWORD, Role::TextField, "Senha", row(PASSWORD), true),
                node(REMEMBER, Role::CheckBox, "Lembrar", row(REMEMBER), false),
            ],
        )
        .with_window(
            window(
                VAULT,
                "1Password.exe",
                "Banco - cofre",
                Rect::new(500, 0, 300, 300),
            ),
            vec![node(
                1,
                Role::Button,
                "Copiar",
                Rect::new(510, 40, 80, 30),
                false,
            )],
        )
}

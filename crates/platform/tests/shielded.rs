//! A proteção vale para qualquer backend: senhas e gerenciadores ficam de fora.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use vereda_domain::{
    ElementAction, ElementHandle, Exclusions, Hotkey, Modifier, Point, Rect, WindowIdentity,
    WindowInfo,
};
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_platform::{
    Accessibility, CaptureTarget, HeldKey, InputAction, InputSynth, LaunchTarget, Launcher,
    MouseButton, PlatformError, Screen, Shielded, TypedText, WindowManager,
};

/// A plataforma protegida e um segundo acesso ao mesmo desktop falso.
fn shielded() -> (Shielded<FakeDesktop>, FakeDesktop) {
    let raw = desktop();
    (Shielded::new(raw.clone(), Exclusions::default()), raw)
}

fn click_at(at: Point) -> InputAction {
    InputAction::Click {
        at,
        button: MouseButton::Left,
        count: 1,
    }
}

fn on_password_field() -> (Shielded<FakeDesktop>, FakeDesktop) {
    let (platform, raw) = shielded();
    platform.send(&click_at(center_of(PASSWORD))).unwrap();
    (platform, raw)
}

fn keys(text: &str) -> InputAction {
    InputAction::Press(text.parse::<Hotkey>().unwrap())
}

fn excluded<T: std::fmt::Debug>(result: Result<T, PlatformError>) {
    assert!(
        matches!(result, Err(PlatformError::Excluded { .. })),
        "{result:?}"
    );
}

#[test]
fn password_values_never_leave_the_platform() {
    let (platform, raw) = on_password_field();
    let stored = raw.focused_element().unwrap().unwrap().value;
    assert_eq!(stored.as_deref(), Some("hunter2"));
    let tree = platform.ui_tree(EDITOR).unwrap();
    assert!(tree.nodes.iter().all(|n| n.value.is_none()));
    assert_eq!(platform.focused_element().unwrap().unwrap().value, None);
}

#[test]
fn nothing_can_be_typed_pasted_or_submitted_in_a_password_field() {
    let (platform, raw) = on_password_field();
    let before = raw.calls().len();
    let w = "w".parse::<Hotkey>().unwrap().key();
    for action in [
        InputAction::TypeText(TypedText::new("x")),
        keys("ctrl+v"),
        keys("shift+insert"),
        keys("enter"),
        keys("ctrl+tab"),
        InputAction::KeyDown(HeldKey::Key(w)),
        InputAction::KeyDown(HeldKey::Modifier(Modifier::Ctrl)),
    ] {
        assert!(
            matches!(platform.send(&action), Err(PlatformError::ProtectedField)),
            "passou {action:?}"
        );
    }
    let generation = platform.ui_tree(EDITOR).unwrap().generation;
    let password = ElementHandle {
        window: EDITOR,
        generation,
        id: id(PASSWORD),
    };
    assert!(matches!(
        platform.invoke(&password, &ElementAction::SetValue("x".into())),
        Err(PlatformError::ProtectedField)
    ));
    assert_eq!(raw.calls().len(), before);
}

#[test]
fn the_user_can_still_be_taken_out_of_a_password_field() {
    let (platform, _raw) = on_password_field();
    platform.send(&keys("tab")).unwrap();
    platform.send(&keys("shift+tab")).unwrap();
    platform.send(&keys("escape")).unwrap();
    platform.send(&click_at(center_of(SUBJECT))).unwrap();
    platform
        .send(&InputAction::TypeText(TypedText::new("ana")))
        .unwrap();
}

#[test]
fn excluded_apps_are_not_read_focused_or_launched() {
    let (platform, raw) = shielded();
    let vault = platform.windows().unwrap()[1].clone();
    assert_eq!(vault.title, "", "o título do cofre vazou");
    excluded(platform.ui_tree(VAULT));
    excluded(platform.capture(CaptureTarget::Window(VAULT)));
    excluded(platform.focus_window(&vault.identity));
    excluded(platform.launch(&LaunchTarget::App("1Password".into())));
    assert!(raw.calls().is_empty());
}

#[test]
fn pointer_cannot_touch_an_excluded_window_even_from_another_app() {
    let (platform, raw) = shielded();
    let over_vault = Point { x: 520, y: 50 };
    excluded(platform.send(&click_at(over_vault)));
    excluded(platform.send(&InputAction::Drag {
        from: center_of(SUBJECT),
        to: over_vault,
        button: MouseButton::Left,
    }));
    assert!(raw.calls().is_empty());
}

#[test]
fn screen_capture_is_refused_while_a_password_manager_is_visible() {
    let (platform, _raw) = shielded();
    excluded(platform.capture(CaptureTarget::Screen));
    excluded(platform.capture(CaptureTarget::Region(Rect::new(0, 0, 10, 10))));
    platform.capture(CaptureTarget::Window(EDITOR)).unwrap();
}

#[test]
fn input_is_refused_while_an_excluded_app_is_in_front() {
    let (platform, raw) = shielded();
    raw.bring_to_front(VAULT);
    excluded(platform.send(&InputAction::TypeText(TypedText::new("x"))));
    excluded(platform.send(&keys("ctrl+c")));
    excluded(platform.focused_element());
}

#[test]
fn launching_by_full_path_does_not_get_around_the_exclusion() {
    let (platform, raw) = shielded();
    let path = "C:/Program Files/1Password/1Password.exe";
    excluded(platform.launch(&LaunchTarget::App(path.into())));
    excluded(platform.launch(&LaunchTarget::Path(path.into())));
    assert!(raw.calls().is_empty());
}

#[test]
fn a_window_whose_process_is_unknown_is_not_trusted() {
    let unknown = WindowInfo {
        identity: WindowIdentity {
            id: EDITOR,
            process_id: 4,
            process_name: String::new(),
        },
        title: "Algo com privilégio elevado".into(),
        bounds: Rect::new(0, 0, 400, 300),
        minimized: false,
    };
    let raw = FakeDesktop::new().with_window(unknown, Vec::new());
    let platform = Shielded::new(raw.clone(), Exclusions::default());

    let refused = |result: Result<(), PlatformError>| {
        assert!(
            matches!(result, Err(PlatformError::UnknownProcess)),
            "{result:?}"
        );
    };
    refused(platform.ui_tree(EDITOR).map(drop));
    refused(platform.capture(CaptureTarget::Screen).map(drop));
    refused(platform.send(&keys("tab")));
    assert_eq!(platform.windows().unwrap()[0].title, "");
    assert!(raw.calls().is_empty());
}

#[test]
fn releasing_is_never_blocked() {
    let (platform, raw) = on_password_field();
    raw.bring_to_front(VAULT);
    let w = "w".parse::<Hotkey>().unwrap().key();
    platform.send(&InputAction::KeyUp(HeldKey::Key(w))).unwrap();
    platform
        .send(&InputAction::ButtonUp {
            at: Point { x: 520, y: 50 },
            button: MouseButton::Left,
        })
        .unwrap();
    platform.release_all().unwrap();
    assert_eq!(raw.calls().last(), Some(&FakeCall::ReleaseAll));
}

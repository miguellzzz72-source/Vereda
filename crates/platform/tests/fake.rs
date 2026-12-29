//! O backend falso se comporta como uma área de trabalho simples e previsível.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use vereda_domain::{ElementAction, ElementHandle, Hotkey, SecretId, SecretStore, SecretString};
use vereda_platform::fake::{FakeCall, MemorySecretStore};
use vereda_platform::{
    Accessibility, CaptureTarget, Clipboard, ClipboardContent, HeldKey, InputAction, InputSynth,
    MouseButton, Permission, PlatformError, Screen, TypedText, WindowManager,
};

fn click(number: u32) -> InputAction {
    InputAction::Click {
        at: center_of(number),
        button: MouseButton::Left,
        count: 1,
    }
}

#[test]
fn clicking_focuses_and_typing_fills_the_focused_field() {
    let desktop = desktop();
    desktop.send(&click(SUBJECT)).unwrap();
    desktop
        .send(&InputAction::TypeText(TypedText::new("ana")))
        .unwrap();
    let focused = desktop.focused_element().unwrap().unwrap();
    assert_eq!(focused.id, id(SUBJECT));
    assert_eq!(focused.value.as_deref(), Some("ana"));
}

#[test]
fn every_change_bumps_the_generation_and_stales_old_handles() {
    let desktop = desktop();
    let before = desktop.ui_tree(EDITOR).unwrap().generation;
    let handle = ElementHandle {
        window: EDITOR,
        generation: before,
        id: id(REMEMBER),
    };
    desktop
        .invoke(&handle, &ElementAction::SetToggle(true))
        .unwrap();
    assert!(desktop.ui_tree(EDITOR).unwrap().generation > before);
    assert!(matches!(
        desktop.invoke(&handle, &ElementAction::Press),
        Err(PlatformError::StaleElement)
    ));
}

#[test]
fn unsupported_element_actions_are_refused() {
    let desktop = desktop();
    let generation = desktop.ui_tree(EDITOR).unwrap().generation;
    let handle = ElementHandle {
        window: EDITOR,
        generation,
        id: id(SUBJECT),
    };
    assert!(matches!(
        desktop.invoke(&handle, &ElementAction::SetToggle(true)),
        Err(PlatformError::UnsupportedAction)
    ));
}

#[test]
fn release_all_drops_every_held_key_and_button() {
    let desktop = desktop();
    desktop
        .send(&InputAction::KeyDown(HeldKey::Key(
            "w".parse::<Hotkey>().unwrap().key(),
        )))
        .unwrap();
    desktop
        .send(&InputAction::ButtonDown {
            at: center_of(SUBJECT),
            button: MouseButton::Left,
        })
        .unwrap();
    assert_eq!(desktop.held_count(), 2);
    desktop.release_all().unwrap();
    assert_eq!(desktop.held_count(), 0);
    assert_eq!(desktop.calls().last(), Some(&FakeCall::ReleaseAll));
}

#[test]
fn missing_permissions_are_typed_errors() {
    let desktop = desktop();
    desktop.revoke(Permission::ScreenCapture);
    desktop.revoke(Permission::Input);
    assert!(matches!(
        desktop.capture(CaptureTarget::Screen),
        Err(PlatformError::PermissionDenied(Permission::ScreenCapture))
    ));
    assert!(matches!(
        desktop.send(&click(SUBJECT)),
        Err(PlatformError::PermissionDenied(Permission::Input))
    ));
    assert!(desktop.calls().is_empty());
}

#[test]
fn focus_requires_the_window_to_still_be_the_same_one() {
    let desktop = desktop();
    let mut identity = desktop.windows().unwrap()[1].identity.clone();
    identity.process_id += 1;
    assert!(matches!(
        desktop.focus_window(&identity),
        Err(PlatformError::WindowNotFound)
    ));
}

#[test]
fn typed_and_copied_text_stay_out_of_debug_output() {
    let desktop = desktop();
    desktop.send(&click(SUBJECT)).unwrap();
    desktop
        .send(&InputAction::TypeText(TypedText::new("texto-privado")))
        .unwrap();
    desktop.write_text("outro-privado").unwrap();
    let shown = format!("{:?}", desktop.calls());
    assert!(!shown.contains("privado"), "{shown}");
    assert_eq!(
        desktop.read_clipboard().unwrap(),
        ClipboardContent::Text("outro-privado".into())
    );
}

#[test]
fn memory_secret_store_round_trips() {
    let store = MemorySecretStore::default();
    let key = SecretId::new("provider.key").unwrap();
    assert!(store.get(&key).unwrap().is_none());
    store.set(&key, SecretString::new("valor")).unwrap();
    assert_eq!(store.get(&key).unwrap().unwrap().expose(), "valor");
    store.delete(&key).unwrap();
    assert!(store.get(&key).unwrap().is_none());
}

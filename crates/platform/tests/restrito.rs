//! Modo restrito: o agente só enxerga e toca um único app.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::PathBuf;

use common::*;
use vereda_domain::{Exclusions, Rect, WebUrl};
use vereda_platform::fake::FakeDesktop;
use vereda_platform::{
    Accessibility, CaptureTarget, Clipboard, Files, InputAction, InputSynth, LaunchTarget,
    Launcher, MouseButton, PlatformError, Screen, Shielded, WindowManager,
};

fn only_editor() -> (Shielded<FakeDesktop>, FakeDesktop) {
    let raw = desktop();
    let platform = Shielded::new(raw.clone(), Exclusions::empty()).confined_to("editor.exe");
    (platform, raw)
}

#[test]
fn the_allowed_app_works_and_every_other_one_is_invisible() {
    let (platform, raw) = only_editor();
    platform.ui_tree(EDITOR).unwrap();
    assert!(matches!(
        platform.ui_tree(VAULT),
        Err(PlatformError::Excluded { .. })
    ));
    assert_eq!(platform.windows().unwrap()[1].title, "");
    raw.bring_to_front(VAULT);
    assert!(platform.focused_element().is_err());
}

#[test]
fn nothing_outside_the_app_can_be_opened_listed_or_copied() {
    let (platform, raw) = only_editor();
    let confined = |result: Result<(), PlatformError>| {
        assert!(matches!(result, Err(PlatformError::Confined)), "{result:?}");
    };
    let url = WebUrl::parse("https://example.com").unwrap();
    confined(platform.launch(&LaunchTarget::Url(url)));
    confined(platform.launch(&LaunchTarget::Path(PathBuf::from("/x/a.txt"))));
    confined(platform.list_files(&PathBuf::from("/x"), None, 5).map(drop));
    confined(platform.read_clipboard().map(drop));
    confined(platform.write_text("x"));
    confined(platform.write_files(&[PathBuf::from("/x/a.txt")]));
    assert!(platform.capture(CaptureTarget::Screen).is_err());
    assert!(raw.calls().is_empty());
}

#[test]
fn another_app_behind_the_allowed_one_does_not_block_the_pointer() {
    let (platform, raw) = only_editor();
    // Uma janela de outro programa ocupa a mesma área (como as barras que
    // modificadores de aparência criam), mas não é ela que recebe o clique.
    raw.move_window(VAULT, Rect::new(0, 0, 400, 300));
    let click = InputAction::Click {
        at: center_of(SUBJECT),
        button: MouseButton::Left,
        count: 1,
    };
    platform.send(&click).unwrap();

    raw.pin_on_top(VAULT);
    let before = raw.calls().len();
    assert!(matches!(
        platform.send(&click),
        Err(PlatformError::Excluded { .. })
    ));
    assert_eq!(raw.calls().len(), before);
}

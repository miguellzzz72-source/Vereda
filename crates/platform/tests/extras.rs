//! Abas, controle de janela, arquivos e área de transferência sob proteção.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::PathBuf;

use common::*;
use vereda_domain::{Exclusions, WindowIdentity, WindowInfo};
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_platform::{
    BrowserTab, Clipboard, ClipboardContent, FileEntry, Files, PlatformError, Shielded, Tabs,
    WindowManager, WindowOp,
};

fn tab(id: u64, window: vereda_domain::WindowId, title: &str) -> BrowserTab {
    BrowserTab {
        id,
        window,
        title: title.into(),
        url: None,
        active: false,
    }
}

fn shielded(raw: &FakeDesktop) -> Shielded<FakeDesktop> {
    Shielded::new(raw.clone(), Exclusions::default())
}

fn identity(raw: &FakeDesktop, index: usize) -> WindowIdentity {
    let windows: Vec<WindowInfo> = raw.windows().unwrap();
    windows[index].identity.clone()
}

#[test]
fn closing_a_window_with_several_tabs_is_ambiguous() {
    let raw = desktop()
        .with_tab(tab(1, EDITOR, "Um"))
        .with_tab(tab(2, EDITOR, "Dois"));
    let platform = shielded(&raw);
    let editor = identity(&raw, 0);
    assert!(matches!(
        platform.control_window(&editor, WindowOp::Close),
        Err(PlatformError::AmbiguousClose { tabs: 2 })
    ));
    assert!(raw.calls().is_empty());
    platform
        .control_window(&editor, WindowOp::Minimize)
        .unwrap();
}

#[test]
fn closing_a_single_tab_window_is_allowed() {
    let raw = desktop().with_tab(tab(1, EDITOR, "Um"));
    let platform = shielded(&raw);
    let editor = identity(&raw, 0);
    platform.control_window(&editor, WindowOp::Close).unwrap();
    assert_eq!(raw.calls(), [FakeCall::Control(EDITOR, WindowOp::Close)]);
}

#[test]
fn an_excluded_window_cannot_be_controlled_and_its_tabs_are_hidden() {
    let raw = desktop()
        .with_tab(tab(1, EDITOR, "Notícias"))
        .with_tab(tab(9, VAULT, "Banco"));
    let platform = shielded(&raw);
    let titles: Vec<String> = platform
        .list_tabs()
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(titles, ["Notícias"]);
    assert!(matches!(
        platform.focus_tab(9),
        Err(PlatformError::Excluded { .. })
    ));
    assert!(matches!(
        platform.control_window(&identity(&raw, 1), WindowOp::Minimize),
        Err(PlatformError::Excluded { .. })
    ));
    assert!(matches!(
        platform.focus_tab(77),
        Err(PlatformError::TabNotFound)
    ));
    platform.focus_tab(1).unwrap();
}

#[test]
fn concealed_clipboard_content_is_never_returned() {
    let raw = desktop();
    let platform = shielded(&raw);
    assert_eq!(platform.read_clipboard().unwrap(), ClipboardContent::Empty);
    raw.conceal_clipboard("senha-copiada");
    assert_eq!(
        platform.read_clipboard().unwrap(),
        ClipboardContent::Concealed
    );
    platform.write_text("livre").unwrap();
    assert_eq!(
        platform.read_clipboard().unwrap(),
        ClipboardContent::Text("livre".into())
    );
    raw.bring_to_front(VAULT);
    assert!(matches!(
        platform.read_clipboard(),
        Err(PlatformError::Excluded { .. })
    ));
}

#[test]
fn files_are_listed_by_folder_query_and_limit() {
    let entry = |name: &str| FileEntry {
        path: PathBuf::from("/docs").join(name),
        is_dir: false,
        size: 1,
    };
    let raw = desktop().with_files(
        "/docs",
        vec![entry("a.pdf"), entry("b.PDF"), entry("c.txt")],
    );
    let platform = shielded(&raw);
    let found = platform
        .list_files(&PathBuf::from("/docs"), Some(".pdf"), 1)
        .unwrap();
    assert_eq!(found, [entry("a.pdf")]);
    assert!(matches!(
        platform.list_files(&PathBuf::from("/nada"), None, 10),
        Err(PlatformError::PathNotFound)
    ));
    platform
        .write_files(&[PathBuf::from("/docs/c.txt")])
        .unwrap();
}

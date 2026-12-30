use vereda_domain::{Point, Rect, WindowId, WindowIdentity, WindowInfo};
use vereda_platform::BrowserTab;
use vereda_platform::fake::FakeDesktop;

use super::*;

fn window(id: u64, name: &str, bounds: Rect) -> WindowInfo {
    WindowInfo {
        identity: WindowIdentity {
            id: WindowId(id),
            process_id: 7,
            process_name: name.into(),
        },
        title: "Página".into(),
        bounds,
        minimized: false,
    }
}

const WHOLE: Rect = Rect {
    x: 0,
    y: 0,
    width: 800,
    height: 600,
};

fn tab(id: u64, window: u64, active: bool) -> BrowserTab {
    BrowserTab {
        id,
        window: WindowId(window),
        title: "Aba".into(),
        url: None,
        active,
    }
}

#[test]
fn rola_no_meio_da_janela_da_frente() {
    let desktop = FakeDesktop::new().with_window(window(1, "chrome.exe", WHOLE), vec![]);
    let at = Point { x: 400, y: 300 };
    let expected = InputAction::Scroll { at, dx: 0, dy: 6 };
    assert_eq!(scroll(&desktop, 6), Some(expected));
}

#[test]
fn nao_rola_se_outra_janela_cobre_o_meio() {
    let desktop = FakeDesktop::new()
        .with_window(window(1, "chrome.exe", WHOLE), vec![])
        .with_window(window(2, "outra.exe", WHOLE), vec![]);
    desktop.bring_to_front(WindowId(1));
    desktop.pin_on_top(WindowId(2));
    assert_eq!(scroll(&desktop, 6), None);
}

#[test]
fn fecha_a_aba_ativa_do_navegador_da_frente() {
    let desktop = FakeDesktop::new()
        .with_window(window(1, "chrome.exe", WHOLE), vec![])
        .with_tab(tab(10, 1, false))
        .with_tab(tab(11, 1, true));
    let expected = InputAction::Press("ctrl+w".parse().unwrap());
    assert_eq!(close_tab(&desktop), Some(expected));
}

#[test]
fn fora_de_um_navegador_ou_na_duvida_nao_fecha_nada() {
    let note = || FakeDesktop::new().with_window(window(1, "notepad.exe", WHOLE), vec![]);
    let nothing = note();
    // A aba ativa é de outra janela.
    let elsewhere = note().with_tab(tab(10, 2, true));
    let doubtful = note().with_tab(tab(10, 1, true)).with_tab(tab(11, 1, true));
    for desktop in [nothing, elsewhere, doubtful] {
        assert_eq!(close_tab(&desktop), None);
    }
}

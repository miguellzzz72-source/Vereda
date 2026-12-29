//! Caminhos por onde um modelo enganado tentaria contornar a proteção.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::PathBuf;

use common::*;
use vereda_domain::{
    ElementAction, ElementHandle, Exclusions, Hotkey, Point, Rect, WindowId, WindowIdentity,
    WindowInfo,
};
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_platform::{
    Accessibility, BrowserTab, CaptureTarget, Clipboard, FileEntry, Files, HeldKey, InputAction,
    InputSynth, LaunchTarget, Launcher, MouseButton, PlatformError, Screen, Shielded, TypedText,
    WindowManager, WindowOp,
};

const OWN: WindowId = WindowId(9);

fn shield(raw: &FakeDesktop) -> Shielded<FakeDesktop> {
    Shielded::new(raw.clone(), Exclusions::empty())
}

fn click(at: Point, button: MouseButton) -> InputAction {
    InputAction::Click {
        at,
        button,
        count: 1,
    }
}

fn typed(text: &str) -> InputAction {
    InputAction::TypeText(TypedText::new(text))
}

fn keys(text: &str) -> InputAction {
    InputAction::Press(text.parse::<Hotkey>().unwrap())
}

/// O desktop comum com uma janela do próprio Vereda sobre o editor.
fn with_own_window(process_id: u32, process: &str) -> FakeDesktop {
    let info = WindowInfo {
        identity: WindowIdentity {
            id: OWN,
            process_id,
            process_name: process.into(),
        },
        title: "Autorizar ação?".into(),
        bounds: Rect::new(0, 0, 400, 60),
        minimized: false,
    };
    let raw = desktop().with_window(info, Vec::new());
    raw.pin_on_top(OWN);
    raw
}

#[test]
fn caminho_de_rede_ou_de_dispositivo_nunca_chega_ao_sistema() {
    let raw = desktop();
    let platform = shield(&raw);
    for path in [
        r"\\atacante.example\s",
        "//atacante.example/s",
        r"\/atacante.example/s",
        r"\\?\C:\x",
        r"\\.\pipe\x",
        r"\??\C:\x",
    ] {
        let path = PathBuf::from(path);
        let refused = |result: Result<(), PlatformError>| {
            assert_eq!(result, Err(PlatformError::NetworkPath), "{path:?}");
        };
        refused(platform.list_files(&path, None, 5).map(drop));
        refused(platform.write_files(std::slice::from_ref(&path)));
        refused(platform.launch(&LaunchTarget::Path(path.clone())));
        refused(platform.launch(&LaunchTarget::App(path.display().to_string())));
    }
    assert!(raw.calls().is_empty());
}

#[test]
fn o_agente_nao_clica_na_propria_janela_de_consentimento() {
    for raw in [
        with_own_window(std::process::id(), "app.exe"),
        with_own_window(55, "Vereda.exe"),
        with_own_window(55, "vereda-hud"),
    ] {
        let platform = shield(&raw);
        let over_hud = Point { x: 20, y: 20 };
        assert_eq!(
            platform.send(&click(over_hud, MouseButton::Left)),
            Err(PlatformError::OwnWindow)
        );
        let own = platform.windows().unwrap()[2].identity.clone();
        assert_eq!(platform.focus_window(&own), Err(PlatformError::OwnWindow));
        assert_eq!(
            platform.control_window(&own, WindowOp::Close),
            Err(PlatformError::OwnWindow)
        );
        let handle = ElementHandle {
            window: OWN,
            generation: platform.ui_tree(OWN).unwrap().generation,
            id: id(1),
        };
        assert_eq!(
            platform.invoke(&handle, &ElementAction::Press),
            Err(PlatformError::OwnWindow)
        );
        raw.bring_to_front(OWN);
        assert_eq!(platform.send(&keys("enter")), Err(PlatformError::OwnWindow));
        assert!(raw.calls().is_empty());
    }
}

#[test]
fn o_hud_visivel_nao_impede_captura_nem_clique_fora_dele() {
    let platform = shield(&with_own_window(std::process::id(), "vereda.exe"));
    platform.capture(CaptureTarget::Screen).unwrap();
    platform
        .send(&click(center_of(REMEMBER), MouseButton::Left))
        .unwrap();
}

#[test]
fn sem_janela_na_frente_nada_e_enviado() {
    let raw = FakeDesktop::new();
    let platform = shield(&raw);
    assert_eq!(platform.send(&keys("a")), Err(PlatformError::NoForeground));
    assert!(platform.read_clipboard().is_err());
    assert_eq!(platform.focused_element(), Ok(None));
    assert!(raw.calls().is_empty());
}

#[test]
fn ponto_sem_janela_conhecida_e_recusado() {
    let raw = desktop();
    let nowhere = Point { x: 5_000, y: 5_000 };
    assert_eq!(
        shield(&raw).send(&click(nowhere, MouseButton::Left)),
        Err(PlatformError::UnknownTarget)
    );
}

#[test]
fn tab_no_meio_do_texto_nao_leva_a_digitacao_ao_campo_de_senha() {
    let raw = desktop();
    let platform = shield(&raw);
    platform
        .send(&click(center_of(SUBJECT), MouseButton::Left))
        .unwrap();
    for text in ["ana\tsegredo", "\t ", "a\u{1b}", "a\rb", "a\u{8}"] {
        assert_eq!(
            platform.send(&typed(text)),
            Err(PlatformError::ControlCharacter)
        );
    }
    platform.send(&typed("linha\n")).unwrap();
}

#[test]
fn foco_desconhecido_recusa_texto_e_colagem_mas_nao_navegacao() {
    let raw = desktop();
    let platform = shield(&raw);
    assert_eq!(platform.focused_element(), Ok(None));
    for action in [
        typed("x"),
        keys("ctrl+v"),
        keys("ctrl+shift+v"),
        keys("meta+v"),
        keys("shift+insert"),
    ] {
        assert_eq!(
            platform.send(&action),
            Err(PlatformError::UnknownFocus),
            "{action:?}"
        );
    }
    platform.send(&keys("down")).unwrap();
    let w = "w".parse::<Hotkey>().unwrap().key();
    platform
        .send(&InputAction::KeyDown(HeldKey::Key(w)))
        .unwrap();
}

#[test]
fn arrastar_ou_colar_com_o_botao_do_meio_num_campo_de_senha_e_recusado() {
    let raw = desktop();
    let platform = shield(&raw);
    let password = center_of(PASSWORD);
    let drop_text = InputAction::Drag {
        from: center_of(SUBJECT),
        to: password,
        button: MouseButton::Left,
    };
    for action in [
        drop_text,
        click(password, MouseButton::Middle),
        InputAction::ButtonDown {
            at: password,
            button: MouseButton::Middle,
        },
    ] {
        assert_eq!(platform.send(&action), Err(PlatformError::ProtectedField));
    }
    assert!(raw.calls().is_empty());
    platform.send(&click(password, MouseButton::Left)).unwrap();
}

#[test]
fn captura_e_descartada_se_um_cofre_aparece_no_meio() {
    let raw = desktop();
    let vault = raw.windows().unwrap()[1].identity.clone();
    raw.control_window(&vault, WindowOp::Minimize).unwrap();
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    platform.capture(CaptureTarget::Screen).unwrap();
    raw.after_each(move |desktop, call| match call {
        FakeCall::Capture(_) => desktop.control_window(&vault, WindowOp::Restore),
        _ => Ok(()),
    });
    assert!(matches!(
        platform.capture(CaptureTarget::Screen),
        Err(PlatformError::Excluded { .. })
    ));
}

#[test]
fn atalho_ou_ponto_final_no_nome_nao_abre_um_app_excluido() {
    let raw = desktop();
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    for path in [
        "C:/x/1Password.lnk",
        "C:/x/1Password.exe.lnk",
        "C:/x/1Password.exe.",
        "C:/x/1Password.exe. .",
        "C:/x/1Password.exe::$DATA",
        r"C:\x\1Password.exe",
        "/usr/share/applications/bitwarden.desktop",
    ] {
        for target in [
            LaunchTarget::Path(path.into()),
            LaunchTarget::App(path.into()),
        ] {
            assert!(
                matches!(
                    platform.launch(&target),
                    Err(PlatformError::Excluded { .. })
                ),
                "abriu {path}"
            );
        }
    }
    assert!(raw.calls().is_empty());
}

#[test]
fn debug_nao_mostra_texto_da_tela_caminhos_nem_enderecos() {
    let raw = desktop()
        .with_tab(BrowserTab {
            id: 1,
            window: EDITOR,
            title: "privado".into(),
            url: Some("https://privado.example".into()),
            active: true,
        })
        .with_files(
            "/privado",
            vec![FileEntry {
                path: "/privado/x".into(),
                is_dir: false,
                size: 1,
            }],
        );
    raw.edit_nodes(EDITOR, |nodes| {
        nodes[0].name = "privado".into();
        nodes[0].value = Some("privado".into());
    });
    let platform = shield(&raw);
    platform
        .launch(&LaunchTarget::Path("/tmp/privado".into()))
        .unwrap();
    platform
        .launch(&LaunchTarget::App("privado".into()))
        .unwrap();
    platform.write_files(&["/tmp/privado".into()]).unwrap();
    let shown = format!(
        "{raw:?} {:?} {:?} {:?}",
        raw.ui_tree(EDITOR).unwrap(),
        raw.windows().unwrap(),
        raw.calls()
    );
    assert!(!shown.contains("privado"), "{shown}");
    assert!(!shown.contains("Entrar"), "título vazou: {shown}");
}

#[test]
fn so_erro_garantidamente_anterior_ao_envio_conta_como_recusa() {
    assert!(PlatformError::ProtectedField.is_before_dispatch());
    assert!(PlatformError::StaleElement.is_before_dispatch());
    for late in [
        PlatformError::Backend("x".into()),
        PlatformError::ElementNotFound,
        PlatformError::WindowNotFound,
        PlatformError::TabNotFound,
        PlatformError::PathNotFound,
    ] {
        assert!(!late.is_before_dispatch(), "{late:?}");
    }
}

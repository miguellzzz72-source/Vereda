//! O backend de verdade sobre uma janela criada aqui.
//!
//! Os testes que criam a janela são `#[ignore]`; rode-os só com o usuário avisado.
//! Nada neste arquivo envia teclado ou ponteiro, muda a janela da frente ou toca em
//! outro programa. Das janelas do usuário só se conta quantas são.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use common::*;
use vereda_domain::{
    Capability, ElementAction, ElementHandle, Exclusions, Point, Rect, Role, UiSnapshot,
    WindowIdentity,
};
use vereda_platform::{
    Accessibility, CaptureTarget, DesktopPlatform, Permissions, PlatformError, Screen, Shielded,
    Tabs, WindowManager, WindowOp,
};
use vereda_platform_windows::WindowsDesktop;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETDROPPEDSTATE, CB_SHOWDROPDOWN, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
};

#[test]
fn o_backend_atende_ao_contrato_completo_e_pode_ser_protegido() {
    fn whole(_: impl DesktopPlatform) {}
    whole(desktop());
    whole(Shielded::new(desktop(), Exclusions::default()));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn a_janela_e_listada_com_dono_titulo_e_lugar() {
    let _turn = alone();
    let window = TestWindow::open();
    let info = window.info(&desktop());
    let exe = std::env::current_exe().unwrap();
    let exe = exe.file_name().unwrap().to_string_lossy();
    assert_eq!(info.identity.process_name, exe);
    assert_eq!(info.identity.process_id, std::process::id());
    assert_eq!(info.title, TITLE);
    assert!(!info.minimized);
    assert!(info.bounds.width > 350 && info.bounds.height > 280);
    assert!(info.bounds.contains(window.center_of(BUTTON)));
}

#[test]
fn toda_janela_visivel_tem_processo_conhecido() {
    let windows = desktop().windows().unwrap();
    let nameless = windows
        .iter()
        .filter(|w| w.identity.process_name.is_empty())
        .count();
    let titled = windows.iter().filter(|w| !w.title.is_empty()).count();
    println!(
        "{} janelas, {titled} com título, {nameless} sem processo",
        windows.len()
    );
    assert!(!windows.is_empty());
    assert_eq!(nameless, 0);
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn a_arvore_mostra_os_controles_e_esconde_a_senha() {
    let _turn = alone();
    let window = TestWindow::open();
    let start = Instant::now();
    let tree = desktop().ui_tree(window.id()).unwrap();
    println!("{} nós em {:?}", tree.nodes.len(), start.elapsed());

    let edit = field(&tree);
    assert_eq!(edit.role, Role::TextField);
    assert_eq!(edit.value.as_deref(), Some("valor inicial"));
    assert!(edit.capabilities.contains(&Capability::SetValue));
    assert!(edit.bounds.contains(window.center_of(EDIT)));

    let password = tree.nodes.iter().find(|n| n.state.protected).unwrap();
    assert!(password.bounds.contains(window.center_of(PASSWORD)));
    assert_eq!(password.value, None);
    assert!(!tree.render_compact().contains("segredo"));

    let button = named(&tree, "Contar");
    assert_eq!(button.role, Role::Button);
    assert!(button.capabilities.contains(&Capability::Press));
    let check = named(&tree, "Lembrar");
    assert_eq!(
        (check.role, check.state.checked),
        (Role::CheckBox, Some(false))
    );
    assert!(tree.nodes.iter().any(|n| n.role == Role::ComboBox));
    // Fechar e minimizar pertencem à moldura e têm ação própria.
    assert!(tree.nodes.len() < 20, "{} nós", tree.nodes.len());
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn a_geracao_e_estavel_ate_o_conteudo_mudar_e_os_ids_continuam() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open());
    let first = settled(&desktop, &window);
    let again = desktop.ui_tree(window.id()).unwrap();
    assert_eq!(first, again);
    window.set_text(EDIT, "outro valor");
    let changed = desktop.ui_tree(window.id()).unwrap();
    assert!(changed.generation > first.generation);
    let ids = |tree: &UiSnapshot| tree.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    assert_eq!(ids(&first), ids(&changed));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn acao_sobre_retrato_velho_senha_ou_sem_suporte_e_recusada_antes() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open());
    let tree = settled(&desktop, &window);
    let old = handle(&tree, "Contar");
    let clicks = CLICKS.load(Ordering::SeqCst);
    window.set_text(EDIT, "mudou");
    let error = desktop.invoke(&old, &ElementAction::Press).unwrap_err();
    assert_eq!(error, PlatformError::StaleElement);

    let tree = settled(&desktop, &window);
    let password = tree.nodes.iter().find(|n| n.state.protected).unwrap();
    let target = ElementHandle {
        id: password.id,
        ..handle(&tree, "Contar")
    };
    let fill = ElementAction::SetValue("x".into());
    assert_eq!(
        desktop.invoke(&target, &fill),
        Err(PlatformError::ProtectedField)
    );
    let on_button = desktop.invoke(&handle(&tree, "Contar"), &fill);
    assert_eq!(on_button, Err(PlatformError::UnsupportedAction));
    assert_eq!(CLICKS.load(Ordering::SeqCst), clicks);
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn janela_travada_devolve_erro_no_prazo_e_a_proxima_leitura_funciona() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open());
    window.sleep(Duration::from_secs(3));
    let start = Instant::now();
    let tree = desktop.ui_tree(window.id());
    println!("árvore ok: {}, em {:?}", tree.is_ok(), start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(8));
    // Listar e achar janelas não depende da janela travada.
    let start = Instant::now();
    assert_eq!(window.info(&desktop).title, TITLE);
    assert!(start.elapsed() < Duration::from_secs(1));
    let recovered = || {
        desktop
            .ui_tree(window.id())
            .is_ok_and(|t| t.nodes.len() > 5)
    };
    assert!(wait_until(Duration::from_secs(3), recovered));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn o_ponto_pertence_a_janela_de_cima_e_nao_a_camadas_transparentes() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open_on_screen());
    let point = window.center_of(BUTTON);
    let at = |point| desktop.window_at(point).unwrap().map(|w| w.id);
    assert_eq!(at(point), Some(window.id()));
    {
        let _hud = TestWindow::cover(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE);
        assert_eq!(at(point), Some(window.id()));
    }
    let cover = TestWindow::cover(WS_EX_NOACTIVATE);
    assert_eq!(at(point), Some(cover.id()));
    // Desabilitada, ela some para o sistema, mas ainda engole o clique: ninguém o
    // recebe, e a janela de baixo não pode ser apontada.
    // SAFETY: a janela é deste processo.
    let _ = unsafe { EnableWindow(cover.handle(), false) };
    assert_eq!(at(point), None);
}

#[test]
fn ponto_fora_de_todos_os_monitores_nao_tem_janela() {
    let far = Point {
        x: 900_000,
        y: 900_000,
    };
    assert_eq!(desktop().window_at(far).unwrap(), None);
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn lista_suspensa_conta_como_a_janela_dona_e_aparece_na_arvore() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open_on_screen());
    // Se outra janela tomar a frente no meio, a lista se fecha sozinha: tenta de novo.
    let is_open = || window.message(COMBO, CB_GETDROPPEDSTATE, 0) != 0;
    let open = (0..5).find_map(|_| {
        window.message(COMBO, CB_SHOWDROPDOWN, 1);
        std::thread::sleep(Duration::from_millis(400));
        let tree = desktop.ui_tree(window.id()).unwrap();
        is_open().then_some(tree)
    });
    let tree = open.expect("a lista não ficou aberta");
    // Nada de fora da janela pode aparecer, nem a área de trabalho.
    assert!(tree.nodes.len() < 20);
    let item = named(&tree, "Terceira");
    let owner = desktop.window_at(item.bounds.center()).unwrap();
    let same = tree.nodes.iter().filter(|n| n.name == "Terceira").count();
    window.message(COMBO, CB_SHOWDROPDOWN, 0);
    assert_eq!(owner.map(|w| w.id), Some(window.id()));
    assert_eq!(same, 1);
}

fn pixel(frame: &vereda_platform::Frame, x: u32, y: u32) -> [u8; 4] {
    let start = (y * frame.width + x) as usize * 4;
    frame.rgba[start..start + 4].try_into().unwrap()
}

/// O fundo da janela de teste, com folga.
///
/// Ferramentas que enfeitam janelas mudam o brilho e o tom aos poucos. A ordem das
/// cores e a distância até o preto, o branco e o cinza continuam reveladoras.
fn is_background(pixel: [u8; 4]) -> bool {
    let [red, green, blue, alpha] = pixel;
    let ordered = red.saturating_add(20) < green && green.saturating_add(20) < blue;
    let near = pixel
        .iter()
        .zip(BACKGROUND)
        .all(|(a, b)| a.abs_diff(b) <= 50);
    alpha == 255 && ordered && near
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn a_captura_da_janela_bate_com_o_lugar_dela_mesmo_coberta() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open_on_screen());
    let bounds = window.info(&desktop).bounds;
    let _cover = TestWindow::cover(WS_EX_NOACTIVATE);
    let frame = desktop.capture(CaptureTarget::Window(window.id())).unwrap();
    assert_eq!((frame.width, frame.height), (bounds.width, bounds.height));
    assert_eq!(
        frame.rgba.len(),
        (bounds.width * bounds.height * 4) as usize
    );
    // Um ponto do fundo, à direita dos controles, e um do botão.
    let button = window.center_of(BUTTON);
    let y = (button.y - bounds.y).cast_unsigned();
    assert!(is_background(pixel(&frame, bounds.width - 30, y)));
    let x = (button.x - bounds.x).cast_unsigned();
    assert!(!is_background(pixel(&frame, x - 100, y)));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn a_captura_de_regiao_mostra_a_tela_e_completa_com_preto() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open_on_screen());
    let bounds = window.info(&desktop).bounds;
    let button = window.center_of(BUTTON);
    let right = bounds.x + bounds.width.cast_signed();
    let area = Rect::new(right - 40, button.y, 16, 8);
    let frame = desktop.capture(CaptureTarget::Region(area)).unwrap();
    assert_eq!((frame.width, frame.height), (16, 8));
    assert!(is_background(pixel(&frame, 3, 3)));

    let outside = Rect::new(900_000, 900_000, 4, 4);
    let frame = desktop.capture(CaptureTarget::Region(outside)).unwrap();
    assert_eq!(pixel(&frame, 0, 0), [0, 0, 0, 255]);
    let empty = desktop.capture(CaptureTarget::Region(Rect::new(0, 0, 0, 5)));
    assert!(empty.is_err());
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn identidade_que_nao_confere_nao_e_controlada() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open());
    let real = window.info(&desktop).identity;
    let fake = WindowIdentity {
        process_id: real.process_id + 1,
        ..real
    };
    for result in [
        desktop.focus_window(&fake),
        desktop.control_window(&fake, WindowOp::Close),
    ] {
        assert_eq!(result, Err(PlatformError::WindowNotFound));
    }
    std::thread::sleep(Duration::from_millis(100));
    assert!(!window.info(&desktop).minimized);
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn minimizar_e_fechar_a_propria_janela() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open());
    let target = window.info(&desktop).identity;
    desktop.control_window(&target, WindowOp::Minimize).unwrap();
    assert!(window.info(&desktop).minimized);
    assert!(desktop.capture(CaptureTarget::Window(window.id())).is_err());
    desktop.control_window(&target, WindowOp::Close).unwrap();
    let gone = || {
        desktop
            .windows()
            .unwrap()
            .iter()
            .all(|w| w.identity != target)
    };
    assert!(wait_until(Duration::from_secs(3), gone));
    assert_eq!(
        desktop.ui_tree(window.id()),
        Err(PlatformError::WindowNotFound)
    );
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn protegido_o_backend_le_mas_nao_age_na_propria_janela() {
    let _turn = alone();
    let window = TestWindow::open();
    let shielded = Shielded::new(desktop(), Exclusions::default());
    let tree = shielded.ui_tree(window.id()).unwrap();
    assert!(!tree.nodes.is_empty());
    let press = shielded.invoke(&handle(&tree, "Contar"), &ElementAction::Press);
    assert_eq!(press, Err(PlatformError::OwnWindow));
}

#[test]
fn permissoes_e_abas_respondem_no_prazo() {
    let desktop: WindowsDesktop = desktop();
    let start = Instant::now();
    let report = desktop.permissions();
    assert!(report.accessibility);
    let tabs = desktop.list_tabs().unwrap();
    println!("{} abas, em {:?}", tabs.len(), start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(9));
    let missing = desktop.focus_tab(u64::MAX);
    assert_eq!(missing, Err(PlatformError::TabNotFound));
}

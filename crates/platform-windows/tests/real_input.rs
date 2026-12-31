//! Teclado, ponteiro, foco e área de transferência de verdade.
//!
//! Todos ficam de fora da execução normal: mexem no computador de quem está usando.
//! Só agem sobre a janela criada aqui e conferem, antes de cada envio, que ela está
//! na frente. Rode com:
//!
//! `cargo test -p vereda-platform-windows --test real_input -- --ignored --test-threads=1`

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use common::*;
use vereda_domain::{ElementAction, Hotkey, Key, Modifier, Point};
use vereda_platform::{
    Accessibility, Clipboard, ClipboardContent, HeldKey, InputAction, InputSynth, MouseButton,
    PlatformError, WindowManager, WindowOp,
};
use vereda_platform_windows::WindowsDesktop;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{BM_GETCHECK, GetCursorPos};

const LIMIT: Duration = Duration::from_secs(2);

fn open_in_front(desktop: &WindowsDesktop) -> TestWindow {
    let window = TestWindow::open_on_screen();
    desktop
        .focus_window(&window.info(desktop).identity)
        .unwrap();
    window
}

/// Envia só se a janela de teste está na frente e, com o ponteiro, sob ele.
fn send(desktop: &WindowsDesktop, window: &TestWindow, action: &InputAction) {
    let front = desktop.foreground_window().unwrap();
    let ours = |id| id == Some(window.id());
    assert!(
        ours(front.map(|w| w.identity.id)),
        "a janela de teste saiu da frente"
    );
    for point in action.points() {
        // Há quem anime janelas novas com uma cobertura de tela inteira: ela logo sai.
        let clear = || ours(desktop.window_at(point).unwrap().map(|w| w.id));
        assert!(wait_until(LIMIT, clear), "outra janela está sobre o ponto");
    }
    SENT_INPUT.store(true, Ordering::SeqCst);
    desktop.send(action).unwrap();
}

fn click(at: Point, count: u8) -> InputAction {
    InputAction::Click {
        at,
        button: MouseButton::Left,
        count,
    }
}

fn press(keys: &str) -> InputAction {
    InputAction::Press(keys.parse::<Hotkey>().unwrap())
}

fn value(desktop: &WindowsDesktop) -> Option<String> {
    desktop
        .focused_element()
        .unwrap()
        .and_then(|node| node.value)
}

/// Quem estava na frente e por cima quando algo falhou.
fn scene(desktop: &WindowsDesktop, window: &TestWindow) -> String {
    let name = |id: Option<vereda_domain::WindowIdentity>| id.map(|w| w.process_name);
    let front = desktop.foreground_window().unwrap().map(|w| w.identity);
    let over = [EDIT, BUTTON].map(|control| {
        let top = desktop.window_at(window.center_of(control)).unwrap();
        name(top)
    });
    // Só o tamanho do que não é nosso: pode ser da pessoa.
    let ours = front.as_ref().is_some_and(|w| w.id == window.id());
    let value = value(desktop).filter(|_| ours);
    format!(
        "frente {:?}, por cima {over:?}, campo {value:?}",
        name(front)
    )
}

fn is_down(code: i32) -> bool {
    // SAFETY: só lê o estado do teclado.
    (unsafe { GetAsyncKeyState(code) }) < 0
}

fn cursor() -> Point {
    physical_pixels();
    let mut at = POINT::default();
    // SAFETY: `at` vive durante a chamada.
    unsafe { GetCursorPos(&mut at) }.unwrap();
    Point { x: at.x, y: at.y }
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn clica_no_campo_e_digita_acentos_e_emoji() {
    let _turn = alone();
    let desktop = desktop();
    let window = open_in_front(&desktop);
    let at = window.center_of(EDIT);
    let mine = cursor();
    send(&desktop, &window, &click(at, 1));
    // O ponteiro é devolvido. A folga é o mouse da pessoa, que pode se mexer no meio.
    let now = cursor();
    let far = |a: i32, b: i32| (a - b).abs();
    assert!(
        far(now.x, mine.x) + far(now.y, mine.y) < 40,
        "{now:?} {mine:?}"
    );
    let focused = || value(&desktop).as_deref() == Some("valor inicial");
    assert!(wait_until(LIMIT, focused));

    // O campo daqui é o antigo do Windows, que não conhece Ctrl+A.
    send(&desktop, &window, &press("home"));
    send(&desktop, &window, &press("shift+end"));
    let text = "ação 😀 ~^´\"%&+ XyZ";
    send(&desktop, &window, &InputAction::TypeText(text.into()));
    let typed = || value(&desktop).as_deref() == Some(text);
    assert!(wait_until(LIMIT, typed), "{}", scene(&desktop, &window));

    send(&desktop, &window, &press("home"));
    send(&desktop, &window, &press("shift+end"));
    send(&desktop, &window, &press("delete"));
    assert!(wait_until(LIMIT, || value(&desktop).as_deref() == Some("")));
    desktop.release_all().unwrap();
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn clique_acerta_o_botao_e_conta_quantas_vezes() {
    let _turn = alone();
    let desktop = desktop();
    let window = open_in_front(&desktop);
    let before = CLICKS.load(Ordering::SeqCst);
    send(&desktop, &window, &click(window.center_of(BUTTON), 1));
    let clicked = || CLICKS.load(Ordering::SeqCst) == before + 1;
    assert!(wait_until(LIMIT, clicked));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn parada_de_emergencia_solta_tudo_o_que_esta_preso() {
    let _turn = alone();
    let desktop = desktop();
    let window = open_in_front(&desktop);
    let (shift, right) = (0xA0, 0x27);
    let keys = [HeldKey::Modifier(Modifier::Shift), HeldKey::Key(Key::Right)];
    for key in keys {
        send(&desktop, &window, &InputAction::KeyDown(key));
    }
    assert!(wait_until(LIMIT, || is_down(shift) && is_down(right)));
    send(&desktop, &window, &InputAction::KeyUp(keys[1]));
    assert!(wait_until(LIMIT, || !is_down(right)));
    assert!(is_down(shift));
    let at = window.center_of(EDIT);
    let button = MouseButton::Left;
    send(&desktop, &window, &InputAction::ButtonDown { at, button });
    assert!(wait_until(LIMIT, || is_down(0x01)));
    desktop.release_all().unwrap();
    assert!(wait_until(LIMIT, || !is_down(shift) && !is_down(0x01)));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn descartar_o_backend_solta_as_teclas() {
    let _turn = alone();
    let desktop = desktop();
    let window = open_in_front(&desktop);
    let shift = InputAction::KeyDown(HeldKey::Modifier(Modifier::Shift));
    send(&desktop, &window, &shift);
    assert!(wait_until(LIMIT, || is_down(0xA0)));
    drop(desktop);
    assert!(wait_until(LIMIT, || !is_down(0xA0)));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn arrastar_seleciona_o_texto_e_a_roda_chega_a_janela() {
    let _turn = alone();
    let desktop = desktop();
    let window = open_in_front(&desktop);
    let middle = window.center_of(EDIT);
    let drag = InputAction::Drag {
        from: Point {
            x: middle.x + 110,
            ..middle
        },
        to: Point {
            x: middle.x - 126,
            ..middle
        },
        button: MouseButton::Left,
    };
    send(&desktop, &window, &drag);
    send(&desktop, &window, &InputAction::TypeText("x".into()));
    assert!(wait_until(LIMIT, || value(&desktop).as_deref() == Some("x")));

    let before = WHEEL.load(Ordering::SeqCst);
    let button = window.center_of(BUTTON);
    let at = Point {
        x: button.x + 180,
        ..button
    };
    send(&desktop, &window, &InputAction::Scroll { at, dx: 0, dy: 3 });
    let scrolled = || WHEEL.load(Ordering::SeqCst) >= before + 3;
    assert!(wait_until(LIMIT, scrolled), "{}", scene(&desktop, &window));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn focar_maximizar_e_restaurar() {
    let _turn = alone();
    let desktop = desktop();
    let window = TestWindow::open_on_screen();
    let start = window.info(&desktop);
    let target = start.identity.clone();
    desktop.control_window(&target, WindowOp::Minimize).unwrap();
    desktop.focus_window(&target).unwrap();
    let front = desktop.foreground_window().unwrap().unwrap();
    assert_eq!(front.identity, target);
    assert!(!front.minimized);
    desktop.control_window(&target, WindowOp::Maximize).unwrap();
    assert!(window.info(&desktop).bounds.width > start.bounds.width);
    desktop.control_window(&target, WindowOp::Restore).unwrap();
    let back = || window.info(&desktop).bounds == start.bounds;
    assert!(wait_until(LIMIT, back));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn foco_na_senha_e_informado_sem_o_valor() {
    let _turn = alone();
    let desktop = desktop();
    let window = open_in_front(&desktop);
    send(&desktop, &window, &click(window.center_of(PASSWORD), 1));
    let protected = || {
        let node = desktop.focused_element().unwrap();
        node.is_some_and(|n| n.state.protected && n.value.is_none())
    };
    assert!(wait_until(LIMIT, protected));
}

/// Se havia texto, ele volta no fim; qualquer outro conteúdo se perde. Se o conteúdo
/// não é texto ou é sigiloso, o teste para sem tocar em nada.
#[test]
#[ignore = "troca o conteúdo da área de transferência e tenta devolver o anterior"]
fn area_de_transferencia_guarda_texto_e_arquivos() {
    let _turn = alone();
    let desktop = desktop();
    let previous = match desktop.read_clipboard() {
        Ok(ClipboardContent::Text(text)) => Some(text),
        Ok(ClipboardContent::Empty) => None,
        _ => panic!("esvazie a área de transferência antes: ela não tem texto comum"),
    };
    let written = desktop.write_text("linha 1\nlinha 2 😀");
    let read = desktop.read_clipboard();
    let file = std::env::current_exe().unwrap();
    let files = desktop.write_files(&[file]);
    let not_text = desktop.read_clipboard();
    let missing = desktop.write_files(&["C:\\nao-existe\\a".into()]);
    if let Some(text) = previous {
        desktop.write_text(text.as_str()).unwrap();
    }
    written.unwrap();
    files.unwrap();
    // `assert!` sem mostrar o conteúdo, que pode ser do usuário.
    let expected = "linha 1\r\nlinha 2 😀";
    assert!(matches!(read, Ok(ClipboardContent::Text(t)) if t.as_str() == expected));
    assert!(matches!(not_text, Err(PlatformError::Backend(_))));
    assert_eq!(missing, Err(PlatformError::PathNotFound));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn acoes_pela_automacao_mudam_a_janela() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open_on_screen());
    let clicks = CLICKS.load(Ordering::SeqCst);
    let tree = settled(&desktop, &window);
    desktop
        .invoke(&handle(&tree, "Contar"), &ElementAction::Press)
        .unwrap();
    let counted = || CLICKS.load(Ordering::SeqCst) == clicks + 1;
    assert!(wait_until(Duration::from_secs(2), counted));

    let tree = settled(&desktop, &window);
    let toggle = |on| ElementAction::SetToggle(on);
    desktop
        .invoke(&handle(&tree, "Lembrar"), &toggle(true))
        .unwrap();
    assert_eq!(window.message(CHECK, BM_GETCHECK, 0), 1);
    // Pedir o mesmo estado de novo não alterna.
    let tree = settled(&desktop, &window);
    desktop
        .invoke(&handle(&tree, "Lembrar"), &toggle(true))
        .unwrap();
    assert_eq!(window.message(CHECK, BM_GETCHECK, 0), 1);

    let tree = settled(&desktop, &window);
    desktop
        .invoke(&handle_to(&tree, field(&tree)), &ElementAction::Focus)
        .unwrap();
    let landed = || field(&settled(&desktop, &window)).state.focused;
    assert!(wait_until(LIMIT, landed));

    let tree = settled(&desktop, &window);
    let text = ElementAction::SetValue("ação 😀".into());
    desktop
        .invoke(&handle_to(&tree, field(&tree)), &text)
        .unwrap();
    let tree = settled(&desktop, &window);
    assert_eq!(field(&tree).value.as_deref(), Some("ação 😀"));
}

#[test]
#[ignore = "mostra uma janela na tela; rodar só com o usuário avisado"]
fn botao_que_demora_nao_prende_o_agente() {
    let _turn = alone();
    let (desktop, window) = (desktop(), TestWindow::open_on_screen());
    let tree = settled(&desktop, &window);
    let start = Instant::now();
    let result = desktop.invoke(&handle(&tree, "Demorado"), &ElementAction::Press);
    println!("ok: {}, em {:?}", result.is_ok(), start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(8));
    if let Err(error) = result {
        assert!(!error.is_before_dispatch());
    }
}

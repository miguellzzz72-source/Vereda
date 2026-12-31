//! Janela de teste, criada e destruída por cada teste.
//!
//! Todo teste que a usa é `#[ignore]`: só roda com o usuário avisado. Ela nasce fora
//! da área visível, a não ser que o teste dependa da tela, nunca por cima das outras
//! nem com o foco. É destruída ao sair de escopo, até num `panic`; se algo travar, um
//! vigia encerra o processo inteiro, e o Windows a destrói junto.

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use vereda_domain::{
    ElementHandle, Exclusions, Key, Modifier, Point, Rect, Role, UiNode, UiSnapshot, WindowId,
    WindowInfo,
};
use vereda_platform::{
    Accessibility, HeldKey, InputAction, InputSynth, MouseButton, WindowManager,
};
use vereda_platform_windows::WindowsDesktop;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, UpdateWindow};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

pub const TITLE: &str = "Vereda: janela de teste";
/// Fundo da janela, em vermelho, verde e azul.
pub const BACKGROUND: [u8; 3] = [0x33, 0x66, 0x99];
const WIDTH: i32 = 420;
const HEIGHT: i32 = 330;
const CLASS: PCWSTR = w!("VeredaJanelaDeTeste");

pub const EDIT: i32 = 101;
pub const PASSWORD: i32 = 102;
pub const BUTTON: i32 = 103;
pub const CHECK: i32 = 104;
pub const COMBO: i32 = 105;
pub const SLOW: i32 = 106;

/// Vida máxima de uma janela de teste.
const WATCHDOG: Duration = Duration::from_secs(8);

/// Pede à thread da janela que durma, para simular um programa travado.
const WM_SLEEP: u32 = WM_APP + 1;

pub static CLICKS: AtomicU32 = AtomicU32::new(0);
pub static WHEEL: AtomicU64 = AtomicU64::new(0);

/// As janelas de teste usam contadores comuns e o mesmo lugar da tela.
pub fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn desktop() -> WindowsDesktop {
    WindowsDesktop::new(Exclusions::default())
}

pub fn physical_pixels() {
    // SAFETY: altera só a thread do teste.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub struct TestWindow {
    raw: isize,
    thread: Option<JoinHandle<()>>,
    /// Avisa o vigia de que a janela já foi destruída.
    destroyed: mpsc::Sender<()>,
}

/// `true` depois que um teste enviou teclado ou ponteiro.
pub static SENT_INPUT: AtomicBool = AtomicBool::new(false);

/// Sair do processo não descarta o backend do teste, e uma tecla ficaria presa.
fn release_input() {
    if !SENT_INPUT.load(Ordering::SeqCst) {
        return;
    }
    let desktop = desktop();
    for key in [
        HeldKey::Modifier(Modifier::Shift),
        HeldKey::Modifier(Modifier::Ctrl),
        HeldKey::Key(Key::Right),
    ] {
        let _ = desktop.send(&InputAction::KeyUp(key));
    }
    let mut at = POINT::default();
    // SAFETY: `at` vive durante a chamada.
    if unsafe { GetCursorPos(&mut at) }.is_ok() {
        let _ = desktop.send(&InputAction::ButtonUp {
            at: Point { x: at.x, y: at.y },
            button: MouseButton::Left,
        });
    }
}

/// Encerra o processo se a janela não for destruída a tempo.
fn watch() -> mpsc::Sender<()> {
    let (destroyed, wait) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        if wait.recv_timeout(WATCHDOG).is_err() {
            release_input();
            eprintln!("vigia: a janela de teste não foi destruída a tempo");
            std::process::exit(101);
        }
    });
    destroyed
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND => {
            let (id, event) = (wparam.0 & 0xFFFF, wparam.0 >> 16);
            if event == BN_CLICKED as usize && id == BUTTON as usize {
                CLICKS.fetch_add(1, Ordering::SeqCst);
            }
            if event == BN_CLICKED as usize && id == SLOW as usize {
                std::thread::sleep(Duration::from_millis(2_500));
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            // O Windows pode juntar várias voltas numa mensagem: conta a distância.
            let turned = ((wparam.0 >> 16) as u16).cast_signed().unsigned_abs();
            WHEEL.fetch_add(u64::from(turned / 120), Ordering::SeqCst);
            LRESULT(0)
        }
        WM_SLEEP => {
            std::thread::sleep(Duration::from_millis(wparam.0 as u64));
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: encerra o laço de mensagens desta thread.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: repassa a mensagem recebida, sem mudanças.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

#[derive(Clone, Copy)]
enum Place {
    /// À esquerda de todos os monitores: existe, mas ninguém a vê.
    Hidden,
    /// Canto de baixo da tela principal, dentro da área livre.
    Corner,
}

fn position(place: Place) -> (i32, i32) {
    if matches!(place, Place::Hidden) {
        // SAFETY: só lê a posição da área de trabalho.
        let left = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        return (left - 3 * WIDTH, 0);
    }
    let mut area = RECT::default();
    // SAFETY: `area` é o `RECT` que esta consulta preenche.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(std::ptr::from_mut(&mut area).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .unwrap();
    (area.right - WIDTH - 20, area.bottom - HEIGHT - 20)
}

fn child(parent: HWND, class: PCWSTR, text: &str, style: i32, id: i32, y: i32, height: i32) {
    let style = WINDOW_STYLE(style.cast_unsigned()) | WS_CHILD | WS_VISIBLE;
    // SAFETY: classe do sistema e textos vivos durante a chamada.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            &HSTRING::from(text),
            style,
            10,
            y,
            260,
            height,
            Some(parent),
            Some(HMENU(id as usize as *mut _)),
            None,
            None,
        )
    }
    .unwrap();
}

fn controls(parent: HWND) {
    let tab = WS_TABSTOP.0.cast_signed();
    let border = WS_BORDER.0.cast_signed();
    child(parent, w!("STATIC"), "Nome:", 0, 0, 8, 18);
    child(
        parent,
        w!("EDIT"),
        "valor inicial",
        tab | border | ES_AUTOHSCROLL,
        EDIT,
        28,
        24,
    );
    child(parent, w!("STATIC"), "Senha:", 0, 0, 58, 18);
    child(
        parent,
        w!("EDIT"),
        "segredo",
        tab | border | ES_PASSWORD,
        PASSWORD,
        78,
        24,
    );
    child(
        parent,
        w!("BUTTON"),
        "Contar",
        tab | BS_PUSHBUTTON,
        BUTTON,
        110,
        28,
    );
    child(
        parent,
        w!("BUTTON"),
        "Lembrar",
        tab | BS_AUTOCHECKBOX,
        CHECK,
        145,
        22,
    );
    child(
        parent,
        w!("COMBOBOX"),
        "",
        tab | CBS_DROPDOWNLIST,
        COMBO,
        175,
        200,
    );
    child(
        parent,
        w!("BUTTON"),
        "Demorado",
        tab | BS_PUSHBUTTON,
        SLOW,
        210,
        28,
    );
    // SAFETY: o controle existe e copia os textos.
    unsafe {
        let combo = GetDlgItem(Some(parent), COMBO).unwrap();
        for item in ["Primeira", "Segunda", "Terceira"] {
            let text = HSTRING::from(item);
            let text = LPARAM(text.as_ptr() as isize);
            SendMessageW(combo, CB_ADDSTRING, Some(WPARAM(0)), Some(text));
        }
        SendMessageW(combo, CB_SETCURSEL, Some(WPARAM(0)), None);
    }
}

fn register() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let [r, g, b] = BACKGROUND.map(u32::from);
        // SAFETY: a classe usa uma função deste módulo e um pincel que dura até o fim
        // do processo.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hbrBackground: CreateSolidBrush(COLORREF(r | g << 8 | b << 16)),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&class), 0);
        }
    });
}

impl TestWindow {
    /// Janela com controles, fora da área visível.
    pub fn open() -> Self {
        let none = WINDOW_EX_STYLE(0);
        Self::create(none, WS_OVERLAPPEDWINDOW, true, Place::Hidden)
    }

    /// Só para testes que dependem do que está na tela.
    pub fn open_on_screen() -> Self {
        let none = WINDOW_EX_STYLE(0);
        Self::create(none, WS_OVERLAPPEDWINDOW, true, Place::Corner)
    }

    /// Janela lisa no canto da tela, para cobrir a outra.
    pub fn cover(extended: WINDOW_EX_STYLE) -> Self {
        Self::create(extended, WS_POPUP, false, Place::Corner)
    }

    fn create(extended: WINDOW_EX_STYLE, style: WINDOW_STYLE, full: bool, place: Place) -> Self {
        let destroyed = watch();
        let (tell, ready) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            physical_pixels();
            register();
            let (x, y) = position(place);
            // SAFETY: a janela pertence a esta thread, que roda o laço de mensagens.
            unsafe {
                let window = CreateWindowExW(
                    extended,
                    CLASS,
                    &HSTRING::from(TITLE),
                    style,
                    x,
                    y,
                    WIDTH,
                    HEIGHT,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                if extended.contains(WS_EX_LAYERED) {
                    SetLayeredWindowAttributes(window, COLORREF(0), 40, LWA_ALPHA).unwrap();
                }
                if full {
                    controls(window);
                }
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                let _ = UpdateWindow(window);
                tell.send(window.0 as isize).unwrap();
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        });
        let raw = ready.recv_timeout(Duration::from_secs(5)).unwrap();
        // O compositor precisa de um instante para mostrar a janela.
        std::thread::sleep(Duration::from_millis(250));
        Self {
            raw,
            thread: Some(thread),
            destroyed,
        }
    }

    pub fn handle(&self) -> HWND {
        HWND(self.raw as *mut _)
    }

    pub fn id(&self) -> WindowId {
        WindowId(self.raw as usize as u64)
    }

    pub fn control(&self, id: i32) -> HWND {
        // SAFETY: só procura um filho da janela de teste.
        unsafe { GetDlgItem(Some(self.handle()), id) }.unwrap()
    }

    pub fn set_text(&self, id: i32, text: &str) {
        // SAFETY: janela deste processo, com o laço de mensagens rodando.
        unsafe { SetWindowTextW(self.control(id), &HSTRING::from(text)) }.unwrap();
    }

    pub fn message(&self, id: i32, message: u32, wparam: usize) -> isize {
        // SAFETY: mensagem sem ponteiros para um controle deste processo.
        unsafe { SendMessageW(self.control(id), message, Some(WPARAM(wparam)), None) }.0
    }

    pub fn sleep(&self, duration: Duration) {
        let time = WPARAM(duration.as_millis() as usize);
        // SAFETY: mensagem sem ponteiros para a janela de teste.
        unsafe { PostMessageW(Some(self.handle()), WM_SLEEP, time, LPARAM(0)) }.unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }

    pub fn info(&self, desktop: &WindowsDesktop) -> WindowInfo {
        let windows = desktop.windows().unwrap();
        let found = windows.into_iter().find(|w| w.identity.id == self.id());
        found.expect("a janela de teste não foi listada")
    }

    pub fn center_of(&self, id: i32) -> Point {
        physical_pixels();
        let mut area = RECT::default();
        // SAFETY: `area` vive durante a chamada.
        unsafe { GetWindowRect(self.control(id), &mut area) }.unwrap();
        Rect::new(
            area.left,
            area.top,
            (area.right - area.left).cast_unsigned(),
            (area.bottom - area.top).cast_unsigned(),
        )
        .center()
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: pede à própria thread da janela que a feche; se já fechou, falha.
        let _ = unsafe { PostMessageW(Some(self.handle()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // Só agora o vigia pode descansar.
        let _ = self.destroyed.send(());
    }
}

pub fn named<'a>(tree: &'a UiSnapshot, name: &str) -> &'a UiNode {
    let found = tree.nodes.iter().find(|n| n.name == name);
    found.unwrap_or_else(|| panic!("sem elemento {name:?} entre {} nós", tree.nodes.len()))
}

pub fn wait_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    done()
}

/// O retrato depois que a janela parou de mudar.
pub fn settled(desktop: &WindowsDesktop, window: &TestWindow) -> UiSnapshot {
    let mut last = desktop.ui_tree(window.id()).unwrap();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(60));
        let next = desktop.ui_tree(window.id()).unwrap();
        if next.generation == last.generation {
            return next;
        }
        last = next;
    }
    last
}

pub fn handle_to(tree: &UiSnapshot, node: &UiNode) -> ElementHandle {
    ElementHandle {
        window: tree.window.identity.id,
        generation: tree.generation,
        id: node.id,
    }
}

pub fn handle(tree: &UiSnapshot, name: &str) -> ElementHandle {
    handle_to(tree, named(tree, name))
}

/// O rótulo e o campo têm o mesmo nome.
pub fn field(tree: &UiSnapshot) -> &UiNode {
    let field = |n: &&UiNode| n.role == Role::TextField && !n.state.protected;
    tree.nodes.iter().find(field).unwrap()
}

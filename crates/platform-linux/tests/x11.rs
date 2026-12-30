//! Ensaios com um servidor X11 de verdade. Digitam e trocam a área de transferência, então
//! só rodam quando pedidos, num servidor à parte:
//!
//! `xvfb-run -a cargo test -p vereda-platform-linux --test x11 -- --ignored --test-threads=1`

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use vereda_domain::{Exclusions, Point, Rect, WindowId};
use vereda_platform::{
    CaptureTarget, Clipboard, ClipboardContent, InputAction, InputSynth, MouseButton, Screen,
    TypedText, WindowManager,
};
use vereda_platform_linux::LinuxDesktop;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt, CreateWindowAux, EventMask, InputFocus, KeyButMask, PropMode, Window,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const AREA: Rect = Rect {
    x: 30,
    y: 20,
    width: 200,
    height: 100,
};
const RED: u32 = 0xff_0000;

/// Uma janela vermelha que anota o que recebe. Faz também o papel do gerenciador de
/// janelas, que diz quais existem e qual está na frente.
struct Sheet {
    conn: RustConnection,
    window: Window,
}

impl Sheet {
    fn new() -> Self {
        let (conn, number) = x11rb::connect(None).unwrap();
        let screen = conn.setup().roots[number].clone();
        let window = conn.generate_id().unwrap();
        let events = EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::EXPOSURE;
        let look = CreateWindowAux::new()
            .background_pixel(RED)
            .event_mask(events);
        conn.create_window(
            screen.root_depth,
            window,
            screen.root,
            30,
            20,
            200,
            100,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &look,
        )
        .unwrap()
        .check()
        .unwrap();
        conn.map_window(window).unwrap().check().unwrap();
        for name in ["_NET_CLIENT_LIST_STACKING", "_NET_ACTIVE_WINDOW"] {
            let name = conn.intern_atom(false, name.as_bytes()).unwrap();
            let name = name.reply().unwrap().atom;
            let kind = AtomEnum::WINDOW;
            conn.change_property32(PropMode::REPLACE, screen.root, name, kind, &[window])
                .unwrap()
                .check()
                .unwrap();
        }
        let sheet = Self { conn, window };
        sheet.wait(|event| matches!(event, Event::Expose(_)).then_some(()));
        let focus = InputFocus::POINTER_ROOT;
        let focus = sheet.conn.set_input_focus(focus, window, 0u32).unwrap();
        focus.check().unwrap();
        sheet
    }

    fn wait<T>(&self, found: impl Fn(&Event) -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match self.conn.poll_for_event().unwrap() {
                Some(event) => {
                    if let Some(found) = found(&event) {
                        return found;
                    }
                }
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        panic!("o servidor não avisou a tempo");
    }

    /// O próximo caractere digitado, lido com o teclado daquele instante.
    fn next_char(&self) -> char {
        loop {
            let (code, state) = self.wait(|event| match event {
                Event::KeyPress(key) => Some((key.detail, key.state)),
                _ => None,
            });
            let map = self.conn.get_keyboard_mapping(code, 1).unwrap();
            let symbols = map.reply().unwrap().keysyms;
            let shifted = usize::from(state.contains(KeyButMask::SHIFT));
            let symbol = symbols[shifted];
            // Os modificadores também são teclas.
            if symbol < 0xff00 {
                return char::from_u32(symbol).unwrap();
            }
            if symbol >= 0x0100_0000 {
                return char::from_u32(symbol - 0x0100_0000).unwrap();
            }
        }
    }
}

fn desktop() -> LinuxDesktop {
    LinuxDesktop::new(Exclusions::empty()).unwrap()
}

#[test]
#[ignore = "precisa de um servidor X11 à parte"]
fn descreve_e_acha_a_janela() {
    let sheet = Sheet::new();
    let desktop = desktop();
    let windows = desktop.windows().unwrap();
    assert_eq!(windows.len(), 1);
    let ours = &windows[0];
    assert_eq!(ours.identity.id, WindowId(sheet.window.into()));
    assert_eq!(ours.identity.process_id, std::process::id());
    let exe = std::env::current_exe().unwrap();
    let name = exe.file_name().unwrap().to_str().unwrap();
    assert_eq!(ours.identity.process_name, name);
    assert_eq!(ours.bounds, AREA);
    let front = desktop.foreground_window().unwrap().unwrap();
    assert_eq!(front.identity, ours.identity);
    let inside = desktop.window_at(Point { x: 40, y: 30 }).unwrap();
    assert_eq!(inside.as_ref(), Some(&ours.identity));
    assert_eq!(desktop.window_at(Point { x: 5, y: 5 }).unwrap(), None);
}

#[test]
#[ignore = "precisa de um servidor X11 à parte"]
fn fotografa_as_cores_certas() {
    let _sheet = Sheet::new();
    // Metade dentro e metade fora da janela.
    let area = Rect::new(20, 40, 20, 2);
    let frame = desktop().capture(CaptureTarget::Region(area)).unwrap();
    assert_eq!((frame.width, frame.height), (20, 2));
    assert_eq!(frame.rgba.len(), 160);
    assert_ne!(frame.rgba[..4], [255, 0, 0, 255]);
    assert_eq!(frame.rgba[76..80], [255, 0, 0, 255]);
}

#[test]
#[ignore = "precisa de um servidor X11 à parte"]
fn digita_e_clica_na_janela() {
    let text = "Olá, Ação 42! ñ → €";
    let sheet = Sheet::new();
    let reader = std::thread::spawn(move || {
        let typed: String = text.chars().map(|_| sheet.next_char()).collect();
        (typed, sheet)
    });
    let desktop = desktop();
    let action = InputAction::TypeText(TypedText::new(text));
    desktop.send(&action).unwrap();
    let (typed, sheet) = reader.join().unwrap();
    assert_eq!(typed, text);

    desktop
        .send(&InputAction::Click {
            at: Point { x: 50, y: 60 },
            button: MouseButton::Left,
            count: 1,
        })
        .unwrap();
    let click = sheet.wait(|event| match event {
        Event::ButtonPress(press) => Some((press.detail, press.root_x, press.root_y)),
        _ => None,
    });
    assert_eq!(click, (1, 50, 60));
}

#[test]
#[ignore = "precisa de um servidor X11 à parte"]
fn copia_e_le_de_volta() {
    let text = "Cópia com acento ✓";
    desktop().write_text(text).unwrap();
    let copied = desktop().read_clipboard().unwrap();
    assert_eq!(copied, ClipboardContent::Text(TypedText::new(text)));
}

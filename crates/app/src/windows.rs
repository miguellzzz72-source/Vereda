//! As três janelas: a ilha, o cursor por cima da tela e o companion.

use std::error::Error;
#[cfg(windows)]
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

#[cfg(target_os = "linux")]
use vereda_platform_linux::Part;
#[cfg(windows)]
use vereda_platform_windows::Part;

use crate::engine::{Engine, lock};

const ISLAND: (f64, f64) = (680.0, 600.0);
#[cfg(windows)]
const GUARD_EVERY: Duration = Duration::from_millis(100);

/// A aparência vai no endereço: a janela já nasce com as cores certas.
fn look(app: &AppHandle) -> String {
    let engine = app.state::<Engine>();
    let config = lock(&engine.shared.config);
    let (face, motion) = (config.interface.face.id(), config.interface.motion.id());
    let mode = config.modes.current.id();
    format!("tema={face}&movimento={motion}&modo={mode}")
}

fn layer<'a>(
    app: &'a AppHandle,
    label: &'a str,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let page = WebviewUrl::App(format!("{label}.html?{}", look(app)).into());
    WebviewWindowBuilder::new(app, label, page)
        .title("Vereda")
        .transparent(true)
        .visible(false)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
}

pub fn open(app: &AppHandle) -> Result<(), Box<dyn Error>> {
    let hidden = lock(&app.state::<Engine>().shared.config)
        .interface
        .hide_hud;
    let island = layer(app, "island")
        .inner_size(ISLAND.0, ISLAND.1)
        .build()?;
    if let Some(screen) = app.primary_monitor()? {
        let size = island.outer_size()?;
        let left = (screen.size().width.saturating_sub(size.width)) / 2;
        let x = screen.position().x + i32::try_from(left).unwrap_or(0);
        island.set_position(PhysicalPosition::new(x, screen.position().y))?;
    }
    make_layer(&island, false)?;
    shape(&island, &[])?;
    if !hidden {
        island.show()?;
    }
    let cursor = layer(app, "cursor").inner_size(1.0, 1.0).build()?;
    make_layer(&cursor, true)?;
    shape(&cursor, &[])?;
    // Fica sempre mostrada e recortada em nada: mostrá-la na hora piscaria.
    cursor.show()?;
    guard(&island, &cursor)?;
    Ok(())
}

/// Outros programas ligam o vidro nas janelas depois que elas nascem. As duas camadas
/// vivem tanto quanto o app.
#[cfg(windows)]
fn guard(island: &WebviewWindow, cursor: &WebviewWindow) -> tauri::Result<()> {
    let layers = [island.hwnd()?.0 as isize, cursor.hwnd()?.0 as isize];
    std::thread::spawn(move || {
        loop {
            for layer in layers {
                vereda_platform_windows::clear_glass(layer);
            }
            std::thread::sleep(GUARD_EVERY);
        }
    });
    Ok(())
}

#[cfg(target_os = "linux")]
fn guard(_: &WebviewWindow, _: &WebviewWindow) -> tauri::Result<()> {
    Ok(())
}

/// Tira de vez a moldura, e o clique passa pela janela ou não.
#[cfg(windows)]
fn make_layer(window: &WebviewWindow, click_through: bool) -> Result<(), Box<dyn Error>> {
    vereda_platform_windows::make_layer(window.hwnd()?.0 as isize, click_through)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn make_layer(window: &WebviewWindow, click_through: bool) -> Result<(), Box<dyn Error>> {
    window.set_ignore_cursor_events(click_through)?;
    Ok(())
}

/// Recorta a janela no formato do desenho. Cada parte é `[x, y, largura, altura, raio]`
/// em pontos. Fora dele, a janela não existe: nem fundo, nem clique.
pub fn shape(window: &WebviewWindow, parts: &[[f64; 5]]) -> tauri::Result<()> {
    let scale = window.scale_factor()?;
    // Arredonda para fora: melhor sobrar um pixel que cortar o desenho. A folga evita que
    // um 4,9999 da conta de escala vire um pixel a mais.
    const SLACK: f64 = 0.01;
    let part = |[x, y, w, h, r]: &[f64; 5]| {
        let (left, top) = ((x * scale + SLACK).floor(), (y * scale + SLACK).floor());
        Part {
            x: left as i32,
            y: top as i32,
            width: (((x + w) * scale - SLACK).ceil() - left) as i32,
            height: (((y + h) * scale - SLACK).ceil() - top) as i32,
            radius: (r * scale).round() as i32,
        }
    };
    let parts: Vec<_> = parts.iter().map(part).collect();
    cut(window, &parts)
}

#[cfg(windows)]
fn cut(window: &WebviewWindow, parts: &[Part]) -> tauri::Result<()> {
    vereda_platform_windows::shape_layer(window.hwnd()?.0 as isize, parts);
    Ok(())
}

/// Sem recorte (numa sessão Wayland, por exemplo) a janela fica inteira, mas o app abre
/// e explica o que falta.
#[cfg(target_os = "linux")]
fn cut(window: &WebviewWindow, parts: &[Part]) -> tauri::Result<()> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = window.window_handle().map(|handle| handle.as_raw());
    if let Ok(RawWindowHandle::Xlib(handle)) = handle {
        let window = u32::try_from(handle.window).unwrap_or_default();
        let _ = vereda_platform_linux::shape_layer(window, parts);
    }
    Ok(())
}

/// Abre a ilha para ouvir, ou para digitar se a voz estiver desligada.
pub fn call_island(app: &AppHandle) {
    if let Some(island) = app.get_webview_window("island") {
        let _ = island.show();
        let _ = island.set_focus();
        let _ = app.emit_to("island", "call", crate::voice::is_on(app));
    }
}

/// Cobre com a camada do cursor o monitor que contém o ponto.
pub fn cursor_over(app: &AppHandle, x: i32, y: i32) {
    let Some(layer) = app.get_webview_window("cursor") else {
        return;
    };
    let Ok(Some(screen)) = app.monitor_from_point(f64::from(x), f64::from(y)) else {
        return;
    };
    let (origin, size) = (*screen.position(), *screen.size());
    if layer.outer_position().ok() != Some(origin) || layer.outer_size().ok() != Some(size) {
        let _ = layer.set_size(PhysicalSize::new(size.width, size.height));
        let _ = layer.set_position(PhysicalPosition::new(origin.x, origin.y));
    }
    let _ = app.emit_to(
        "cursor",
        "screen",
        (
            origin.x,
            origin.y,
            screen.scale_factor(),
            size.width,
            size.height,
        ),
    );
}

/// Some com a setinha e encolhe a camada, para não cobrir a tela à toa.
pub fn hide_cursor(app: &AppHandle) {
    if let Some(layer) = app.get_webview_window("cursor") {
        let _ = shape(&layer, &[]);
        let _ = layer.set_size(PhysicalSize::new(1, 1));
    }
}

pub fn companion(app: &AppHandle, view: &str) -> tauri::Result<()> {
    if let Some(open) = app.get_webview_window("companion") {
        open.show()?;
        open.unminimize()?;
        open.set_focus()?;
        return app.emit_to("companion", "view", view);
    }
    let page = WebviewUrl::App(format!("companion.html?janela={view}&{}", look(app)).into());
    WebviewWindowBuilder::new(app, "companion", page)
        .title("Vereda")
        .inner_size(1120.0, 720.0)
        .min_inner_size(640.0, 480.0)
        .center()
        .build()?;
    Ok(())
}

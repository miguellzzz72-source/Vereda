//! As três janelas: a ilha, o cursor por cima da tela e o companion.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::engine::{Engine, lock};

const ISLAND: (f64, f64) = (680.0, 600.0);

/// Onde a ilha está, em pontos dentro da janela dela: x, y, largura, altura.
#[derive(Default)]
pub struct IslandArea(pub Mutex<Option<[f64; 4]>>);

fn layer<'a>(
    app: &'a AppHandle,
    label: &'a str,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let page = WebviewUrl::App(format!("{label}.html").into());
    WebviewWindowBuilder::new(app, label, page)
        .title("Vereda")
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    let hidden = lock(&app.state::<Engine>().shared.config)
        .interface
        .hide_hud;
    let island = layer(app, "island")
        .inner_size(ISLAND.0, ISLAND.1)
        .visible(!hidden)
        .build()?;
    if let Some(screen) = app.primary_monitor()? {
        let size = island.outer_size()?;
        let left = (screen.size().width.saturating_sub(size.width)) / 2;
        let x = screen.position().x + i32::try_from(left).unwrap_or(0);
        island.set_position(PhysicalPosition::new(x, screen.position().y))?;
    }
    island.set_ignore_cursor_events(true)?;
    let cursor = layer(app, "cursor").visible(false).build()?;
    cursor.set_ignore_cursor_events(true)?;
    follow_pointer(island);
    Ok(())
}

/// A janela da ilha é maior que ela. Fora do desenho, o clique passa direto para o
/// programa de baixo.
fn follow_pointer(island: WebviewWindow) {
    std::thread::spawn(move || {
        let mut solid = false;
        loop {
            std::thread::sleep(Duration::from_millis(33));
            let area = *lock(&island.state::<IslandArea>().0);
            let inside = area.is_some_and(|area| pointer_in(&island, area).unwrap_or(false));
            if inside != solid && island.set_ignore_cursor_events(!inside).is_ok() {
                solid = inside;
            }
        }
    });
}

fn pointer_in(island: &WebviewWindow, [x, y, w, h]: [f64; 4]) -> tauri::Result<bool> {
    let (at, origin) = (island.cursor_position()?, island.outer_position()?);
    let scale = island.scale_factor()?;
    let px = (at.x - f64::from(origin.x)) / scale;
    let py = (at.y - f64::from(origin.y)) / scale;
    Ok((x..x + w).contains(&px) && (y..y + h).contains(&py))
}

/// Abre a ilha para digitar.
pub fn call_island(app: &AppHandle) {
    if let Some(island) = app.get_webview_window("island") {
        let _ = island.show();
        let _ = island.set_focus();
        let _ = app.emit_to("island", "call", ());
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
        (origin.x, origin.y, screen.scale_factor()),
    );
    let _ = layer.show();
}

pub fn companion(app: &AppHandle, view: &str) -> tauri::Result<()> {
    if let Some(open) = app.get_webview_window("companion") {
        open.show()?;
        open.unminimize()?;
        open.set_focus()?;
        return app.emit_to("companion", "view", view);
    }
    let page = WebviewUrl::App(format!("companion.html?janela={view}").into());
    WebviewWindowBuilder::new(app, "companion", page)
        .title("Vereda")
        .inner_size(1120.0, 720.0)
        .min_inner_size(640.0, 480.0)
        .center()
        .build()?;
    Ok(())
}

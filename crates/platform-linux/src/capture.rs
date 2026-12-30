//! Imagens da tela e de uma janela.
//!
//! Com um compositor, cada janela tem a própria imagem, e ela sai inteira mesmo coberta.
//! Sem ele, só se vê o que está na tela: uma janela coberta é recusada, para a imagem não
//! levar pedaços de outro programa.

use vereda_domain::{Rect, WindowId};
use vereda_platform::{CaptureTarget, Frame, PlatformError};
use x11rb::connection::Connection;
use x11rb::protocol::composite;
use x11rb::protocol::xproto::{ConnectionExt, Drawable, ImageFormat, ImageOrder, Window};

use crate::display::{Display, backend, lost};
use crate::window;

/// Vermelho, verde e azul como quase todo servidor os guarda.
const MASKS: (u32, u32, u32) = (0xff_0000, 0xff00, 0xff);

pub(crate) fn capture(display: &Display, target: CaptureTarget) -> Result<Frame, PlatformError> {
    match target {
        CaptureTarget::Screen => on_screen(display, display.screen()?),
        CaptureTarget::Region(area) => on_screen(display, area),
        CaptureTarget::Window(id) => one_window(display, id),
    }
}

fn on_screen(display: &Display, area: Rect) -> Result<Frame, PlatformError> {
    read(display, display.root, display.screen()?, area)
}

fn one_window(display: &Display, id: WindowId) -> Result<Frame, PlatformError> {
    let missing = PlatformError::WindowNotFound;
    let target = window::handle_of(id).ok_or(missing.clone())?;
    let area = window::describe(display, target).ok_or(missing.clone())?;
    if area.minimized {
        return Err(backend("a janela está minimizada"));
    }
    let frame = window::frame_of(display, target).ok_or(missing.clone())?;
    let whole = window::outer(display, frame).ok_or(missing)?;
    if has_compositor(display) {
        return from_compositor(display, frame, whole, area.bounds);
    }
    if !window::is_uncovered(display, frame) {
        return Err(backend("a janela está coberta por outra"));
    }
    on_screen(display, area.bounds)
}

fn has_compositor(display: &Display) -> bool {
    let ask = display
        .conn
        .get_selection_owner(display.atoms._NET_WM_CM_S0);
    let reply = ask.ok().and_then(|cookie| cookie.reply().ok());
    reply.is_some_and(|reply| reply.owner != x11rb::NONE)
}

fn from_compositor(
    display: &Display,
    frame: Window,
    whole: Rect,
    area: Rect,
) -> Result<Frame, PlatformError> {
    let version = composite::query_version(&display.conn, 0, 4).map_err(lost)?;
    version.reply().map_err(lost)?;
    let pixmap = display.conn.generate_id().map_err(lost)?;
    let named = composite::name_window_pixmap(&display.conn, frame, pixmap).map_err(lost)?;
    named.check().map_err(lost)?;
    let image = read(display, pixmap, whole, area);
    // Se falhar, o servidor libera quando a conexão fechar.
    let _ = display.conn.free_pixmap(pixmap);
    image
}

/// Copia `area` de uma imagem que ocupa `whole` na tela. O que cai fora fica preto, para o
/// ponto (0, 0) ser sempre o canto de `area`.
fn read(
    display: &Display,
    from: Drawable,
    whole: Rect,
    area: Rect,
) -> Result<Frame, PlatformError> {
    let setup = display.conn.setup();
    let visuals = setup.roots.iter().flat_map(|screen| &screen.allowed_depths);
    let mut visuals = visuals.flat_map(|depth| &depth.visuals);
    let usual = setup.image_byte_order == ImageOrder::LSB_FIRST
        && visuals.any(|v| (v.red_mask, v.green_mask, v.blue_mask) == MASKS);
    let size = usize::try_from(u64::from(area.width) * u64::from(area.height) * 4);
    let (Ok(size), true) = (size, usual && area.width > 0 && area.height > 0) else {
        return Err(backend("formato de tela desconhecido"));
    };
    let mut rgba = [0, 0, 0, 255].repeat(size / 4);
    let span = |start: i32, length: u32, from: i32, limit: u32| {
        let start = i64::from(start) - i64::from(from);
        let end = (start + i64::from(length)).min(i64::from(limit));
        (start.max(0), end - start.max(0))
    };
    let (x, width) = span(area.x, area.width, whole.x, whole.width);
    let (y, height) = span(area.y, area.height, whole.y, whole.height);
    if width > 0 && height > 0 {
        let big = |_| backend("a imagem é grande demais");
        let ask = display.conn.get_image(
            ImageFormat::Z_PIXMAP,
            from,
            i16::try_from(x).map_err(big)?,
            i16::try_from(y).map_err(big)?,
            u16::try_from(width).map_err(big)?,
            u16::try_from(height).map_err(big)?,
            u32::MAX,
        );
        let image = ask.map_err(lost)?.reply().map_err(lost)?;
        let pixels = u64::try_from(width * height * 4).unwrap_or(u64::MAX);
        if !matches!(image.depth, 24 | 32) || image.data.len() as u64 != pixels {
            return Err(backend("formato de imagem desconhecido"));
        }
        let left = whole.x.saturating_add(i32::try_from(x).unwrap_or(0)) - area.x;
        let top = whole.y.saturating_add(i32::try_from(y).unwrap_or(0)) - area.y;
        let (left, top) = (left.unsigned_abs() as usize, top.unsigned_abs() as usize);
        let row = usize::try_from(width).unwrap_or(1) * 4;
        for (index, line) in image.data.chunks_exact(row).enumerate() {
            let start = ((top + index) * area.width as usize + left) * 4;
            let Some(out) = rgba.get_mut(start..start + row) else {
                break;
            };
            let (pixels, _) = line.as_chunks::<4>();
            for (to, from) in out.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
                to[..3].copy_from_slice(&[from[2], from[1], from[0]]);
            }
        }
    }
    Ok(Frame {
        width: area.width,
        height: area.height,
        rgba,
    })
}

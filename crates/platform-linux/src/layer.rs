//! Aplica o recorte no servidor X11.

use std::sync::OnceLock;

use vereda_platform::PlatformError;
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xproto::{ClipOrdering, Rectangle};

use crate::display::{Display, backend, lost};
use crate::shape::{Part, Strip, strips};

/// Recorta uma janela deste app. Sem partes, ela some e deixa de receber cliques.
pub fn shape_layer(window: u32, parts: &[Part]) -> Result<(), PlatformError> {
    // Uma conexão só: o recorte muda a cada quadro de uma animação.
    static DISPLAY: OnceLock<Option<Display>> = OnceLock::new();
    let display = DISPLAY.get_or_init(|| Display::open().ok()).as_ref();
    let display = display.ok_or_else(|| backend("nenhuma tela X11"))?;
    let strips = parts.iter().flat_map(strips);
    let strips: Vec<Rectangle> = strips.filter_map(rectangle).collect();
    let (set, kind, order) = (SO::SET, SK::BOUNDING, ClipOrdering::UNSORTED);
    shape::rectangles(&display.conn, set, kind, order, window, 0, 0, &strips).map_err(lost)?;
    display.conn.flush().map_err(lost)
}

fn rectangle([x, y, width, height]: Strip) -> Option<Rectangle> {
    Some(Rectangle {
        x: x.try_into().ok()?,
        y: y.try_into().ok()?,
        width: width.try_into().ok()?,
        height: height.try_into().ok()?,
    })
}

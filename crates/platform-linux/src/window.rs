//! Janelas: quais existem, de quem são e qual recebe o ponteiro.
//!
//! O processo dono vem do servidor, pela extensão XRes, e não de `_NET_WM_PID`, que a
//! própria janela escreve: um programa excluído poderia se passar por outro. Sem resposta,
//! o nome fica vazio e a janela é recusada.

use std::thread::sleep;
use std::time::Duration;

use vereda_domain::{Point, Rect, WindowId, WindowIdentity, WindowInfo};
use vereda_platform::{PlatformError, WindowOp};
use x11rb::connection::Connection;
use x11rb::protocol::res::{self, ClientIdMask, ClientIdSpec};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, MapState, Window,
};

use crate::display::{Display, backend, lost};

/// Diz ao gerenciador de janelas que o pedido vem de uma ação da pessoa.
const FROM_PAGER: u32 = 2;
const ICONIC: u32 = 3;
const REMOVE: u32 = 0;
const ADD: u32 = 1;
const MAX_DEPTH: u32 = 32;
const WAITS: u32 = 40;
const WAIT: Duration = Duration::from_millis(25);

pub(crate) fn handle_of(id: WindowId) -> Option<Window> {
    u32::try_from(id.0).ok().filter(|window| *window != 0)
}

fn clients(display: &Display) -> Vec<Window> {
    display.numbers(display.root, display.atoms._NET_CLIENT_LIST_STACKING)
}

pub(crate) fn foreground(display: &Display) -> Option<Window> {
    let active = display.numbers(display.root, display.atoms._NET_ACTIVE_WINDOW);
    active.first().copied().filter(|window| *window != 0)
}

fn process_id(display: &Display, window: Window) -> Option<u32> {
    let spec = ClientIdSpec {
        client: window,
        mask: ClientIdMask::LOCAL_CLIENT_PID,
    };
    let reply = res::query_client_ids(&display.conn, &[spec]).ok()?;
    let ids = reply.reply().ok()?.ids;
    let known = ids
        .iter()
        .find(|id| id.spec.mask.contains(ClientIdMask::LOCAL_CLIENT_PID))?;
    known.value.first().copied().filter(|pid| *pid != 0)
}

/// O arquivo que está rodando. O nome que o processo dá a si mesmo não serve.
fn process_name(pid: u32) -> Option<String> {
    let path = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let name = path.file_name()?.to_str()?;
    // Atualizado enquanto rodava.
    Some(name.strip_suffix(" (deleted)").unwrap_or(name).to_owned())
}

pub(crate) fn identity(display: &Display, window: Window) -> WindowIdentity {
    let process_id = process_id(display, window).unwrap_or_default();
    WindowIdentity {
        id: WindowId(window.into()),
        process_id,
        process_name: process_name(process_id).unwrap_or_default(),
    }
}

/// O lugar da janela na tela, com a sombra que ela mesma desenha.
pub(crate) fn outer(display: &Display, window: Window) -> Option<Rect> {
    let size = display.conn.get_geometry(window).ok()?.reply().ok()?;
    let ask = display
        .conn
        .translate_coordinates(window, display.root, 0, 0);
    let corner = ask.ok()?.reply().ok()?;
    Some(Rect::new(
        corner.dst_x.into(),
        corner.dst_y.into(),
        size.width.into(),
        size.height.into(),
    ))
}

/// Sem a sombra.
fn bounds(display: &Display, window: Window) -> Option<Rect> {
    let outer = outer(display, window)?;
    let shadow = display.numbers(window, display.atoms._GTK_FRAME_EXTENTS);
    let &[left, right, top, bottom] = shadow.as_slice() else {
        return Some(outer);
    };
    let side = |value: u32| i32::try_from(value).unwrap_or_default();
    Some(Rect::new(
        outer.x.saturating_add(side(left)),
        outer.y.saturating_add(side(top)),
        outer.width.saturating_sub(left.saturating_add(right)),
        outer.height.saturating_sub(top.saturating_add(bottom)),
    ))
}

pub(crate) fn describe(display: &Display, window: Window) -> Option<WindowInfo> {
    let title = display
        .text(window, display.atoms._NET_WM_NAME)
        .or_else(|| display.text(window, AtomEnum::WM_NAME));
    let state = display.numbers(window, display.atoms._NET_WM_STATE);
    Some(WindowInfo {
        identity: identity(display, window),
        title: title.unwrap_or_default(),
        bounds: bounds(display, window)?,
        minimized: state.contains(&display.atoms._NET_WM_STATE_HIDDEN),
    })
}

/// Da que está mais à frente para a que está mais atrás.
pub(crate) fn list(display: &Display) -> Vec<WindowInfo> {
    let clients = clients(display);
    let front_first = clients.into_iter().rev();
    front_first
        .filter_map(|window| describe(display, window))
        .collect()
}

/// A janela mapeada mais funda no ponto, já contando a forma que recebe o clique.
fn path_at(display: &Display, point: Point) -> Result<Vec<Window>, PlatformError> {
    let (Ok(x), Ok(y)) = (i16::try_from(point.x), i16::try_from(point.y)) else {
        return Ok(Vec::new());
    };
    let (mut current, mut path) = (display.root, Vec::new());
    for _ in 0..MAX_DEPTH {
        let ask = display
            .conn
            .translate_coordinates(display.root, current, x, y);
        let reply = ask.map_err(lost)?.reply().map_err(lost)?;
        if reply.child == x11rb::NONE {
            break;
        }
        current = reply.child;
        path.push(current);
    }
    Ok(path)
}

/// O dono de um menu ou lista, que não aparece entre as janelas.
fn owner_of_popup(display: &Display, popup: Window, clients: &[Window]) -> Option<Window> {
    let mut current = popup;
    for _ in 0..MAX_DEPTH {
        let parent = display.numbers(current, AtomEnum::WM_TRANSIENT_FOR.into());
        match parent.first() {
            Some(parent) if clients.contains(parent) => return Some(*parent),
            Some(parent) if *parent != 0 && *parent != display.root => current = *parent,
            _ => break,
        }
    }
    // Menus sem dono declarado: só vale se são do programa que está na frente.
    let front = foreground(display)?;
    let same = process_id(display, popup)? == process_id(display, front)?;
    same.then_some(front)
}

fn target_at(display: &Display, point: Point) -> Result<Option<Window>, PlatformError> {
    let path = path_at(display, point)?;
    let clients = clients(display);
    if let Some(client) = path.iter().find(|window| clients.contains(window)) {
        return Ok(Some(*client));
    }
    let top = path.first();
    Ok(top.and_then(|top| owner_of_popup(display, *top, &clients)))
}

/// `None` se não há janela, ou se a tela mudou enquanto se olhava.
pub(crate) fn at(display: &Display, point: Point) -> Result<Option<WindowIdentity>, PlatformError> {
    let before = target_at(display, point)?;
    let found = before.map(|window| identity(display, window));
    Ok(found.filter(|_| target_at(display, point).is_ok_and(|after| after == before)))
}

/// A mesma janela de antes: o número sozinho pode ter passado a outra.
fn confirm(display: &Display, target: &WindowIdentity) -> Result<Window, PlatformError> {
    let window = handle_of(target.id).ok_or(PlatformError::WindowNotFound)?;
    let same =
        clients(display).contains(&window) && identity(display, window).is_same_window(target);
    same.then_some(window).ok_or(PlatformError::WindowNotFound)
}

/// Pede algo ao gerenciador de janelas.
fn ask_manager(
    display: &Display,
    window: Window,
    what: u32,
    data: [u32; 5],
) -> Result<(), PlatformError> {
    let event = ClientMessageEvent::new(32, window, what, data);
    let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    let sent = display.conn.send_event(false, display.root, to, event);
    sent.map_err(lost)?.check().map_err(lost)?;
    display.conn.flush().map_err(lost)
}

fn wait_until(done: impl Fn() -> bool, what: &str) -> Result<(), PlatformError> {
    for _ in 0..WAITS {
        if done() {
            return Ok(());
        }
        sleep(WAIT);
    }
    Err(backend(what))
}

pub(crate) fn focus(display: &Display, target: &WindowIdentity) -> Result<(), PlatformError> {
    let window = confirm(display, target)?;
    let current = foreground(display).unwrap_or_default();
    if current == window {
        return Ok(());
    }
    let data = [FROM_PAGER, x11rb::CURRENT_TIME, current, 0, 0];
    ask_manager(display, window, display.atoms._NET_ACTIVE_WINDOW, data)?;
    wait_until(
        || foreground(display) == Some(window),
        "a janela não veio para a frente",
    )
}

pub(crate) fn control(
    display: &Display,
    target: &WindowIdentity,
    op: WindowOp,
) -> Result<(), PlatformError> {
    let window = confirm(display, target)?;
    let atoms = &display.atoms;
    let maximized = |change| {
        let (across, down) = (
            atoms._NET_WM_STATE_MAXIMIZED_HORZ,
            atoms._NET_WM_STATE_MAXIMIZED_VERT,
        );
        let data = [change, across, down, FROM_PAGER, 0];
        ask_manager(display, window, atoms._NET_WM_STATE, data)
    };
    match op {
        WindowOp::Minimize => {
            ask_manager(display, window, atoms.WM_CHANGE_STATE, [ICONIC, 0, 0, 0, 0])
        }
        WindowOp::Maximize => maximized(ADD),
        WindowOp::Restore => {
            maximized(REMOVE)?;
            focus(display, target)
        }
        WindowOp::Close => {
            let data = [x11rb::CURRENT_TIME, FROM_PAGER, 0, 0, 0];
            ask_manager(display, window, atoms._NET_CLOSE_WINDOW, data)
        }
    }
}

/// A moldura que o gerenciador põe em volta: a filha direta da raiz.
pub(crate) fn frame_of(display: &Display, window: Window) -> Option<Window> {
    let mut current = window;
    for _ in 0..MAX_DEPTH {
        let tree = display.conn.query_tree(current).ok()?.reply().ok()?;
        if tree.parent == display.root || tree.parent == x11rb::NONE {
            return Some(current);
        }
        current = tree.parent;
    }
    None
}

/// `true` se nada visível está por cima da moldura.
pub(crate) fn is_uncovered(display: &Display, frame: Window) -> bool {
    let tree = display.conn.query_tree(display.root);
    let Some(tree) = tree.ok().and_then(|cookie| cookie.reply().ok()) else {
        return false;
    };
    let Some(area) = outer(display, frame) else {
        return false;
    };
    let above = tree.children.iter().rev().take_while(|w| **w != frame);
    let mut covering = above.filter(|window| {
        let ask = display.conn.get_window_attributes(**window);
        let shown = ask.ok().and_then(|cookie| cookie.reply().ok());
        // Uma janela que não responde conta como visível.
        shown.is_none_or(|shown| shown.map_state == MapState::VIEWABLE)
            && outer(display, **window).is_none_or(|other| overlap(area, other))
    });
    tree.children.contains(&frame) && covering.next().is_none()
}

fn overlap(a: Rect, b: Rect) -> bool {
    let apart = |a: i32, a_size: u32, b: i32, b_size: u32| {
        i64::from(a) + i64::from(a_size) <= i64::from(b)
            || i64::from(b) + i64::from(b_size) <= i64::from(a)
    };
    !apart(a.x, a.width, b.x, b.width) && !apart(a.y, a.height, b.y, b.height)
}

//! A conexão com o servidor X11 e o que se pergunta a ele o tempo todo.

use vereda_domain::Rect;
use vereda_platform::PlatformError;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

/// Palavras de 32 bits lidas de uma propriedade, no máximo.
const MAX_WORDS: u32 = 64 * 1024;

x11rb::atom_manager! {
    pub(crate) Atoms: AtomsCookie {
        UTF8_STRING,
        WM_CHANGE_STATE,
        _GTK_FRAME_EXTENTS,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST_STACKING,
        _NET_CLOSE_WINDOW,
        _NET_WM_CM_S0,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_STATE_MAXIMIZED_VERT,
    }
}

pub(crate) struct Display {
    pub(crate) conn: RustConnection,
    pub(crate) root: Window,
    pub(crate) atoms: Atoms,
}

pub(crate) fn backend(what: &str) -> PlatformError {
    PlatformError::Backend(what.to_owned())
}

/// Troca o erro do X11 por um texto nosso: o dele pode citar o conteúdo do pedido.
pub(crate) fn lost<E>(_: E) -> PlatformError {
    backend("o servidor X11 não respondeu")
}

impl Display {
    pub(crate) fn open() -> Result<Self, PlatformError> {
        let (conn, number) = x11rb::connect(None).map_err(lost)?;
        let atoms = Atoms::new(&conn).map_err(lost)?.reply().map_err(lost)?;
        let screen = conn.setup().roots.get(number);
        let screen = screen.ok_or_else(|| backend("nenhuma tela X11"))?;
        let root = screen.root;
        Ok(Self { conn, root, atoms })
    }

    /// A tela inteira agora: a resolução muda e monitores entram e saem.
    pub(crate) fn screen(&self) -> Result<Rect, PlatformError> {
        let ask = self.conn.get_geometry(self.root).map_err(lost)?;
        let size = ask.reply().map_err(lost)?;
        Ok(Rect::new(0, 0, size.width.into(), size.height.into()))
    }

    /// Espera o servidor chegar até aqui: tudo o que foi pedido antes já aconteceu.
    pub(crate) fn sync(&self) -> Result<(), PlatformError> {
        self.conn
            .get_input_focus()
            .map_err(lost)?
            .reply()
            .map(drop)
            .map_err(lost)
    }

    /// Uma lista de números guardada numa janela. Vazia se ela não existe.
    pub(crate) fn numbers(&self, window: Window, property: Atom) -> Vec<u32> {
        let ask = self
            .conn
            .get_property(false, window, property, AtomEnum::ANY, 0, MAX_WORDS);
        let reply = ask.ok().and_then(|cookie| cookie.reply().ok());
        reply
            .and_then(|reply| reply.value32().map(Iterator::collect))
            .unwrap_or_default()
    }

    pub(crate) fn text(&self, window: Window, property: impl Into<Atom>) -> Option<String> {
        let ask = self
            .conn
            .get_property(false, window, property, AtomEnum::ANY, 0, MAX_WORDS);
        let reply = ask.ok()?.reply().ok()?;
        (reply.format == 8).then(|| String::from_utf8_lossy(&reply.value).into_owned())
    }
}

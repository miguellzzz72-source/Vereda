//! Área de transferência.
//!
//! No X11 quem copia fica com o conteúdo e o entrega a cada programa que cola. Por isso o
//! que o agente copia vive numa thread própria, até outro programa copiar algo.

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use vereda_platform::{ClipboardContent, PlatformError, TypedText};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt, CreateWindowAux, EventMask, PropMode, Property,
    SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::display::{backend, lost};
use crate::offers::{Offer, SECRET, TEXT};

x11rb::atom_manager! {
    Names: NamesCookie {
        CLIPBOARD,
        INCR,
        TARGETS,
        VEREDA,
    }
}

const LIMIT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(5);
/// Limite de leitura, para um conteúdo gigante não travar o agente.
const MAX_READ: usize = 8 * 1024 * 1024;
/// Espaço para o cabeçalho de um pedido.
const HEADER: usize = 1024;

/// Uma janela invisível: quem copia ou cola precisa de uma.
struct Corner {
    conn: RustConnection,
    window: Window,
    names: Names,
}

impl Corner {
    fn open() -> Result<Self, PlatformError> {
        let (conn, number) = x11rb::connect(None).map_err(lost)?;
        let names = Names::new(&conn).map_err(lost)?.reply().map_err(lost)?;
        let window = conn.generate_id().map_err(lost)?;
        let root = conn.setup().roots.get(number);
        let root = root.ok_or_else(|| backend("nenhuma tela X11"))?.root;
        let events = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        let kind = WindowClass::INPUT_ONLY;
        conn.create_window(0, window, root, 0, 0, 1, 1, 0, kind, 0, &events)
            .map_err(lost)?
            .check()
            .map_err(lost)?;
        Ok(Self {
            conn,
            window,
            names,
        })
    }

    fn atom(&self, name: &str) -> Result<Atom, PlatformError> {
        let ask = self.conn.intern_atom(false, name.as_bytes());
        Ok(ask.map_err(lost)?.reply().map_err(lost)?.atom)
    }

    fn owner(&self) -> Result<Window, PlatformError> {
        let ask = self.conn.get_selection_owner(self.names.CLIPBOARD);
        Ok(ask.map_err(lost)?.reply().map_err(lost)?.owner)
    }

    fn wait<T>(
        &self,
        deadline: Instant,
        found: impl Fn(&Event) -> Option<T>,
    ) -> Result<T, PlatformError> {
        while Instant::now() < deadline {
            match self.conn.poll_for_event().map_err(lost)? {
                Some(event) => {
                    if let Some(found) = found(&event) {
                        return Ok(found);
                    }
                }
                None => sleep(POLL),
            }
        }
        Err(backend("quem copiou não respondeu"))
    }

    /// Tira o que foi deixado na nossa janela.
    fn take(&self) -> Result<(Atom, Vec<u8>), PlatformError> {
        let words = u32::try_from(MAX_READ / 4).unwrap_or(u32::MAX);
        let (window, place) = (self.window, self.names.VEREDA);
        let ask = self
            .conn
            .get_property(true, window, place, AtomEnum::ANY, 0, words);
        let reply = ask.map_err(lost)?.reply().map_err(lost)?;
        Ok((reply.type_, reply.value))
    }

    /// O conteúdo neste formato. `None` se quem copiou não o oferece.
    fn convert(&self, format: Atom) -> Result<Option<Vec<u8>>, PlatformError> {
        let deadline = Instant::now() + LIMIT;
        let Names {
            CLIPBOARD, VEREDA, ..
        } = self.names;
        let now = x11rb::CURRENT_TIME;
        self.conn
            .convert_selection(self.window, CLIPBOARD, format, VEREDA, now)
            .map_err(lost)?;
        self.conn.flush().map_err(lost)?;
        let given = self.wait(deadline, |event| match event {
            Event::SelectionNotify(answer) if answer.target == format => Some(answer.property),
            _ => None,
        })?;
        if given == x11rb::NONE {
            return Ok(None);
        }
        let (kind, bytes) = self.take()?;
        if kind != self.names.INCR {
            return Ok(Some(bytes));
        }
        // Conteúdo grande vem aos pedaços; um pedaço vazio é o fim.
        let mut whole = Vec::new();
        loop {
            self.wait(deadline, |event| match event {
                Event::PropertyNotify(change)
                    if change.atom == VEREDA && change.state == Property::NEW_VALUE =>
                {
                    Some(())
                }
                _ => None,
            })?;
            let (_, piece) = self.take()?;
            if piece.is_empty() {
                return Ok(Some(whole));
            }
            whole.extend(piece);
            if whole.len() > MAX_READ {
                return Err(backend("o que foi copiado é grande demais"));
            }
        }
    }
}

pub(crate) fn read() -> Result<ClipboardContent, PlatformError> {
    let corner = Corner::open()?;
    if corner.owner()? == x11rb::NONE {
        return Ok(ClipboardContent::Empty);
    }
    let offered = corner.convert(corner.names.TARGETS)?.unwrap_or_default();
    let (words, _) = offered.as_chunks::<4>();
    let offered: Vec<Atom> = words.iter().map(|word| u32::from_ne_bytes(*word)).collect();
    if offered.contains(&corner.atom(SECRET)?) {
        return Ok(ClipboardContent::Concealed);
    }
    for format in TEXT {
        let format = corner.atom(format)?;
        if !offered.contains(&format) {
            continue;
        }
        if let Some(bytes) = corner.convert(format)? {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            return Ok(ClipboardContent::Text(TypedText::new(text)));
        }
    }
    Ok(ClipboardContent::Empty)
}

pub(crate) fn write_text(text: &str) -> Result<(), PlatformError> {
    offer(Offer::text(text))
}

pub(crate) fn write_files(paths: &[PathBuf]) -> Result<(), PlatformError> {
    offer(Offer::files(paths).ok_or(PlatformError::UnsupportedAction)?)
}

fn offer(offer: Offer) -> Result<(), PlatformError> {
    let corner = Corner::open()?;
    let largest = offer.0.iter().map(|(_, bytes)| bytes.len()).max();
    let room = corner.conn.maximum_request_bytes().saturating_sub(HEADER);
    if largest.unwrap_or_default() > room {
        return Err(backend("é grande demais para copiar"));
    }
    let formats = offer.0.into_iter();
    let formats: Result<Vec<(Atom, Vec<u8>)>, _> = formats
        .map(|(name, bytes)| Ok((corner.atom(name)?, bytes)))
        .collect();
    let formats = formats?;
    let (ready, started) = mpsc::channel();
    std::thread::spawn(move || {
        let taken = own(&corner);
        let owns = taken.is_ok();
        let _ = ready.send(taken);
        if owns {
            // Sem conexão não há mais a quem entregar.
            let _ = serve(&corner, &formats);
        }
    });
    let taken = started.recv_timeout(LIMIT);
    taken.map_err(|_| backend("não consegui copiar"))?
}

fn own(corner: &Corner) -> Result<(), PlatformError> {
    let (window, place) = (corner.window, corner.names.CLIPBOARD);
    corner
        .conn
        .set_selection_owner(window, place, x11rb::CURRENT_TIME)
        .map_err(lost)?
        .check()
        .map_err(lost)?;
    (corner.owner()? == window)
        .then_some(())
        .ok_or_else(|| backend("não consegui copiar"))
}

/// Entrega o conteúdo a quem cola, até outro programa copiar algo.
fn serve(corner: &Corner, formats: &[(Atom, Vec<u8>)]) -> Result<(), PlatformError> {
    loop {
        match corner.conn.wait_for_event().map_err(lost)? {
            Event::SelectionClear(_) => return Ok(()),
            // O programa que cola pode fechar no meio: os outros continuam servidos.
            Event::SelectionRequest(request) => drop(deliver(corner, formats, &request)),
            _ => {}
        }
    }
}

fn deliver(
    corner: &Corner,
    formats: &[(Atom, Vec<u8>)],
    request: &SelectionRequestEvent,
) -> Result<(), PlatformError> {
    let (conn, to) = (&corner.conn, request.requestor);
    // Programas antigos não dizem onde pôr.
    let place = match request.property {
        x11rb::NONE => request.target,
        place => place,
    };
    let known = formats.iter().find(|(format, _)| *format == request.target);
    let mut given = place;
    if request.target == corner.names.TARGETS {
        let all = formats.iter().map(|(format, _)| *format);
        let all: Vec<Atom> = all.chain([corner.names.TARGETS]).collect();
        conn.change_property32(PropMode::REPLACE, to, place, AtomEnum::ATOM, &all)
            .map_err(lost)?;
    } else if let Some((format, bytes)) = known {
        conn.change_property8(PropMode::REPLACE, to, place, *format, bytes)
            .map_err(lost)?;
    } else {
        given = x11rb::NONE;
    }
    let answer = SelectionNotifyEvent {
        response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: request.time,
        requestor: to,
        selection: request.selection,
        target: request.target,
        property: given,
    };
    conn.send_event(false, to, EventMask::NO_EVENT, answer)
        .map_err(lost)?;
    conn.flush().map_err(lost)
}

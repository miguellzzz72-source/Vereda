//! Teclado e ponteiro, pela extensão XTEST.
//!
//! O que o agente aperta fica anotado e é solto se algo falhar, na parada de emergência e
//! quando o app fecha.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use vereda_domain::{Hotkey, Modifier, Point};
use vereda_platform::{HeldKey, InputAction, Loan, MouseButton, PlatformError};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
    KeyButMask, MOTION_NOTIFY_EVENT,
};
use x11rb::protocol::xtest;

use crate::display::{Display, backend, lost};
use crate::keysyms::{self, Keymap, NONE, Stroke};
use crate::window;

/// Botões da roda: cima, baixo, esquerda e direita.
const WHEEL: [u8; 4] = [4, 5, 6, 7];
const MAX_SCROLL: u32 = 200;
const DRAG_STEPS: i32 = 24;
const DRAG_STEP: Duration = Duration::from_millis(8);
const DRAG_SETTLE: Duration = Duration::from_millis(60);
/// Os programas leem o mapa de novo quando ele muda, e precisam de um instante.
const REMAP: Duration = Duration::from_millis(20);
/// Quanto esperar a pessoa soltar uma tecla dela.
const PATIENCE: Duration = Duration::from_millis(800);
const POLL: Duration = Duration::from_millis(15);
/// Quanto o ponteiro fica no alvo antes de voltar: jogos e alguns menus perguntam onde
/// ele está um quadro depois do clique.
const GLANCE: Duration = Duration::from_millis(30);
/// Caracteres entre uma conferência e outra da janela da frente.
const TEXT_CHUNK: usize = 16;
/// Os bits do estado que dizem o leiaute em uso.
const GROUP: u16 = 0x6000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pressed {
    Key(u8),
    Button(u8),
}

#[derive(Default)]
struct State {
    /// Na ordem em que foram apertados.
    held: Vec<Pressed>,
    /// A tecla exata de cada pedido: o leiaute pode mudar antes de soltar.
    keys: HashMap<HeldKey, u8>,
    /// O ponteiro da pessoa, enquanto um gesto o usa.
    loan: Option<Loan>,
}

pub(crate) struct Synth {
    display: Arc<Display>,
    state: Mutex<State>,
    /// Muda a cada parada de emergência; ações longas a conferem a cada passo.
    stops: AtomicU64,
}

impl Drop for Synth {
    fn drop(&mut self) {
        let _ = self.release_all();
    }
}

impl Synth {
    pub(crate) fn new(display: Arc<Display>) -> Self {
        Self {
            display,
            state: Mutex::default(),
            stops: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn send(&self, action: &InputAction) -> Result<(), PlatformError> {
        let stops = self.stops.load(Ordering::SeqCst);
        let mut state = self.lock();
        let before = state.held.clone();
        let points = action.points();
        // Mover sem botão apertado é ir a um lugar para ficar nele.
        let stays = matches!(action, InputAction::MovePointer { .. });
        if !points.is_empty() && !stays && state.loan.is_none() {
            state.loan = self.pointer().ok().map(Loan::new);
        }
        let result = self.perform(action, &mut state, stops);
        if let (Ok(()), Some(loan), Some(last)) = (&result, &mut state.loan, points.last()) {
            loan.moved(*last);
        }
        if result.is_err() {
            // O erro da ação é o que importa; o que não soltar continua anotado.
            let _ = self.release(&mut state, &before);
        }
        self.give_back(&mut state);
        result
    }

    /// Onde o ponteiro está.
    fn pointer(&self) -> Result<Point, PlatformError> {
        let ask = self.display.conn.query_pointer(self.display.root);
        let reply = ask.map_err(lost)?.reply().map_err(lost)?;
        Ok(Point {
            x: reply.root_x.into(),
            y: reply.root_y.into(),
        })
    }

    /// Terminado o gesto, devolve o ponteiro à pessoa. O gesto já aconteceu: não
    /// conseguir devolver não o transforma em falha.
    fn give_back(&self, state: &mut State) {
        if state.held.iter().any(|h| matches!(h, Pressed::Button(_))) {
            return;
        }
        let Some(loan) = state.loan.take().filter(Loan::is_out) else {
            return;
        };
        sleep(GLANCE);
        let back = self.pointer().map(|now| loan.back(now));
        let returned = back.and_then(|back| self.move_to(back));
        let _ = returned
            .or_else(|_| self.move_to(loan.home()))
            .and_then(|()| self.display.sync());
    }

    pub(crate) fn release_all(&self) -> Result<(), PlatformError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        let mut state = self.lock();
        state.keys.clear();
        self.release(&mut state, &[])?;
        self.give_back(&mut state);
        Ok(())
    }

    /// Solta o que não estava em `keep`. Primeiro os botões: soltar Ctrl antes mudaria
    /// "copiar" para "mover".
    fn release(&self, state: &mut State, keep: &[Pressed]) -> Result<(), PlatformError> {
        let mut extra: Vec<Pressed> = state.held.iter().rev().copied().collect();
        extra.retain(|pressed| !keep.contains(pressed));
        extra.sort_by_key(|pressed| matches!(pressed, Pressed::Key(_)));
        // Uma tecla que não solta não impede as outras de soltarem.
        let mut result = Ok(());
        for pressed in extra {
            result = result.and(self.set(state, pressed, false));
        }
        result.and_then(|()| self.display.sync())
    }

    fn check_stop(&self, stops: u64) -> Result<(), PlatformError> {
        (self.stops.load(Ordering::SeqCst) == stops)
            .then_some(())
            .ok_or_else(|| backend("interrompido pela parada de emergência"))
    }

    fn fake(&self, kind: u8, detail: u8, at: Point) -> Result<(), PlatformError> {
        let place = |value: i32| i16::try_from(value).map_err(|_| PlatformError::UnknownTarget);
        let (conn, root) = (&self.display.conn, self.display.root);
        let (x, y) = (place(at.x)?, place(at.y)?);
        xtest::fake_input(conn, kind, detail, x11rb::CURRENT_TIME, root, x, y, 0)
            .map_err(lost)?
            .check()
            .map_err(lost)
    }

    fn set(&self, state: &mut State, what: Pressed, down: bool) -> Result<(), PlatformError> {
        let (kind, code) = match (what, down) {
            (Pressed::Key(code), true) => (KEY_PRESS_EVENT, code),
            (Pressed::Key(code), false) => (KEY_RELEASE_EVENT, code),
            (Pressed::Button(code), true) => (BUTTON_PRESS_EVENT, code),
            (Pressed::Button(code), false) => (BUTTON_RELEASE_EVENT, code),
        };
        if down {
            // Anotado antes: se a resposta se perder, ainda assim será solto.
            state.held.push(what);
        }
        self.fake(kind, code, Point { x: 0, y: 0 })?;
        if !down {
            state.held.retain(|held| *held != what);
        }
        Ok(())
    }

    fn tap(&self, state: &mut State, what: Pressed) -> Result<(), PlatformError> {
        self.set(state, what, true)?;
        self.set(state, what, false)
    }

    fn move_to(&self, to: Point) -> Result<(), PlatformError> {
        if !self.display.screen()?.contains(to) {
            return Err(PlatformError::UnknownTarget);
        }
        self.fake(MOTION_NOTIFY_EVENT, 0, to)
    }

    /// Quem troca os botões do mouse troca também os que enviamos: aqui se desfaz.
    fn button(&self, button: MouseButton) -> Result<Pressed, PlatformError> {
        let wanted = match button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 3,
        };
        let map = self.display.conn.get_pointer_mapping().map_err(lost)?;
        let map = map.reply().map_err(lost)?.map;
        let physical = map.iter().position(|logical| *logical == wanted);
        let physical = physical.and_then(|index| u8::try_from(index + 1).ok());
        physical
            .map(Pressed::Button)
            .ok_or(PlatformError::UnsupportedAction)
    }

    fn keymap(&self) -> Result<Keymap, PlatformError> {
        let setup = self.display.conn.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let ask = self
            .display
            .conn
            .get_keyboard_mapping(first, last - first + 1);
        let reply = ask.map_err(lost)?.reply().map_err(lost)?;
        Ok(Keymap {
            first,
            width: reply.keysyms_per_keycode.into(),
            symbols: reply.keysyms,
        })
    }

    fn mask(&self) -> Result<u16, PlatformError> {
        let ask = self.display.conn.query_pointer(self.display.root);
        Ok(ask.map_err(lost)?.reply().map_err(lost)?.mask.into())
    }

    /// Uma tecla que a pessoa segura mudaria o sentido do que enviamos.
    fn wait_for_user(&self, state: &State, map: &Keymap) -> Result<(), PlatformError> {
        let modifiers = [
            0xffe1, 0xffe2, 0xffe3, 0xffe4, 0xffe9, 0xffea, 0xffeb, 0xffec, 0xfe03,
        ];
        let codes = modifiers.iter().filter_map(|symbol| map.find(*symbol));
        let codes: Vec<u8> = codes
            .map(|stroke| stroke.code)
            .filter(|code| !state.held.contains(&Pressed::Key(*code)))
            .collect();
        let deadline = Instant::now() + PATIENCE;
        loop {
            let keys = self.display.conn.query_keymap().map_err(lost)?;
            let keys = keys.reply().map_err(lost)?.keys;
            let down = |code: &u8| keys[usize::from(code / 8)] & (1 << (code % 8)) != 0;
            if !codes.iter().any(down) {
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(backend("há uma tecla do usuário apertada"));
            }
            sleep(POLL);
        }
    }

    fn perform(
        &self,
        action: &InputAction,
        state: &mut State,
        stops: u64,
    ) -> Result<(), PlatformError> {
        match action {
            InputAction::KeyUp(key) => self.key_up(state, *key)?,
            InputAction::ButtonUp { button, .. } => {
                let button = self.button(*button)?;
                self.set(state, button, false)?;
            }
            InputAction::MovePointer { to } => self.move_to(*to)?,
            InputAction::Click { at, button, count } => {
                self.wait_for_user(state, &self.keymap()?)?;
                let button = self.button(*button)?;
                self.move_to(*at)?;
                for _ in 0..*count {
                    self.tap(state, button)?;
                }
            }
            InputAction::ButtonDown { at, button } => {
                let button = self.button(*button)?;
                self.move_to(*at)?;
                self.set(state, button, true)?;
            }
            InputAction::Scroll { at, dx, dy } => {
                self.move_to(*at)?;
                for (amount, before, after) in [(dy, WHEEL[0], WHEEL[1]), (dx, WHEEL[2], WHEEL[3])]
                {
                    let button = if *amount < 0 { before } else { after };
                    for _ in 0..amount.unsigned_abs().min(MAX_SCROLL) {
                        self.check_stop(stops)?;
                        self.tap(state, Pressed::Button(button))?;
                    }
                }
            }
            InputAction::Drag { from, to, button } => {
                self.drag(state, (*from, *to), *button, stops)?;
            }
            InputAction::Press(hotkey) => self.press(state, *hotkey)?,
            InputAction::KeyDown(key) => {
                let code = self.code_of(*key)?;
                state.keys.insert(*key, code);
                self.set(state, Pressed::Key(code), true)?;
            }
            InputAction::TypeText(text) => self.type_text(state, text.as_str(), stops)?,
        }
        self.display.sync()
    }

    fn drag(
        &self,
        state: &mut State,
        (from, to): (Point, Point),
        button: MouseButton,
        stops: u64,
    ) -> Result<(), PlatformError> {
        self.wait_for_user(state, &self.keymap()?)?;
        let button = self.button(button)?;
        self.move_to(from)?;
        self.set(state, button, true)?;
        self.display.sync()?;
        sleep(DRAG_SETTLE);
        for step in 1..=DRAG_STEPS {
            self.check_stop(stops)?;
            let along = |start: i32, end: i32| start + (end - start) * step / DRAG_STEPS;
            let at = Point {
                x: along(from.x, to.x),
                y: along(from.y, to.y),
            };
            self.move_to(at)?;
            self.display.sync()?;
            if let Some(loan) = &mut state.loan {
                loan.moved(at);
            }
            sleep(DRAG_STEP);
        }
        sleep(DRAG_SETTLE);
        self.set(state, button, false)
    }

    fn code_of(&self, key: HeldKey) -> Result<u8, PlatformError> {
        let symbol = match key {
            HeldKey::Modifier(modifier) => Some(keysyms::of_modifier(modifier)),
            HeldKey::Key(key) => keysyms::of_key(key),
        };
        let map = self.keymap()?;
        let stroke = symbol.and_then(|symbol| map.find(symbol));
        stroke
            .map(|stroke| stroke.code)
            .ok_or(PlatformError::UnsupportedAction)
    }

    fn key_up(&self, state: &mut State, key: HeldKey) -> Result<(), PlatformError> {
        let code = match state.keys.remove(&key) {
            Some(code) => code,
            None => self.code_of(key)?,
        };
        self.set(state, Pressed::Key(code), false)
    }

    fn press(&self, state: &mut State, hotkey: Hotkey) -> Result<(), PlatformError> {
        let map = self.keymap()?;
        let unsupported = PlatformError::UnsupportedAction;
        let stroke = keysyms::of_key(hotkey.key()).and_then(|symbol| map.find(symbol));
        let stroke = stroke.ok_or(unsupported.clone())?;
        let wanted = hotkey.modifiers();
        let modifiers = [
            (wanted.ctrl, Modifier::Ctrl),
            (wanted.alt, Modifier::Alt),
            (wanted.shift || stroke.shift, Modifier::Shift),
            (wanted.meta, Modifier::Meta),
        ];
        let modifiers = modifiers.into_iter().filter(|(on, _)| *on);
        let codes: Option<Vec<u8>> = modifiers
            .map(|(_, modifier)| Some(map.find(keysyms::of_modifier(modifier))?.code))
            .collect();
        self.wait_for_user(state, &map)?;
        self.strike(state, stroke.code, &codes.ok_or(unsupported)?)
    }

    /// Aperta os modificadores que ainda não segura, a tecla, e solta tudo na ordem inversa.
    fn strike(&self, state: &mut State, code: u8, modifiers: &[u8]) -> Result<(), PlatformError> {
        let before = state.held.clone();
        for modifier in modifiers.iter().map(|code| Pressed::Key(*code)) {
            if !before.contains(&modifier) {
                self.set(state, modifier, true)?;
            }
        }
        self.tap(state, Pressed::Key(code))?;
        self.release(state, &before)
    }

    fn type_text(&self, state: &mut State, text: &str, stops: u64) -> Result<(), PlatformError> {
        let map = self.keymap()?;
        self.wait_for_user(state, &map)?;
        let front = window::foreground(&self.display);
        let shift = map.find(keysyms::of_modifier(Modifier::Shift));
        let shift = shift.ok_or(PlatformError::UnsupportedAction)?.code;
        let mask = self.mask()?;
        let caps = mask & u16::from(KeyButMask::LOCK) != 0;
        let mut spare = Spare {
            display: &self.display,
            code: map.spare(),
            width: map.width,
            symbol: NONE,
        };
        for (index, c) in text.chars().enumerate() {
            if index % TEXT_CHUNK == 0 {
                self.check_stop(stops)?;
                if window::foreground(&self.display) != front {
                    return Err(backend("outra janela veio para a frente"));
                }
            }
            // Em outro leiaute, ou com Caps Lock, a mesma tecla daria outra letra.
            let usual = mask & GROUP == 0 && !(caps && c.is_alphabetic());
            let known = map.find_char(c).filter(|_| usual);
            let Stroke { code, shift: up } = match known {
                Some(stroke) => stroke,
                None => spare.lend(c)?,
            };
            let modifiers: &[u8] = if up { &[shift] } else { &[] };
            self.strike(state, code, modifiers)?;
        }
        Ok(())
    }
}

/// Uma tecla sem uso, emprestada aos caracteres que o teclado não tem e devolvida no fim.
struct Spare<'a> {
    display: &'a Display,
    code: Option<u8>,
    width: usize,
    symbol: u32,
}

impl Spare<'_> {
    fn lend(&mut self, c: char) -> Result<Stroke, PlatformError> {
        let symbol = keysyms::of_char(c).ok_or(PlatformError::ControlCharacter)?;
        let code = self.code.ok_or(PlatformError::UnsupportedAction)?;
        if self.symbol != symbol {
            // O caractere anterior precisa ter sido lido com o mapa dele.
            sleep(REMAP);
            self.bind(code, symbol)?;
            sleep(REMAP);
        }
        Ok(Stroke { code, shift: false })
    }

    /// O mesmo símbolo em todos os níveis: Shift e Caps Lock não o mudam.
    fn bind(&mut self, code: u8, symbol: u32) -> Result<(), PlatformError> {
        let width = u8::try_from(self.width).unwrap_or(1).max(1);
        let symbols = vec![symbol; width.into()];
        self.symbol = symbol;
        let conn = &self.display.conn;
        conn.change_keyboard_mapping(1, code, width, &symbols)
            .map_err(lost)?
            .check()
            .map_err(lost)
    }
}

impl Drop for Spare<'_> {
    fn drop(&mut self) {
        if let Some(code) = self.code.filter(|_| self.symbol != NONE) {
            sleep(REMAP);
            let _ = self.bind(code, NONE);
        }
    }
}

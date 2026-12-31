//! Teclado e ponteiro de verdade, com `SendInput`.
//!
//! O Windows descarta em silêncio o que é enviado a um programa com mais
//! privilégio, à tela de bloqueio ou ao pedido de administrador. Por isso o destino
//! é conferido antes: descartar sem avisar pareceria sucesso.

mod keys;
mod plan;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use vereda_domain::{Hotkey, Key, Point, Rect};
use vereda_platform::{HeldKey, InputAction, Loan, MouseButton, Permission, PlatformError};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MapVirtualKeyExW,
    SendInput, VIRTUAL_KEY, VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_SWAPBUTTON};

use crate::failure::backend;
use crate::geometry::{drag_path, to_absolute};
use crate::{capture, permissions, process, window};
use keys::PhysicalKey;
use plan::{Event, Held};

/// Marca em `dwExtraInfo` de tudo o que o agente envia, para o app distinguir o
/// próprio agente do usuário.
pub const INPUT_TAG: usize = 0x5652_4441;

/// Caracteres por envio; entre um e outro, a frente e a parada são conferidas.
const TEXT_CHUNK: usize = 64;
const DRAG_STEPS: u32 = 24;
const DRAG_STEP: Duration = Duration::from_millis(8);
/// Muitos apps só percebem o arrasto se o botão ficar parado um instante.
const DRAG_SETTLE: Duration = Duration::from_millis(60);
/// Quanto esperar o usuário soltar uma tecla dele.
const USER_PATIENCE: Duration = Duration::from_millis(800);
const POLL: Duration = Duration::from_millis(15);
const MAX_SCROLL: u32 = 200;
/// Quanto o ponteiro fica no alvo antes de voltar. Jogos e alguns menus perguntam onde
/// ele está um quadro depois do clique.
const GLANCE: Duration = Duration::from_millis(30);
/// Quanto esperar o Windows aplicar um movimento que já aceitou. Com programas que
/// vigiam o mouse, ele pode demorar.
const LANDING: Duration = Duration::from_millis(400);

/// Ctrl, Alt, Shift e Win, dos dois lados.
const MODIFIER_CODES: [u16; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];
/// Botões físicos do ponteiro.
const BUTTON_CODES: [u16; 3] = [0x01, 0x02, 0x04];

#[derive(Default)]
struct State {
    held: Held,
    /// A tecla exata usada ao apertar: o leiaute pode mudar antes de soltar.
    pressed: HashMap<HeldKey, PhysicalKey>,
    /// O ponteiro da pessoa, enquanto um gesto o usa.
    loan: Option<Loan>,
}

#[derive(Default)]
pub(crate) struct Synth {
    state: Mutex<State>,
    /// Muda a cada parada de emergência; ações longas a conferem a cada passo.
    stops: AtomicU64,
}

impl Synth {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn send(&self, action: &InputAction) -> Result<(), PlatformError> {
        // Lido antes da trava: uma parada pedida enquanto se espera também vale.
        let run = Run {
            synth: self,
            stops: self.stops.load(Ordering::SeqCst),
        };
        let mut state = self.lock();
        let before = state.held.clone();
        let points = action.points();
        // Mover sem botão apertado é ir a um lugar para ficar nele.
        let stays = matches!(action, InputAction::MovePointer { .. });
        if !points.is_empty() && !stays && state.loan.is_none() {
            state.loan = pointer().map(Loan::new);
        }
        let result = run.perform(action, &mut state);
        if let (Ok(()), Some(loan), Some(last)) = (&result, &mut state.loan, points.last()) {
            loan.moved(*last);
        }
        if result.is_err() {
            let undo = state.held.releases_since(&before);
            // O erro da ação é o que importa; o que não soltar continua registrado
            // e a parada de emergência tenta de novo.
            let _ = dispatch(&undo, &mut state.held);
        }
        give_back(&mut state);
        result
    }

    pub(crate) fn release_all(&self) -> Result<(), PlatformError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        let mut state = self.lock();
        let releases = state.held.releases();
        dispatch(&releases, &mut state.held)?;
        state.pressed.clear();
        give_back(&mut state);
        Ok(())
    }
}

impl Drop for Synth {
    fn drop(&mut self) {
        // Nada pode ficar apertado quando o app fecha.
        let _ = self.release_all();
    }
}

struct Run<'a> {
    synth: &'a Synth,
    stops: u64,
}

impl Run<'_> {
    fn check_stop(&self) -> Result<(), PlatformError> {
        (self.synth.stops.load(Ordering::SeqCst) == self.stops)
            .then_some(())
            .ok_or_else(|| backend("interrompido pela parada de emergência"))
    }

    fn perform(&self, action: &InputAction, state: &mut State) -> Result<(), PlatformError> {
        match action {
            // Soltar nunca é recusado: só o próprio sistema pode falhar.
            InputAction::KeyUp(key) => return key_up(*key, state),
            InputAction::ButtonUp { at, button } => return button_up(*at, *button, state),
            _ => {}
        }
        let points = action.points();
        let absolute = points
            .iter()
            .map(|point| on_screen(*point))
            .collect::<Result<Vec<_>, _>>()?;
        reachable(&points)?;
        match action {
            InputAction::MovePointer { .. } => dispatch(&[move_to(absolute[0])], &mut state.held),
            InputAction::Click { button, count, .. } => {
                self.wait_for_user(&state.held, true)?;
                let events = plan::click(absolute[0], *button, *count);
                dispatch(&events, &mut state.held)
            }
            InputAction::Scroll { dx, dy, .. } => {
                let amount = dx.unsigned_abs().saturating_add(dy.unsigned_abs());
                if amount > MAX_SCROLL {
                    return Err(PlatformError::UnsupportedAction);
                }
                self.wait_for_user(&state.held, true)?;
                dispatch(&plan::scroll(absolute[0], *dx, *dy), &mut state.held)
            }
            InputAction::Drag { from, to, button } => {
                self.wait_for_user(&state.held, true)?;
                let ends = [(*from, absolute[0]), (*to, absolute[1])];
                self.drag(ends, *button, state)
            }
            InputAction::ButtonDown { button, .. } => {
                self.wait_for_user(&state.held, true)?;
                let down = Event::Button {
                    button: *button,
                    down: true,
                };
                dispatch(&[move_to(absolute[0]), down], &mut state.held)
            }
            InputAction::TypeText(text) => self.type_text(text.as_str(), state),
            InputAction::Press(hotkey) => {
                self.wait_for_user(&state.held, false)?;
                press(*hotkey, state)
            }
            InputAction::KeyDown(key) => {
                self.wait_for_user(&state.held, false)?;
                key_down(*key, state)
            }
            InputAction::KeyUp(_) | InputAction::ButtonUp { .. } => Ok(()),
        }
    }

    /// Uma tecla que o **usuário** segura mudaria a ação: `w` viraria Ctrl+W.
    fn wait_for_user(&self, held: &Held, pointer: bool) -> Result<(), PlatformError> {
        let start = Instant::now();
        while user_is_holding(held, pointer) {
            self.check_stop()?;
            if start.elapsed() > USER_PATIENCE {
                return Err(backend(
                    "o usuário está segurando uma tecla ou botão; nada foi enviado",
                ));
            }
            std::thread::sleep(POLL);
        }
        self.check_stop()
    }

    fn type_text(&self, text: &str, state: &mut State) -> Result<(), PlatformError> {
        if text.contains(|c: char| c.is_control() && c != '\n') {
            return Err(PlatformError::ControlCharacter);
        }
        let front = window::foreground().ok_or(PlatformError::NoForeground)?;
        let chars: Vec<char> = text.chars().collect();
        for (index, chunk) in chars.chunks(TEXT_CHUNK).enumerate() {
            self.wait_for_user(&state.held, false)?;
            if window::foreground() != Some(front) {
                return Err(if index == 0 {
                    PlatformError::NoForeground
                } else {
                    backend("a janela da frente mudou durante a digitação")
                });
            }
            let chunk: String = chunk.iter().collect();
            dispatch(&plan::text(&chunk), &mut state.held)?;
        }
        Ok(())
    }

    fn drag(
        &self,
        [(from, start), (to, end)]: [(Point, (i32, i32)); 2],
        button: MouseButton,
        state: &mut State,
    ) -> Result<(), PlatformError> {
        let down = Event::Button { button, down: true };
        dispatch(&[move_to(start), down], &mut state.held)?;
        std::thread::sleep(DRAG_SETTLE);
        let desktop = capture::desktop_area();
        for point in drag_path(from, to, DRAG_STEPS) {
            self.check_stop()?;
            // Entre monitores de tamanhos diferentes há vãos: o sistema encosta o
            // ponteiro na borda e o caminho continua.
            if let Some(position) = to_absolute(point, desktop) {
                dispatch(&[move_to(position)], &mut state.held)?;
                if let Some(loan) = &mut state.loan {
                    loan.moved(point);
                }
            }
            std::thread::sleep(DRAG_STEP);
        }
        std::thread::sleep(DRAG_SETTLE);
        self.check_stop()?;
        let up = Event::Button {
            button,
            down: false,
        };
        dispatch(&[move_to(end), up], &mut state.held)
    }
}

/// Onde o ponteiro está, se o Windows souber dizer.
fn pointer() -> Option<Point> {
    let mut raw = POINT::default();
    // SAFETY: `raw` é nosso e vive até o fim da chamada.
    unsafe { GetCursorPos(&raw mut raw) }.ok()?;
    Some(Point { x: raw.x, y: raw.y })
}

/// Terminado o gesto, devolve o ponteiro à pessoa. O gesto já aconteceu: não conseguir
/// devolver não o transforma em falha.
fn give_back(state: &mut State) {
    if !state.held.buttons.is_empty() {
        return;
    }
    let Some(loan) = state.loan.take().filter(Loan::is_out) else {
        return;
    };
    // Se ele não chega, vale o lugar de origem: os envios são aplicados em ordem.
    let landed = wait_pointer(|now| loan.has_arrived(now));
    std::thread::sleep(GLANCE);
    let back = pointer().filter(|_| landed).map(|now| loan.back(now));
    let back = back.filter(|to| on_screen(*to).is_ok());
    let back = back.unwrap_or_else(|| loan.home());
    let Ok(position) = on_screen(back) else {
        return;
    };
    if dispatch(&[move_to(position)], &mut state.held).is_ok() {
        // O próximo gesto anota de onde saiu: a volta precisa ter terminado.
        let mut trip = Loan::new(loan.last());
        trip.moved(back);
        wait_pointer(|now| trip.has_arrived(now));
    }
}

fn wait_pointer(there: impl Fn(Point) -> bool) -> bool {
    let start = Instant::now();
    loop {
        if pointer().is_some_and(&there) {
            return true;
        }
        if start.elapsed() > LANDING {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn move_to((x, y): (i32, i32)) -> Event {
    Event::Move { x, y }
}

/// O ponto na escala de `SendInput`, se algum monitor o mostra.
fn on_screen(point: Point) -> Result<(i32, i32), PlatformError> {
    let raw = POINT {
        x: point.x,
        y: point.y,
    };
    // SAFETY: só consulta; nulo quer dizer que nenhum monitor contém o ponto.
    let monitor = unsafe { MonitorFromPoint(raw, MONITOR_DEFAULTTONULL) };
    let desktop: Rect = capture::desktop_area();
    (!monitor.is_invalid())
        .then(|| to_absolute(point, desktop))
        .flatten()
        .ok_or(PlatformError::UnknownTarget)
}

/// Recusa se o Windows fosse descartar o envio sem avisar.
fn reachable(points: &[Point]) -> Result<(), PlatformError> {
    let denied = PlatformError::PermissionDenied(Permission::Input);
    if !permissions::desktop_accepts_input() {
        return Err(denied);
    }
    let processes = if points.is_empty() {
        let front = window::foreground().ok_or(PlatformError::NoForeground)?;
        vec![window::thread_and_process(front).1]
    } else {
        let owner = |point: &Point| {
            let target = window::identity_at(*point)?;
            Ok(target.ok_or(PlatformError::UnknownTarget)?.process_id)
        };
        points
            .iter()
            .map(owner)
            .collect::<Result<_, PlatformError>>()?
    };
    let blocked = processes.into_iter().any(process::outranks_us);
    (!blocked).then_some(()).ok_or(denied)
}

fn is_down(code: u16) -> bool {
    // SAFETY: só lê o estado do teclado e do ponteiro.
    (unsafe { GetAsyncKeyState(i32::from(code)) }) < 0
}

fn user_is_holding(held: &Held, pointer: bool) -> bool {
    let ours = |code: &u16| held.keys.iter().any(|key| key.code == *code);
    if MODIFIER_CODES.iter().any(|c| is_down(*c) && !ours(c)) {
        return true;
    }
    pointer && held.buttons.is_empty() && BUTTON_CODES.iter().any(|c| is_down(*c))
}

/// Pergunta ao leiaute da janela da frente, que é quem vai interpretar a tecla.
fn ask_layout(c: char) -> keys::LayoutAnswer {
    let thread = window::foreground().map_or(0, |front| window::thread_and_process(front).0);
    let unit = u16::try_from(u32::from(c)).ok()?;
    // SAFETY: só consultas; `-1` quer dizer que o leiaute não tem o caractere.
    let answer = unsafe { VkKeyScanExW(unit, GetKeyboardLayout(thread)) };
    let [code, state] = answer.to_le_bytes();
    (answer != -1).then_some((code, state))
}

fn press(hotkey: Hotkey, state: &mut State) -> Result<(), PlatformError> {
    let wanted = hotkey.modifiers();
    let command = wanted.ctrl || wanted.alt || wanted.meta;
    let stroke =
        keys::stroke(hotkey.key(), command, ask_layout).ok_or(PlatformError::UnsupportedAction)?;
    let events = plan::press(&keys::modifiers(wanted), stroke, &state.held);
    dispatch(&events, &mut state.held)
}

fn physical(key: HeldKey) -> Option<PhysicalKey> {
    match key {
        HeldKey::Modifier(modifier) => Some(keys::modifier(modifier)),
        // Segurar é para jogos e navegação: vale a tecla, e não o caractere.
        HeldKey::Key(Key::Char(c)) => {
            keys::stroke(Key::Char(c), true, ask_layout).map(|stroke| stroke.key)
        }
        HeldKey::Key(key) => keys::stroke(key, true, |_| None).map(|stroke| stroke.key),
    }
}

fn key_down(key: HeldKey, state: &mut State) -> Result<(), PlatformError> {
    let physical = physical(key).ok_or(PlatformError::UnsupportedAction)?;
    let down = Event::Key {
        key: physical,
        down: true,
    };
    dispatch(&[down], &mut state.held)?;
    state.pressed.insert(key, physical);
    Ok(())
}

fn key_up(key: HeldKey, state: &mut State) -> Result<(), PlatformError> {
    let known = state.pressed.get(&key).copied();
    let physical = known
        .or_else(|| physical(key))
        .ok_or(PlatformError::UnsupportedAction)?;
    let up = Event::Key {
        key: physical,
        down: false,
    };
    dispatch(&[up], &mut state.held)?;
    state.pressed.remove(&key);
    Ok(())
}

fn button_up(at: Point, button: MouseButton, state: &mut State) -> Result<(), PlatformError> {
    let up = Event::Button {
        button,
        down: false,
    };
    // Se o ponto não existe mais (um monitor foi desligado), solta onde estiver.
    let events: Vec<Event> = on_screen(at)
        .ok()
        .map(move_to)
        .into_iter()
        .chain([up])
        .collect();
    dispatch(&events, &mut state.held)
}

/// Único lugar que envia. Registra exatamente o que o sistema aceitou.
fn dispatch(events: &[Event], held: &mut Held) -> Result<(), PlatformError> {
    if events.is_empty() {
        return Ok(());
    }
    // SAFETY: só lê uma configuração do sistema.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let inputs: Vec<INPUT> = events.iter().map(|event| encode(*event, swapped)).collect();
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or_default();
    // SAFETY: `inputs` é uma lista de `INPUT` completos e `size` é o tamanho de um.
    let accepted = unsafe { SendInput(&inputs, size) } as usize;
    held.apply(&events[..accepted.min(events.len())]);
    (accepted == events.len())
        .then_some(())
        .ok_or_else(|| backend("o Windows não aceitou toda a entrada"))
}

fn encode(event: Event, swapped: bool) -> INPUT {
    match event {
        Event::Key { key, down } => keyboard(KEYBDINPUT {
            wVk: VIRTUAL_KEY(key.code),
            wScan: scan_code(key.code),
            dwFlags: [
                (!down, KEYEVENTF_KEYUP),
                (key.extended, KEYEVENTF_EXTENDEDKEY),
            ]
            .into_iter()
            .filter(|(on, _)| *on)
            .fold(Default::default(), |all, (_, flag)| all | flag),
            time: 0,
            dwExtraInfo: INPUT_TAG,
        }),
        Event::Unit { unit, down } => keyboard(KEYBDINPUT {
            wVk: VIRTUAL_KEY(0),
            wScan: unit,
            dwFlags: if down {
                KEYEVENTF_UNICODE
            } else {
                KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
            },
            time: 0,
            dwExtraInfo: INPUT_TAG,
        }),
        Event::Button { button, down } => {
            // `SendInput` fala do botão físico; com os botões trocados nas
            // configurações, o "esquerdo" do usuário é o direito.
            let physical = match button {
                MouseButton::Left if swapped => MouseButton::Right,
                MouseButton::Right if swapped => MouseButton::Left,
                other => other,
            };
            mouse(MOUSEINPUT {
                dwFlags: match (physical, down) {
                    (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
                    (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
                    (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
                    (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
                    (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
                    (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
                },
                ..Default::default()
            })
        }
        Event::Move { x, y } => mouse(MOUSEINPUT {
            dx: x,
            dy: y,
            dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            ..Default::default()
        }),
        Event::Wheel { horizontal, delta } => mouse(MOUSEINPUT {
            // O campo é sem sinal, mas o sistema o lê com sinal.
            mouseData: delta.cast_unsigned(),
            dwFlags: if horizontal {
                MOUSEEVENTF_HWHEEL
            } else {
                MOUSEEVENTF_WHEEL
            },
            ..Default::default()
        }),
    }
}

/// O código físico vai junto porque jogos leem a tecla física, e não a virtual.
fn scan_code(code: u16) -> u16 {
    // SAFETY: só consulta a tabela do leiaute; zero quer dizer que não há código.
    let scan = unsafe { MapVirtualKeyExW(u32::from(code), MAPVK_VK_TO_VSC, None) };
    u16::try_from(scan).unwrap_or_default()
}

fn keyboard(ki: KEYBDINPUT) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki },
    }
}

fn mouse(mi: MOUSEINPUT) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwExtraInfo: INPUT_TAG,
                ..mi
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(event: Event, swapped: bool) -> u32 {
        let input = encode(event, swapped);
        assert_eq!(input.r#type, INPUT_MOUSE);
        // SAFETY: o tipo acima diz que o campo preenchido é o do ponteiro.
        unsafe { input.Anonymous.mi }.dwFlags.0
    }

    #[test]
    fn botoes_trocados_nas_configuracoes_sao_compensados() {
        let left = Event::Button {
            button: MouseButton::Left,
            down: true,
        };
        assert_eq!(flags(left, false), MOUSEEVENTF_LEFTDOWN.0);
        assert_eq!(flags(left, true), MOUSEEVENTF_RIGHTDOWN.0);
        let middle = Event::Button {
            button: MouseButton::Middle,
            down: false,
        };
        assert_eq!(flags(middle, true), MOUSEEVENTF_MIDDLEUP.0);
    }

    #[test]
    fn tecla_leva_codigo_fisico_marca_e_direcao() {
        let key = keys::stroke(Key::Left, false, |_| None).unwrap().key;
        let input = encode(Event::Key { key, down: false }, false);
        // SAFETY: `encode` preencheu o campo do teclado.
        let sent = unsafe { input.Anonymous.ki };
        assert_eq!(sent.dwFlags, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY);
        assert_eq!(sent.dwExtraInfo, INPUT_TAG);
        assert_ne!(sent.wScan, 0);
    }

    #[test]
    fn soltar_sem_nada_preso_nao_envia_nada() {
        // Lista vazia: `dispatch` volta antes de chamar o sistema.
        assert_eq!(Synth::default().release_all(), Ok(()));
    }

    #[test]
    fn ponto_fora_dos_monitores_e_recusado_antes_do_envio() {
        let far = Point {
            x: 1_000_000,
            y: 1_000_000,
        };
        let error = on_screen(far).unwrap_err();
        assert!(error.is_before_dispatch());
    }
}

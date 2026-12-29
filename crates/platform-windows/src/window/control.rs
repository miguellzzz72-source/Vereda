//! Trazer para a frente, minimizar, maximizar, restaurar e fechar.

use std::time::{Duration, Instant};

use vereda_domain::WindowIdentity;
use vereda_platform::{Permission, PlatformError, WindowOp};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, IsHungAppWindow, IsZoomed, PM_NOREMOVE, PeekMessageW, PostMessageW,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WM_CLOSE,
};

use super::{foreground, handle_of, identity, is_minimized, thread_and_process};
use crate::bounded::{self, Ticket};
use crate::failure::{backend, during};
use crate::process;

/// Quanto esperar a janela mudar de estado.
const SETTLE: Duration = Duration::from_millis(1_000);
const LIMIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(15);

/// O mesmo handle pode ter passado a outra janela: a identidade é conferida.
fn verified(target: &WindowIdentity) -> Result<HWND, PlatformError> {
    let window = handle_of(target.id).ok_or(PlatformError::WindowNotFound)?;
    let same = identity(window).is_some_and(|now| now.is_same_window(target));
    if !same {
        return Err(PlatformError::WindowNotFound);
    }
    let owner = thread_and_process(window).1;
    if process::outranks_us(owner) {
        return Err(PlatformError::PermissionDenied(Permission::Input));
    }
    Ok(window)
}

fn wait_until(done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if done() {
            return true;
        }
        if start.elapsed() > SETTLE {
            return false;
        }
        std::thread::sleep(POLL);
    }
}

pub(crate) fn focus(target: &WindowIdentity) -> Result<(), PlatformError> {
    let target = target.clone();
    bounded::run(LIMIT, move |ticket| {
        let window = verified(&target)?;
        if foreground() == Some(window) && !is_minimized(window) {
            return Ok(());
        }
        ticket.begin()?;
        if is_minimized(window) {
            // SAFETY: só agenda o pedido na fila da janela, sem esperar por ela.
            let _ = unsafe { ShowWindowAsync(window, SW_RESTORE) };
            wait_until(|| !is_minimized(window));
        }
        // SAFETY: pedido simples ao sistema, que pode recusá-lo.
        let _ = unsafe { SetForegroundWindow(window) };
        if wait_until(|| foreground() == Some(window)) {
            return Ok(());
        }
        borrow_foreground(window, ticket)?;
        wait_until(|| foreground() == Some(window))
            .then_some(())
            .ok_or_else(|| backend("o Windows não deixou trazer a janela para a frente"))
    })
}

/// O Windows só deixa trocar a frente a quem está nela. Ligar por um instante a
/// nossa entrada à da janela da frente satisfaz a regra sem simular teclas.
fn borrow_foreground(window: HWND, ticket: &Ticket) -> Result<(), PlatformError> {
    let Some(front) = foreground() else {
        return Err(backend("nenhuma janela na frente para ceder o lugar"));
    };
    // SAFETY: só consultas.
    let hung = unsafe { IsHungAppWindow(front).as_bool() || IsHungAppWindow(window).as_bool() };
    if hung {
        return Err(backend("uma janela não está respondendo"));
    }
    ticket.begin()?;
    let theirs = thread_and_process(front).0;
    let mut message = Default::default();
    // SAFETY: roda numa thread curta, só nossa. `PeekMessageW` cria a fila que
    // `AttachThreadInput` exige. A ligação é sempre desfeita, e o fim da thread
    // também a desfaria.
    unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let ours = GetCurrentThreadId();
        if AttachThreadInput(ours, theirs, true).as_bool() {
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
            let _ = AttachThreadInput(ours, theirs, false);
        }
    }
    Ok(())
}

pub(crate) fn control(target: &WindowIdentity, op: WindowOp) -> Result<(), PlatformError> {
    let window = verified(target)?;
    // SAFETY: só lê o estado da janela.
    let maximized = || unsafe { IsZoomed(window) }.as_bool();
    let (command, reached): (_, &dyn Fn() -> bool) = match op {
        WindowOp::Close => {
            // SAFETY: só põe a mensagem na fila; a janela decide se fecha ou pergunta.
            return unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) }
                .map_err(during("falha ao pedir para fechar a janela"));
        }
        WindowOp::Minimize => (SW_MINIMIZE, &|| is_minimized(window)),
        WindowOp::Maximize => (SW_MAXIMIZE, &|| maximized() && !is_minimized(window)),
        // Restaurar uma janela minimizada que era maximizada a deixa maximizada.
        WindowOp::Restore if is_minimized(window) => (SW_RESTORE, &|| !is_minimized(window)),
        WindowOp::Restore => (SW_RESTORE, &|| !maximized() && !is_minimized(window)),
    };
    // SAFETY: só agenda o pedido na fila da janela, sem esperar por ela.
    let _ = unsafe { ShowWindowAsync(window, command) };
    wait_until(reached)
        .then_some(())
        .ok_or_else(|| backend("a janela não mudou de estado"))
}

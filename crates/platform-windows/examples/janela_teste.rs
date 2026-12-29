//! Janela descartável para o primeiro teste real: um campo e um botão.
//!
//! `janela_teste <segundos> <arquivo>`: fica aberta no máximo esse tempo e grava
//! no arquivo o que foi digitado e quantas vezes o botão foi clicado. Não tira o
//! foco de ninguém ao abrir e nunca fica por cima das outras.

// Sem console: só a janela do teste.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    window::main();
}

#[cfg(windows)]
mod window {
    use std::sync::atomic::{AtomicU32, Ordering};

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{PCWSTR, w};

    const EDIT: usize = 101;
    const BUTTON: usize = 102;
    static CLICKS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn on_message(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let clicked = message == WM_COMMAND && wparam.0 & 0xFFFF == BUTTON;
        if clicked && wparam.0 >> 16 == BN_CLICKED as usize {
            CLICKS.fetch_add(1, Ordering::SeqCst);
        }
        if message == WM_TIMER || message == WM_CLOSE {
            // SAFETY: encerra o laço de mensagens desta thread.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        // SAFETY: repassa a mensagem recebida, sem alterá-la.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    /// Cria um controle filho da janela.
    ///
    /// # Safety
    /// `parent` precisa ser uma janela desta thread.
    unsafe fn child(
        parent: HWND,
        class: PCWSTR,
        text: PCWSTR,
        id: usize,
        (x, y, width): (i32, i32, i32),
        style: WINDOW_STYLE,
    ) -> windows::core::Result<HWND> {
        let style = WS_CHILD | WS_VISIBLE | style;
        let menu = (id != 0).then_some(HMENU(id as *mut _));
        // SAFETY: os textos são constantes e `parent` é válido (contrato acima).
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                text,
                style,
                x,
                y,
                width,
                28,
                Some(parent),
                menu,
                None,
                None,
            )
        }
    }

    fn open(seconds: u32) -> windows::core::Result<HWND> {
        let class = w!("VeredaPrimeiroTeste");
        let definition = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            lpszClassName: class,
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut _),
            ..Default::default()
        };
        // SAFETY: a classe e as janelas pertencem a esta thread, que roda o laço.
        unsafe {
            RegisterClassW(&definition);
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!("Vereda: primeiro teste real"),
                WS_OVERLAPPEDWINDOW,
                120,
                120,
                420,
                220,
                None,
                None,
                None,
                None,
            )?;
            child(
                window,
                w!("STATIC"),
                w!("Nome:"),
                0,
                (20, 30, 60),
                WINDOW_STYLE(0),
            )?;
            child(
                window,
                w!("EDIT"),
                w!(""),
                EDIT,
                (90, 26, 280),
                WS_BORDER | WS_TABSTOP,
            )?;
            child(
                window,
                w!("BUTTON"),
                w!("Saudar"),
                BUTTON,
                (90, 80, 120),
                WS_TABSTOP,
            )?;
            SetTimer(Some(window), 1, seconds.saturating_mul(1_000), None);
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            Ok(window)
        }
    }

    fn typed(window: HWND) -> String {
        let mut text = [0_u16; 256];
        // SAFETY: `text` vive durante a chamada e o tamanho vai junto.
        let length = unsafe { GetDlgItemTextW(window, EDIT as i32, &mut text) };
        String::from_utf16_lossy(&text[..length as usize])
    }

    pub fn main() {
        let mut args = std::env::args().skip(1);
        let seconds = args.next().and_then(|s| s.parse().ok()).unwrap_or(60);
        let report = args.next();
        let window = match open(seconds.min(180)) {
            Ok(window) => window,
            Err(error) => {
                eprintln!("não consegui abrir a janela: {error}");
                std::process::exit(1);
            }
        };
        let mut message = MSG::default();
        // SAFETY: laço de mensagens da thread que criou a janela.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
            // SAFETY: `message` foi preenchida por `GetMessageW`.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let result = format!(
            "campo={}\ncliques={}\n",
            typed(window),
            CLICKS.load(Ordering::SeqCst)
        );
        let written = report.map(|path| std::fs::write(path, &result));
        if !matches!(written, Some(Ok(()))) {
            print!("{result}");
        }
    }
}

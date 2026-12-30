//! Camadas transparentes por cima da tela, sem nada de janela comum.
//!
//! Três coisas deixariam marcas em volta do desenho:
//!
//! - **A moldura.** A biblioteca de janelas devolve os estilos de título sempre que
//!   mostra a janela. Vendo título e recorte juntos, o Windows desenha a moldura antiga
//!   e troca o recorte pelo dele. [`make_layer`] filtra os estilos antes de gravados, e a
//!   janela não os tem nem por um instante.
//! - **O vidro.** Modificadores de aparência (como o MicaForEveryone) o ligam em qualquer
//!   janela, sobre a área inteira, ignorando o recorte. [`clear_glass`] o desliga.
//! - **O resto da área.** [`shape_layer`] recorta a janela no formato do desenho. Fora
//!   dele ela não existe, e o clique vai para o programa de baixo.

use vereda_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WINDOW_LONG_PTR_INDEX,
    WM_NCDESTROY, WM_STYLECHANGING, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME,
};
use windows::core::{s, w};

use crate::failure::{backend, during};

/// Distingue este filtro dos que outras bibliotecas põem na mesma janela.
const FILTER: usize = 0x5645_5245;

/// Estilo de uma camada: sem título, bordas nem botões.
fn bare(style: u32) -> u32 {
    let frame = WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    (style & !frame.0) | WS_POPUP.0
}

/// Estilo estendido de uma camada: fora da barra de tarefas e do Alt+Tab, com o clique
/// passando por ela ou não.
fn overlaid(extended: u32, click_through: bool) -> u32 {
    // O clique só passa se os dois estiverem ligados.
    let through = WS_EX_TRANSPARENT | WS_EX_LAYERED;
    let kept = extended & !(WS_EX_WINDOWEDGE | WS_EX_APPWINDOW | through).0;
    kept | WS_EX_TOOLWINDOW.0 | if click_through { through.0 } else { 0 }
}

/// Faz de uma janela do próprio app uma camada, de vez.
///
/// Chame na thread que criou a janela, antes de mostrá-la.
pub fn make_layer(window: isize, click_through: bool) -> Result<(), PlatformError> {
    let window = HWND(window as *mut _);
    // SAFETY: as chamadas aceitam qualquer handle e falham se ele não valer. O filtro é
    // uma função deste módulo, que existe enquanto o processo existir.
    unsafe {
        if !SetWindowSubclass(window, Some(filter), FILTER, usize::from(click_through)).as_bool() {
            return Err(backend("não foi possível preparar a camada"));
        }
        for which in [GWL_EXSTYLE, GWL_STYLE] {
            // Regravar o valor atual basta: ele passa pelo filtro.
            SetWindowLongPtrW(window, which, GetWindowLongPtrW(window, which));
        }
        let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(window, None, 0, 0, 0, 0, same | SWP_FRAMECHANGED)
            .map_err(during("não foi possível tirar a moldura da camada"))
    }
}

/// Fica à frente do procedimento da janela e só altera a troca de estilos.
unsafe extern "system" fn filter(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    click_through: usize,
) -> LRESULT {
    // SAFETY: os argumentos são os que o sistema passou. Em `WM_STYLECHANGING`, `lparam`
    // aponta para um `STYLESTRUCT` que quem recebe pode alterar.
    unsafe {
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(window, Some(filter), id);
        }
        let answer = DefSubclassProc(window, message, wparam, lparam);
        if message == WM_STYLECHANGING
            && let Some(change) = (lparam.0 as *mut STYLESTRUCT).as_mut()
        {
            match WINDOW_LONG_PTR_INDEX(wparam.0 as i32) {
                GWL_STYLE => change.styleNew = bare(change.styleNew),
                GWL_EXSTYLE => change.styleNew = overlaid(change.styleNew, click_through != 0),
                _ => {}
            }
        }
        answer
    }
}

/// `ACCENT_POLICY`, da API não documentada de efeitos do compositor.
#[repr(C)]
struct Accent {
    /// Zero desliga o efeito.
    state: u32,
    flags: u32,
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionAttribute {
    attribute: u32,
    data: *mut Accent,
    size: usize,
}

type SetComposition = unsafe extern "system" fn(HWND, *mut CompositionAttribute) -> i32;

/// Desliga o vidro que outro programa tenha posto na camada.
///
/// Chame de tempos em tempos: ele pode voltar a qualquer hora.
pub fn clear_glass(window: isize) {
    const ACCENT_POLICY: u32 = 19;
    let mut accent = Accent {
        state: 0,
        flags: 0,
        color: 0,
        animation: 0,
    };
    // SAFETY: a função existe na user32 desde o Windows 10 com esta assinatura, e os
    // dados vivem durante a chamada. Se um dia sumir, nada é chamado.
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
            return;
        };
        let Some(found) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            return;
        };
        let set: SetComposition = std::mem::transmute(found);
        set(
            HWND(window as *mut _),
            &mut CompositionAttribute {
                attribute: ACCENT_POLICY,
                data: &mut accent,
                size: size_of::<Accent>(),
            },
        );
    }
}

/// Um retângulo do recorte, em pixels físicos dentro da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: i32,
}

/// Recorta a janela do próprio app na união das partes. Sem partes, ela some.
pub fn shape_layer(window: isize, parts: &[Part]) {
    let window = HWND(window as *mut _);
    // SAFETY: cada região criada aqui é apagada depois de unida; a final passa a ser do
    // sistema se `SetWindowRgn` aceitar, e é apagada aqui se não.
    unsafe {
        let whole = CreateRectRgn(0, 0, 0, 0);
        for part in parts {
            let (right, bottom) = (part.x + part.width, part.y + part.height);
            let piece = if part.radius > 0 {
                let round = part.radius * 2;
                CreateRoundRectRgn(part.x, part.y, right + 1, bottom + 1, round, round)
            } else {
                CreateRectRgn(part.x, part.y, right, bottom)
            };
            CombineRgn(Some(whole), Some(whole), Some(piece), RGN_OR);
            let _ = DeleteObject(piece.into());
        }
        if SetWindowRgn(window, Some(whole), true) == 0 {
            let _ = DeleteObject(whole.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{GetWindowRgn, PtInRegion};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
    };

    /// Uma janela comum que nunca é mostrada.
    struct Hidden(HWND);

    impl Hidden {
        fn new() -> Self {
            // SAFETY: a classe é do sistema, e os textos são constantes.
            let created = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("teste"),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    300,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
            };
            Self(created.expect("a janela de teste não foi criada"))
        }

        fn id(&self) -> isize {
            self.0.0 as isize
        }

        fn read(&self, which: WINDOW_LONG_PTR_INDEX) -> u32 {
            // SAFETY: a janela vive tanto quanto `self`.
            unsafe { GetWindowLongPtrW(self.0, which) as u32 }
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            // SAFETY: a janela foi criada por esta mesma thread.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn a_moldura_nao_volta_quando_a_biblioteca_regrava_os_estilos() {
        for click_through in [false, true] {
            let window = Hidden::new();
            assert_ne!(window.read(GWL_STYLE) & WS_CAPTION.0, 0);
            make_layer(window.id(), click_through).unwrap();

            // É o que ela faz a cada vez que mostra a janela.
            let titled = (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX).0 as isize;
            // SAFETY: a janela é deste teste e está viva.
            unsafe {
                SetWindowLongPtrW(window.0, GWL_STYLE, titled);
                SetWindowLongPtrW(window.0, GWL_EXSTYLE, WS_EX_APPWINDOW.0 as isize);
            }

            let (style, extended) = (window.read(GWL_STYLE), window.read(GWL_EXSTYLE));
            assert_eq!(style & titled as u32, 0, "a moldura voltou");
            let layer = WS_EX_TOOLWINDOW | WS_EX_APPWINDOW | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            let wanted = overlaid(0, click_through);
            assert_eq!(extended & layer.0, wanted, "clique passa: {click_through}");
        }
    }

    #[test]
    fn o_recorte_e_a_uniao_das_partes() {
        let window = Hidden::new();
        let part = |x, radius| Part {
            x,
            y: 10,
            width: 40,
            height: 40,
            radius,
        };
        shape_layer(window.id(), &[part(10, 0), part(100, 20)]);
        let inside = |x, y| {
            // SAFETY: a janela está viva, e a região criada aqui é apagada aqui.
            unsafe {
                let region = CreateRectRgn(0, 0, 0, 0);
                GetWindowRgn(window.0, region);
                let found = PtInRegion(region, x, y).as_bool();
                let _ = DeleteObject(region.into());
                found
            }
        };
        assert!(inside(10, 10), "canto do retângulo");
        assert!(inside(120, 30), "meio da parte arredondada");
        assert!(!inside(100, 10), "canto da parte arredondada");
        assert!(!inside(70, 30), "entre as partes");

        shape_layer(window.id(), &[]);
        assert!(!inside(10, 10), "sem partes, nada sobra");
    }
}

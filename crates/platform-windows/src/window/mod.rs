//! Janelas de topo: quais existem, de quem são e quem está na frente.
//!
//! Nada aqui manda mensagem a outra janela, então uma janela travada não trava a
//! leitura.

mod control;
mod hit;
mod popup;

use std::collections::HashSet;
use std::ffi::c_void;

use vereda_domain::{WindowId, WindowIdentity, WindowInfo};
use vereda_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, InternalGetWindowText, IsIconic,
    IsWindow, IsWindowVisible, WS_EX_LAYERED,
};
use windows::core::{BOOL, BSTR, GUID, PCWSTR, w};

use crate::failure::during;
use crate::geometry;
use crate::process;

pub(crate) use control::{control, focus};
pub(crate) use hit::at as identity_at;
pub(crate) use popup::{list_of, main_window, popups_of, root_of};

const APP_FRAME: &str = "ApplicationFrameWindow";
const APP_CORE: PCWSTR = w!("Windows.UI.Core.CoreWindow");
/// `PKEY_AppUserModel_ID`.
const APP_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

pub(crate) fn id_of(window: HWND) -> WindowId {
    WindowId(window.0 as usize as u64)
}

/// `None` se o número não cabe num handle ou se a janela não existe mais.
pub(crate) fn handle_of(id: WindowId) -> Option<HWND> {
    let window = HWND(usize::try_from(id.0).ok()? as *mut c_void);
    exists(window).then_some(window)
}

fn exists(window: HWND) -> bool {
    // SAFETY: aceita qualquer valor, inclusive de janela que já fechou.
    !window.is_invalid() && unsafe { IsWindow(Some(window)) }.as_bool()
}

/// Todas as janelas de topo, da mais alta para a mais baixa na pilha.
///
/// Falha em vez de devolver uma lista pela metade: a proteção confia nela para
/// saber se um app excluído está à vista.
pub(crate) fn top_level() -> Result<Vec<HWND>, PlatformError> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` é o endereço do `Vec` abaixo, vivo durante toda a chamada e
        // usado só por esta função, na mesma thread.
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        list.push(window);
        true.into()
    }
    let mut found: Vec<HWND> = Vec::with_capacity(256);
    let list = LPARAM(std::ptr::from_mut(&mut found) as isize);
    // SAFETY: a função chama `collect` só antes de retornar, com o ponteiro acima.
    unsafe { EnumWindows(Some(collect), list) }.map_err(during("falha ao listar as janelas"))?;
    // `EnumWindows` omite as janelas do shell moderno, que ficam acima das outras.
    let mut above = shell_windows(&found);
    above.append(&mut found);
    Ok(above)
}

fn shell_windows(known: &[HWND]) -> Vec<HWND> {
    let known: HashSet<usize> = known.iter().map(|w| w.0 as usize).collect();
    let mut seen = HashSet::new();
    let mut extra = Vec::new();
    let mut previous = None;
    // Se a janela anterior fechar ou mudar de lugar, a busca acaba ou se repete.
    // SAFETY: percorre janelas de topo a partir da anterior; aceita handle inválido.
    while let Ok(next) = unsafe { FindWindowExW(None, previous, None, None) } {
        if !seen.insert(next.0 as usize) {
            break;
        }
        if !known.contains(&(next.0 as usize)) {
            extra.push(next);
        }
        previous = Some(next);
    }
    extra
}

pub(crate) fn class_name(window: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: o sistema escreve no máximo o tamanho de `buffer`.
    let length = unsafe { GetClassNameW(window, &mut buffer) };
    text(&buffer, length)
}

/// Lê o título guardado pelo sistema. `GetWindowText` mandaria mensagem às janelas
/// do próprio processo e poderia travar.
fn title(window: HWND) -> String {
    let mut buffer = [0u16; 1024];
    // SAFETY: o sistema escreve no máximo o tamanho de `buffer`.
    let length = unsafe { InternalGetWindowText(window, &mut buffer) };
    text(&buffer, length)
}

fn text(buffer: &[u16], length: i32) -> String {
    let length = usize::try_from(length).unwrap_or_default();
    String::from_utf16_lossy(&buffer[..length.min(buffer.len())])
}

pub(crate) struct Style {
    pub(crate) base: u32,
    pub(crate) extended: u32,
}

pub(crate) fn style(window: HWND) -> Style {
    // Os estilos são de 32 bits; o resto do valor é só preenchimento.
    let read = |index| {
        // SAFETY: só lê um valor da janela; devolve zero se ela não existe.
        (unsafe { GetWindowLongPtrW(window, index) }) as u32
    };
    Style {
        base: read(GWL_STYLE),
        extended: read(GWL_EXSTYLE),
    }
}

pub(crate) fn is_layered(window: HWND) -> bool {
    style(window).extended & WS_EX_LAYERED.0 != 0
}

pub(crate) fn thread_and_process(window: HWND) -> (u32, u32) {
    let mut process_id = 0;
    // SAFETY: `process_id` vive durante a chamada.
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut process_id)) };
    (thread, process_id)
}

fn attribute<T: Default>(
    window: HWND,
    which: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE,
) -> Option<T> {
    let mut value = T::default();
    let size = u32::try_from(size_of::<T>()).ok()?;
    // SAFETY: ponteiro e tamanho descrevem `value`. Os dois usos deste módulo passam o
    // tipo que cada atributo documenta: `u32` e `RECT`.
    unsafe { DwmGetWindowAttribute(window, which, std::ptr::from_mut(&mut value).cast(), size) }
        .ok()?;
    Some(value)
}

/// Retângulo cru, com a borda invisível de redimensionar.
pub(crate) fn outer_rect(window: HWND) -> RECT {
    let mut rect = RECT::default();
    // SAFETY: `rect` vive durante a chamada; em falha ele fica zerado.
    let _ = unsafe { GetWindowRect(window, &mut rect) };
    rect
}

/// O retângulo que o usuário vê.
pub(crate) fn bounds(window: HWND) -> vereda_domain::Rect {
    let frame = attribute::<RECT>(window, DWMWA_EXTENDED_FRAME_BOUNDS).map(geometry::rect);
    frame
        .filter(|frame| !geometry::is_empty(*frame))
        .unwrap_or_else(|| geometry::rect(outer_rect(window)))
}

pub(crate) fn is_minimized(window: HWND) -> bool {
    // SAFETY: só lê o estado da janela.
    unsafe { IsIconic(window) }.as_bool()
}

/// Visível de verdade: apps suspensos e de outra área virtual ficam "ocultos" pelo
/// sistema mesmo marcados como visíveis.
pub(crate) fn is_shown(window: HWND) -> bool {
    // SAFETY: só lê o estado da janela.
    let visible = unsafe { IsWindowVisible(window) }.as_bool();
    visible
        && attribute::<u32>(window, DWMWA_CLOAKED).unwrap_or_default() == 0
        && (is_minimized(window) || !geometry::is_empty(bounds(window)))
}

/// De que processo é a janela.
///
/// Apps da loja aparecem dentro de uma moldura de outro processo. O nome que
/// importa é o do app: é ele que a lista de exclusão conhece. Se o app não for
/// encontrado, o nome fica vazio e a proteção recusa.
pub(crate) fn identity(window: HWND) -> Option<WindowIdentity> {
    let (_, mut process_id) = thread_and_process(window);
    if process_id == 0 {
        return None;
    }
    let mut process_name = process::name(process_id);
    if class_name(window) == APP_FRAME {
        match hosted_app(window, process_id) {
            Some(app) => {
                process_id = app;
                process_name = process::name(app);
            }
            None => process_name.clear(),
        }
    }
    Some(WindowIdentity {
        id: id_of(window),
        process_id,
        process_name,
    })
}

fn hosted_app(frame: HWND, host: u32) -> Option<u32> {
    let foreign = |window: HWND| Some(thread_and_process(window).1).filter(|id| *id != host);
    // SAFETY: só procura uma janela filha pela classe.
    let child = unsafe { FindWindowExW(Some(frame), None, APP_CORE, None) };
    if let Some(app) = child.ok().and_then(foreign) {
        return Some(app);
    }
    // Minimizado, o app sai de dentro da moldura; o identificador ainda os liga.
    let wanted = frame_model_id(frame)?;
    let mut previous = None;
    // O limite só evita um laço sem fim se janelas nascem e morrem durante a busca.
    for _ in 0..512 {
        // SAFETY: percorre janelas de topo da classe pedida, a partir da anterior.
        let next = unsafe { FindWindowExW(None, previous, APP_CORE, None) }.ok()?;
        if let Some(app) = foreign(next)
            && process::app_model_id(app).is_some_and(|id| id == wanted)
        {
            return Some(app);
        }
        previous = Some(next);
    }
    None
}

fn frame_model_id(frame: HWND) -> Option<String> {
    // SAFETY: lê uma propriedade da janela. O valor devolvido é dono da própria
    // memória e o objeto é usado só nesta thread.
    let value = unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(frame).ok()?;
        store.GetValue(&APP_MODEL_ID).ok()?
    };
    let id = String::from_utf16_lossy(&BSTR::try_from(&value).ok()?);
    (!id.is_empty()).then_some(id)
}

pub(crate) fn describe(window: HWND) -> Option<WindowInfo> {
    Some(WindowInfo {
        identity: identity(window)?,
        title: title(window),
        bounds: bounds(window),
        minimized: is_minimized(window),
    })
}

/// Toda janela visível, até sem título: a proteção precisa enxergar as janelinhas de
/// um cofre de senhas antes de uma captura.
pub(crate) fn list() -> Result<Vec<WindowInfo>, PlatformError> {
    let shown = top_level()?.into_iter().filter(|window| is_shown(*window));
    Ok(shown.filter_map(describe).collect())
}

pub(crate) fn foreground() -> Option<HWND> {
    // SAFETY: só lê; devolve nulo durante a troca de janelas.
    let front = unsafe { GetForegroundWindow() };
    (!front.is_invalid()).then_some(front)
}

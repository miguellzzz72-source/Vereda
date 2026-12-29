//! Menus, listas suspensas e dicas: janelas de topo que agem em nome de outra.

use vereda_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Controls::{COMBOBOXINFO, GetComboBoxInfo};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GA_ROOT, GUITHREADINFO, GW_OWNER, GetAncestor, GetGUIThreadInfo, GetWindow,
    WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::BOOL;

use super::hit::lets_clicks_through;
use super::{Style, class_name, foreground, is_shown, style, thread_and_process, top_level};

const MENU: &str = "#32768";
const COMBO_LIST: &str = "ComboLBox";
/// Classes que o Windows usa só para janelas suspensas.
const POPUP_CLASSES: &[&str] = &[
    MENU,
    COMBO_LIST,
    "Auto-Suggest Dropdown",
    "DropDown",
    "MozillaDropShadowWindowClass",
    "Xaml_WindowedPopupClass",
    "tooltips_class32",
];
/// Um submenu de submenu ainda chega ao dono.
const MAX_STEPS: usize = 8;

/// Decide só pela aparência; quem chama confere se há dono.
fn looks_like_popup(class: &str, style: &Style) -> bool {
    let has = |bits: u32, wanted: u32| bits & wanted == wanted;
    if POPUP_CLASSES.contains(&class) {
        return true;
    }
    let bare = has(style.base, WS_POPUP.0) && !has(style.base, WS_CAPTION.0);
    // Caixas de diálogo têm barra de título e tomam a frente: não entram aqui.
    bare && style.extended & (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) != 0
}

pub(crate) fn root_of(window: HWND) -> Option<HWND> {
    // SAFETY: só lê a hierarquia; devolve nulo se a janela não existe.
    let root = unsafe { GetAncestor(window, GA_ROOT) };
    (!root.is_invalid()).then_some(root)
}

fn owner(window: HWND, class: &str) -> Option<HWND> {
    // SAFETY: só lê a hierarquia; o erro quer dizer que não há dono.
    let direct = unsafe { GetWindow(window, GW_OWNER) }.ok();
    if let Some(owner) = direct.filter(|w| !w.is_invalid()).and_then(root_of) {
        return Some(owner);
    }
    // Menus e listas clássicos não guardam o dono.
    match class {
        MENU => menu_owner(window),
        COMBO_LIST => combo_owner(window),
        _ => None,
    }
}

/// A thread do menu sabe que janela o abriu.
fn menu_owner(menu: HWND) -> Option<HWND> {
    let mut info = GUITHREADINFO {
        cbSize: u32::try_from(size_of::<GUITHREADINFO>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `info` vive durante a chamada e tem `cbSize` preenchido.
    unsafe { GetGUIThreadInfo(thread_and_process(menu).0, &mut info) }.ok()?;
    [info.hwndMenuOwner, info.hwndActive]
        .into_iter()
        .filter(|w| !w.is_invalid())
        .filter_map(root_of)
        .find(|w| *w != menu)
}

/// Só a caixa sabe qual é a lista dela: procura a caixa na mesma thread.
fn combo_owner(list: HWND) -> Option<HWND> {
    let thread = thread_and_process(list).0;
    let mut windows = top_level().ok()?;
    windows.retain(|w| *w != list && thread_and_process(*w).0 == thread);
    windows.into_iter().find(|window| {
        let mut children = children_of(*window);
        children.any(|child| list_of(child) == Some(list))
    })
}

fn children_of(window: HWND) -> impl Iterator<Item = HWND> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` é o endereço do `Vec` abaixo, vivo durante toda a chamada e
        // usado só por esta função, na mesma thread.
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        list.push(window);
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    let list = LPARAM(std::ptr::from_mut(&mut found) as isize);
    // SAFETY: a função chama `collect` só antes de retornar, com o ponteiro acima.
    let _ = unsafe { EnumChildWindows(Some(window), Some(collect), list) };
    found.into_iter()
}

/// A lista de uma caixa de combinação clássica.
pub(crate) fn list_of(combo: HWND) -> Option<HWND> {
    // Bibliotecas derivam a classe, como `WindowsForms10.COMBOBOX.app`.
    if !class_name(combo).to_lowercase().contains("combobox") {
        return None;
    }
    let mut info = COMBOBOXINFO {
        cbSize: u32::try_from(size_of::<COMBOBOXINFO>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `info` vive durante a chamada e tem `cbSize` preenchido.
    unsafe { GetComboBoxInfo(combo, &mut info) }.ok()?;
    Some(info.hwndList)
}

/// A janela em nome de quem `window` age: ela mesma, se não for um menu ou lista.
///
/// `None` quando é um menu cujo dono não dá para descobrir.
pub(crate) fn main_window(window: HWND) -> Option<HWND> {
    let mut current = window;
    for _ in 0..MAX_STEPS {
        let class = class_name(current);
        if foreground() == Some(current) || !looks_like_popup(&class, &style(current)) {
            return Some(current);
        }
        let same_process = |w: &HWND| thread_and_process(*w).1 == thread_and_process(current).1;
        let next = owner(current, &class).filter(same_process);
        match next.filter(|w| *w != current && is_shown(*w)) {
            Some(next) => current = next,
            None if [MENU, COMBO_LIST].contains(&class.as_str()) => return None,
            None => return Some(current),
        }
    }
    None
}

/// Menus e listas abertos em nome de `window`, do mais alto para o mais baixo.
///
/// Enfeites que deixam o clique passar, como sombras e molduras, não contam.
pub(crate) fn popups_of(window: HWND) -> Result<Vec<HWND>, PlatformError> {
    let process = thread_and_process(window).1;
    Ok(top_level()?
        .into_iter()
        .filter(|other| *other != window && thread_and_process(*other).1 == process)
        .filter(|other| is_shown(*other) && !lets_clicks_through(&style(*other)))
        .filter(|other| main_window(*other) == Some(window))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST;

    fn style(base: u32, extended: u32) -> Style {
        Style { base, extended }
    }

    #[test]
    fn menus_e_listas_sao_reconhecidos_pela_classe() {
        for class in ["#32768", "ComboLBox", "tooltips_class32"] {
            assert!(looks_like_popup(class, &style(0, 0)), "{class}");
        }
    }

    #[test]
    fn janela_sem_barra_que_nao_toma_a_frente_e_suspensa() {
        assert!(looks_like_popup(
            "X",
            &style(WS_POPUP.0, WS_EX_NOACTIVATE.0)
        ));
        assert!(looks_like_popup(
            "X",
            &style(WS_POPUP.0, WS_EX_TOOLWINDOW.0)
        ));
    }

    #[test]
    fn dialogo_e_janela_comum_nao_sao_suspensos() {
        let dialog = WS_POPUP.0 | WS_CAPTION.0;
        assert!(!looks_like_popup(
            "#32770",
            &style(dialog, WS_EX_TOOLWINDOW.0)
        ));
        assert!(!looks_like_popup("X", &style(WS_CAPTION.0, 0)));
        // Um aviso solto por cima de tudo não age em nome de ninguém.
        assert!(!looks_like_popup("X", &style(WS_POPUP.0, WS_EX_TOPMOST.0)));
    }
}

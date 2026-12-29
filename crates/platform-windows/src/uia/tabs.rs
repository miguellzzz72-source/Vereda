//! Abas de navegadores, lidas da barra de abas deles.
//!
//! Na dúvida, nenhuma aba é informada: um palpite errado fecharia ou mostraria a
//! página errada.

use std::time::{Duration, Instant};

use vereda_platform::PlatformError;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::*;

use super::client::{Client, runtime_id};
use crate::bounded::Ticket;
use crate::failure::during;

/// Navegadores cuja barra de abas segue o padrão da automação.
const BROWSERS: &[&str] = &[
    "arc.exe",
    "brave.exe",
    "chrome.exe",
    "chromium.exe",
    "firefox.exe",
    "librewolf.exe",
    "msedge.exe",
    "opera.exe",
    "vivaldi.exe",
    "waterfox.exe",
];
const SEARCH_LIMIT: Duration = Duration::from_millis(1_200);
/// A barra de abas fica perto do topo da árvore.
const MAX_VISITED: usize = 400;

pub(crate) fn is_browser(process_name: &str) -> bool {
    BROWSERS.contains(&process_name.to_lowercase().as_str())
}

pub(super) struct Tab {
    pub(super) element: IUIAutomationElement,
    pub(super) runtime: Vec<i32>,
    pub(super) title: String,
    pub(super) active: bool,
}

fn kind(element: &IUIAutomationElement) -> UIA_CONTROLTYPE_ID {
    // SAFETY: a propriedade está no pedido de cache e o elemento é desta thread.
    unsafe { element.CachedControlType() }.unwrap_or_default()
}

/// Procura a barra de abas em largura, sem entrar na página: um site poderia
/// desenhar "abas" falsas.
fn strip(
    client: &Client,
    window: IUIAutomationElement,
    allowed: &[HWND],
) -> Option<Vec<IUIAutomationElement>> {
    let deadline = Instant::now() + SEARCH_LIMIT;
    let mut level = vec![window];
    let mut visited = 0;
    while !level.is_empty() {
        let mut next = Vec::new();
        for element in level {
            visited += 1;
            if visited > MAX_VISITED || Instant::now() > deadline {
                return None;
            }
            let children = client.children(&element, allowed);
            if kind(&element) == UIA_TabControlTypeId {
                let tabs = tab_items(client, children, allowed);
                if !tabs.is_empty() {
                    return Some(tabs);
                }
                continue;
            }
            let outside = |child: &IUIAutomationElement| kind(child) != UIA_DocumentControlTypeId;
            next.extend(children.into_iter().filter(outside));
        }
        level = next;
    }
    None
}

/// As abas podem estar dentro de um grupo ou de um painel com rolagem.
fn tab_items(
    client: &Client,
    mut level: Vec<IUIAutomationElement>,
    allowed: &[HWND],
) -> Vec<IUIAutomationElement> {
    let mut found = Vec::new();
    for _ in 0..3 {
        let mut next = Vec::new();
        for element in level {
            let kind = kind(&element);
            if kind == UIA_TabItemControlTypeId {
                found.push(element);
            } else if kind != UIA_DocumentControlTypeId && kind != UIA_ButtonControlTypeId {
                next.extend(client.children(&element, allowed));
            }
        }
        level = next;
    }
    found
}

/// `None` se a barra não foi achada ou não faz sentido.
pub(super) fn read(client: &Client, window: HWND) -> Option<Vec<Tab>> {
    let items = strip(client, client.root(window).ok()?, &[window])?;
    let tabs: Vec<Tab> = items
        .into_iter()
        .map(|element| {
            let mut no_text = 0;
            let raw = super::client::read(&element, None, &mut no_text);
            Tab {
                runtime: runtime_id(&element),
                element,
                title: raw.name,
                active: raw.state.checked == Some(true),
            }
        })
        .collect();
    let one_active = tabs.iter().filter(|tab| tab.active).count() == 1;
    let identified = tabs.iter().all(|tab| !tab.runtime.is_empty());
    (one_active && identified).then_some(tabs)
}

pub(super) fn select(tab: &Tab, ticket: &Ticket) -> Result<(), PlatformError> {
    if tab.active {
        return Ok(());
    }
    // SAFETY: o elemento é desta thread e a interface é a que o ID documenta.
    let pattern: IUIAutomationSelectionItemPattern =
        unsafe { tab.element.GetCurrentPatternAs(UIA_SelectionItemPatternId) }
            .map_err(|_| PlatformError::UnsupportedAction)?;
    ticket.begin()?;
    // SAFETY: objeto desta thread.
    unsafe { pattern.Select() }.map_err(during("o navegador não trocou de aba"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_navegadores_conhecidos_tem_abas() {
        assert!(is_browser("Chrome.exe"));
        assert!(is_browser("msedge.exe"));
        assert!(!is_browser("notepad.exe"));
        assert!(!is_browser("chrome"));
        assert!(!is_browser(""));
    }
}

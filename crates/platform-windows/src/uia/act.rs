//! Ações pela automação: apertar, marcar, preencher e escolher.

use vereda_domain::ElementAction;
use vereda_platform::PlatformError;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface};

use crate::bounded::Ticket;
use crate::failure::{backend, during};

/// Uma caixa de três estados precisa de até dois toques para chegar ao pedido.
const MAX_TOGGLES: u32 = 3;

fn pattern<T: Interface>(
    element: &IUIAutomationElement,
    id: UIA_PATTERN_ID,
) -> Result<T, PlatformError> {
    // SAFETY: o elemento é desta thread e `T` é a interface que `id` documenta, o que
    // o COM confere ao entregar o objeto.
    unsafe { element.GetCurrentPatternAs(id) }.map_err(|_| PlatformError::UnsupportedAction)
}

/// Quem chama já conferiu que o elemento é o mesmo e aceita a ação.
pub(super) fn perform(
    element: &IUIAutomationElement,
    action: &ElementAction,
    ticket: &Ticket,
) -> Result<(), PlatformError> {
    let failed = "o elemento não aceitou a ação";
    match action {
        ElementAction::Press => press(element, ticket),
        ElementAction::SetToggle(on) => toggle(element, *on, ticket),
        ElementAction::SetValue(text) => {
            let value: IUIAutomationValuePattern = pattern(element, UIA_ValuePatternId)?;
            ticket.begin()?;
            // SAFETY: objeto desta thread; o texto é copiado pela chamada.
            unsafe { value.SetValue(&BSTR::from(text.as_str())) }.map_err(during(failed))
        }
        ElementAction::Focus => {
            ticket.begin()?;
            // SAFETY: objeto desta thread.
            unsafe { element.SetFocus() }.map_err(during(failed))
        }
        ElementAction::Select => {
            let item: IUIAutomationSelectionItemPattern =
                pattern(element, UIA_SelectionItemPatternId)?;
            ticket.begin()?;
            // SAFETY: objeto desta thread.
            unsafe { item.Select() }.map_err(during(failed))
        }
    }
}

fn press(element: &IUIAutomationElement, ticket: &Ticket) -> Result<(), PlatformError> {
    let failed = "o elemento não aceitou a ação";
    let invoke: Result<IUIAutomationInvokePattern, _> = pattern(element, UIA_InvokePatternId);
    if let Ok(invoke) = invoke {
        ticket.begin()?;
        // SAFETY: objeto desta thread.
        return unsafe { invoke.Invoke() }.map_err(during(failed));
    }
    let expand: IUIAutomationExpandCollapsePattern = pattern(element, UIA_ExpandCollapsePatternId)?;
    // SAFETY: objeto desta thread; só leitura.
    let state = unsafe { expand.CurrentExpandCollapseState() }
        .map_err(|_| PlatformError::UnsupportedAction)?;
    if state == ExpandCollapseState_LeafNode {
        return Err(PlatformError::UnsupportedAction);
    }
    ticket.begin()?;
    // SAFETY: objeto desta thread.
    unsafe {
        if state == ExpandCollapseState_Expanded {
            expand.Collapse()
        } else {
            expand.Expand()
        }
    }
    .map_err(during(failed))
}

fn toggle(element: &IUIAutomationElement, on: bool, ticket: &Ticket) -> Result<(), PlatformError> {
    let failed = "o elemento não aceitou a ação";
    let toggle: IUIAutomationTogglePattern = pattern(element, UIA_TogglePatternId)?;
    let wanted = if on { ToggleState_On } else { ToggleState_Off };
    for _ in 0..MAX_TOGGLES {
        // SAFETY: objeto desta thread; só leitura.
        let state = unsafe { toggle.CurrentToggleState() }.map_err(during(failed))?;
        if state == wanted {
            return Ok(());
        }
        ticket.begin()?;
        // SAFETY: objeto desta thread.
        unsafe { toggle.Toggle() }.map_err(during(failed))?;
    }
    // SAFETY: objeto desta thread; só leitura.
    let state = unsafe { toggle.CurrentToggleState() }.map_err(during(failed))?;
    (state == wanted)
        .then_some(())
        .ok_or_else(|| backend("a caixa não ficou no estado pedido"))
}

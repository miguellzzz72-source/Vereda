//! Objetos da automação do Windows (UI Automation) e a leitura da árvore.
//!
//! Tudo aqui vive na thread da automação. Cada chamada traz de uma vez os filhos e
//! as propriedades deles, para não ir e voltar ao outro programa a cada campo.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use vereda_domain::ElementState;
use vereda_platform::{Permission, PlatformError};
use windows::Win32::Foundation::{HWND, POINT, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, SAFEARRAY,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetDim, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayGetVartype, SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::VT_I4;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow;
use windows::core::BSTR;

use super::compact::{Patterns, Raw, is_chrome, role};
use crate::failure::{backend, during};
use crate::{geometry, process, window};

/// Quanto cada chamada ao outro programa pode demorar.
const CALL_LIMIT_MS: u32 = 1_500;
/// Quanto a leitura inteira pode demorar; depois disso a árvore sai cortada.
const WALK_LIMIT: Duration = Duration::from_millis(2_500);
const MAX_VISITED: usize = 4_000;
const MAX_DEPTH: u32 = 64;
const MAX_NAME: usize = 1_000;
const MAX_VALUE: usize = 200_000;
/// Editores que só entregam o texto por outro caminho, mais lento.
const MAX_TEXT_READS: u32 = 3;
const MAX_ANCESTORS: u32 = 100;

const PROPERTIES: &[UIA_PROPERTY_ID] = &[
    UIA_BoundingRectanglePropertyId,
    UIA_ControlTypePropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsTextPatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_NamePropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_RuntimeIdPropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_ValueValuePropertyId,
];

pub(super) struct Client {
    pub(super) automation: IUIAutomation,
    pub(super) request: IUIAutomationCacheRequest,
    pub(super) filter: IUIAutomationCondition,
}

/// Uma árvore lida: `elements[i]` é o objeto de `nodes[i]`.
pub(super) struct Walked {
    pub(super) nodes: Vec<Raw>,
    pub(super) elements: Vec<IUIAutomationElement>,
}

impl Client {
    pub(super) fn start() -> Result<Self, PlatformError> {
        let failed = "a automação do Windows não iniciou";
        // SAFETY: a thread é só da automação e dura tanto quanto os objetos: COM nunca
        // é encerrado antes deles. O modo multithread é o que a documentação pede
        // para clientes sem janelas.
        unsafe {
            let started = CoInitializeEx(None, COINIT_MULTITHREADED);
            if started.is_err() && started != RPC_E_CHANGED_MODE {
                return Err(backend(failed));
            }
            let automation: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                    .map_err(during(failed))?;
            automation
                .SetConnectionTimeout(CALL_LIMIT_MS)
                .and_then(|()| automation.SetTransactionTimeout(CALL_LIMIT_MS))
                .map_err(during(failed))?;
            // Sem isto, a automação poderia dar foco à janela antes de agir nela.
            automation.SetAutoSetFocus(false).map_err(during(failed))?;
            let request = automation.CreateCacheRequest().map_err(during(failed))?;
            for property in PROPERTIES {
                request.AddProperty(*property).map_err(during(failed))?;
            }
            let filter = automation.ControlViewCondition().map_err(during(failed))?;
            Ok(Self {
                automation: automation.into(),
                request,
                filter,
            })
        }
    }

    pub(super) fn root(&self, target: HWND) -> Result<IUIAutomationElement, PlatformError> {
        // SAFETY: só consulta; aceita qualquer valor de janela.
        if unsafe { IsHungAppWindow(target) }.as_bool() {
            return Err(backend("a janela não está respondendo"));
        }
        // SAFETY: objetos criados nesta thread; um handle inválido vira erro.
        let element = unsafe {
            self.automation
                .ElementFromHandleBuildCache(target, &self.request)
        }
        .map_err(during("a janela não informou seus elementos"))?;
        // SAFETY: a propriedade está no pedido de cache.
        let handle = unsafe { element.CachedNativeWindowHandle() }.unwrap_or_default();
        // Precisa ser a janela pedida, e não outra que respondeu por ela.
        (handle == target)
            .then_some(element)
            .ok_or_else(|| backend("a janela não informou seus elementos"))
    }

    /// Os filhos que ficam em alguma das janelas `allowed`.
    ///
    /// A automação pode ligar uma lista suspensa à área de trabalho, e por ela se
    /// chegaria a todas as janelas, até às excluídas. Confere antes de ler: de outra
    /// janela não se guarda nem o nome.
    pub(super) fn children(
        &self,
        element: &IUIAutomationElement,
        allowed: &[HWND],
    ) -> Vec<IUIAutomationElement> {
        // SAFETY: objetos criados nesta thread. O elemento pode ter sumido: vira erro.
        let found =
            unsafe { element.FindAllBuildCache(TreeScope_Children, &self.filter, &self.request) };
        let Ok(found) = found else { return Vec::new() };
        // SAFETY: a lista é nossa e os índices vão até o tamanho informado.
        let count = unsafe { found.Length() }.unwrap_or_default();
        (0..count)
            // SAFETY: igual à chamada acima.
            .filter_map(|index| unsafe { found.GetElement(index) }.ok())
            .filter(|child| is_inside(child, allowed))
            .collect()
    }

    /// Lê a janela e os menus abertos por ela, em ordem, até os limites.
    pub(super) fn walk(&self, target: HWND) -> Result<Walked, PlatformError> {
        let deadline = Instant::now() + WALK_LIMIT;
        let mut text_reads = MAX_TEXT_READS;
        let mut walked = Walked {
            nodes: Vec::new(),
            elements: Vec::new(),
        };
        // Uma lista suspensa pode aparecer dentro da janela e também solta.
        let mut seen: HashSet<Vec<i32>> = HashSet::new();
        let mut pending = vec![(self.root(target)?, None, 0u32)];
        let popups = window::popups_of(target)?;
        let allowed: Vec<HWND> = popups.iter().copied().chain([target]).collect();
        let popups = popups.into_iter().filter_map(|popup| self.root(popup).ok());
        pending.splice(0..0, popups.map(|popup| (popup, Some(0), 1)));
        while let Some((element, parent, depth)) = pending.pop() {
            let late = Instant::now() > deadline;
            if walked.nodes.len() >= MAX_VISITED || late {
                break;
            }
            if is_chrome(kind_of(&element)) {
                continue;
            }
            let node = read(&element, parent, &mut text_reads);
            if !node.key.is_empty() && !seen.insert(node.key.clone()) {
                continue;
            }
            let index = walked.nodes.len();
            // O que está fora da vista não é aberto; e de uma senha não se lê nada.
            let hidden = node.state.offscreen && depth > 2;
            let open = !hidden && !node.state.protected && !is_classic_combo(&element);
            if depth < MAX_DEPTH && open {
                let children = self.children(&element, &allowed).into_iter().rev();
                pending.extend(children.map(|child| (child, Some(index), depth + 1)));
            }
            walked.nodes.push(node);
            walked.elements.push(element);
        }
        Ok(walked)
    }

    /// O elemento com foco e a janela de topo em que ele está.
    pub(super) fn focused(&self) -> Option<(IUIAutomationElement, HWND)> {
        // SAFETY: objetos criados nesta thread; sem foco, vira erro.
        let element = unsafe { self.automation.GetFocusedElementBuildCache(&self.request) }.ok()?;
        let owner = self.window_of(&element)?;
        Some((element, owner))
    }

    /// Sobe até o primeiro ancestral que é uma janela do sistema.
    fn window_of(&self, element: &IUIAutomationElement) -> Option<HWND> {
        // SAFETY: objetos criados nesta thread; o fim da árvore vira erro.
        let walker = unsafe { self.automation.RawViewWalker() }.ok()?;
        let mut current = element.clone();
        for _ in 0..MAX_ANCESTORS {
            // SAFETY: a propriedade está no pedido de cache.
            let handle = unsafe { current.CachedNativeWindowHandle() }.unwrap_or_default();
            if !handle.is_invalid() {
                return window::root_of(handle);
            }
            // SAFETY: igual às chamadas acima.
            current = unsafe { walker.GetParentElementBuildCache(&current, &self.request) }.ok()?;
        }
        None
    }

    /// `true` também quando não dá para saber o que há no ponto.
    pub(super) fn is_protected_at(&self, at: vereda_domain::Point) -> bool {
        let point = POINT { x: at.x, y: at.y };
        // SAFETY: objetos criados nesta thread; a propriedade está no pedido de cache.
        let protected = unsafe {
            self.automation
                .ElementFromPointBuildCache(point, &self.request)
                .and_then(|element| element.CachedIsPassword())
        };
        protected.map_or(true, |protected| protected.as_bool())
    }
}

/// Para achar a lista destas caixas, a automação percorre a área de trabalho inteira,
/// o que pode levar segundos. A lista aberta já é lida como janela suspensa.
fn is_classic_combo(element: &IUIAutomationElement) -> bool {
    // SAFETY: a propriedade está no pedido de cache.
    let handle = unsafe { element.CachedNativeWindowHandle() }.unwrap_or_default();
    !handle.is_invalid() && window::list_of(handle).is_some()
}

/// Um elemento sem janela própria pertence à do pai, que já foi conferida.
fn is_inside(element: &IUIAutomationElement, allowed: &[HWND]) -> bool {
    // SAFETY: a propriedade está no pedido de cache.
    let handle = unsafe { element.CachedNativeWindowHandle() }.unwrap_or_default();
    handle.is_invalid() || window::root_of(handle).is_some_and(|root| allowed.contains(&root))
}

/// Recusa cedo: sem privilégio, a árvore viria vazia, como se não houvesse nada.
pub(super) fn require_access(target: HWND) -> Result<(), PlatformError> {
    let (_, owner) = window::thread_and_process(target);
    (!process::outranks_us(owner))
        .then_some(())
        .ok_or(PlatformError::PermissionDenied(Permission::Accessibility))
}

fn flag(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    // SAFETY: a propriedade está no pedido de cache; o valor devolvido é nosso.
    let value = unsafe { element.GetCachedPropertyValue(property) };
    value.is_ok_and(|value| bool::try_from(&value).unwrap_or(false))
}

fn number(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> Option<i32> {
    // SAFETY: igual a `flag`.
    let value = unsafe { element.GetCachedPropertyValue(property) }.ok()?;
    i32::try_from(&value).ok()
}

fn clip(text: &BSTR, limit: usize) -> String {
    let end = text.len().min(limit);
    String::from_utf16_lossy(&text[..end])
}

fn value_of(element: &IUIAutomationElement) -> Option<String> {
    // SAFETY: igual a `flag`.
    let value = unsafe { element.GetCachedPropertyValue(UIA_ValueValuePropertyId) }.ok()?;
    Some(clip(&BSTR::try_from(&value).ok()?, MAX_VALUE))
}

/// Para editores que não informam um valor simples, como o do Word.
fn document_text(element: &IUIAutomationElement) -> Option<String> {
    let limit = i32::try_from(MAX_VALUE).ok()?;
    // SAFETY: objetos criados nesta thread; o outro programa pode recusar.
    let text = unsafe {
        let pattern: IUIAutomationTextPattern =
            element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        pattern.DocumentRange().ok()?.GetText(limit).ok()?
    };
    Some(clip(&text, MAX_VALUE))
}

fn kind_of(element: &IUIAutomationElement) -> i32 {
    // SAFETY: a propriedade está no pedido de cache e o elemento é desta thread.
    unsafe { element.CachedControlType() }.unwrap_or_default().0
}

pub(super) fn patterns(element: &IUIAutomationElement) -> Patterns {
    let expands = flag(element, UIA_IsExpandCollapsePatternAvailablePropertyId);
    let state = number(element, UIA_ExpandCollapseExpandCollapseStatePropertyId);
    Patterns {
        invoke: flag(element, UIA_IsInvokePatternAvailablePropertyId),
        toggle: flag(element, UIA_IsTogglePatternAvailablePropertyId),
        expand: expands && state != Some(ExpandCollapseState_LeafNode.0),
        select: flag(element, UIA_IsSelectionItemPatternAvailablePropertyId),
        text: flag(element, UIA_IsTextPatternAvailablePropertyId),
        value: flag(element, UIA_IsValuePatternAvailablePropertyId),
        read_only: flag(element, UIA_ValueIsReadOnlyPropertyId),
    }
}

pub(super) fn read(
    element: &IUIAutomationElement,
    parent: Option<usize>,
    text_reads: &mut u32,
) -> Raw {
    let patterns = patterns(element);
    // SAFETY: as propriedades estão no pedido de cache e o elemento é desta thread.
    let (name, bounds, enabled, focused, offscreen, password) = unsafe {
        (
            element.CachedName().unwrap_or_default(),
            element.CachedBoundingRectangle().unwrap_or_default(),
            element.CachedIsEnabled().unwrap_or_default().as_bool(),
            element
                .CachedHasKeyboardFocus()
                .unwrap_or_default()
                .as_bool(),
            element.CachedIsOffscreen().unwrap_or_default().as_bool(),
            element.CachedIsPassword(),
        )
    };
    let role = role(kind_of(element), patterns);
    // Sem resposta, um campo de texto conta como senha.
    let protected = password.map_or(role == vereda_domain::Role::TextField, |p| p.as_bool());
    let value = if protected {
        None
    } else if patterns.value {
        value_of(element)
    } else if patterns.text && role == vereda_domain::Role::TextField && *text_reads > 0 {
        *text_reads -= 1;
        document_text(element)
    } else {
        None
    };
    Raw {
        parent,
        role,
        name: clip(&name, MAX_NAME),
        value: value.filter(|v| !v.is_empty() || role == vereda_domain::Role::TextField),
        bounds: geometry::rect(bounds),
        state: ElementState {
            enabled,
            focused,
            protected,
            offscreen,
            checked: checked(element, role, patterns),
        },
        capabilities: patterns.capabilities(),
        key: runtime_id(element),
    }
}

fn checked(
    element: &IUIAutomationElement,
    role: vereda_domain::Role,
    patterns: Patterns,
) -> Option<bool> {
    use vereda_domain::Role;
    if patterns.toggle {
        // Uma caixa "parcial" não está nem marcada nem desmarcada.
        return match number(element, UIA_ToggleToggleStatePropertyId) {
            Some(state) if state == ToggleState_On.0 => Some(true),
            Some(state) if state == ToggleState_Off.0 => Some(false),
            _ => None,
        };
    }
    if !patterns.select {
        return None;
    }
    let selected = flag(element, UIA_SelectionItemIsSelectedPropertyId);
    match role {
        Role::RadioButton | Role::Tab => Some(selected),
        // Marcar cada item não selecionado de uma lista só faria ruído.
        _ => selected.then_some(true),
    }
}

pub(super) fn runtime_id(element: &IUIAutomationElement) -> Vec<i32> {
    // SAFETY: a lista devolvida passa a ser nossa e é liberada por `integers`.
    unsafe { element.GetRuntimeId() }
        .map(integers)
        .unwrap_or_default()
}

/// Copia e libera uma lista de inteiros do COM.
fn integers(array: *mut SAFEARRAY) -> Vec<i32> {
    if array.is_null() {
        return Vec::new();
    }
    // SAFETY: `array` é nosso. Tipo e dimensão são conferidos antes da leitura; os
    // dados são lidos só entre `AccessData` e `UnaccessData`, dentro dos limites que
    // a própria lista informa, e ela é destruída uma única vez, no fim.
    unsafe {
        let copy = || {
            let usual = SafeArrayGetVartype(array).ok()? == VT_I4 && SafeArrayGetDim(array) == 1;
            let first = SafeArrayGetLBound(array, 1).ok()?;
            let last = SafeArrayGetUBound(array, 1).ok()?;
            let length = usize::try_from(i64::from(last) - i64::from(first) + 1).ok()?;
            if !usual || length == 0 {
                return None;
            }
            let mut data = std::ptr::null_mut();
            SafeArrayAccessData(array, &mut data).ok()?;
            let copy = std::slice::from_raw_parts(data.cast::<i32>(), length).to_vec();
            let _ = SafeArrayUnaccessData(array);
            Some(copy)
        };
        let copy = copy().unwrap_or_default();
        let _ = SafeArrayDestroy(array);
        copy
    }
}

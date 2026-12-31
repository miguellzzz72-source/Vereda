//! Digitação em pedaços, sempre no mesmo campo.

use vereda_domain::{Capability, ElementAction, ElementId, Evidence, Role, TypedText, UiNode};
use vereda_platform::{InputAction, PlatformError};

use crate::context::ToolContext;
use crate::error::ToolError;

/// Caracteres por envio: entre um e outro, foco, janela e cancelamento são conferidos.
const CHUNK_CHARS: usize = 64;
/// Quantas vezes conferir se o foco chegou ao campo depois do clique.
const FOCUS_CHECKS: u32 = 10;
/// O mesmo sem clique: se o campo não responde logo, clicar resolve.
const QUICK_CHECKS: u32 = 3;

pub(crate) fn is_editable(node: &UiNode) -> bool {
    matches!(node.role, Role::TextField | Role::ComboBox)
        || node.capabilities.contains(&Capability::SetValue)
}

/// O elemento que receberá a digitação.
pub(crate) fn focus(context: &ToolContext<'_>) -> Result<UiNode, ToolError> {
    let node = context.platform().focused_element()?;
    Ok(node.ok_or(PlatformError::UnknownFocus)?)
}

/// O foco, se ele já está no campo. Numa caixa de combinação, o foco costuma
/// ficar num campo interno, por isso vale estar dentro dela.
pub(crate) fn landed(
    context: &ToolContext<'_>,
    field: ElementId,
) -> Result<Option<UiNode>, ToolError> {
    let tree = context.read_tree()?;
    let node = tree.nodes.iter().find(|n| n.id == field);
    let node = node.ok_or(ToolError::ElementNotFound)?;
    let focused = context.platform().focused_element()?;
    Ok(focused.filter(|f| is_editable(f) && node.bounds.contains(f.bounds.center())))
}

/// Pede o foco sem usar o ponteiro. `None` se o campo não aceitou: nada mudou nele, e
/// clicar continua sendo seguro.
pub(crate) fn enter(
    context: &ToolContext<'_>,
    field: ElementId,
) -> Result<Option<UiNode>, ToolError> {
    context.require_front()?;
    let handle = context.handle(field)?;
    if (context.effect(|p| p.invoke(&handle, &ElementAction::Focus))).is_err() {
        context.check_cancelled()?;
        return Ok(None);
    }
    for _ in 0..QUICK_CHECKS {
        context.check_cancelled()?;
        if let Some(focused) = landed(context, field)? {
            return Ok(Some(focused));
        }
        context.pause_step();
    }
    Ok(None)
}

/// Espera um pouco o clique dar foco ao campo.
pub(crate) fn wait_landing(
    context: &ToolContext<'_>,
    field: ElementId,
) -> Result<UiNode, ToolError> {
    for _ in 0..FOCUS_CHECKS {
        context.check_cancelled()?;
        if let Some(focused) = landed(context, field)? {
            return Ok(focused);
        }
        context.pause_step();
    }
    Err(ToolError::FocusMissed)
}

/// O valor muda ao digitar e o campo pode crescer: só a identidade conta.
pub(crate) fn require_focus(context: &ToolContext<'_>, field: &UiNode) -> Result<(), ToolError> {
    let now = focus(context)?;
    let same = now.role == field.role && (now.id == field.id || now.name == field.name);
    same.then_some(()).ok_or(ToolError::FocusMissed)
}

pub(crate) fn type_text(
    context: &ToolContext<'_>,
    field: &UiNode,
    text: &str,
) -> Result<(), ToolError> {
    for chunk in chunks(text) {
        require_focus(context, field)?;
        context.send(&InputAction::TypeText(TypedText::new(chunk)))?;
    }
    Ok(())
}

/// Corta também depois de cada quebra de linha, que pode enviar ou mudar o foco.
fn chunks(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut chunk = String::new();
    let mut size = 0;
    for c in text.chars() {
        chunk.push(c);
        size += 1;
        if c == '\n' || size == CHUNK_CHARS {
            chunks.push(std::mem::take(&mut chunk));
            size = 0;
        }
    }
    if !chunk.is_empty() {
        chunks.push(chunk);
    }
    chunks
}

pub(crate) fn value(context: &ToolContext<'_>, field: ElementId) -> Result<String, ToolError> {
    let tree = context.read_tree()?;
    let node = tree.nodes.into_iter().find(|n| n.id == field);
    let value = node.ok_or(ToolError::ElementNotFound)?.value;
    // O Windows costuma guardar `\r\n` nos campos.
    Ok(value.unwrap_or_default().replace("\r\n", "\n"))
}

/// Confere se o campo ficou só com o texto novo. Campos antigos do Windows ignoram o
/// "selecionar tudo": neles, o novo se juntaria ao que já estava lá.
pub(crate) fn replaced(context: &ToolContext<'_>, field: ElementId, text: &str) -> Evidence {
    match value(context, field) {
        Ok(after) => Evidence::ValueObserved {
            element: field,
            matches_expected: after.trim_end() == text.trim_end(),
        },
        Err(error) => Evidence::Unavailable {
            reason: error.to_string(),
        },
    }
}

/// `true` se o texto que devia sair continua no campo.
pub(crate) fn kept(
    context: &ToolContext<'_>,
    field: ElementId,
    before: &str,
    text: &str,
) -> Result<bool, ToolError> {
    let old = before.trim();
    Ok(!old.is_empty() && !text.contains(old) && value(context, field)?.contains(old))
}

/// Compara o campo antes e depois. Só afirma o que a comparação prova.
pub(crate) fn evidence(
    context: &ToolContext<'_>,
    field: ElementId,
    before: &str,
    text: &str,
) -> Evidence {
    let unavailable = |reason: &str| Evidence::Unavailable {
        reason: reason.to_owned(),
    };
    let after = match value(context, field) {
        Ok(after) => after,
        Err(error) => return unavailable(&error.to_string()),
    };
    let (had, has) = (before.matches(text).count(), after.matches(text).count());
    if has > had {
        Evidence::ValueObserved {
            element: field,
            matches_expected: true,
        }
    } else if has > 0 {
        unavailable("o texto já estava no campo")
    } else if text.contains('\n') {
        unavailable("a quebra de linha pode ter enviado o texto")
    } else {
        Evidence::ValueObserved {
            element: field,
            matches_expected: false,
        }
    }
}

use serde::Deserialize;
use vereda_domain::{ElementId, Hotkey, Key, Modifiers, RiskTier, ToolName, TypedText, UiNode};
use vereda_platform::{InputAction, MouseButton};

use crate::args::{ElementRef, LINE_BREAKS, require, typed};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;
use crate::typing;

/// O maior texto que a digitação substitui sozinha.
const REPLACED: usize = 4_000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TypeText {
    into: Option<ElementRef>,
    #[serde(deserialize_with = "typed")]
    text: TypedText,
    /// Aperta Enter ao terminar.
    #[serde(default)]
    submit: bool,
    /// Põe o texto no lugar do que está no campo.
    #[serde(default)]
    replace: bool,
}

impl ToolHandler for TypeText {
    const TOOL: ToolName = ToolName::TypeText;

    fn validate(&self) -> Result<(), &'static str> {
        let length = self.text.as_str().chars().count();
        require(
            (1..=20_000).contains(&length),
            "text tem de 1 a 20000 caracteres",
        )?;
        // Tab e Escape levariam o resto do texto a outro lugar.
        let control = |c: char| c.is_control() && c != '\n';
        require(
            !self.text.as_str().contains(control),
            "text só aceita quebra de linha (\\n) como caractere de controle",
        )?;
        require(
            !self.replace || self.into.is_some(),
            "para substituir, diga o campo em into",
        )
    }

    /// Enter e quebra de linha costumam enviar a mensagem ou o formulário.
    fn escalation(&self) -> Option<RiskTier> {
        let breaks = self.text.as_str().contains(LINE_BREAKS);
        (self.submit || breaks).then_some(RiskTier::Consequential)
    }

    fn element(&self) -> Option<ElementId> {
        self.into.map(|e| e.0)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        let text = self.text.as_str();
        let field = match self.into {
            Some(field) => reach(context, field.0, self.replace)?,
            None => typing::focus(context)?,
        };
        let before = match self.into {
            Some(field) => typing::value(context, field.0)?,
            None => String::new(),
        };
        if self.replace {
            // Num documento, "selecionar tudo" levaria junto o que ninguém pediu para apagar.
            if before.chars().count() > REPLACED {
                return Err(ToolError::TooMuchText);
            }
            typing::require_focus(context, &field)?;
            let all: Hotkey = "ctrl+a".parse().map_err(|_| ToolError::Unsupported)?;
            context.send(&InputAction::Press(all))?;
        }
        typing::type_text(context, &field, text)?;
        if let Some(field) = self.into
            && self.replace
            && self.submit
            && typing::kept(context, field.0, &before, text)?
        {
            return Err(ToolError::OldTextKept);
        }
        if self.submit {
            let enter = Hotkey::new(Modifiers::default(), Key::Enter)
                .map_err(|_| ToolError::Unsupported)?;
            typing::require_focus(context, &field)?;
            context.send(&InputAction::Press(enter))?;
        }
        Ok(match self.into {
            // Enviar costuma limpar o campo: vazio não quer dizer que falhou.
            Some(_) if self.submit => Outcome::unverified("o campo pode ter sido limpo ao enviar"),
            Some(field) if self.replace => Outcome::seen(typing::replaced(context, field.0, text)),
            Some(field) => Outcome::seen(typing::evidence(context, field.0, &before, text)),
            None => Outcome::changed(),
        })
    }
}

/// Dá foco ao campo, clicando só se for preciso, e confere que ele chegou lá.
///
/// Sem o clique, o cursor de texto pode cair no começo do campo: só serve quando ele
/// está vazio ou o que há nele vai ser trocado.
fn reach(context: &ToolContext<'_>, field: ElementId, replace: bool) -> Result<UiNode, ToolError> {
    let node = context.node(field)?;
    if !typing::is_editable(node) {
        return Err(ToolError::NotEditable);
    }
    let at = context.point_of(field)?;
    if let Some(focused) = typing::landed(context, field)? {
        return Ok(focused);
    }
    let empty = node.value.as_deref().is_some_and(|v| v.trim().is_empty());
    if (empty || replace)
        && let Some(focused) = typing::enter(context, field)?
    {
        return Ok(focused);
    }
    context.send(&InputAction::Click {
        at,
        button: MouseButton::Left,
        count: 1,
    })?;
    typing::wait_landing(context, field)
}

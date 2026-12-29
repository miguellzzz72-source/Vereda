use serde::Deserialize;
use vereda_domain::{ElementId, Hotkey, Key, Modifiers, RiskTier, ToolName, TypedText, UiNode};
use vereda_platform::{InputAction, MouseButton};

use crate::args::{ElementRef, LINE_BREAKS, require, typed};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;
use crate::typing;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TypeText {
    into: Option<ElementRef>,
    #[serde(deserialize_with = "typed")]
    text: TypedText,
    /// Aperta Enter ao terminar.
    #[serde(default)]
    submit: bool,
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
            Some(field) => reach(context, field.0)?,
            None => typing::focus(context)?,
        };
        let before = match self.into {
            Some(field) => typing::value(context, field.0)?,
            None => String::new(),
        };
        typing::type_text(context, &field, text)?;
        if self.submit {
            let enter = Hotkey::new(Modifiers::default(), Key::Enter)
                .map_err(|_| ToolError::Unsupported)?;
            typing::require_focus(context, &field)?;
            context.send(&InputAction::Press(enter))?;
        }
        Ok(match self.into {
            // Enviar costuma limpar o campo: vazio não quer dizer que falhou.
            Some(_) if self.submit => Outcome::unverified("o campo pode ter sido limpo ao enviar"),
            Some(field) => Outcome::seen(typing::evidence(context, field.0, &before, text)),
            None => Outcome::changed(),
        })
    }
}

/// Dá foco ao campo, clicando só se for preciso, e confere que ele chegou lá.
fn reach(context: &ToolContext<'_>, field: ElementId) -> Result<UiNode, ToolError> {
    if !typing::is_editable(context.node(field)?) {
        return Err(ToolError::NotEditable);
    }
    let at = context.point_of(field)?;
    if let Some(focused) = typing::landed(context, field)? {
        return Ok(focused);
    }
    context.send(&InputAction::Click {
        at,
        button: MouseButton::Left,
        count: 1,
    })?;
    typing::wait_landing(context, field)
}

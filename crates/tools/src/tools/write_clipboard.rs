use serde::Deserialize;
use vereda_domain::{RiskTier, ToolName, TypedText};

use crate::args::{LINE_BREAKS, require, typed};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteClipboard {
    #[serde(deserialize_with = "typed")]
    text: TypedText,
    #[serde(default)]
    paste: bool,
}

impl ToolHandler for WriteClipboard {
    const TOOL: ToolName = ToolName::WriteClipboard;

    fn validate(&self) -> Result<(), &'static str> {
        let length = self.text.as_str().chars().count();
        require(
            (1..=100_000).contains(&length),
            "text tem de 1 a 100000 caracteres",
        )
    }

    /// Colar várias linhas num terminal executa comandos.
    fn escalation(&self) -> Option<RiskTier> {
        let breaks = self.text.as_str().contains(LINE_BREAKS);
        (self.paste && breaks).then_some(RiskTier::Consequential)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        if self.paste {
            context.require_front()?;
        }
        context.effect(|p| p.write_text(self.text.as_str()))?;
        if !self.paste {
            return Ok(Outcome::unverified(
                "a área de transferência não foi relida",
            ));
        }
        super::paste(context)?;
        Ok(Outcome::changed())
    }
}

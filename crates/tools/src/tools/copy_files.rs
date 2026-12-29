use serde::Deserialize;
use std::path::PathBuf;
use vereda_domain::{RiskTier, ToolName};

use crate::args::{absolute_all, require};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyFiles {
    paths: Vec<PathBuf>,
    #[serde(default)]
    paste: bool,
}

impl ToolHandler for CopyFiles {
    const TOOL: ToolName = ToolName::CopyFiles;

    fn validate(&self) -> Result<(), &'static str> {
        require((1..=50).contains(&self.paths.len()), "de 1 a 50 arquivos")?;
        absolute_all(&self.paths)
    }

    /// Colar pode anexar os arquivos a uma mensagem.
    fn escalation(&self) -> Option<RiskTier> {
        self.paste.then_some(RiskTier::Consequential)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        if self.paste {
            context.require_front()?;
        }
        context.effect(|p| p.write_files(&self.paths))?;
        if !self.paste {
            return Ok(Outcome::unverified(
                "a área de transferência não foi relida",
            ));
        }
        super::paste(context)?;
        Ok(Outcome::changed())
    }
}

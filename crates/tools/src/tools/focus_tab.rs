use serde::Deserialize;
use vereda_domain::ToolName;

use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FocusTab {
    tab: u64,
}

impl ToolHandler for FocusTab {
    const TOOL: ToolName = ToolName::FocusTab;

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.effect(|p| p.focus_tab(self.tab))?;
        Ok(Outcome::unverified("a aba pode estar em outra janela"))
    }
}

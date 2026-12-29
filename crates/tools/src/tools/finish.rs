use serde::Deserialize;
use vereda_domain::ToolName;

use crate::args::require;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Finish {
    summary: String,
}

impl ToolHandler for Finish {
    const TOOL: ToolName = ToolName::Finish;

    fn validate(&self) -> Result<(), &'static str> {
        let length = self.summary.chars().count();
        require(
            (1..=2_000).contains(&length),
            "summary tem de 1 a 2000 caracteres",
        )
    }

    fn run(&self, _context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        Ok(Outcome::read(self.summary.clone()))
    }
}

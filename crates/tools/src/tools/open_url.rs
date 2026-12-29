use serde::Deserialize;
use vereda_domain::{ToolName, WebUrl};
use vereda_platform::LaunchTarget;

use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenUrl {
    url: WebUrl,
}

impl ToolHandler for OpenUrl {
    const TOOL: ToolName = ToolName::OpenUrl;

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        let target = LaunchTarget::Url(self.url.clone());
        context.effect(|p| p.launch(&target))?;
        Ok(Outcome::unverified("o endereço abre em outra janela"))
    }
}

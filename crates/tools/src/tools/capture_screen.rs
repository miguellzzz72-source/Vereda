use serde::Deserialize;
use vereda_domain::ToolName;
use vereda_platform::CaptureTarget;

use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CaptureScreen {
    #[serde(default)]
    scope: Scope,
}

impl ToolHandler for CaptureScreen {
    const TOOL: ToolName = ToolName::CaptureScreen;

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        let target = match self.scope {
            Scope::Window => CaptureTarget::Window(context.window().identity.id),
            Scope::Screen => CaptureTarget::Screen,
        };
        super::capture(context, target)
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Scope {
    #[default]
    Window,
    Screen,
}

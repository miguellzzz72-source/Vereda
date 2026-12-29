use serde::Deserialize;
use vereda_domain::{ElementId, ToolName};
use vereda_platform::InputAction;

use crate::args::{Button, TargetArg, exactly_one};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Drag {
    from: TargetArg,
    to: TargetArg,
    #[serde(default)]
    button: Button,
}

impl ToolHandler for Drag {
    const TOOL: ToolName = ToolName::Drag;

    fn validate(&self) -> Result<(), &'static str> {
        exactly_one(self.from.on, self.from.at)?;
        exactly_one(self.to.on, self.to.at)
    }

    /// O destino é o que recebe o efeito.
    fn element(&self) -> Option<ElementId> {
        self.to.on.map(|e| e.0)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        let point = |end: TargetArg| context.resolve(end.on.map(|e| e.0), end.at.map(Into::into));
        context.send(&InputAction::Drag {
            from: point(self.from)?,
            to: point(self.to)?,
            button: self.button.into(),
        })?;
        Ok(Outcome::changed())
    }
}

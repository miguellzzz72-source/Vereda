use serde::Deserialize;
use vereda_domain::{ElementId, ToolName};
use vereda_platform::InputAction;

use crate::args::{ElementRef, PointArg, require};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scroll {
    on: Option<ElementRef>,
    at: Option<PointArg>,
    #[serde(default)]
    dx: i32,
    #[serde(default)]
    dy: i32,
}

impl ToolHandler for Scroll {
    const TOOL: ToolName = ToolName::Scroll;

    fn validate(&self) -> Result<(), &'static str> {
        require(
            self.on.is_none() || self.at.is_none(),
            "informe só `on` ou `at`",
        )?;
        let range = -50..=50;
        require(
            range.contains(&self.dx) && range.contains(&self.dy),
            "dx e dy vão de -50 a 50",
        )?;
        require(self.dx != 0 || self.dy != 0, "informe dx ou dy")
    }

    fn element(&self) -> Option<ElementId> {
        self.on.map(|e| e.0)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        let at = context.resolve(self.element(), self.at.map(Into::into))?;
        context.send(&InputAction::Scroll {
            at,
            dx: self.dx,
            dy: self.dy,
        })?;
        Ok(Outcome::changed())
    }
}

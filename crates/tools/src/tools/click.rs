use serde::Deserialize;
use vereda_domain::{Capability, ElementAction, ElementId, ToolName};
use vereda_platform::{InputAction, MouseButton};

use crate::args::{Button, ElementRef, PointArg, exactly_one, require};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Click {
    on: Option<ElementRef>,
    at: Option<PointArg>,
    #[serde(default)]
    button: Button,
    #[serde(default = "one")]
    count: u8,
}

impl ToolHandler for Click {
    const TOOL: ToolName = ToolName::Click;

    fn validate(&self) -> Result<(), &'static str> {
        exactly_one(self.on, self.at)?;
        require((1..=3).contains(&self.count), "count vai de 1 a 3")
    }

    fn element(&self) -> Option<ElementId> {
        self.on.map(|e| e.0)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        let button = MouseButton::from(self.button);
        if let Some(element) = self.on {
            let node = context.node(element.0)?;
            let plain = button == MouseButton::Left && self.count == 1;
            if plain && node.capabilities.contains(&Capability::Press) {
                let handle = context.handle(element.0)?;
                context.effect(|p| p.invoke(&handle, &ElementAction::Press))?;
                return Ok(Outcome::changed());
            }
        }
        let at = context.resolve(self.element(), self.at.map(Into::into))?;
        context.send(&InputAction::Click {
            at,
            button,
            count: self.count,
        })?;
        Ok(Outcome::changed())
    }
}

fn one() -> u8 {
    1
}

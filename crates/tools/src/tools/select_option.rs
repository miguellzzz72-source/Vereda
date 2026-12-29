use serde::Deserialize;
use vereda_domain::{ElementAction, ElementId, ToolName};

use crate::args::ElementRef;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SelectOption {
    on: ElementRef,
}

impl ToolHandler for SelectOption {
    const TOOL: ToolName = ToolName::SelectOption;

    fn element(&self) -> Option<ElementId> {
        Some(self.on.0)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        context.node(self.on.0)?;
        let handle = context.handle(self.on.0)?;
        context.effect(|p| p.invoke(&handle, &ElementAction::Select))?;
        Ok(Outcome::changed())
    }
}

use serde::Deserialize;
use vereda_domain::{ElementAction, ElementId, ToolName};

use crate::args::ElementRef;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetToggle {
    on: ElementRef,
    checked: bool,
}

impl ToolHandler for SetToggle {
    const TOOL: ToolName = ToolName::SetToggle;

    fn element(&self) -> Option<ElementId> {
        Some(self.on.0)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        let wanted = Some(self.checked);
        // Já está como pedido: não mexe.
        if context.node(self.on.0)?.state.checked != wanted {
            let handle = context.handle(self.on.0)?;
            let action = ElementAction::SetToggle(self.checked);
            context.effect(|p| p.invoke(&handle, &action))?;
        }
        Ok(Outcome::verified(context, self.on.0, |node| {
            node.state.checked == wanted
        }))
    }
}

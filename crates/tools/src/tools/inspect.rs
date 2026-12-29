use serde::Deserialize;
use vereda_domain::{ElementId, ToolName};

use crate::args::ElementRef;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Inspect {
    on: Option<ElementRef>,
}

impl ToolHandler for Inspect {
    const TOOL: ToolName = ToolName::Inspect;

    fn element(&self) -> Option<ElementId> {
        self.on.map(|e| e.0)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        if !context.host().may_send_ui_tree() {
            return Err(ToolError::SharingDisabled);
        }
        let mut tree = context.read_tree()?;
        if let Some(element) = self.on {
            tree.nodes.retain(|n| n.id == element.0);
            if tree.nodes.is_empty() {
                return Err(ToolError::ElementNotFound);
            }
        }
        Ok(Outcome::read(tree.render_compact()))
    }
}

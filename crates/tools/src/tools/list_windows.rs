use serde::Deserialize;
use vereda_domain::ToolName;

use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListWindows {}

impl ToolHandler for ListWindows {
    const TOOL: ToolName = ToolName::ListWindows;

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        if !context.host().may_send_ui_tree() {
            return Err(ToolError::SharingDisabled);
        }
        let windows = context.platform().windows()?;
        let lines = windows.iter().map(|w| {
            let title: String = w.title.chars().filter(|c| !c.is_control()).collect();
            let identity = &w.identity;
            format!("{} [{}] {title}", identity.id.0, identity.process_name)
        });
        Ok(Outcome::read(lines.collect::<Vec<_>>().join("\n")))
    }
}

use serde::Deserialize;
use vereda_domain::ToolName;

use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListTabs {}

impl ToolHandler for ListTabs {
    const TOOL: ToolName = ToolName::ListTabs;

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        if !context.host().may_send_ui_tree() {
            return Err(ToolError::SharingDisabled);
        }
        let tabs = context.platform().list_tabs()?;
        let lines = tabs.iter().map(|tab| {
            let title: String = tab.title.chars().filter(|c| !c.is_control()).collect();
            let active = if tab.active { " (ativa)" } else { "" };
            format!("{} {title}{active}", tab.id)
        });
        Ok(Outcome::read(lines.collect::<Vec<_>>().join("\n")))
    }
}

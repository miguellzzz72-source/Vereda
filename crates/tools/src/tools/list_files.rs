use serde::Deserialize;
use std::path::PathBuf;
use vereda_domain::ToolName;

use crate::args::{absolute, require};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListFiles {
    folder: PathBuf,
    query: Option<String>,
    #[serde(default = "default_limit")]
    limit: usize,
}

impl ToolHandler for ListFiles {
    const TOOL: ToolName = ToolName::ListFiles;

    fn validate(&self) -> Result<(), &'static str> {
        require((1..=500).contains(&self.limit), "limit vai de 1 a 500")?;
        absolute(&self.folder)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        if !context.host().may_send_ui_tree() {
            return Err(ToolError::SharingDisabled);
        }
        let platform = context.platform();
        let entries = platform.list_files(&self.folder, self.query.as_deref(), self.limit)?;
        let lines = entries.iter().map(|e| {
            let kind = if e.is_dir { "pasta" } else { "arquivo" };
            format!("{kind} {} ({} bytes)", e.path.display(), e.size)
        });
        Ok(Outcome::read(lines.collect::<Vec<_>>().join("\n")))
    }
}

fn default_limit() -> usize {
    50
}

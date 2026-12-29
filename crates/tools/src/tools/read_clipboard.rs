use serde::Deserialize;
use vereda_domain::ToolName;
use vereda_platform::ClipboardContent;

use crate::args::require;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadClipboard {
    #[serde(default = "default_chars")]
    max_chars: usize,
}

impl ToolHandler for ReadClipboard {
    const TOOL: ToolName = ToolName::ReadClipboard;

    fn validate(&self) -> Result<(), &'static str> {
        require(
            (1..=20_000).contains(&self.max_chars),
            "max_chars vai de 1 a 20000",
        )
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        if !context.host().may_send_ui_tree() {
            return Err(ToolError::SharingDisabled);
        }
        Ok(Outcome::read(
            match context.platform().read_clipboard()? {
                ClipboardContent::Empty => "área de transferência vazia".into(),
                ClipboardContent::Concealed => "conteúdo sigiloso: não lido".into(),
                ClipboardContent::Text(text) => {
                    text.as_str().chars().take(self.max_chars).collect()
                }
            },
        ))
    }
}

fn default_chars() -> usize {
    4_000
}

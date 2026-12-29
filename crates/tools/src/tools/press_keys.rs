use serde::Deserialize;
use vereda_domain::{Hotkey, Key, ToolName};
use vereda_platform::InputAction;

use crate::args::require;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PressKeys {
    keys: Hotkey,
    #[serde(default = "once")]
    repeat: u8,
}

impl ToolHandler for PressKeys {
    const TOOL: ToolName = ToolName::PressKeys;

    fn validate(&self) -> Result<(), &'static str> {
        require((1..=20).contains(&self.repeat), "repeat vai de 1 a 20")?;
        // Repetir um destes fecharia ou enviaria também o que vier em seguida.
        let once_only = !self.keys.modifiers().is_empty()
            || matches!(self.keys.key(), Key::Enter | Key::Escape);
        require(
            self.repeat == 1 || !once_only,
            "não repita Enter, Escape nem atalhos com modificador",
        )
    }

    fn hotkey(&self) -> Option<Hotkey> {
        Some(self.keys)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        for _ in 0..self.repeat {
            context.send(&InputAction::Press(self.keys))?;
        }
        Ok(Outcome::changed())
    }
}

fn once() -> u8 {
    1
}

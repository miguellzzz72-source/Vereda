use serde::Deserialize;
use std::time::Duration;
use vereda_domain::{Hotkey, Modifier, ToolName};
use vereda_platform::{HeldKey, InputAction};

use crate::args::require;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HoldKey {
    key: HeldArg,
    ms: u64,
}

impl ToolHandler for HoldKey {
    const TOOL: ToolName = ToolName::HoldKey;

    fn validate(&self) -> Result<(), &'static str> {
        require((20..=5_000).contains(&self.ms), "ms vai de 20 a 5000")
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        let time = Duration::from_millis(self.ms);
        context.hold(
            &InputAction::KeyDown(self.key.0),
            &|| InputAction::KeyUp(self.key.0),
            || context.pause_in_front(time),
        )?;
        Ok(Outcome::changed())
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(try_from = "String")]
struct HeldArg(HeldKey);

impl TryFrom<String> for HeldArg {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let modifier = match text.to_ascii_lowercase().as_str() {
            "ctrl" => Some(Modifier::Ctrl),
            "alt" => Some(Modifier::Alt),
            "shift" => Some(Modifier::Shift),
            "meta" => Some(Modifier::Meta),
            _ => None,
        };
        if let Some(modifier) = modifier {
            return Ok(Self(HeldKey::Modifier(modifier)));
        }
        let single: Hotkey = text.parse().map_err(|_| "tecla desconhecida")?;
        require(single.modifiers().is_empty(), "segure uma tecla por vez")?;
        Ok(Self(HeldKey::Key(single.key())))
    }
}

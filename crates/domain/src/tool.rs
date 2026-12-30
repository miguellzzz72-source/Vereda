//! Catálogo fechado de ferramentas e níveis de risco.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

macro_rules! tool_names {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        /// Uma ferramenta que o agente pode pedir. Não há apelidos.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum ToolName {
            $(#[serde(rename = $name)] $variant),+
        }

        impl ToolName {
            pub const ALL: &'static [ToolName] = &[$(ToolName::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(ToolName::$variant => $name),+
                }
            }
        }
    };
}

tool_names! {
    Click => "click",
    TypeText => "type_text",
    SetToggle => "set_toggle",
    SelectOption => "select_option",
    PressKeys => "press_keys",
    HoldKey => "hold_key",
    Scroll => "scroll",
    Drag => "drag",
    Draw => "draw",
    ReadClipboard => "read_clipboard",
    WriteClipboard => "write_clipboard",
    CopyFiles => "copy_files",
    LaunchApp => "launch_app",
    OpenUrl => "open_url",
    OpenPath => "open_path",
    ListFiles => "list_files",
    ListWindows => "list_windows",
    ListTabs => "list_tabs",
    FocusTab => "focus_tab",
    ControlWindow => "control_window",
    CaptureScreen => "capture_screen",
    CaptureRegion => "capture_region",
    Wait => "wait",
    Inspect => "inspect",
    Chess => "chess",
    Finish => "finish",
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("ferramenta desconhecida")]
pub struct UnknownTool;

impl FromStr for ToolName {
    type Err = UnknownTool;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .copied()
            .find(|tool| tool.as_str() == text)
            .ok_or(UnknownTool)
    }
}

/// Quanto uma ação pode custar se for feita por engano.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskTier {
    /// Só observa.
    ReadOnly,
    /// Muda algo que dá para desfazer.
    Reversible,
    /// Envia, publica, paga ou apaga: exige autorização e nunca é repetida às cegas.
    Consequential,
}

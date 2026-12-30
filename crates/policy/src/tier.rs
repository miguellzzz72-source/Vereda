//! Nível de risco básico de cada ferramenta, antes de olhar para a tela.

use vereda_domain::{RiskTier, ToolName};

/// O piso de risco da ferramenta. Nada do que se observa depois o reduz.
///
/// Sem braço curinga: uma ferramenta nova não compila sem uma decisão aqui.
pub fn baseline_tier(tool: ToolName) -> RiskTier {
    match tool {
        ToolName::ReadClipboard
        | ToolName::ListFiles
        | ToolName::ListWindows
        | ToolName::ListTabs
        | ToolName::CaptureScreen
        | ToolName::CaptureRegion
        | ToolName::Wait
        | ToolName::Inspect
        | ToolName::Finish => RiskTier::ReadOnly,
        ToolName::Click
        | ToolName::TypeText
        | ToolName::SetToggle
        | ToolName::SelectOption
        | ToolName::PressKeys
        | ToolName::HoldKey
        | ToolName::Scroll
        | ToolName::Drag
        | ToolName::Draw
        | ToolName::WriteClipboard
        | ToolName::CopyFiles
        | ToolName::LaunchApp
        | ToolName::OpenUrl
        | ToolName::OpenPath
        | ToolName::FocusTab
        | ToolName::ControlWindow
        | ToolName::Chess => RiskTier::Reversible,
    }
}

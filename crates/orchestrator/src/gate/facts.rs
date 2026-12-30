//! O que o gate precisa saber de cada ferramenta. Sem braços curinga: uma
//! ferramenta nova não compila sem uma decisão em cada tabela.

use vereda_domain::ToolName;
use vereda_policy::{CallDetails, Place, TargetSpec};

/// Tipos de alvo que a ferramenta aceita. Um alvo mais vago que o necessário é
/// recusado, porque pularia a conferência do elemento.
pub(super) fn accepts(tool: ToolName, target: &TargetSpec) -> bool {
    use TargetSpec::{Desktop, Element, Focus, Point, Window};
    match tool {
        ToolName::Click | ToolName::Drag => matches!(target, Element { .. } | Point { .. }),
        ToolName::SetToggle | ToolName::SelectOption => matches!(target, Element { .. }),
        ToolName::TypeText => matches!(target, Element { .. } | Focus { .. }),
        ToolName::PressKeys | ToolName::HoldKey => matches!(target, Focus { .. }),
        ToolName::Draw => matches!(target, Point { .. }),
        ToolName::Scroll => {
            matches!(target, Element { .. } | Point { .. } | Window { .. })
        }
        ToolName::ControlWindow | ToolName::Chess => matches!(target, Window { .. }),
        // Com `paste`, precisam do foco; ver `CallDetails::pastes`.
        ToolName::WriteClipboard | ToolName::CopyFiles => {
            matches!(target, Focus { .. } | Desktop)
        }
        ToolName::FocusTab
        | ToolName::CaptureScreen
        | ToolName::CaptureRegion
        | ToolName::Inspect
        | ToolName::ListTabs => matches!(target, Window { .. } | Desktop),
        ToolName::ReadClipboard
        | ToolName::LaunchApp
        | ToolName::OpenUrl
        | ToolName::OpenPath
        | ToolName::ListFiles
        | ToolName::ListWindows
        | ToolName::Wait
        | ToolName::Finish => matches!(target, Desktop),
    }
}

/// O alvo é o elemento, ponto ou janela que os argumentos citam.
pub(super) fn is_target_of(details: &CallDetails, target: &TargetSpec) -> bool {
    let same_place = match (details.place, target) {
        (Some(Place::Element(id)), TargetSpec::Element { handle, .. }) => handle.id == id,
        (Some(Place::Point(point)), TargetSpec::Point { at, .. }) => *at == point,
        (Some(_), _) | (None, TargetSpec::Element { .. } | TargetSpec::Point { .. }) => false,
        (None, _) => true,
    };
    let same_window = details
        .window
        .is_none_or(|id| target.window().is_some_and(|window| window.id == id));
    let has_focus = !details.pastes || matches!(target, TargetSpec::Focus { .. });
    same_place && same_window && has_focus
}

/// `true` se a ferramenta lê ou muda a área de trabalho.
pub(super) fn touches_desktop(tool: ToolName) -> bool {
    match tool {
        ToolName::Wait | ToolName::Finish => false,
        ToolName::Click
        | ToolName::TypeText
        | ToolName::SetToggle
        | ToolName::SelectOption
        | ToolName::PressKeys
        | ToolName::HoldKey
        | ToolName::Scroll
        | ToolName::Chess
        | ToolName::Drag
        | ToolName::Draw
        | ToolName::ReadClipboard
        | ToolName::WriteClipboard
        | ToolName::CopyFiles
        | ToolName::LaunchApp
        | ToolName::OpenUrl
        | ToolName::OpenPath
        | ToolName::ListFiles
        | ToolName::ListWindows
        | ToolName::ListTabs
        | ToolName::FocusTab
        | ToolName::ControlWindow
        | ToolName::CaptureScreen
        | ToolName::CaptureRegion
        | ToolName::Inspect => true,
    }
}

/// `true` se depois dela o retrato da tela pode não valer mais.
pub(super) fn disturbs_screen(tool: ToolName) -> bool {
    match tool {
        ToolName::Click
        | ToolName::TypeText
        | ToolName::SetToggle
        | ToolName::SelectOption
        | ToolName::PressKeys
        | ToolName::HoldKey
        | ToolName::Scroll
        | ToolName::Chess
        | ToolName::Drag
        | ToolName::Draw
        | ToolName::LaunchApp
        | ToolName::OpenUrl
        | ToolName::OpenPath
        | ToolName::FocusTab
        | ToolName::ControlWindow
        // Podem colar na janela da frente.
        | ToolName::WriteClipboard
        | ToolName::CopyFiles
        // O tempo passa: a tela pode ter mudado.
        | ToolName::Wait => true,
        ToolName::ReadClipboard
        | ToolName::ListFiles
        | ToolName::ListWindows
        | ToolName::ListTabs
        | ToolName::CaptureScreen
        | ToolName::CaptureRegion
        | ToolName::Inspect
        | ToolName::Finish => false,
    }
}

/// Ferramentas cujos argumentos só endereçam um elemento: o mesmo botão pode
/// ganhar outro ID no retrato seguinte, então a repetição se reconhece por ele.
pub(super) fn is_addressed_by_element(tool: ToolName) -> bool {
    match tool {
        ToolName::Click | ToolName::SetToggle | ToolName::SelectOption => true,
        ToolName::TypeText
        | ToolName::PressKeys
        | ToolName::HoldKey
        | ToolName::Scroll
        | ToolName::Chess
        | ToolName::Drag
        | ToolName::Draw
        | ToolName::ReadClipboard
        | ToolName::WriteClipboard
        | ToolName::CopyFiles
        | ToolName::LaunchApp
        | ToolName::OpenUrl
        | ToolName::OpenPath
        | ToolName::ListFiles
        | ToolName::ListWindows
        | ToolName::ListTabs
        | ToolName::FocusTab
        | ToolName::ControlWindow
        | ToolName::CaptureScreen
        | ToolName::CaptureRegion
        | ToolName::Wait
        | ToolName::Inspect
        | ToolName::Finish => false,
    }
}

//! Um arquivo por ferramenta, e o que mais de uma delas faz.

use vereda_domain::{Hotkey, Key, Modifier, Modifiers};
use vereda_platform::{CaptureTarget, InputAction};

use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::{Decoder, entry};
use crate::observed::Outcome;

mod capture_region;
mod capture_screen;
mod chess;
mod click;
mod control_window;
mod copy_files;
mod drag;
mod draw;
mod finish;
mod focus_tab;
mod hold_key;
mod inspect;
mod launch_app;
mod list_files;
mod list_tabs;
mod list_windows;
mod open_path;
mod open_url;
mod press_keys;
mod read_clipboard;
mod scroll;
mod select_option;
mod set_toggle;
mod type_text;
mod wait;
mod write_clipboard;

pub(crate) const REGISTRY: &[(vereda_domain::ToolName, Decoder)] = &[
    entry::<capture_region::CaptureRegion>(),
    entry::<capture_screen::CaptureScreen>(),
    entry::<chess::Chess>(),
    entry::<click::Click>(),
    entry::<control_window::ControlWindow>(),
    entry::<copy_files::CopyFiles>(),
    entry::<drag::Drag>(),
    entry::<draw::Draw>(),
    entry::<finish::Finish>(),
    entry::<focus_tab::FocusTab>(),
    entry::<hold_key::HoldKey>(),
    entry::<inspect::Inspect>(),
    entry::<launch_app::LaunchApp>(),
    entry::<list_files::ListFiles>(),
    entry::<list_tabs::ListTabs>(),
    entry::<list_windows::ListWindows>(),
    entry::<open_path::OpenPath>(),
    entry::<open_url::OpenUrl>(),
    entry::<press_keys::PressKeys>(),
    entry::<read_clipboard::ReadClipboard>(),
    entry::<scroll::Scroll>(),
    entry::<select_option::SelectOption>(),
    entry::<set_toggle::SetToggle>(),
    entry::<type_text::TypeText>(),
    entry::<wait::Wait>(),
    entry::<write_clipboard::WriteClipboard>(),
];

/// Aperta o atalho de colar do sistema.
fn paste(context: &ToolContext<'_>) -> Result<(), ToolError> {
    let mut modifiers = Modifiers::default();
    match context.platform().primary_modifier() {
        Modifier::Meta => modifiers.meta = true,
        _ => modifiers.ctrl = true,
    }
    let hotkey = Hotkey::new(modifiers, Key::Char('v')).map_err(|_| ToolError::Unsupported)?;
    context.send(&InputAction::Press(hotkey))
}

fn capture(context: &ToolContext<'_>, target: CaptureTarget) -> Result<Outcome, ToolError> {
    if !context.host().may_send_screenshots() {
        return Err(ToolError::SharingDisabled);
    }
    let frame = context.platform().capture(target)?;
    Ok(Outcome {
        image: Some(frame),
        ..Outcome::read(String::new())
    })
}

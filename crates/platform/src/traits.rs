//! Um trait por capacidade, para cada parte do app pedir só o que usa.

use vereda_domain::{
    ElementAction, ElementHandle, UiNode, UiSnapshot, WindowId, WindowIdentity, WindowInfo,
};

use crate::error::PlatformError;
use crate::input::{CaptureTarget, Frame, InputAction, LaunchTarget, PermissionReport};

pub trait WindowManager {
    fn windows(&self) -> Result<Vec<WindowInfo>, PlatformError>;
    fn foreground_window(&self) -> Result<Option<WindowInfo>, PlatformError>;
    fn focus_window(&self, target: &WindowIdentity) -> Result<(), PlatformError>;
}

pub trait Accessibility {
    fn ui_tree(&self, window: WindowId) -> Result<UiSnapshot, PlatformError>;
    fn focused_element(&self) -> Result<Option<UiNode>, PlatformError>;
    fn invoke(&self, target: &ElementHandle, action: &ElementAction) -> Result<(), PlatformError>;
}

pub trait InputSynth {
    fn send(&self, action: &InputAction) -> Result<(), PlatformError>;
    /// Parada de emergência: solta todas as teclas e botões que o agente segura.
    fn release_all(&self) -> Result<(), PlatformError>;
}

pub trait Screen {
    fn capture(&self, target: CaptureTarget) -> Result<Frame, PlatformError>;
}

pub trait Clipboard {
    fn read_text(&self) -> Result<Option<String>, PlatformError>;
    fn write_text(&self, text: &str) -> Result<(), PlatformError>;
}

pub trait Launcher {
    fn launch(&self, target: &LaunchTarget) -> Result<(), PlatformError>;
}

pub trait Permissions {
    fn permissions(&self) -> PermissionReport;
}

/// Tudo o que um backend de desktop oferece.
pub trait DesktopPlatform:
    WindowManager
    + Accessibility
    + InputSynth
    + Screen
    + Clipboard
    + Launcher
    + Permissions
    + Send
    + Sync
{
}

impl<T> DesktopPlatform for T where
    T: WindowManager
        + Accessibility
        + InputSynth
        + Screen
        + Clipboard
        + Launcher
        + Permissions
        + Send
        + Sync
{
}

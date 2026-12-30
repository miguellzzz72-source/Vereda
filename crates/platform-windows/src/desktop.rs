//! O backend completo: liga cada trait à parte que o implementa.

use std::fmt;
use std::path::{Path, PathBuf};

use vereda_domain::{
    ElementAction, ElementHandle, Exclusions, Point, UiNode, UiSnapshot, WindowId, WindowIdentity,
    WindowInfo,
};
use vereda_platform::{
    Accessibility, BrowserTab, CaptureTarget, Clipboard, ClipboardContent, FileEntry, Files, Frame,
    InputAction, InputSynth, LaunchTarget, Launcher, MouseButton, PermissionReport, Permissions,
    PlatformError, Screen, Tabs, WindowManager, WindowOp,
};

use crate::dpi::PhysicalPixels;
use crate::input::Synth;
use crate::uia::{self, Uia};
use crate::{capture, clipboard, files, launch, permissions, window};

/// Área de trabalho do Windows. Use sempre dentro de `Shielded`.
///
/// Ao ser descartada, solta tudo o que o agente ainda segura.
pub struct WindowsDesktop {
    uia: Uia,
    synth: Synth,
    /// Só para abrir apps: um atalho pode levar a um programa excluído, e apenas o
    /// backend sabe aonde ele leva.
    exclusions: Exclusions,
}

impl fmt::Debug for WindowsDesktop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WindowsDesktop").finish_non_exhaustive()
    }
}

impl WindowsDesktop {
    /// `exclusions` deve ser a mesma lista entregue a `Shielded`.
    pub fn new(exclusions: Exclusions) -> Self {
        Self {
            uia: Uia::default(),
            synth: Synth::default(),
            exclusions,
        }
    }

    /// Fechar um navegador fecha todas as abas. Se não dá para contá-las, recusa.
    fn allow_close(&self, target: &WindowIdentity) -> Result<(), PlatformError> {
        if !uia::is_browser(&target.process_name) {
            return Ok(());
        }
        match self.uia.count_tabs(target.id)? {
            Some(1) => Ok(()),
            Some(tabs) => Err(PlatformError::AmbiguousClose { tabs }),
            None => Err(PlatformError::UnsupportedAction),
        }
    }

    /// Onde a ação solta conteúdo com o ponteiro.
    fn drops_at(action: &InputAction) -> Option<Point> {
        match action {
            InputAction::Drag { to, .. } => Some(*to),
            InputAction::Click { at, button, .. } | InputAction::ButtonDown { at, button }
                if *button == MouseButton::Middle =>
            {
                Some(*at)
            }
            _ => None,
        }
    }
}

impl WindowManager for WindowsDesktop {
    fn windows(&self) -> Result<Vec<WindowInfo>, PlatformError> {
        let _pixels = PhysicalPixels::enter();
        window::list()
    }

    fn foreground_window(&self) -> Result<Option<WindowInfo>, PlatformError> {
        let _pixels = PhysicalPixels::enter();
        Ok(window::foreground().and_then(window::describe))
    }

    fn window_at(&self, point: Point) -> Result<Option<WindowIdentity>, PlatformError> {
        let _pixels = PhysicalPixels::enter();
        window::identity_at(point)
    }

    fn focus_window(&self, target: &WindowIdentity) -> Result<(), PlatformError> {
        window::focus(target)
    }

    fn control_window(&self, target: &WindowIdentity, op: WindowOp) -> Result<(), PlatformError> {
        let _pixels = PhysicalPixels::enter();
        if op == WindowOp::Close {
            self.allow_close(target)?;
        }
        window::control(target, op)
    }
}

impl Accessibility for WindowsDesktop {
    fn ui_tree(&self, window: WindowId) -> Result<UiSnapshot, PlatformError> {
        self.uia.tree(window)
    }

    fn focused_element(&self) -> Result<Option<UiNode>, PlatformError> {
        self.uia.focused()
    }

    fn invoke(&self, target: &ElementHandle, action: &ElementAction) -> Result<(), PlatformError> {
        self.uia.invoke(target, action)
    }
}

impl InputSynth for WindowsDesktop {
    fn send(&self, action: &InputAction) -> Result<(), PlatformError> {
        let _pixels = PhysicalPixels::enter();
        if let Some(point) = Self::drops_at(action)
            && self.uia.is_protected_at(point)?
        {
            return Err(PlatformError::ProtectedField);
        }
        self.synth.send(action)
    }

    fn release_all(&self) -> Result<(), PlatformError> {
        let _pixels = PhysicalPixels::enter();
        self.synth.release_all()
    }
}

impl Screen for WindowsDesktop {
    fn capture(&self, target: CaptureTarget) -> Result<Frame, PlatformError> {
        let _pixels = PhysicalPixels::enter();
        capture::capture(target)
    }
}

impl Clipboard for WindowsDesktop {
    fn read_clipboard(&self) -> Result<ClipboardContent, PlatformError> {
        clipboard::read()
    }

    fn write_text(&self, text: &str) -> Result<(), PlatformError> {
        clipboard::write_text(text)
    }

    fn write_files(&self, paths: &[PathBuf]) -> Result<(), PlatformError> {
        clipboard::write_files(paths)
    }
}

impl Launcher for WindowsDesktop {
    fn launch(&self, target: &LaunchTarget) -> Result<(), PlatformError> {
        launch::launch(target, &self.exclusions)
    }
}

impl Files for WindowsDesktop {
    fn list_files(
        &self,
        folder: &Path,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<FileEntry>, PlatformError> {
        files::list(folder, query, limit)
    }
}

impl Tabs for WindowsDesktop {
    fn list_tabs(&self) -> Result<Vec<BrowserTab>, PlatformError> {
        let _pixels = PhysicalPixels::enter();
        let mut browsers = window::list()?;
        browsers.retain(|w| uia::is_browser(&w.identity.process_name) && !w.title.is_empty());
        if browsers.is_empty() {
            return Ok(Vec::new());
        }
        self.uia.tabs(browsers)
    }

    /// Mostra a aba: escolhe-a e traz a janela dela para a frente.
    fn focus_tab(&self, id: u64) -> Result<(), PlatformError> {
        let _pixels = PhysicalPixels::enter();
        let id = self.uia.select_tab(id)?;
        let window = window::handle_of(id).and_then(window::identity);
        window::focus(&window.ok_or(PlatformError::WindowNotFound)?)
    }
}

impl Permissions for WindowsDesktop {
    fn permissions(&self) -> PermissionReport {
        permissions::report(self.uia.is_available())
    }
}

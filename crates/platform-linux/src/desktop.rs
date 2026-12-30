//! O backend completo: liga cada trait à parte que o implementa.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use vereda_domain::{
    ElementAction, ElementHandle, Exclusions, Point, UiNode, UiSnapshot, WindowId, WindowIdentity,
    WindowInfo,
};
use vereda_platform::{
    Accessibility, BrowserTab, CaptureTarget, Clipboard, ClipboardContent, FileEntry, Files, Frame,
    InputAction, InputSynth, LaunchTarget, Launcher, MouseButton, PermissionReport, Permissions,
    PlatformError, Screen, Tabs, WindowManager, WindowOp,
};
use x11rb::protocol::{res, xtest};

use crate::a11y::is_browser;
use crate::atspi::Atspi;
use crate::display::{Display, backend, lost};
use crate::input::Synth;
use crate::{capture, clipboard, files, launch, window};

/// Área de trabalho do Linux com X11. Use sempre dentro de `Shielded`.
///
/// Ao ser descartada, solta tudo o que o agente ainda segura.
pub struct LinuxDesktop {
    display: Arc<Display>,
    atspi: Atspi,
    synth: Synth,
    exclusions: Exclusions,
}

impl fmt::Debug for LinuxDesktop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinuxDesktop").finish_non_exhaustive()
    }
}

impl LinuxDesktop {
    /// `exclusions` deve ser a mesma lista entregue a `Shielded`.
    pub fn new(exclusions: Exclusions) -> Result<Self, PlatformError> {
        let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        if is_set("WAYLAND_DISPLAY") {
            return Err(backend(
                "esta sessão usa Wayland, que não deixa um programa controlar os outros; \
                 entre de novo escolhendo a sessão X11 (Xorg)",
            ));
        }
        let display = Arc::new(Display::open()?);
        // Sem a XRes não se sabe de quem é uma janela; sem a XTEST não se digita.
        let conn = &display.conn;
        res::query_version(conn, 1, 2)
            .map_err(lost)?
            .reply()
            .map_err(lost)?;
        xtest::get_version(conn, 2, 2)
            .map_err(lost)?
            .reply()
            .map_err(lost)?;
        Ok(Self {
            atspi: Atspi::new(Arc::clone(&display)),
            synth: Synth::new(Arc::clone(&display)),
            display,
            exclusions,
        })
    }

    /// Fechar um navegador fecha todas as abas. Se não dá para contá-las, recusa.
    fn allow_close(&self, target: &WindowIdentity) -> Result<(), PlatformError> {
        if !is_browser(&target.process_name) {
            return Ok(());
        }
        match self.atspi.count_tabs(target.id) {
            Some(1) => Ok(()),
            Some(tabs) => Err(PlatformError::AmbiguousClose { tabs }),
            None => Err(PlatformError::UnsupportedAction),
        }
    }

    /// Onde a ação solta ou cola conteúdo com o ponteiro.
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

impl WindowManager for LinuxDesktop {
    fn windows(&self) -> Result<Vec<WindowInfo>, PlatformError> {
        Ok(window::list(&self.display))
    }

    fn foreground_window(&self) -> Result<Option<WindowInfo>, PlatformError> {
        let front = window::foreground(&self.display);
        Ok(front.and_then(|front| window::describe(&self.display, front)))
    }

    fn window_at(&self, point: Point) -> Result<Option<WindowIdentity>, PlatformError> {
        window::at(&self.display, point)
    }

    fn focus_window(&self, target: &WindowIdentity) -> Result<(), PlatformError> {
        window::focus(&self.display, target)
    }

    fn control_window(&self, target: &WindowIdentity, op: WindowOp) -> Result<(), PlatformError> {
        if op == WindowOp::Close {
            self.allow_close(target)?;
        }
        window::control(&self.display, target, op)
    }
}

impl Accessibility for LinuxDesktop {
    fn ui_tree(&self, window: WindowId) -> Result<UiSnapshot, PlatformError> {
        self.atspi.tree(window)
    }

    fn focused_element(&self) -> Result<Option<UiNode>, PlatformError> {
        self.atspi.focused()
    }

    fn invoke(&self, target: &ElementHandle, action: &ElementAction) -> Result<(), PlatformError> {
        self.atspi.invoke(target, action)
    }
}

impl InputSynth for LinuxDesktop {
    fn send(&self, action: &InputAction) -> Result<(), PlatformError> {
        if let Some(point) = Self::drops_at(action) {
            let target = window::at(&self.display, point)?;
            let target = target.ok_or(PlatformError::UnknownTarget)?;
            if self.atspi.is_protected_at(target.id, point) {
                return Err(PlatformError::ProtectedField);
            }
        }
        self.synth.send(action)
    }

    fn release_all(&self) -> Result<(), PlatformError> {
        self.synth.release_all()
    }
}

impl Screen for LinuxDesktop {
    fn capture(&self, target: CaptureTarget) -> Result<Frame, PlatformError> {
        capture::capture(&self.display, target)
    }
}

impl Clipboard for LinuxDesktop {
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

impl Launcher for LinuxDesktop {
    fn launch(&self, target: &LaunchTarget) -> Result<(), PlatformError> {
        launch::launch(target, &self.exclusions)
    }
}

impl Files for LinuxDesktop {
    fn list_files(
        &self,
        folder: &Path,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<FileEntry>, PlatformError> {
        files::list(folder, query, limit)
    }
}

impl Tabs for LinuxDesktop {
    fn list_tabs(&self) -> Result<Vec<BrowserTab>, PlatformError> {
        Ok(self.atspi.tabs())
    }

    /// Mostra a aba: escolhe-a e traz a janela dela para a frente.
    fn focus_tab(&self, id: u64) -> Result<(), PlatformError> {
        let window = self.atspi.select_tab(id)?;
        let handle = window::handle_of(window).ok_or(PlatformError::WindowNotFound)?;
        window::focus(&self.display, &window::identity(&self.display, handle))
    }
}

impl Permissions for LinuxDesktop {
    /// No X11 não há permissões por programa: o que se confere é se cada parte responde.
    fn permissions(&self) -> PermissionReport {
        PermissionReport {
            accessibility: self.atspi.is_available(),
            screen_capture: true,
            input: true,
            microphone: true,
        }
    }
}

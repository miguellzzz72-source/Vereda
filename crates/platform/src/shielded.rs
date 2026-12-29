//! Proteção aplicada sobre qualquer backend, num lugar só.
//!
//! Apps excluídos não são lidos, capturados, focados, abertos nem tocados.
//! Campos de senha não têm o valor lido e não recebem texto. O backend fica
//! privado: não há como contornar a proteção a partir daqui.
//!
//! Sem a ordem de empilhamento das janelas, um clique sobre a área de uma janela
//! excluída é recusado mesmo que ela esteja atrás. Falhar fechado é proposital.

use std::path::Path;

use vereda_domain::{
    ElementAction, ElementHandle, Exclusions, Point, UiNode, UiSnapshot, WindowId, WindowIdentity,
    WindowInfo,
};

use crate::error::PlatformError;
use crate::input::{CaptureTarget, Frame, InputAction, LaunchTarget, PermissionReport};
use crate::traits::{
    Accessibility, Clipboard, DesktopPlatform, InputSynth, Launcher, Permissions, Screen,
    WindowManager,
};

#[derive(Debug)]
pub struct Shielded<P> {
    inner: P,
    exclusions: Exclusions,
}

impl<P: DesktopPlatform> Shielded<P> {
    pub fn new(inner: P, exclusions: Exclusions) -> Self {
        Self { inner, exclusions }
    }

    /// Processo desconhecido não é confiável: pode ser um cofre com privilégio elevado.
    fn refuse(&self, process: &str) -> Result<(), PlatformError> {
        if process.trim().is_empty() {
            return Err(PlatformError::UnknownProcess);
        }
        if self.exclusions.matches(process) {
            return Err(PlatformError::Excluded {
                process: process.to_owned(),
            });
        }
        Ok(())
    }

    fn allow_window(&self, id: WindowId) -> Result<(), PlatformError> {
        let window = self
            .inner
            .windows()?
            .into_iter()
            .find(|w| w.identity.id == id)
            .ok_or(PlatformError::WindowNotFound)?;
        self.refuse(&window.identity.process_name)
    }

    fn allow_foreground(&self) -> Result<(), PlatformError> {
        match self.inner.foreground_window()? {
            Some(window) => self.refuse(&window.identity.process_name),
            None => Ok(()),
        }
    }

    /// Recusa se alguma janela excluída visível satisfaz `hit`.
    fn refuse_visible(&self, hit: impl Fn(&WindowInfo) -> bool) -> Result<(), PlatformError> {
        for window in self.inner.windows()? {
            if !window.minimized && hit(&window) {
                self.refuse(&window.identity.process_name)?;
            }
        }
        Ok(())
    }

    fn allow_points(&self, points: &[Point]) -> Result<(), PlatformError> {
        if points.is_empty() {
            return Ok(());
        }
        self.refuse_visible(|w| points.iter().any(|p| w.bounds.contains(*p)))
    }

    fn hide_title(&self, mut window: WindowInfo) -> WindowInfo {
        if self.refuse(&window.identity.process_name).is_err() {
            window.title.clear();
        }
        window
    }
}

fn redact(mut node: UiNode) -> UiNode {
    if node.state.protected {
        node.value = None;
    }
    node
}

impl<P: DesktopPlatform> WindowManager for Shielded<P> {
    fn windows(&self) -> Result<Vec<WindowInfo>, PlatformError> {
        let windows = self.inner.windows()?;
        Ok(windows.into_iter().map(|w| self.hide_title(w)).collect())
    }

    fn foreground_window(&self) -> Result<Option<WindowInfo>, PlatformError> {
        let window = self.inner.foreground_window()?;
        Ok(window.map(|w| self.hide_title(w)))
    }

    fn focus_window(&self, target: &WindowIdentity) -> Result<(), PlatformError> {
        self.allow_window(target.id)?;
        self.inner.focus_window(target)
    }
}

impl<P: DesktopPlatform> Accessibility for Shielded<P> {
    fn ui_tree(&self, window: WindowId) -> Result<UiSnapshot, PlatformError> {
        self.allow_window(window)?;
        let mut snapshot = self.inner.ui_tree(window)?;
        self.refuse(&snapshot.window.identity.process_name)?;
        snapshot.nodes = snapshot.nodes.into_iter().map(redact).collect();
        Ok(snapshot)
    }

    fn focused_element(&self) -> Result<Option<UiNode>, PlatformError> {
        self.allow_foreground()?;
        Ok(self.inner.focused_element()?.map(redact))
    }

    fn invoke(&self, target: &ElementHandle, action: &ElementAction) -> Result<(), PlatformError> {
        self.allow_window(target.window)?;
        // Pressionar só dá foco; o resto altera o conteúdo do campo.
        if *action != ElementAction::Press {
            let tree = self.inner.ui_tree(target.window)?;
            if tree.generation != target.generation {
                return Err(PlatformError::StaleElement);
            }
            let node = tree
                .nodes
                .iter()
                .find(|n| n.id == target.id)
                .ok_or(PlatformError::ElementNotFound)?;
            if node.state.protected {
                return Err(PlatformError::ProtectedField);
            }
        }
        self.inner.invoke(target, action)
    }
}

impl<P: DesktopPlatform> InputSynth for Shielded<P> {
    fn send(&self, action: &InputAction) -> Result<(), PlatformError> {
        if !action.is_release() {
            self.allow_foreground()?;
            self.allow_points(&action.points())?;
            let protected = action.writes_to_focus()
                && self
                    .inner
                    .focused_element()?
                    .is_some_and(|node| node.state.protected);
            if protected {
                return Err(PlatformError::ProtectedField);
            }
        }
        self.inner.send(action)
    }

    fn release_all(&self) -> Result<(), PlatformError> {
        self.inner.release_all()
    }
}

impl<P: DesktopPlatform> Screen for Shielded<P> {
    fn capture(&self, target: CaptureTarget) -> Result<Frame, PlatformError> {
        match target {
            CaptureTarget::Window(id) => self.allow_window(id)?,
            // Tela e região podem mostrar qualquer janela visível.
            CaptureTarget::Screen | CaptureTarget::Region(_) => self.refuse_visible(|_| true)?,
        }
        self.inner.capture(target)
    }
}

impl<P: DesktopPlatform> Clipboard for Shielded<P> {
    fn read_text(&self) -> Result<Option<String>, PlatformError> {
        self.inner.read_text()
    }

    fn write_text(&self, text: &str) -> Result<(), PlatformError> {
        self.inner.write_text(text)
    }
}

impl<P: DesktopPlatform> Launcher for Shielded<P> {
    fn launch(&self, target: &LaunchTarget) -> Result<(), PlatformError> {
        let file_name = |path: &Path| path.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        match target {
            LaunchTarget::App(name) => {
                let file = file_name(Path::new(name));
                self.refuse(file.as_deref().unwrap_or(name))?;
            }
            // A raiz de um disco não tem nome de arquivo e não é um app.
            LaunchTarget::Path(path) => {
                if let Some(file) = file_name(path) {
                    self.refuse(&file)?;
                }
            }
            LaunchTarget::Url(_) => {}
        }
        self.inner.launch(target)
    }
}

impl<P: DesktopPlatform> Permissions for Shielded<P> {
    fn permissions(&self) -> PermissionReport {
        self.inner.permissions()
    }
}

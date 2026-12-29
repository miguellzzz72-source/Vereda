//! Proteção aplicada sobre qualquer backend, num lugar só.
//!
//! Apps excluídos não são lidos, capturados, focados, abertos nem tocados.
//! Campos de senha não têm o valor lido e não recebem texto. O backend fica
//! privado: não há como contornar a proteção a partir daqui.
//!
//! Um clique sobre a área de uma janela excluída é recusado mesmo que ela esteja
//! atrás. Falhar fechado é proposital.
//!
//! O agente também não age nas janelas do próprio Vereda: poderia autorizar a si
//! mesmo. Elas podem ser capturadas, porque o HUD fica sempre visível.

use std::path::{Path, PathBuf};

use vereda_domain::{
    ElementAction, ElementHandle, Exclusions, Modifier, Point, UiNode, UiSnapshot, WindowId,
    WindowIdentity, WindowInfo,
};

use crate::desktop::{BrowserTab, ClipboardContent, FileEntry, WindowOp, is_network_path};
use crate::error::PlatformError;
use crate::input::{CaptureTarget, Frame, InputAction, LaunchTarget, PermissionReport};
use crate::traits::{
    Accessibility, Clipboard, DesktopPlatform, Files, InputSynth, Launcher, Permissions, Screen,
    Tabs, WindowManager,
};

#[derive(Debug)]
pub struct Shielded<P> {
    inner: P,
    exclusions: Exclusions,
    /// Modo restrito: o único app permitido.
    only: Option<Exclusions>,
}

impl<P: DesktopPlatform> Shielded<P> {
    pub fn new(inner: P, exclusions: Exclusions) -> Self {
        Self {
            inner,
            exclusions,
            only: None,
        }
    }

    /// Restringe tudo a um único app. Os outros passam a ser tratados como
    /// excluídos, e o que não pertence a uma janela (arquivos, endereços e área
    /// de transferência) fica indisponível.
    #[must_use]
    pub fn confined_to(mut self, process_name: &str) -> Self {
        self.only = Some(Exclusions::empty().with_app(process_name));
        self
    }

    fn allow_unbound(&self) -> Result<(), PlatformError> {
        self.only
            .is_none()
            .then_some(())
            .ok_or(PlatformError::Confined)
    }

    /// Processo desconhecido não é confiável: pode ser um cofre com privilégio elevado.
    fn refuse(&self, process: &str) -> Result<(), PlatformError> {
        self.refuse_forbidden(process)?;
        match &self.only {
            Some(only) if !only.matches(process) => Err(excluded(process)),
            _ => Ok(()),
        }
    }

    /// O que nunca se toca, restrito ou não: desconhecidos e a lista de exclusão.
    fn refuse_forbidden(&self, process: &str) -> Result<(), PlatformError> {
        if process.trim().is_empty() {
            return Err(PlatformError::UnknownProcess);
        }
        if self.exclusions.matches(process) {
            return Err(excluded(process));
        }
        Ok(())
    }

    fn allow_window(&self, id: WindowId) -> Result<WindowIdentity, PlatformError> {
        let window = self
            .inner
            .windows()?
            .into_iter()
            .find(|w| w.identity.id == id)
            .ok_or(PlatformError::WindowNotFound)?;
        self.refuse(&window.identity.process_name)?;
        Ok(window.identity)
    }

    /// Janela em que se pode agir, e não só ler.
    fn allow_control(&self, id: WindowId) -> Result<(), PlatformError> {
        refuse_own(&self.allow_window(id)?)
    }

    fn allow_foreground(&self) -> Result<WindowIdentity, PlatformError> {
        let front = self.inner.foreground_window()?;
        let front = front.ok_or(PlatformError::NoForeground)?.identity;
        self.refuse(&front.process_name)?;
        Ok(front)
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
        // Área sobreposta a um cofre é recusada mesmo que ele esteja atrás. Já o
        // modo restrito olha só quem recebe o ponteiro: sempre há janelas de
        // outros programas por trás.
        for window in self.inner.windows()? {
            let hit = points.iter().any(|p| window.bounds.contains(*p));
            if !window.minimized && hit {
                self.refuse_forbidden(&window.identity.process_name)?;
            }
        }
        points.iter().try_for_each(|point| {
            let top = self.inner.window_at(*point)?;
            let top = top.ok_or(PlatformError::UnknownTarget)?;
            self.refuse(&top.process_name)?;
            refuse_own(&top)
        })
    }

    fn is_protected_at(&self, point: Point) -> Result<bool, PlatformError> {
        let top = self.inner.window_at(point)?;
        let top = top.ok_or(PlatformError::UnknownTarget)?;
        let tree = self.inner.ui_tree(top.id)?;
        let hit = |n: &UiNode| n.state.protected && n.bounds.contains(point);
        Ok(tree.nodes.iter().any(hit))
    }

    /// Campo de senha não recebe texto; campo desconhecido, só navegação.
    fn allow_focus(&self, action: &InputAction) -> Result<(), PlatformError> {
        if !action.writes_to_focus() {
            return Ok(());
        }
        match self.inner.focused_element()? {
            Some(node) if node.state.protected => Err(PlatformError::ProtectedField),
            None if action.needs_known_focus() => Err(PlatformError::UnknownFocus),
            _ => Ok(()),
        }
    }

    fn allow_capture(&self, target: CaptureTarget) -> Result<(), PlatformError> {
        match target {
            CaptureTarget::Window(id) => self.allow_window(id).map(drop),
            // Tela e região podem mostrar qualquer janela visível.
            CaptureTarget::Screen | CaptureTarget::Region(_) => self.refuse_visible(|_| true),
        }
    }

    fn hide_title(&self, mut window: WindowInfo) -> WindowInfo {
        if self.refuse(&window.identity.process_name).is_err() {
            window.title.clear();
        }
        window
    }
}

/// Janela do próprio Vereda, como a que pede autorização ao usuário.
fn refuse_own(window: &WindowIdentity) -> Result<(), PlatformError> {
    let name = window.process_name.trim().to_lowercase();
    let own = window.process_id == std::process::id() || name.starts_with("vereda");
    (!own).then_some(()).ok_or(PlatformError::OwnWindow)
}

fn refuse_network(path: &Path) -> Result<(), PlatformError> {
    (!is_network_path(path))
        .then_some(())
        .ok_or(PlatformError::NetworkPath)
}

fn redact(mut node: UiNode) -> UiNode {
    if node.state.protected {
        node.value = None;
    }
    node
}

fn excluded(process: &str) -> PlatformError {
    PlatformError::Excluded {
        process: process.to_owned(),
    }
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

    fn window_at(&self, point: Point) -> Result<Option<WindowIdentity>, PlatformError> {
        self.inner.window_at(point)
    }

    fn focus_window(&self, target: &WindowIdentity) -> Result<(), PlatformError> {
        self.allow_control(target.id)?;
        self.inner.focus_window(target)
    }

    fn control_window(&self, target: &WindowIdentity, op: WindowOp) -> Result<(), PlatformError> {
        self.allow_control(target.id)?;
        if op == WindowOp::Close {
            let all = self.inner.list_tabs()?;
            let tabs = all.iter().filter(|t| t.window == target.id).count();
            if tabs > 1 {
                return Err(PlatformError::AmbiguousClose { tabs });
            }
        }
        self.inner.control_window(target, op)
    }
}

impl<P: DesktopPlatform> Accessibility for Shielded<P> {
    fn ui_tree(&self, window: WindowId) -> Result<UiSnapshot, PlatformError> {
        let before = self.allow_window(window)?;
        let mut snapshot = self.inner.ui_tree(window)?;
        self.refuse(&snapshot.window.identity.process_name)?;
        // O sistema pode dar o mesmo número a outra janela.
        if !snapshot.window.identity.is_same_window(&before) {
            return Err(PlatformError::WindowNotFound);
        }
        snapshot.nodes = snapshot.nodes.into_iter().map(redact).collect();
        Ok(snapshot)
    }

    fn focused_element(&self) -> Result<Option<UiNode>, PlatformError> {
        let before = match self.allow_foreground() {
            Err(PlatformError::NoForeground) => return Ok(None),
            front => front?,
        };
        let node = self.inner.focused_element()?;
        // Se a frente mudou no meio, não se sabe de que janela é o elemento.
        let same = self.allow_foreground()?.is_same_window(&before);
        Ok(node.filter(|_| same).map(redact))
    }

    fn invoke(&self, target: &ElementHandle, action: &ElementAction) -> Result<(), PlatformError> {
        self.allow_control(target.window)?;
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
            refuse_own(&self.allow_foreground()?)?;
            self.allow_points(&action.points())?;
            if action.has_control_character() {
                return Err(PlatformError::ControlCharacter);
            }
            if let Some(point) = action.drops_at()
                && self.is_protected_at(point)?
            {
                return Err(PlatformError::ProtectedField);
            }
            self.allow_focus(action)?;
        }
        self.inner.send(action)
    }

    fn release_all(&self) -> Result<(), PlatformError> {
        self.inner.release_all()
    }

    fn primary_modifier(&self) -> Modifier {
        self.inner.primary_modifier()
    }
}

impl<P: DesktopPlatform> Screen for Shielded<P> {
    fn capture(&self, target: CaptureTarget) -> Result<Frame, PlatformError> {
        self.allow_capture(target)?;
        let frame = self.inner.capture(target)?;
        // Um cofre pode ter aparecido durante a captura: a imagem é descartada.
        self.allow_capture(target)?;
        Ok(frame)
    }
}

impl<P: DesktopPlatform> Clipboard for Shielded<P> {
    fn read_clipboard(&self) -> Result<ClipboardContent, PlatformError> {
        self.allow_unbound()?;
        self.allow_foreground()?;
        self.inner.read_clipboard()
    }

    fn write_text(&self, text: &str) -> Result<(), PlatformError> {
        self.allow_unbound()?;
        self.inner.write_text(text)
    }

    fn write_files(&self, paths: &[PathBuf]) -> Result<(), PlatformError> {
        self.allow_unbound()?;
        paths.iter().try_for_each(|path| refuse_network(path))?;
        self.inner.write_files(paths)
    }
}

impl<P: DesktopPlatform> Launcher for Shielded<P> {
    fn launch(&self, target: &LaunchTarget) -> Result<(), PlatformError> {
        let last = |text: &str| {
            let end = text.trim_end_matches(['/', '\\']);
            end.rsplit(['/', '\\']).next().unwrap_or(end).to_owned()
        };
        if !matches!(target, LaunchTarget::App(_)) {
            self.allow_unbound()?;
        }
        match target {
            LaunchTarget::App(name) => {
                refuse_network(Path::new(name))?;
                self.refuse(&last(name))?;
            }
            LaunchTarget::Path(path) => {
                refuse_network(path)?;
                let file = last(&path.to_string_lossy());
                // A raiz de um disco não tem nome de arquivo e não é um app.
                if !file.is_empty() {
                    self.refuse(&file)?;
                }
            }
            LaunchTarget::Url(_) => {}
        }
        self.inner.launch(target)
    }
}

impl<P: DesktopPlatform> Files for Shielded<P> {
    fn list_files(
        &self,
        folder: &Path,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<FileEntry>, PlatformError> {
        self.allow_unbound()?;
        refuse_network(folder)?;
        self.inner.list_files(folder, query, limit)
    }
}

impl<P: DesktopPlatform> Tabs for Shielded<P> {
    fn list_tabs(&self) -> Result<Vec<BrowserTab>, PlatformError> {
        let mut tabs = self.inner.list_tabs()?;
        let windows = self.inner.windows()?;
        // Aba de janela excluída ou desconhecida não aparece.
        tabs.retain(|tab| {
            let window = windows.iter().find(|w| w.identity.id == tab.window);
            window.is_some_and(|w| self.refuse(&w.identity.process_name).is_ok())
        });
        Ok(tabs)
    }

    fn focus_tab(&self, id: u64) -> Result<(), PlatformError> {
        let tabs = self.inner.list_tabs()?;
        let tab = tabs.iter().find(|t| t.id == id);
        self.allow_control(tab.ok_or(PlatformError::TabNotFound)?.window)?;
        self.inner.focus_tab(id)
    }
}

impl<P: DesktopPlatform> Permissions for Shielded<P> {
    fn permissions(&self) -> PermissionReport {
        self.inner.permissions()
    }
}

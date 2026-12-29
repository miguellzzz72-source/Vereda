//! Mostra cada gesto antes de fazê-lo: o cursor do app chega primeiro ao alvo.
//!
//! Fica por fora de `Shielded`, que continua decidindo tudo. Aqui nada é liberado:
//! no máximo um gesto é recusado porque a tela mudou enquanto o cursor andava.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use vereda_domain::{
    Capability, ElementAction, ElementHandle, Key, Modifier, Point, UiNode, UiSnapshot, WindowId,
    WindowIdentity, WindowInfo,
};
use vereda_platform::{
    Accessibility, BrowserTab, CaptureTarget, Clipboard, ClipboardContent, DesktopPlatform,
    FileEntry, Files, Frame, InputAction, InputSynth, LaunchTarget, Launcher, PermissionReport,
    Permissions, PlatformError, Screen, Tabs, WindowManager, WindowOp,
};

/// Um gesto, em pixels físicos da tela.
#[derive(Debug, Clone, Serialize)]
pub struct Gesture {
    pub at: Option<(i32, i32)>,
    pub label: String,
}

/// O que o app faz em volta de cada gesto.
pub trait Audience: Send + Sync {
    fn show(&self, gesture: Gesture);
    /// Executa `press` sem que o atalho de parar do app capture a tecla.
    fn without_stop_key(&self, press: &mut dyn FnMut());
}

type Inner = Arc<dyn DesktopPlatform>;
type Outcome<T> = Result<T, PlatformError>;

pub struct Shown {
    inner: Inner,
    audience: Arc<dyn Audience>,
    glide: Duration,
}

impl Shown {
    pub fn new(inner: Inner, audience: Arc<dyn Audience>, glide: Duration) -> Self {
        Self {
            inner,
            audience,
            glide,
        }
    }

    fn show(&self, at: Option<Point>, label: impl Into<String>) {
        self.audience.show(Gesture {
            at: at.map(|p| (p.x, p.y)),
            label: label.into(),
        });
    }

    /// Quem está na frente e quem receberia o ponteiro.
    fn scene(&self, at: Point) -> Outcome<(Option<WindowIdentity>, Option<WindowIdentity>)> {
        let front = self.inner.foreground_window()?.map(|w| w.identity);
        Ok((front, self.inner.window_at(at)?))
    }
}

fn quoted(verb: &str, name: &str) -> String {
    let name: String = name.trim().chars().take(32).collect();
    if name.is_empty() {
        verb.to_owned()
    } else {
        format!("{verb} em “{name}”")
    }
}

fn describe(action: &InputAction) -> Option<&'static str> {
    Some(match action {
        InputAction::Click { .. } => "Clicando",
        InputAction::Scroll { .. } => "Rolando a página",
        InputAction::Drag { .. } => "Arrastando",
        InputAction::ButtonDown { .. } => "Desenhando",
        InputAction::TypeText(_) => "Digitando",
        InputAction::Press(_) => "Usando um atalho",
        InputAction::KeyDown(_) => "Segurando uma tecla",
        InputAction::MovePointer { .. } | InputAction::KeyUp(_) | InputAction::ButtonUp { .. } => {
            return None;
        }
    })
}

impl InputSynth for Shown {
    fn send(&self, action: &InputAction) -> Outcome<()> {
        let at = action.points().first().copied();
        if let Some(label) = describe(action) {
            self.show(at, label);
            // O traço de um desenho segue ponto a ponto, sem pausa.
            if let Some(at) = at {
                let before = self.scene(at)?;
                std::thread::sleep(self.glide);
                if self.scene(at)? != before {
                    return Err(PlatformError::StaleElement);
                }
            }
        } else if let InputAction::MovePointer { to } = action {
            self.show(Some(*to), "Desenhando");
        }
        if matches!(action, InputAction::Press(hotkey) if hotkey.key() == Key::Escape) {
            let mut sent = Ok(());
            self.audience
                .without_stop_key(&mut || sent = self.inner.send(action));
            return sent;
        }
        self.inner.send(action)
    }

    fn release_all(&self) -> Outcome<()> {
        self.inner.release_all()
    }

    fn primary_modifier(&self) -> Modifier {
        self.inner.primary_modifier()
    }
}

impl Accessibility for Shown {
    fn ui_tree(&self, window: WindowId) -> Outcome<UiSnapshot> {
        self.inner.ui_tree(window)
    }

    fn focused_element(&self) -> Outcome<Option<UiNode>> {
        self.inner.focused_element()
    }

    fn invoke(&self, target: &ElementHandle, action: &ElementAction) -> Outcome<()> {
        let verb = match action.requires() {
            Capability::Press => "Clicando",
            Capability::Toggle => "Marcando",
            Capability::SetValue => "Preenchendo",
            Capability::Select => "Escolhendo",
        };
        let tree = self.inner.ui_tree(target.window)?;
        if let Some(node) = tree.nodes.iter().find(|n| n.id == target.id) {
            self.show(Some(node.bounds.center()), quoted(verb, &node.name));
            std::thread::sleep(self.glide);
        }
        // O backend recusa se a tela mudou desde o retrato.
        self.inner.invoke(target, action)
    }
}

impl WindowManager for Shown {
    fn windows(&self) -> Outcome<Vec<WindowInfo>> {
        self.inner.windows()
    }
    fn foreground_window(&self) -> Outcome<Option<WindowInfo>> {
        self.inner.foreground_window()
    }
    fn window_at(&self, point: Point) -> Outcome<Option<WindowIdentity>> {
        self.inner.window_at(point)
    }
    fn focus_window(&self, target: &WindowIdentity) -> Outcome<()> {
        self.inner.focus_window(target)
    }
    fn control_window(&self, target: &WindowIdentity, op: WindowOp) -> Outcome<()> {
        self.show(
            None,
            match op {
                WindowOp::Close => "Fechando a janela",
                WindowOp::Minimize => "Minimizando a janela",
                WindowOp::Maximize => "Maximizando a janela",
                WindowOp::Restore => "Restaurando a janela",
            },
        );
        self.inner.control_window(target, op)
    }
}

impl Screen for Shown {
    fn capture(&self, target: CaptureTarget) -> Outcome<Frame> {
        self.inner.capture(target)
    }
}

impl Clipboard for Shown {
    fn read_clipboard(&self) -> Outcome<ClipboardContent> {
        self.inner.read_clipboard()
    }
    fn write_text(&self, text: &str) -> Outcome<()> {
        self.inner.write_text(text)
    }
    fn write_files(&self, paths: &[PathBuf]) -> Outcome<()> {
        self.inner.write_files(paths)
    }
}

impl Launcher for Shown {
    fn launch(&self, target: &LaunchTarget) -> Outcome<()> {
        let label = match target {
            LaunchTarget::App(name) => quoted("Abrindo", name).replacen(" em ", " ", 1),
            LaunchTarget::Url(url) => {
                format!("Abrindo {}", url.as_url().host_str().unwrap_or("um site"))
            }
            LaunchTarget::Path(_) => "Abrindo um arquivo".into(),
        };
        self.show(None, label);
        self.inner.launch(target)
    }
}

impl Files for Shown {
    fn list_files(
        &self,
        folder: &Path,
        query: Option<&str>,
        limit: usize,
    ) -> Outcome<Vec<FileEntry>> {
        self.show(None, "Procurando arquivos");
        self.inner.list_files(folder, query, limit)
    }
}

impl Tabs for Shown {
    fn list_tabs(&self) -> Outcome<Vec<BrowserTab>> {
        self.inner.list_tabs()
    }
    fn focus_tab(&self, id: u64) -> Outcome<()> {
        self.show(None, "Trocando de aba");
        self.inner.focus_tab(id)
    }
}

impl Permissions for Shown {
    fn permissions(&self) -> PermissionReport {
        self.inner.permissions()
    }
}

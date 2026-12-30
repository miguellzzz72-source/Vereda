//! Mostra cada gesto antes de fazê-lo: o cursor do app chega primeiro ao alvo.
//!
//! Fica por fora de `Shielded`, que continua decidindo tudo. Aqui nada é liberado:
//! no máximo um gesto é recusado porque a tela mudou enquanto o cursor andava.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use vereda_domain::{
    ElementAction, ElementHandle, Key, Modifier, Point, UiNode, UiSnapshot, WindowId,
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

    /// Quem está na frente, e quem receberia o ponteiro em cada ponto.
    fn scene(&self, points: &[Point]) -> Outcome<Vec<Option<WindowIdentity>>> {
        let front = self.inner.foreground_window()?.map(|w| w.identity);
        let under = points.iter().map(|point| self.inner.window_at(*point));
        std::iter::once(Ok(front)).chain(under).collect()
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
        let points = action.points();
        let at = points.first().copied();
        if let Some(label) = describe(action) {
            // Lida antes de mostrar: o que mudar a partir daqui cancela o gesto.
            let before = self.scene(&points)?;
            self.show(at, label);
            if at.is_some() {
                std::thread::sleep(self.glide);
                if self.scene(&points)? != before {
                    return Err(PlatformError::StaleElement);
                }
            }
        } else if let InputAction::MovePointer { to } = action {
            // O traço de um desenho segue ponto a ponto, sem pausa.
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
        let verb = match action {
            ElementAction::Press => "Clicando",
            ElementAction::SetToggle(_) => "Marcando",
            ElementAction::SetValue(_) => "Preenchendo",
            ElementAction::Select => "Escolhendo",
            ElementAction::Focus => "Entrando",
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use vereda_domain::{
        Capability, ElementId, ElementState, Exclusions, Rect, Role, SnapshotGeneration,
    };
    use vereda_platform::fake::{FakeCall, FakeDesktop};
    use vereda_platform::{MouseButton, Shielded};

    use super::*;

    const APP: WindowId = WindowId(1);
    const OTHER: WindowId = WindowId(2);

    /// Anota o que foi mostrado e faz algo na tela enquanto o cursor anda.
    #[derive(Default)]
    struct Watcher {
        seen: Mutex<Vec<String>>,
        meanwhile: Option<Box<dyn Fn() + Send + Sync>>,
    }

    impl Watcher {
        fn write(&self, line: impl Into<String>) {
            self.seen.lock().unwrap().push(line.into());
        }
    }

    impl Audience for Watcher {
        fn show(&self, gesture: Gesture) {
            self.write(gesture.label);
            if let Some(act) = &self.meanwhile {
                act();
            }
        }

        fn without_stop_key(&self, press: &mut dyn FnMut()) {
            self.write("tecla solta");
            press();
            self.write("tecla de volta");
        }
    }

    fn window(id: WindowId, name: &str) -> WindowInfo {
        WindowInfo {
            identity: WindowIdentity {
                id,
                process_id: 100 + u32::try_from(id.0).unwrap(),
                process_name: name.into(),
            },
            title: name.into(),
            bounds: Rect::new(0, 0, 300, 200),
            minimized: false,
        }
    }

    fn desktop() -> FakeDesktop {
        let save = UiNode {
            id: ElementId::new(1).unwrap(),
            role: Role::Button,
            name: "Salvar".into(),
            value: None,
            bounds: Rect::new(10, 10, 80, 20),
            state: ElementState {
                enabled: true,
                focused: true,
                ..ElementState::default()
            },
            capabilities: vec![Capability::Press],
        };
        FakeDesktop::new()
            .with_window(window(APP, "editor.exe"), vec![save])
            .with_window(window(OTHER, "outro.exe"), Vec::new())
    }

    fn shown(raw: &FakeDesktop, watcher: Watcher) -> (Shown, Arc<Watcher>) {
        let watcher = Arc::new(watcher);
        let inner = Arc::new(Shielded::new(raw.clone(), Exclusions::default()));
        let audience = Arc::clone(&watcher) as Arc<dyn Audience>;
        (Shown::new(inner, audience, Duration::ZERO), watcher)
    }

    fn click() -> InputAction {
        InputAction::Click {
            at: Point { x: 20, y: 20 },
            button: MouseButton::Left,
            count: 1,
        }
    }

    #[test]
    fn o_cursor_aparece_antes_e_o_clique_acontece() {
        let raw = desktop();
        let (platform, watcher) = shown(&raw, Watcher::default());
        platform.send(&click()).unwrap();
        assert_eq!(*watcher.seen.lock().unwrap(), ["Clicando"]);
        assert_eq!(raw.calls(), [FakeCall::Input(click())]);
    }

    #[test]
    fn se_algo_cobre_o_alvo_enquanto_o_cursor_anda_o_clique_nao_sai() {
        let raw = desktop();
        let behind = raw.clone();
        let watcher = Watcher {
            meanwhile: Some(Box::new(move || behind.pin_on_top(OTHER))),
            ..Watcher::default()
        };
        let (platform, _) = shown(&raw, watcher);
        let refused = platform.send(&click()).unwrap_err();
        assert_eq!(refused, PlatformError::StaleElement);
        // Nada chegou ao sistema: a ação pode ser tentada de novo.
        assert!(refused.is_before_dispatch());
        assert!(raw.calls().is_empty());
    }

    #[test]
    fn o_esc_do_agente_nao_para_o_proprio_agente() {
        let raw = desktop();
        let (platform, watcher) = shown(&raw, Watcher::default());
        let escape = InputAction::Press("escape".parse().unwrap());
        platform.send(&escape).unwrap();
        let seen = watcher.seen.lock().unwrap();
        assert_eq!(*seen, ["Usando um atalho", "tecla solta", "tecla de volta"]);
        assert_eq!(raw.calls(), [FakeCall::Input(escape)]);
    }

    #[test]
    fn apertar_um_botao_diz_o_nome_dele() {
        let raw = desktop();
        let (platform, watcher) = shown(&raw, Watcher::default());
        let handle = ElementHandle {
            window: APP,
            generation: SnapshotGeneration(1),
            id: ElementId::new(1).unwrap(),
        };
        platform.invoke(&handle, &ElementAction::Press).unwrap();
        assert_eq!(*watcher.seen.lock().unwrap(), ["Clicando em “Salvar”"]);
    }

    #[test]
    fn nome_longo_ou_vazio_nao_estraga_a_legenda() {
        assert_eq!(quoted("Clicando", "  "), "Clicando");
        let long = quoted("Clicando", &"a".repeat(90));
        assert!(long.chars().count() < 50, "{long}");
    }
}

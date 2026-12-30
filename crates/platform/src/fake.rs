//! Área de trabalho em memória, para testes e replay sem tela.
//!
//! Clones compartilham o mesmo estado: o teste guarda um e entrega o outro.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use vereda_domain::{
    Capability, ElementAction, ElementHandle, Point, Rect, SecretId, SecretStore, SecretStoreError,
    SecretString, SnapshotGeneration, TypedText, UiNode, UiSnapshot, WindowId, WindowIdentity,
    WindowInfo,
};

use crate::desktop::{BrowserTab, ClipboardContent, FileEntry, WindowOp};
use crate::error::PlatformError;
use crate::input::{
    CaptureTarget, Frame, HeldKey, InputAction, LaunchTarget, MouseButton, Permission,
    PermissionReport,
};
use crate::traits::{
    Accessibility, Clipboard, Files, InputSynth, Launcher, Permissions, Screen, Tabs, WindowManager,
};

/// Tudo o que foi efetivamente pedido ao sistema.
#[derive(Clone, PartialEq, Eq)]
pub enum FakeCall {
    Input(InputAction),
    Invoke(ElementHandle, ElementAction),
    Focus(WindowId),
    Capture(CaptureTarget),
    ClipboardWrite(TypedText),
    ClipboardFiles(Vec<PathBuf>),
    Control(WindowId, WindowOp),
    FocusTab(u64),
    Launch(LaunchTarget),
    ReleaseAll,
}

impl fmt::Debug for FakeCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(action) => f.debug_tuple("Input").field(action).finish(),
            Self::Invoke(target, action) => {
                let mut tuple = f.debug_tuple("Invoke");
                tuple.field(target).field(action).finish()
            }
            Self::Focus(window) => f.debug_tuple("Focus").field(window).finish(),
            Self::Capture(target) => f.debug_tuple("Capture").field(target).finish(),
            Self::ClipboardWrite(text) => f.debug_tuple("ClipboardWrite").field(text).finish(),
            // Os caminhos podem ser privados.
            Self::ClipboardFiles(paths) => {
                write!(f, "ClipboardFiles(<{} caminhos>)", paths.len())
            }
            Self::Control(window, op) => f.debug_tuple("Control").field(window).field(op).finish(),
            Self::FocusTab(id) => f.debug_tuple("FocusTab").field(id).finish(),
            Self::Launch(target) => f.debug_tuple("Launch").field(target).finish(),
            Self::ReleaseAll => f.write_str("ReleaseAll"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    Key(HeldKey),
    Button(MouseButton),
}

#[derive(Debug)]
struct FakeWindow {
    info: WindowInfo,
    generation: SnapshotGeneration,
    nodes: Vec<UiNode>,
}

#[derive(Default)]
struct Folders(HashMap<PathBuf, Vec<FileEntry>>);

impl fmt::Debug for Folders {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Folders(<{} pastas>)", self.0.len())
    }
}

#[derive(Debug, Default)]
struct State {
    windows: Vec<FakeWindow>,
    foreground: Option<WindowId>,
    topmost: Option<WindowId>,
    clipboard: Option<ClipboardContent>,
    tabs: Vec<BrowserTab>,
    files: Folders,
    picture: Option<Frame>,
    calls: Vec<FakeCall>,
    held: HashSet<Held>,
    revoked: HashSet<Permission>,
}

impl State {
    fn require(&self, permission: Permission) -> Result<(), PlatformError> {
        if self.revoked.contains(&permission) {
            return Err(PlatformError::PermissionDenied(permission));
        }
        Ok(())
    }

    fn window(&mut self, id: WindowId) -> Result<&mut FakeWindow, PlatformError> {
        self.windows
            .iter_mut()
            .find(|w| w.info.identity.id == id)
            .ok_or(PlatformError::WindowNotFound)
    }

    fn front(&mut self) -> Option<&mut FakeWindow> {
        let id = self.foreground?;
        self.window(id).ok()
    }

    /// Quem está por cima: a janela fixada no topo, a da frente e depois as outras.
    fn top_at(&self, at: Point) -> Option<&WindowInfo> {
        let order = [self.topmost, self.foreground].into_iter().flatten();
        let first = order.filter_map(|id| self.windows.iter().find(|w| w.info.identity.id == id));
        first
            .chain(&self.windows)
            .map(|w| &w.info)
            .find(|info| !info.minimized && info.bounds.contains(at))
    }

    fn click(&mut self, at: Point) {
        let Some(id) = self.top_at(at).map(|w| w.identity.id) else {
            return;
        };
        self.foreground = Some(id);
        let Some(window) = self.front() else { return };
        let Some(target) = window.nodes.iter().position(|n| n.bounds.contains(at)) else {
            return;
        };
        for (index, node) in window.nodes.iter_mut().enumerate() {
            node.state.focused = index == target;
        }
        let node = &mut window.nodes[target];
        if node.capabilities.contains(&Capability::Toggle) {
            node.state.checked = node.state.checked.map(|on| !on);
        }
        window.generation.0 += 1;
    }

    fn type_text(&mut self, text: &TypedText) {
        let Some(window) = self.front() else { return };
        let Some(node) = window.nodes.iter_mut().find(|n| n.state.focused) else {
            return;
        };
        node.value.get_or_insert_default().push_str(text.as_str());
        window.generation.0 += 1;
    }

    fn apply(&mut self, action: &InputAction) {
        match action {
            InputAction::Click { at, .. } => self.click(*at),
            InputAction::TypeText(text) => self.type_text(text),
            InputAction::KeyDown(key) => {
                self.held.insert(Held::Key(*key));
            }
            InputAction::KeyUp(key) => {
                self.held.remove(&Held::Key(*key));
            }
            InputAction::ButtonDown { button, .. } => {
                self.held.insert(Held::Button(*button));
            }
            InputAction::ButtonUp { button, .. } => {
                self.held.remove(&Held::Button(*button));
            }
            InputAction::MovePointer { .. }
            | InputAction::Scroll { .. }
            | InputAction::Drag { .. }
            | InputAction::Press(_) => {}
        }
    }
}

type Hook = dyn Fn(&FakeDesktop, &FakeCall) -> Result<(), PlatformError> + Send + Sync;

#[derive(Clone, Default)]
pub struct FakeDesktop {
    state: Arc<Mutex<State>>,
    hook: Arc<Mutex<Option<Box<Hook>>>>,
}

impl fmt::Debug for FakeDesktop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeDesktop")
            .field("state", &*self.lock())
            .finish_non_exhaustive()
    }
}

impl FakeDesktop {
    pub fn new() -> Self {
        Self::default()
    }

    /// A primeira janela adicionada fica na frente.
    #[must_use]
    pub fn with_window(self, info: WindowInfo, nodes: Vec<UiNode>) -> Self {
        {
            let mut state = self.lock();
            state.foreground.get_or_insert(info.identity.id);
            state.windows.push(FakeWindow {
                info,
                generation: SnapshotGeneration(1),
                nodes,
            });
        }
        self
    }

    #[must_use]
    pub fn with_tab(self, tab: BrowserTab) -> Self {
        self.lock().tabs.push(tab);
        self
    }

    #[must_use]
    pub fn with_files(self, folder: impl Into<PathBuf>, entries: Vec<FileEntry>) -> Self {
        self.lock().files.0.insert(folder.into(), entries);
        self
    }

    /// Simula um gerenciador de senhas copiando algo marcado como sigiloso.
    pub fn conceal_clipboard(&self, _secret: &str) {
        self.lock().clipboard = Some(ClipboardContent::Concealed);
    }

    /// O que as próximas capturas mostram.
    pub fn show(&self, frame: Frame) {
        self.lock().picture = Some(frame);
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        self.lock().calls.clone()
    }

    pub fn held_count(&self) -> usize {
        self.lock().held.len()
    }

    pub fn revoke(&self, permission: Permission) {
        self.lock().revoked.insert(permission);
    }

    /// Simula o usuário trocando de janela.
    pub fn bring_to_front(&self, window: WindowId) {
        self.lock().foreground = Some(window);
    }

    /// Mantém uma janela por cima das outras sem tomar a frente, como um aviso.
    pub fn pin_on_top(&self, window: WindowId) {
        self.lock().topmost = Some(window);
    }

    /// Simula o usuário movendo ou redimensionando uma janela.
    pub fn move_window(&self, window: WindowId, bounds: Rect) {
        if let Ok(window) = self.lock().window(window) {
            window.info.bounds = bounds;
        }
    }

    /// Simula uma mudança na tela que não veio do agente.
    pub fn edit_nodes(&self, window: WindowId, edit: impl FnOnce(&mut Vec<UiNode>)) {
        if let Ok(window) = self.lock().window(window) {
            edit(&mut window.nodes);
            window.generation.0 += 1;
        }
    }

    /// Roda depois de cada pedido já feito ao sistema: simula reações da tela e
    /// falhas tardias. O que o próprio `hook` pedir não o chama de novo.
    pub fn after_each(
        &self,
        hook: impl Fn(&FakeDesktop, &FakeCall) -> Result<(), PlatformError> + Send + Sync + 'static,
    ) {
        *self.hook_slot() = Some(Box::new(hook));
    }

    fn hook_slot(&self) -> MutexGuard<'_, Option<Box<Hook>>> {
        self.hook.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn record(
        &self,
        mut state: MutexGuard<'_, State>,
        call: FakeCall,
    ) -> Result<(), PlatformError> {
        state.calls.push(call.clone());
        drop(state);
        let hook = self.hook_slot().take();
        let result = hook.as_ref().map_or(Ok(()), |hook| hook(self, &call));
        *self.hook_slot() = hook;
        result
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl WindowManager for FakeDesktop {
    fn windows(&self) -> Result<Vec<WindowInfo>, PlatformError> {
        Ok(self.lock().windows.iter().map(|w| w.info.clone()).collect())
    }

    fn foreground_window(&self) -> Result<Option<WindowInfo>, PlatformError> {
        Ok(self.lock().front().map(|w| w.info.clone()))
    }

    fn window_at(&self, point: Point) -> Result<Option<WindowIdentity>, PlatformError> {
        Ok(self.lock().top_at(point).map(|w| w.identity.clone()))
    }

    fn focus_window(&self, target: &WindowIdentity) -> Result<(), PlatformError> {
        let mut state = self.lock();
        if !state
            .window(target.id)?
            .info
            .identity
            .is_same_window(target)
        {
            return Err(PlatformError::WindowNotFound);
        }
        state.foreground = Some(target.id);
        self.record(state, FakeCall::Focus(target.id))
    }

    fn control_window(&self, target: &WindowIdentity, op: WindowOp) -> Result<(), PlatformError> {
        let mut state = self.lock();
        let window = state.window(target.id)?;
        if !window.info.identity.is_same_window(target) {
            return Err(PlatformError::WindowNotFound);
        }
        match op {
            WindowOp::Minimize => window.info.minimized = true,
            WindowOp::Maximize | WindowOp::Restore => window.info.minimized = false,
            WindowOp::Close => state.windows.retain(|w| w.info.identity.id != target.id),
        }
        self.record(state, FakeCall::Control(target.id, op))
    }
}

impl Accessibility for FakeDesktop {
    fn ui_tree(&self, window: WindowId) -> Result<UiSnapshot, PlatformError> {
        let mut state = self.lock();
        state.require(Permission::Accessibility)?;
        let window = state.window(window)?;
        Ok(UiSnapshot {
            generation: window.generation,
            window: window.info.clone(),
            nodes: window.nodes.clone(),
        })
    }

    fn focused_element(&self) -> Result<Option<UiNode>, PlatformError> {
        let mut state = self.lock();
        state.require(Permission::Accessibility)?;
        let focused = |w: &mut FakeWindow| w.nodes.iter().find(|n| n.state.focused).cloned();
        Ok(state.front().and_then(focused))
    }

    fn invoke(&self, target: &ElementHandle, action: &ElementAction) -> Result<(), PlatformError> {
        let mut state = self.lock();
        state.require(Permission::Accessibility)?;
        let window = state.window(target.window)?;
        if window.generation != target.generation {
            return Err(PlatformError::StaleElement);
        }
        let node = window
            .nodes
            .iter_mut()
            .find(|n| n.id == target.id)
            .ok_or(PlatformError::ElementNotFound)?;
        if !node.accepts(action) {
            return Err(PlatformError::UnsupportedAction);
        }
        match action {
            ElementAction::SetToggle(on) => node.state.checked = Some(*on),
            ElementAction::SetValue(text) => node.value = Some(text.as_str().to_owned()),
            ElementAction::Press | ElementAction::Select | ElementAction::Focus => {}
        }
        if *action == ElementAction::Focus {
            for node in &mut window.nodes {
                node.state.focused = node.id == target.id;
            }
        }
        window.generation.0 += 1;
        self.record(state, FakeCall::Invoke(*target, action.clone()))
    }
}

impl InputSynth for FakeDesktop {
    fn send(&self, action: &InputAction) -> Result<(), PlatformError> {
        let mut state = self.lock();
        state.require(Permission::Input)?;
        state.apply(action);
        self.record(state, FakeCall::Input(action.clone()))
    }

    fn release_all(&self) -> Result<(), PlatformError> {
        let mut state = self.lock();
        state.held.clear();
        self.record(state, FakeCall::ReleaseAll)
    }
}

impl Screen for FakeDesktop {
    fn capture(&self, target: CaptureTarget) -> Result<Frame, PlatformError> {
        let state = self.lock();
        state.require(Permission::ScreenCapture)?;
        self.record(state, FakeCall::Capture(target))?;
        let shown = self.lock().picture.clone();
        Ok(shown.unwrap_or(Frame {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        }))
    }
}

impl Clipboard for FakeDesktop {
    fn read_clipboard(&self) -> Result<ClipboardContent, PlatformError> {
        let content = self.lock().clipboard.clone();
        Ok(content.unwrap_or(ClipboardContent::Empty))
    }

    fn write_text(&self, text: &str) -> Result<(), PlatformError> {
        let mut state = self.lock();
        state.clipboard = Some(ClipboardContent::Text(text.into()));
        self.record(state, FakeCall::ClipboardWrite(text.into()))
    }

    fn write_files(&self, paths: &[PathBuf]) -> Result<(), PlatformError> {
        let call = FakeCall::ClipboardFiles(paths.to_vec());
        self.record(self.lock(), call)
    }
}

impl Launcher for FakeDesktop {
    fn launch(&self, target: &LaunchTarget) -> Result<(), PlatformError> {
        self.record(self.lock(), FakeCall::Launch(target.clone()))
    }
}

impl Permissions for FakeDesktop {
    fn permissions(&self) -> PermissionReport {
        let state = self.lock();
        let granted = |p| !state.revoked.contains(&p);
        PermissionReport {
            accessibility: granted(Permission::Accessibility),
            screen_capture: granted(Permission::ScreenCapture),
            input: granted(Permission::Input),
            microphone: granted(Permission::Microphone),
        }
    }
}

impl Files for FakeDesktop {
    fn list_files(
        &self,
        folder: &Path,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<FileEntry>, PlatformError> {
        let state = self.lock();
        let entries = state
            .files
            .0
            .get(folder)
            .ok_or(PlatformError::PathNotFound)?;
        let wanted = query.map(str::to_lowercase);
        let matches = |entry: &&FileEntry| {
            let name = entry.path.file_name().map(|n| n.to_string_lossy());
            let name = name.unwrap_or_default().to_lowercase();
            wanted.as_ref().is_none_or(|q| name.contains(q))
        };
        Ok(entries
            .iter()
            .filter(matches)
            .take(limit)
            .cloned()
            .collect())
    }
}

impl Tabs for FakeDesktop {
    fn list_tabs(&self) -> Result<Vec<BrowserTab>, PlatformError> {
        Ok(self.lock().tabs.clone())
    }

    fn focus_tab(&self, id: u64) -> Result<(), PlatformError> {
        let mut state = self.lock();
        if !state.tabs.iter().any(|t| t.id == id) {
            return Err(PlatformError::TabNotFound);
        }
        for tab in &mut state.tabs {
            tab.active = tab.id == id;
        }
        self.record(state, FakeCall::FocusTab(id))
    }
}

/// Cofre em memória, para testes.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<SecretId, SecretString>>,
}

impl MemorySecretStore {
    fn lock(&self) -> MutexGuard<'_, HashMap<SecretId, SecretString>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, id: &SecretId) -> Result<Option<SecretString>, SecretStoreError> {
        Ok(self.lock().get(id).cloned())
    }

    fn set(&self, id: &SecretId, value: SecretString) -> Result<(), SecretStoreError> {
        self.lock().insert(id.clone(), value);
        Ok(())
    }

    fn delete(&self, id: &SecretId) -> Result<(), SecretStoreError> {
        self.lock().remove(id);
        Ok(())
    }
}

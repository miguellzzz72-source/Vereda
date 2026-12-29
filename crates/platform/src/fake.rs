//! Área de trabalho em memória, para testes e replay sem tela.
//!
//! Clones compartilham o mesmo estado: o teste guarda um e entrega o outro.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use vereda_domain::{
    Capability, ElementAction, ElementHandle, Point, SecretId, SecretStore, SecretStoreError,
    SecretString, SnapshotGeneration, TypedText, UiNode, UiSnapshot, WindowId, WindowIdentity,
    WindowInfo,
};

use crate::error::PlatformError;
use crate::input::{
    CaptureTarget, Frame, HeldKey, InputAction, LaunchTarget, MouseButton, Permission,
    PermissionReport,
};
use crate::traits::{
    Accessibility, Clipboard, InputSynth, Launcher, Permissions, Screen, WindowManager,
};

/// Tudo o que foi efetivamente pedido ao sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeCall {
    Input(InputAction),
    Invoke(ElementHandle, ElementAction),
    Focus(WindowId),
    Capture(CaptureTarget),
    ClipboardWrite(TypedText),
    Launch(LaunchTarget),
    ReleaseAll,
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

#[derive(Debug, Default)]
struct State {
    windows: Vec<FakeWindow>,
    foreground: Option<WindowId>,
    clipboard: Option<String>,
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

    fn click(&mut self, at: Point) {
        let hit = self.windows.iter().find(|w| w.info.bounds.contains(at));
        let Some(id) = hit.map(|w| w.info.identity.id) else {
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

#[derive(Debug, Clone, Default)]
pub struct FakeDesktop {
    state: Arc<Mutex<State>>,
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
        state.calls.push(FakeCall::Focus(target.id));
        Ok(())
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
        if !node.capabilities.contains(&action.requires()) {
            return Err(PlatformError::UnsupportedAction);
        }
        match action {
            ElementAction::SetToggle(on) => node.state.checked = Some(*on),
            ElementAction::SetValue(text) => node.value = Some(text.as_str().to_owned()),
            ElementAction::Press | ElementAction::Select => {}
        }
        window.generation.0 += 1;
        state.calls.push(FakeCall::Invoke(*target, action.clone()));
        Ok(())
    }
}

impl InputSynth for FakeDesktop {
    fn send(&self, action: &InputAction) -> Result<(), PlatformError> {
        let mut state = self.lock();
        state.require(Permission::Input)?;
        state.apply(action);
        state.calls.push(FakeCall::Input(action.clone()));
        Ok(())
    }

    fn release_all(&self) -> Result<(), PlatformError> {
        let mut state = self.lock();
        state.held.clear();
        state.calls.push(FakeCall::ReleaseAll);
        Ok(())
    }
}

impl Screen for FakeDesktop {
    fn capture(&self, target: CaptureTarget) -> Result<Frame, PlatformError> {
        let mut state = self.lock();
        state.require(Permission::ScreenCapture)?;
        state.calls.push(FakeCall::Capture(target));
        Ok(Frame {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        })
    }
}

impl Clipboard for FakeDesktop {
    fn read_text(&self) -> Result<Option<String>, PlatformError> {
        Ok(self.lock().clipboard.clone())
    }

    fn write_text(&self, text: &str) -> Result<(), PlatformError> {
        let mut state = self.lock();
        state.clipboard = Some(text.to_owned());
        state.calls.push(FakeCall::ClipboardWrite(text.into()));
        Ok(())
    }
}

impl Launcher for FakeDesktop {
    fn launch(&self, target: &LaunchTarget) -> Result<(), PlatformError> {
        self.lock().calls.push(FakeCall::Launch(target.clone()));
        Ok(())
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

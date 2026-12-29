//! Leitura e uso dos elementos de uma janela pela automação do Windows.
//!
//! Os objetos ficam na thread da automação. Entre leituras só se guardam números:
//! uma ação relê a janela e acha o elemento de novo, então nunca age sobre um objeto
//! velho.

mod act;
mod client;
mod compact;
mod ids;
mod tabs;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use vereda_domain::{
    ElementAction, ElementHandle, Point, UiNode, UiSnapshot, WindowId, WindowInfo,
};
use vereda_platform::{BrowserTab, PlatformError};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::IUIAutomationElement;

use crate::bounded::Worker;
use crate::failure::backend;
use crate::window;
use client::{Client, require_access};
use compact::{MAX_NODES, Raw};
use ids::{Registry, WindowKey};
pub(crate) use tabs::is_browser;

const READ_LIMIT: Duration = Duration::from_secs(6);
const FOCUS_LIMIT: Duration = Duration::from_secs(3);
/// Reler a janela e agir.
const ACT_LIMIT: Duration = Duration::from_secs(10);
const TABS_LIMIT: Duration = Duration::from_secs(5);

pub(crate) struct Uia {
    worker: Worker<Client>,
    registry: Arc<Mutex<Registry>>,
}

impl Default for Uia {
    fn default() -> Self {
        Self {
            worker: Worker::new(Client::start),
            registry: Arc::default(),
        }
    }
}

fn lock(registry: &Mutex<Registry>) -> MutexGuard<'_, Registry> {
    registry.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O retrato e, na mesma ordem dos nós, os objetos.
struct Scene {
    snapshot: UiSnapshot,
    elements: Vec<IUIAutomationElement>,
}

fn key_of(info: &WindowInfo) -> WindowKey {
    (info.identity.id.0, info.identity.process_id)
}

fn target(id: WindowId) -> Result<HWND, PlatformError> {
    window::handle_of(id).ok_or(PlatformError::WindowNotFound)
}

fn node(raw: Raw, id: vereda_domain::ElementId) -> UiNode {
    UiNode {
        id,
        role: raw.role,
        name: raw.name,
        value: raw.value,
        bounds: raw.bounds,
        state: raw.state,
        capabilities: raw.capabilities,
    }
}

fn scene(
    client: &Client,
    registry: &Mutex<Registry>,
    id: WindowId,
) -> Result<Scene, PlatformError> {
    let target = target(id)?;
    require_access(target)?;
    let info = window::describe(target).ok_or(PlatformError::WindowNotFound)?;
    let key = key_of(&info);
    let walked = client.walk(target)?;
    let mut keep = compact::select(&walked.nodes, MAX_NODES)
        .into_iter()
        .peekable();
    let mut registry = lock(registry);
    let mut repeats: HashMap<Vec<i32>, u32> = HashMap::new();
    let (mut nodes, mut elements) = (Vec::new(), Vec::new());
    for (index, (raw, element)) in walked.nodes.into_iter().zip(walked.elements).enumerate() {
        if keep.next_if_eq(&index).is_none() {
            continue;
        }
        let count = repeats.entry(raw.runtime.clone()).or_default();
        let id = registry.id(key, (raw.runtime.clone(), *count));
        *count += 1;
        if let Some(id) = id {
            nodes.push(node(raw, id));
            elements.push(element);
        }
    }
    registry.trim(key, &nodes);
    let generation = registry.generation(key, &info, &nodes);
    Ok(Scene {
        snapshot: UiSnapshot {
            generation,
            window: info,
            nodes,
        },
        elements,
    })
}

impl Uia {
    pub(crate) fn is_available(&self) -> bool {
        self.worker.run(FOCUS_LIMIT, |_, _| Ok(())).is_ok()
    }

    pub(crate) fn tree(&self, id: WindowId) -> Result<UiSnapshot, PlatformError> {
        let registry = Arc::clone(&self.registry);
        self.worker.run(READ_LIMIT, move |client, _| {
            scene(client, &registry, id).map(|scene| scene.snapshot)
        })
    }

    /// `None` quando o foco não está na janela da frente ou ninguém diz em que campo.
    pub(crate) fn focused(&self) -> Result<Option<UiNode>, PlatformError> {
        let registry = Arc::clone(&self.registry);
        self.worker.run(FOCUS_LIMIT, move |client, _| {
            let front = window::foreground();
            let Some(front) = front.filter(|front| require_access(*front).is_ok()) else {
                return Ok(None);
            };
            let Some((element, owner)) = client.focused() else {
                return Ok(None);
            };
            if window::main_window(owner) != Some(front) {
                return Ok(None);
            }
            let raw = client::read(&element, None, &mut 1);
            if !compact::is_real_focus(raw.role, &raw.capabilities) {
                return Ok(None);
            }
            let Some(identity) = window::identity(front) else {
                return Ok(None);
            };
            let key = (identity.id.0, identity.process_id);
            let id = lock(&registry).id(key, (raw.runtime.clone(), 0));
            Ok(id.map(|id| node(raw, id)))
        })
    }

    pub(crate) fn invoke(
        &self,
        handle: &ElementHandle,
        action: &ElementAction,
    ) -> Result<(), PlatformError> {
        let registry = Arc::clone(&self.registry);
        let (handle, action) = (*handle, action.clone());
        self.worker.run(ACT_LIMIT, move |client, ticket| {
            let scene = scene(client, &registry, handle.window)?;
            if scene.snapshot.generation != handle.generation {
                return Err(PlatformError::StaleElement);
            }
            let nodes = &scene.snapshot.nodes;
            let index = nodes.iter().position(|node| node.id == handle.id);
            let index = index.ok_or(PlatformError::ElementNotFound)?;
            let node = &nodes[index];
            if node.state.protected {
                return Err(PlatformError::ProtectedField);
            }
            if !node.state.enabled || !node.capabilities.contains(&action.requires()) {
                return Err(PlatformError::UnsupportedAction);
            }
            act::perform(&scene.elements[index], &action, ticket)
        })
    }

    /// Defesa extra para o que se solta ou cola com o ponteiro: a árvore tem limite
    /// de tamanho e poderia não mostrar um campo de senha.
    pub(crate) fn is_protected_at(&self, point: Point) -> Result<bool, PlatformError> {
        self.worker.run(FOCUS_LIMIT, move |client, _| {
            Ok(client.is_protected_at(point))
        })
    }

    /// Quantas abas a janela tem, se der para saber.
    pub(crate) fn count_tabs(&self, id: WindowId) -> Result<Option<usize>, PlatformError> {
        self.worker.run(TABS_LIMIT, move |client, _| {
            Ok(tabs::read(client, target(id)?).map(|tabs| tabs.len()))
        })
    }

    pub(crate) fn tabs(&self, windows: Vec<WindowInfo>) -> Result<Vec<BrowserTab>, PlatformError> {
        let registry = Arc::clone(&self.registry);
        self.worker.run(TABS_LIMIT, move |client, _| {
            let mut found = Vec::new();
            for info in windows {
                let read = target(info.identity.id)
                    .ok()
                    .and_then(|w| tabs::read(client, w));
                let mut registry = lock(&registry);
                for tab in read.unwrap_or_default() {
                    found.push(BrowserTab {
                        id: registry.tab(key_of(&info), tab.runtime),
                        window: info.identity.id,
                        title: tab.title,
                        // A barra de endereço mostra só parte do endereço.
                        url: None,
                        active: tab.active,
                    });
                }
            }
            let alive: Vec<u64> = found.iter().map(|tab| tab.id).collect();
            lock(&registry).keep_tabs(&alive);
            Ok(found)
        })
    }

    /// Troca de aba e devolve a janela dela.
    pub(crate) fn select_tab(&self, id: u64) -> Result<WindowId, PlatformError> {
        let known = lock(&self.registry).find_tab(id);
        let ((window, _), runtime) = known.ok_or(PlatformError::TabNotFound)?;
        self.worker.run(TABS_LIMIT, move |client, ticket| {
            let target = target(WindowId(window))?;
            require_access(target)?;
            let find = || {
                let tabs = tabs::read(client, target)?;
                tabs.into_iter().find(|tab| tab.runtime == runtime)
            };
            let tab = find().ok_or(PlatformError::TabNotFound)?;
            tabs::select(&tab, ticket)?;
            for _ in 0..20 {
                if find().is_some_and(|tab| tab.active) {
                    return Ok(WindowId(window));
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(backend("o navegador não trocou de aba"))
        })
    }
}

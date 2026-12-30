//! Leitura e uso dos elementos de uma janela pelo AT-SPI, a acessibilidade do Linux.
//!
//! O programa é achado pelo processo que está na outra ponta do D-Bus, informado pelo
//! próprio barramento: um programa não consegue se passar por outro. Uma ação relê a
//! janela antes, então nunca age sobre um elemento velho.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use vereda_domain::{
    ElementAction, ElementHandle, Point, Rect, UiNode, UiSnapshot, WindowId, WindowInfo,
};
use vereda_platform::reading::{MAX_NODES, Raw, Registry, WindowKey, is_real_focus, select};
use vereda_platform::{BrowserTab, PlatformError};
use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Type, Value};

use crate::a11y::{PAGE_TAB, PASSWORD_TEXT, SHOWING, States, Traits, is_browser};
use crate::display::{Display, backend};
use crate::window;

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const COMPONENT: &str = "org.a11y.atspi.Component";
const EDITABLE_TEXT: &str = "org.a11y.atspi.EditableText";
const SELECTION: &str = "org.a11y.atspi.Selection";
const TEXT: &str = "org.a11y.atspi.Text";
const REGISTRY: (&str, &str) = ("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root");
const SCREEN: u32 = 0;
const WINDOW: u32 = 1;

/// Uma resposta. Um programa travado não pode travar o agente.
const ANSWER: Duration = Duration::from_millis(800);
/// A árvore inteira. O que passar disso fica de fora.
const WALK: Duration = Duration::from_millis(2_500);
const MAX_VISITED: usize = 3_000;
const MAX_TEXT: usize = 2_000;
/// Diferença entre o que o programa e o servidor dizem do tamanho da janela.
const SLACK: u32 = 4;

/// Um elemento: o endereço do programa no barramento e o caminho nele.
type Place = (String, OwnedObjectPath);

fn key(place: &Place) -> String {
    format!("{}{}", place.0, place.1.as_str())
}

struct Bus(Connection);

impl Bus {
    fn open() -> zbus::Result<Self> {
        let session = Builder::session()?.method_timeout(ANSWER).build()?;
        let (name, path) = ("org.a11y.Bus", "/org/a11y/bus");
        let address = session.call_method(Some(name), path, Some(name), "GetAddress", &())?;
        let address: String = address.body().deserialize()?;
        // Navegadores e outros só montam a árvore depois que alguém diz que vai ler.
        let on = ("org.a11y.Status", "IsEnabled", Value::from(true));
        let properties = "org.freedesktop.DBus.Properties";
        session.call_method(Some(name), path, Some(properties), "Set", &on)?;
        let bus = Builder::address(address.as_str())?;
        Ok(Self(bus.method_timeout(ANSWER).build()?))
    }

    fn call<B, T>(&self, place: &Place, interface: &str, method: &str, body: &B) -> zbus::Result<T>
    where
        B: serde::Serialize + DynamicType,
        T: serde::de::DeserializeOwned + Type,
    {
        let (bus, path) = (place.0.as_str(), &place.1);
        let reply = self
            .0
            .call_method(Some(bus), path, Some(interface), method, body)?;
        reply.body().deserialize()
    }

    fn process_of(&self, name: &str) -> Option<u32> {
        let (bus, path) = ("org.freedesktop.DBus", "/org/freedesktop/DBus");
        let method = "GetConnectionUnixProcessID";
        let reply = self
            .0
            .call_method(Some(bus), path, Some(bus), method, &(name,));
        reply.ok()?.body().deserialize().ok()
    }

    fn children(&self, place: &Place) -> Vec<Place> {
        self.call(place, ACCESSIBLE, "GetChildren", &())
            .unwrap_or_default()
    }

    fn name(&self, place: &Place) -> String {
        let properties = "org.freedesktop.DBus.Properties";
        let value: zbus::Result<OwnedValue> =
            self.call(place, properties, "Get", &(ACCESSIBLE, "Name"));
        let name = value.ok().and_then(|value| String::try_from(value).ok());
        clip(&name.unwrap_or_default())
    }

    /// `None` se o elemento sumiu ou não respondeu.
    fn traits(&self, place: &Place) -> Option<(Traits, bool)> {
        let role = self.call(place, ACCESSIBLE, "GetRole", &()).ok()?;
        let states: Vec<u32> = self.call(place, ACCESSIBLE, "GetState", &()).ok()?;
        let interfaces: Vec<String> = self
            .call(place, ACCESSIBLE, "GetInterfaces", &())
            .unwrap_or_default();
        let has = |name: &str| interfaces.iter().any(|known| known == name);
        let traits = Traits {
            role,
            states: States::new(&states),
            has_action: has(ACTION),
            has_text: has(TEXT),
            has_editable_text: has(EDITABLE_TEXT),
        };
        Some((traits, has(COMPONENT)))
    }

    fn extents(&self, place: &Place, relative_to: u32) -> Option<Rect> {
        let found = self.call(place, COMPONENT, "GetExtents", &(relative_to,));
        let (x, y, width, height): (i32, i32, i32, i32) = found.ok()?;
        let size = |value: i32| u32::try_from(value).unwrap_or_default();
        Some(Rect::new(x, y, size(width), size(height)))
    }

    fn value(&self, place: &Place) -> Option<String> {
        let end = i32::try_from(MAX_TEXT).unwrap_or(i32::MAX);
        let text: zbus::Result<String> = self.call(place, TEXT, "GetText", &(0i32, end));
        // Alguns só aceitam -1, que quer dizer "até o fim".
        let text = text.or_else(|_| self.call(place, TEXT, "GetText", &(0i32, -1i32)));
        text.ok().map(|text| clip(&text))
    }

    /// As janelas do programa, na acessibilidade.
    fn tops(&self, process: u32) -> Vec<Place> {
        let Ok(root) = OwnedObjectPath::try_from(REGISTRY.1) else {
            return Vec::new();
        };
        let programs = self.children(&(REGISTRY.0.to_owned(), root)).into_iter();
        programs
            .filter(|(name, _)| self.process_of(name) == Some(process))
            .flat_map(|program| self.children(&program))
            .collect()
    }
}

fn clip(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

/// Como traduzir os lugares que o programa informa para pontos da tela.
#[derive(Clone, Copy)]
struct Frame {
    relative_to: u32,
    x: i32,
    y: i32,
}

impl Frame {
    /// Nem todo programa sabe onde está na tela; todos sabem em relação à própria janela.
    fn new(bus: &Bus, top: &Place, on_screen: Rect) -> Self {
        let told = bus.extents(top, SCREEN);
        let agrees = |told: Rect| {
            let near = |a: i32, b: i32| a.abs_diff(b) <= SLACK;
            near(told.x, on_screen.x) && near(told.y, on_screen.y)
        };
        if told.is_some_and(agrees) {
            return Self {
                relative_to: SCREEN,
                x: 0,
                y: 0,
            };
        }
        Self {
            relative_to: WINDOW,
            x: on_screen.x,
            y: on_screen.y,
        }
    }

    fn place(self, bus: &Bus, element: &Place) -> Rect {
        let area = bus.extents(element, self.relative_to);
        let area = area.unwrap_or(Rect::new(0, 0, 0, 0));
        Rect {
            x: area.x.saturating_add(self.x),
            y: area.y.saturating_add(self.y),
            ..area
        }
    }
}

struct Walked {
    nodes: Vec<Raw<String>>,
    places: Vec<Place>,
    roles: Vec<u32>,
}

fn walk(bus: &Bus, top: Place, frame: Frame) -> Walked {
    let deadline = Instant::now() + WALK;
    let mut walked = Walked {
        nodes: Vec::new(),
        places: Vec::new(),
        roles: Vec::new(),
    };
    let mut pending = vec![(top, None)];
    while let Some((place, parent)) = pending.pop() {
        if walked.nodes.len() >= MAX_VISITED || Instant::now() > deadline {
            break;
        }
        let Some((traits, has_place)) = bus.traits(&place) else {
            continue;
        };
        // O que não está à mostra, como as outras abas, traria árvores enormes.
        let hidden = parent.is_some() && !traits.states.has(SHOWING);
        if traits.is_chrome() || (hidden && traits.role != PASSWORD_TEXT) {
            continue;
        }
        let empty = Rect::new(0, 0, 0, 0);
        let value = traits.has_value().then(|| bus.value(&place)).flatten();
        let node = Raw {
            parent,
            role: traits.role(),
            name: bus.name(&place),
            value,
            bounds: if has_place {
                frame.place(bus, &place)
            } else {
                empty
            },
            state: traits.state(),
            capabilities: traits.capabilities(),
            key: key(&place),
        };
        let index = walked.nodes.len();
        let children = bus.children(&place).into_iter().rev();
        pending.extend(children.map(|child| (child, Some(index))));
        walked.nodes.push(node);
        walked.places.push(place);
        walked.roles.push(traits.role);
    }
    walked
}

/// O retrato e, na mesma ordem dos nós, os elementos.
struct Scene {
    snapshot: UiSnapshot,
    places: Vec<Place>,
}

pub(crate) struct Atspi {
    display: Arc<Display>,
    bus: Mutex<Option<Arc<Bus>>>,
    registry: Mutex<Registry<String>>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key_of(info: &WindowInfo) -> WindowKey {
    (info.identity.id.0, info.identity.process_id)
}

fn silent<E>(_: E) -> PlatformError {
    backend("a acessibilidade não respondeu")
}

impl Atspi {
    pub(crate) fn new(display: Arc<Display>) -> Self {
        Self {
            display,
            bus: Mutex::default(),
            registry: Mutex::default(),
        }
    }

    fn bus(&self) -> Result<Arc<Bus>, PlatformError> {
        let mut bus = lock(&self.bus);
        if let Some(bus) = &*bus {
            return Ok(Arc::clone(bus));
        }
        let opened = Arc::new(Bus::open().map_err(silent)?);
        Ok(Arc::clone(bus.insert(opened)))
    }

    pub(crate) fn is_available(&self) -> bool {
        self.bus().is_ok()
    }

    /// A janela do servidor X11 e a mesma janela na acessibilidade.
    fn find(&self, id: WindowId) -> Result<(WindowInfo, Place, Frame), PlatformError> {
        let missing = PlatformError::WindowNotFound;
        let handle = window::handle_of(id).ok_or(missing.clone())?;
        let info = window::describe(&self.display, handle).ok_or(missing.clone())?;
        let on_screen = window::outer(&self.display, handle).ok_or(missing)?;
        let bus = self.bus()?;
        let mut tops = bus.tops(info.identity.process_id);
        tops.retain(|top| bus.traits(top).is_some_and(|(t, _)| t.is_top_level()));
        let titled = |top: &Place| bus.name(top) == info.title;
        let sized = |top: &Place| {
            let told = bus.extents(top, WINDOW);
            told.is_some_and(|told| {
                told.width.abs_diff(on_screen.width) <= SLACK
                    && told.height.abs_diff(on_screen.height) <= SLACK
            })
        };
        let only = tops.len() == 1;
        let place = tops.iter().position(|top| titled(top) && sized(top));
        let place = place.or_else(|| tops.iter().position(titled));
        let place = place.or(only.then_some(0));
        let place = place.ok_or_else(|| backend("o programa não descreve esta janela"))?;
        let top = tops.swap_remove(place);
        let frame = Frame::new(&bus, &top, on_screen);
        Ok((info, top, frame))
    }

    fn scene(&self, id: WindowId) -> Result<Scene, PlatformError> {
        let (info, top, frame) = self.find(id)?;
        let walked = walk(&*self.bus()?, top, frame);
        let keep = select(&walked.nodes, MAX_NODES);
        let mut keep = keep.into_iter().peekable();
        let window = key_of(&info);
        let mut registry = lock(&self.registry);
        let (mut nodes, mut places) = (Vec::new(), Vec::new());
        for (index, (raw, place)) in walked.nodes.into_iter().zip(walked.places).enumerate() {
            if keep.next_if_eq(&index).is_none() {
                continue;
            }
            if let Some(id) = registry.id(window, (raw.key.clone(), 0)) {
                nodes.push(raw.into_node(id));
                places.push(place);
            }
        }
        registry.trim(window, &nodes);
        let generation = registry.generation(window, &info, &nodes);
        Ok(Scene {
            snapshot: UiSnapshot {
                generation,
                window: info,
                nodes,
            },
            places,
        })
    }

    pub(crate) fn tree(&self, id: WindowId) -> Result<UiSnapshot, PlatformError> {
        self.scene(id).map(|scene| scene.snapshot)
    }

    /// `None` quando ninguém diz em que campo da janela da frente está o foco.
    pub(crate) fn focused(&self) -> Result<Option<UiNode>, PlatformError> {
        let Some(front) = window::foreground(&self.display) else {
            return Ok(None);
        };
        let Ok(scene) = self.scene(WindowId(front.into())) else {
            return Ok(None);
        };
        let mut nodes = scene.snapshot.nodes.into_iter().rev();
        // O mais fundo: a caixa em volta do campo também pode dizer que tem o foco.
        let found = nodes.find(|node| node.state.focused);
        Ok(found.filter(|node| is_real_focus(node.role, &node.capabilities)))
    }

    pub(crate) fn invoke(
        &self,
        handle: &ElementHandle,
        action: &ElementAction,
    ) -> Result<(), PlatformError> {
        let scene = self.scene(handle.window)?;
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
        if !node.state.enabled || !node.accepts(action) {
            return Err(PlatformError::UnsupportedAction);
        }
        let (bus, place) = (self.bus()?, &scene.places[index]);
        let done: zbus::Result<bool> = match action {
            ElementAction::SetToggle(wanted) if node.state.checked == Some(*wanted) => {
                return Ok(());
            }
            ElementAction::Press | ElementAction::SetToggle(_) => {
                bus.call(place, ACTION, "DoAction", &(0i32,))
            }
            ElementAction::SetValue(text) => {
                bus.call(place, EDITABLE_TEXT, "SetTextContents", &(text.as_str(),))
            }
            ElementAction::Focus => bus.call(place, COMPONENT, "GrabFocus", &()),
            ElementAction::Select => {
                let index: zbus::Result<i32> = bus.call(place, ACCESSIBLE, "GetIndexInParent", &());
                let parent = parent_of(&bus, place).ok_or(PlatformError::ElementNotFound)?;
                index.and_then(|index| bus.call(&parent, SELECTION, "SelectChild", &(index,)))
            }
        };
        // Daqui em diante o pedido já saiu: o elemento pode ter agido mesmo sem responder.
        done.map_err(silent)?
            .then_some(())
            .ok_or_else(|| backend("o elemento recusou a ação"))
    }

    /// `true` também quando não dá para saber o que há no ponto.
    pub(crate) fn is_protected_at(&self, id: WindowId, point: Point) -> bool {
        let look = || {
            let (_, top, frame) = self.find(id).ok()?;
            let bus = self.bus().ok()?;
            let at = (point.x - frame.x, point.y - frame.y, frame.relative_to);
            let hit: Place = bus
                .call(&top, COMPONENT, "GetAccessibleAtPoint", &at)
                .ok()?;
            Some(bus.traits(&hit)?.0.role == PASSWORD_TEXT)
        };
        look().unwrap_or(true)
    }

    fn tabs_of(&self, id: WindowId) -> Option<Vec<(Place, String, bool)>> {
        let (_, top, frame) = self.find(id).ok()?;
        let walked = walk(&*self.bus().ok()?, top, frame);
        let tabs = walked.roles.iter().zip(walked.nodes).zip(walked.places);
        let tabs: Vec<_> = tabs
            .filter(|((role, _), _)| **role == PAGE_TAB)
            .map(|((_, node), place)| (place, node.name, node.state.checked == Some(true)))
            .collect();
        // Uma página também pode ter abas desenhadas: na dúvida, nenhuma é informada.
        let active = tabs.iter().filter(|(_, _, active)| *active).count();
        (active == 1).then_some(tabs)
    }

    pub(crate) fn count_tabs(&self, id: WindowId) -> Option<usize> {
        self.tabs_of(id).map(|tabs| tabs.len())
    }

    pub(crate) fn tabs(&self) -> Vec<BrowserTab> {
        let mut browsers = window::list(&self.display);
        browsers.retain(|w| is_browser(&w.identity.process_name) && !w.minimized);
        let mut found = Vec::new();
        for info in browsers {
            let tabs = self.tabs_of(info.identity.id).unwrap_or_default();
            let mut registry = lock(&self.registry);
            for (place, title, active) in tabs {
                found.push(BrowserTab {
                    id: registry.tab(key_of(&info), key(&place)),
                    window: info.identity.id,
                    title,
                    url: None,
                    active,
                });
            }
        }
        let alive: Vec<u64> = found.iter().map(|tab| tab.id).collect();
        lock(&self.registry).keep_tabs(&alive);
        found
    }

    /// Troca de aba e devolve a janela dela.
    pub(crate) fn select_tab(&self, id: u64) -> Result<WindowId, PlatformError> {
        let known = lock(&self.registry).find_tab(id);
        let ((window, _), wanted) = known.ok_or(PlatformError::TabNotFound)?;
        let window = WindowId(window);
        let find = || {
            let tabs = self.tabs_of(window)?;
            tabs.into_iter().find(|(place, _, _)| key(place) == wanted)
        };
        let (place, _, _) = find().ok_or(PlatformError::TabNotFound)?;
        let done: zbus::Result<bool> = self.bus()?.call(&place, ACTION, "DoAction", &(0i32,));
        done.map_err(silent)?;
        for _ in 0..5 {
            if find().is_some_and(|(_, _, active)| active) {
                return Ok(window);
            }
            sleep(Duration::from_millis(60));
        }
        Err(backend("o navegador não trocou de aba"))
    }
}

fn parent_of(bus: &Bus, place: &Place) -> Option<Place> {
    let properties = "org.freedesktop.DBus.Properties";
    let value: zbus::Result<OwnedValue> =
        bus.call(place, properties, "Get", &(ACCESSIBLE, "Parent"));
    <(String, OwnedObjectPath)>::try_from(value.ok()?).ok()
}

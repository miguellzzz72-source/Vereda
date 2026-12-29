//! Prova de que o alvo pedido é o que está na tela agora.

use std::fmt;
use std::time::Duration;

use vereda_domain::{
    ElementHandle, ElementId, Point, SnapshotGeneration, UiNode, UiSnapshot, WindowIdentity,
    WindowInfo,
};

use crate::consent::AuthorizationMismatch;
use crate::surroundings::{is_same_node, still_hold};

/// Onde a ação deve agir, como foi planejada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetSpec {
    Element {
        window: WindowIdentity,
        handle: ElementHandle,
    },
    /// Coordenada de tela escolhida sobre um retrato.
    Point {
        window: WindowIdentity,
        generation: SnapshotGeneration,
        at: Point,
    },
    /// O que estiver com o foco do teclado.
    Focus {
        window: WindowIdentity,
        generation: SnapshotGeneration,
    },
    Window {
        window: WindowIdentity,
    },
    /// Nada na tela, como abrir um endereço.
    Desktop,
}

impl TargetSpec {
    pub fn window(&self) -> Option<&WindowIdentity> {
        match self {
            Self::Element { window, .. }
            | Self::Point { window, .. }
            | Self::Focus { window, .. }
            | Self::Window { window } => Some(window),
            Self::Desktop => None,
        }
    }

    /// A geração do retrato em que o alvo foi escolhido, se ele depende de um.
    pub fn generation(&self) -> Option<SnapshotGeneration> {
        match self {
            Self::Element { handle, .. } => Some(handle.generation),
            Self::Point { generation, .. } | Self::Focus { generation, .. } => Some(*generation),
            Self::Window { .. } | Self::Desktop => None,
        }
    }

    /// O mesmo alvo no retrato `now`, se ele continua igual ao de `seen`.
    ///
    /// Numa página que muda sem parar, o retrato que o modelo viu fica velho antes
    /// de a resposta chegar. Em vez de perguntar de novo ao modelo, observe a tela
    /// e traga o alvo para o retrato novo. Papel, nome, valor, lugar, estado e ID
    /// precisam ser os mesmos; na dúvida, [`TargetMismatch::StaleGeneration`].
    ///
    /// Só atualiza a referência: o gate confere tudo de novo.
    pub fn carry_to(&self, seen: &UiSnapshot, now: &UiSnapshot) -> Result<Self, TargetMismatch> {
        let (Some(window), Some(generation)) = (self.window(), self.generation()) else {
            return Ok(self.clone());
        };
        let of_window = |s: &UiSnapshot| s.window.identity.is_same_window(window);
        if !of_window(seen) || !of_window(now) {
            return Err(TargetMismatch::WindowChanged);
        }
        if seen.window.bounds != now.window.bounds {
            return Err(TargetMismatch::WindowMoved);
        }
        let nodes = match self {
            Self::Element { handle, .. } => (
                Some(find_element(seen, handle.id)?),
                Some(find_element(now, handle.id)?),
            ),
            Self::Point { at, .. } => (node_at(seen, *at), node_at(now, *at)),
            _ => (focused_node(seen), focused_node(now)),
        };
        // Sem elemento, não dá para dizer que é o mesmo lugar.
        let is_same = matches!(nodes, (Some(a), Some(b)) if is_same_node(a, b));
        if seen.generation != generation || !is_same {
            return Err(TargetMismatch::StaleGeneration);
        }
        let mut carried = self.clone();
        match &mut carried {
            Self::Element { handle, .. } => handle.generation = now.generation,
            Self::Point { generation, .. } | Self::Focus { generation, .. } => {
                *generation = now.generation;
            }
            Self::Window { .. } | Self::Desktop => {}
        }
        Ok(carried)
    }

    /// Ignora a geração do retrato.
    fn is_same_place(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Element { window, handle },
                Self::Element {
                    window: other_window,
                    handle: other_handle,
                },
            ) => {
                window == other_window
                    && (handle.window, handle.id) == (other_handle.window, other_handle.id)
            }
            (
                Self::Point { window, at, .. },
                Self::Point {
                    window: other_window,
                    at: other_at,
                    ..
                },
            ) => window == other_window && at == other_at,
            (Self::Focus { window, .. }, Self::Focus { window: other, .. })
            | (Self::Window { window }, Self::Window { window: other }) => window == other,
            (Self::Desktop, Self::Desktop) => true,
            _ => false,
        }
    }
}

/// Estado do sistema, lido imediatamente antes de decidir.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct LiveDesktop {
    pub windows: Vec<WindowInfo>,
    pub foreground: Option<WindowIdentity>,
    /// Elemento com o foco do teclado, com o conteúdo dele.
    pub focus: Option<UiNode>,
    /// Geração atual da janela-alvo, lida agora. Sem ela, nada que dependa de um
    /// retrato passa: não haveria como saber se a tela mudou.
    pub generation: Option<SnapshotGeneration>,
}

impl LiveDesktop {
    fn find(&self, expected: &WindowIdentity) -> Result<&WindowInfo, TargetMismatch> {
        let found = self
            .windows
            .iter()
            .find(|w| w.identity.id == expected.id)
            .ok_or(TargetMismatch::WindowGone)?;
        if !found.identity.is_same_window(expected) {
            return Err(TargetMismatch::WindowChanged);
        }
        Ok(found)
    }

    /// Mouse e teclado chegam a quem está na frente, não a quem foi planejado.
    fn require_front(&self, expected: &WindowIdentity) -> Result<&WindowInfo, TargetMismatch> {
        let window = self.find(expected)?;
        if window.minimized {
            return Err(TargetMismatch::Minimized);
        }
        self.foreground
            .as_ref()
            .filter(|front| front.is_same_window(expected))
            .ok_or(TargetMismatch::NotForeground)?;
        Ok(window)
    }
}

impl fmt::Debug for LiveDesktop {
    /// Títulos podem ter texto do usuário.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids: Vec<_> = self.windows.iter().map(|w| w.identity.id).collect();
        f.debug_struct("LiveDesktop")
            .field("windows", &ids)
            .field("foreground", &self.foreground)
            .field("generation", &self.generation)
            .field("focus", &self.focus.as_ref().map(|node| node.role))
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TargetMismatch {
    #[error("não há retrato atual da janela")]
    NoObservation,
    #[error("a tela mudou desde que o alvo foi escolhido")]
    StaleGeneration,
    #[error("a geração atual da tela não foi informada")]
    UnknownGeneration,
    #[error("a janela não existe mais")]
    WindowGone,
    #[error("a janela pertence a outro processo ou a um desconhecido")]
    WindowChanged,
    #[error("a janela mudou de lugar ou de tamanho")]
    WindowMoved,
    #[error("a janela não está na frente")]
    NotForeground,
    #[error("a janela está minimizada")]
    Minimized,
    #[error("o foco do teclado ou o conteúdo do campo mudou")]
    FocusMoved,
    #[error("o ponto está fora da janela")]
    OutsideWindow,
    #[error("o elemento não existe")]
    ElementNotFound,
    #[error("há mais de um elemento com o mesmo ID")]
    AmbiguousElement,
}

/// Um alvo conferido contra a tela.
///
/// Só [`VerifiedTarget::verify`] cria um:
///
/// ```
/// use vereda_policy::{LiveDesktop, TargetSpec, VerifiedTarget};
/// let target = VerifiedTarget::verify(&TargetSpec::Desktop, None, &LiveDesktop::default());
/// assert!(target.is_ok());
/// ```
///
/// Montar a prova à mão não compila (campos privados):
///
/// ```compile_fail,E0451
/// use vereda_policy::{TargetSpec, VerifiedTarget};
/// let target = VerifiedTarget {
///     spec: TargetSpec::Desktop,
///     node: None,
///     window: None,
///     surroundings: Vec::new(),
/// };
/// ```
///
/// Nem guardar uma cópia para depois:
///
/// ```compile_fail,E0599
/// use vereda_policy::{LiveDesktop, TargetSpec, VerifiedTarget};
/// let target = VerifiedTarget::verify(&TargetSpec::Desktop, None, &LiveDesktop::default());
/// let copy = target.unwrap().clone();
/// ```
pub struct VerifiedTarget {
    spec: TargetSpec,
    /// O elemento como estava ao conferir, com o conteúdo.
    node: Option<UiNode>,
    window: Option<WindowInfo>,
    /// Tudo o que havia na janela, se o alvo depende de um retrato.
    surroundings: Vec<UiNode>,
}

impl VerifiedTarget {
    /// Confere janela, geração do retrato e elemento contra o que se observa agora.
    pub fn verify(
        spec: &TargetSpec,
        snapshot: Option<&UiSnapshot>,
        live: &LiveDesktop,
    ) -> Result<Self, TargetMismatch> {
        let node = match spec {
            TargetSpec::Desktop => None,
            TargetSpec::Window { window } => {
                live.find(window)?;
                None
            }
            TargetSpec::Element { window, handle } => {
                // Clicar e digitar num elemento também usa mouse e teclado.
                let now = live.require_front(window)?;
                if handle.window != window.id {
                    return Err(TargetMismatch::WindowChanged);
                }
                let snapshot = current(snapshot, window, handle.generation, live)?;
                if snapshot.window.bounds != now.bounds {
                    return Err(TargetMismatch::WindowMoved);
                }
                Some(find_element(snapshot, handle.id)?)
            }
            TargetSpec::Point {
                window,
                generation,
                at,
            } => {
                let now = live.require_front(window)?;
                let snapshot = current(snapshot, window, *generation, live)?;
                if snapshot.window.bounds != now.bounds {
                    return Err(TargetMismatch::WindowMoved);
                }
                if !now.bounds.contains(*at) {
                    return Err(TargetMismatch::OutsideWindow);
                }
                node_at(snapshot, *at)
            }
            TargetSpec::Focus { window, generation } => {
                live.require_front(window)?;
                let snapshot = current(snapshot, window, *generation, live)?;
                let node = focused_node(snapshot);
                if !is_same_focus(node, live.focus.as_ref()) {
                    return Err(TargetMismatch::FocusMoved);
                }
                node
            }
        };
        let window = spec.window().map(|window| live.find(window)).transpose()?;
        let surroundings = snapshot.filter(|_| spec.generation().is_some());
        Ok(Self {
            spec: spec.clone(),
            node: node.cloned(),
            window: window.cloned(),
            surroundings: surroundings.map(|s| s.nodes.clone()).unwrap_or_default(),
        })
    }

    pub fn spec(&self) -> &TargetSpec {
        &self.spec
    }

    /// A janela que receberá a ação, com o título de agora, para mostrar ao usuário.
    pub fn window(&self) -> Option<&WindowInfo> {
        self.window.as_ref()
    }

    /// A pessoa aprovou `self`; diz se `now` ainda é a mesma situação.
    pub(crate) fn still_holds(
        &self,
        now: &Self,
        elapsed: Duration,
    ) -> Result<(), AuthorizationMismatch> {
        let same_node = match (&self.node, &now.node) {
            (Some(before), Some(now)) => is_same_node(before, now),
            (None, None) => true,
            _ => false,
        };
        if !self.spec.is_same_place(&now.spec) || !same_node {
            return Err(AuthorizationMismatch::Target);
        }
        let title = |target: &Self| target.window.as_ref().map(|w| w.title.clone());
        let same_scene =
            title(self) == title(now) && still_hold(&self.surroundings, &now.surroundings, elapsed);
        same_scene
            .then_some(())
            .ok_or(AuthorizationMismatch::Surroundings)
    }

    pub fn element(&self) -> Option<ElementId> {
        self.node.as_ref().map(|node| node.id)
    }

    /// O elemento que receberá a ação, para mostrar ao usuário.
    pub fn node(&self) -> Option<&UiNode> {
        self.node.as_ref()
    }
}

impl fmt::Debug for VerifiedTarget {
    /// Nome e valor do elemento podem ter texto do usuário.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerifiedTarget")
            .field("spec", &self.spec)
            .field("element", &self.element())
            .finish()
    }
}

fn current<'a>(
    snapshot: Option<&'a UiSnapshot>,
    window: &WindowIdentity,
    generation: SnapshotGeneration,
    live: &LiveDesktop,
) -> Result<&'a UiSnapshot, TargetMismatch> {
    let snapshot = snapshot
        .filter(|s| s.window.identity.is_same_window(window))
        .ok_or(TargetMismatch::NoObservation)?;
    let now = live.generation.ok_or(TargetMismatch::UnknownGeneration)?;
    if snapshot.generation != generation || now != generation {
        return Err(TargetMismatch::StaleGeneration);
    }
    Ok(snapshot)
}

/// O elemento com esse ID, se for um só.
pub fn find_element(snapshot: &UiSnapshot, id: ElementId) -> Result<&UiNode, TargetMismatch> {
    let mut found = snapshot.nodes.iter().filter(|node| node.id == id);
    let node = found.next().ok_or(TargetMismatch::ElementNotFound)?;
    if found.next().is_some() {
        return Err(TargetMismatch::AmbiguousElement);
    }
    Ok(node)
}

/// O ID fica de fora: a leitura avulsa do foco pode numerar de outro jeito.
fn is_same_focus(seen: Option<&UiNode>, now: Option<&UiNode>) -> bool {
    match (seen, now) {
        (None, None) => true,
        (Some(seen), Some(now)) => {
            seen.role == now.role
                && seen.name == now.name
                && seen.value == now.value
                && seen.bounds == now.bounds
                && seen.state.protected == now.state.protected
        }
        _ => false,
    }
}

/// O menor elemento sob o ponto; no empate, o último, que é o mais interno da árvore.
pub fn node_at(snapshot: &UiSnapshot, at: Point) -> Option<&UiNode> {
    let area = |node: &UiNode| u64::from(node.bounds.width) * u64::from(node.bounds.height);
    snapshot
        .nodes
        .iter()
        .rev()
        .filter(|node| !node.state.offscreen && node.bounds.contains(at))
        .min_by_key(|node| area(node))
}

/// O elemento com foco. Mais de um vale como nenhum: não se sabe quem recebe a tecla.
pub fn focused_node(snapshot: &UiSnapshot) -> Option<&UiNode> {
    let mut focused = snapshot.nodes.iter().filter(|node| node.state.focused);
    let node = focused.next()?;
    focused.next().is_none().then_some(node)
}

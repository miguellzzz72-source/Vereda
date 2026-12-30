//! O que uma ferramenta enxerga e por onde ela age.

use std::cell::Cell;
use std::sync::Mutex;
use std::time::Duration;

use vereda_chess::Game;
use vereda_domain::{ElementHandle, ElementId, Point, UiNode, UiSnapshot, WindowInfo};
use vereda_platform::{DesktopPlatform, InputAction, PlatformError};

use crate::error::ToolError;

const PAUSE_STEP: Duration = Duration::from_millis(50);

/// O que quem executa decide: tempo, cancelamento e o que pode sair da máquina.
pub trait ToolHost {
    fn pause(&self, duration: Duration);
    fn cancelled(&self) -> bool;
    fn may_send_screenshots(&self) -> bool;
    fn may_send_ui_tree(&self) -> bool;

    /// A partida que está na tela, lembrada entre uma chamada e outra. `None` onde não há
    /// quem a guarde.
    fn chess(&self) -> Option<&Mutex<Option<Game>>> {
        None
    }
}

pub struct ToolContext<'a> {
    platform: &'a dyn DesktopPlatform,
    host: &'a dyn ToolHost,
    window: WindowInfo,
    snapshot: Option<UiSnapshot>,
    dispatched: Cell<bool>,
}

impl std::fmt::Debug for ToolContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolContext")
            .field("window", &self.window.identity)
            .field("dispatched", &self.dispatched.get())
            .finish_non_exhaustive()
    }
}

/// Solta a tecla ou o botão ao sair de escopo, até num `panic`.
struct Held<'h> {
    platform: &'h dyn DesktopPlatform,
    up: &'h dyn Fn() -> InputAction,
    armed: bool,
}

impl Held<'_> {
    fn release(&mut self) -> Result<(), PlatformError> {
        if !std::mem::take(&mut self.armed) {
            return Ok(());
        }
        self.platform
            .send(&(self.up)())
            .or_else(|_| self.platform.release_all())
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        // Não há a quem devolver o erro aqui; `release_all` já foi tentado.
        let _ = self.release();
    }
}

impl<'a> ToolContext<'a> {
    /// `window` é a janela a que a ação está presa; `snapshot`, o retrato que o
    /// modelo viu. Um retrato de outra janela é recusado: os IDs coincidiriam.
    pub fn new(
        platform: &'a dyn DesktopPlatform,
        host: &'a dyn ToolHost,
        window: WindowInfo,
        snapshot: Option<UiSnapshot>,
    ) -> Result<Self, ToolError> {
        let foreign = |s: &UiSnapshot| !s.window.identity.is_same_window(&window.identity);
        if snapshot.as_ref().is_some_and(foreign) {
            return Err(ToolError::WindowChanged);
        }
        Ok(Self {
            platform,
            host,
            window,
            snapshot,
            dispatched: Cell::new(false),
        })
    }

    pub fn platform(&self) -> &dyn DesktopPlatform {
        self.platform
    }

    pub fn host(&self) -> &dyn ToolHost {
        self.host
    }

    pub fn window(&self) -> &WindowInfo {
        &self.window
    }

    pub fn snapshot(&self) -> Option<&UiSnapshot> {
        self.snapshot.as_ref()
    }

    /// `true` se algum pedido com efeito pode ter chegado ao sistema.
    pub(crate) fn dispatched(&self) -> bool {
        self.dispatched.get()
    }

    /// Todo pedido com efeito passa por aqui.
    pub fn effect(
        &self,
        request: impl FnOnce(&dyn DesktopPlatform) -> Result<(), PlatformError>,
    ) -> Result<(), ToolError> {
        self.check_cancelled()?;
        let result = request(self.platform).map_err(ToolError::from);
        if !matches!(&result, Err(error) if error.is_before_dispatch()) {
            self.dispatched.set(true);
        }
        result
    }

    /// Teclado ou ponteiro. Confere a frente e quem está sob o ponteiro logo
    /// antes de cada envio, mesmo no meio de uma ação longa.
    pub fn send(&self, action: &InputAction) -> Result<(), ToolError> {
        self.require_front()?;
        for point in action.points() {
            let top = self.platform.window_at(point)?;
            let top = top.ok_or(PlatformError::UnknownTarget)?;
            if !top.is_same_window(&self.window.identity) {
                return Err(ToolError::Covered);
            }
        }
        self.effect(|platform| platform.send(action))
    }

    /// Aperta, roda `body` e solta sempre que apertar foi ao menos tentado.
    pub(crate) fn hold(
        &self,
        down: &InputAction,
        up: &dyn Fn() -> InputAction,
        body: impl FnOnce() -> Result<(), ToolError>,
    ) -> Result<(), ToolError> {
        let mut held = Held {
            platform: self.platform,
            up,
            armed: true,
        };
        let pressed = self.send(down);
        if matches!(&pressed, Err(error) if error.is_before_dispatch()) {
            held.armed = false;
            return pressed;
        }
        let result = pressed.and_then(|()| body());
        let released = held.release();
        result?;
        Ok(released?)
    }

    pub fn check_cancelled(&self) -> Result<(), ToolError> {
        (!self.host.cancelled())
            .then_some(())
            .ok_or(ToolError::Cancelled)
    }

    /// Espera em fatias curtas, para o cancelamento valer logo.
    pub fn pause_for(&self, total: Duration) -> Result<(), ToolError> {
        self.pause_while(total, || Ok(()))
    }

    /// Espera enquanto a janela-alvo continuar na frente.
    pub(crate) fn pause_in_front(&self, total: Duration) -> Result<(), ToolError> {
        self.pause_while(total, || self.require_front())
    }

    fn pause_while(
        &self,
        total: Duration,
        check: impl Fn() -> Result<(), ToolError>,
    ) -> Result<(), ToolError> {
        let mut waited = Duration::ZERO;
        while waited < total {
            self.check_cancelled()?;
            check()?;
            waited += self.pause_step();
        }
        self.check_cancelled()
    }

    pub(crate) fn pause_step(&self) -> Duration {
        self.host.pause(PAUSE_STEP);
        PAUSE_STEP
    }

    /// Teclado e ponteiro só agem com a janela-alvo, a mesma, na frente e no
    /// mesmo lugar: as coordenadas foram escolhidas sobre ela ali.
    pub fn require_front(&self) -> Result<(), ToolError> {
        let front = self.platform.foreground_window()?;
        front
            .filter(|w| w.identity.is_same_window(&self.window.identity))
            .filter(|w| w.bounds == self.window.bounds && !w.minimized)
            .map(drop)
            .ok_or(ToolError::WindowChanged)
    }

    pub fn node(&self, id: ElementId) -> Result<&UiNode, ToolError> {
        find_enabled(self.snapshot.as_ref().ok_or(ToolError::NoSnapshot)?, id)
    }

    pub fn handle(&self, id: ElementId) -> Result<ElementHandle, ToolError> {
        let snapshot = self.snapshot.as_ref().ok_or(ToolError::NoSnapshot)?;
        Ok(ElementHandle {
            window: self.window.identity.id,
            generation: snapshot.generation,
            id,
        })
    }

    pub fn inside_window(&self, point: Point) -> Result<Point, ToolError> {
        self.window
            .bounds
            .contains(point)
            .then_some(point)
            .ok_or(ToolError::OutsideWindow)
    }

    /// Onde clicar para acertar o elemento. A tela é relida: se mudou desde o
    /// retrato, outra coisa pode estar naquele lugar.
    pub(crate) fn point_of(&self, id: ElementId) -> Result<Point, ToolError> {
        let snapshot = self.snapshot.as_ref().ok_or(ToolError::NoSnapshot)?;
        let now = self.read_tree()?;
        if now.generation != snapshot.generation {
            return Err(PlatformError::StaleElement.into());
        }
        self.inside_window(find_enabled(&now, id)?.bounds.center())
    }

    /// O centro do elemento, ou o ponto pedido; sempre dentro da janela-alvo.
    pub(crate) fn resolve(
        &self,
        element: Option<ElementId>,
        point: Option<Point>,
    ) -> Result<Point, ToolError> {
        match element {
            Some(id) => self.point_of(id),
            None => self.inside_window(point.unwrap_or_else(|| self.window.bounds.center())),
        }
    }

    /// Retrato novo da janela-alvo, para conferir o resultado.
    pub fn read_tree(&self) -> Result<UiSnapshot, ToolError> {
        let tree = self.platform.ui_tree(self.window.identity.id)?;
        if !tree.window.identity.is_same_window(&self.window.identity) {
            return Err(ToolError::WindowChanged);
        }
        Ok(tree)
    }
}

fn find_enabled(tree: &UiSnapshot, id: ElementId) -> Result<&UiNode, ToolError> {
    let node = tree.nodes.iter().find(|n| n.id == id);
    let node = node.ok_or(ToolError::ElementNotFound)?;
    node.state
        .enabled
        .then_some(node)
        .ok_or(ToolError::Disabled)
}

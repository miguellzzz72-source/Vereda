//! Ler a área de trabalho e entregar a leitura ao gate.
//!
//! Tudo aqui pode demorar segundos: rode fora do executor assíncrono.

use std::fmt;

use vereda_domain::{Evidence, UiSnapshot, WindowInfo};
use vereda_platform::{DesktopPlatform, PlatformError};
use vereda_policy::{LiveDesktop, TargetSpec};

use crate::gate::ExecutionGate;

/// O que se viu numa leitura. O retrato é o mesmo que o gate recebeu.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct View {
    pub(crate) front: Option<WindowInfo>,
    pub(crate) snapshot: Option<UiSnapshot>,
    pub(crate) windows: Vec<WindowInfo>,
    /// Por que não há retrato.
    pub(crate) problem: Option<String>,
}

impl fmt::Debug for View {
    /// O conteúdo da tela fica de fora.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("View")
            .field("front", &self.front)
            .field("generation", &self.snapshot.as_ref().map(|s| s.generation))
            .field("problem", &self.problem)
            .finish_non_exhaustive()
    }
}

impl View {
    /// Nada mudou entre as duas leituras.
    pub(crate) fn is_same_scene(&self, other: &Self) -> bool {
        let generation = |view: &Self| view.snapshot.as_ref().map(|s| s.generation);
        self.front == other.front
            && generation(self) == generation(other)
            && self.windows.len() == other.windows.len()
    }

    /// Títulos vazios de janelas protegidas já chegam assim da plataforma.
    fn has_window(&self, window: &WindowInfo) -> bool {
        let same = |w: &&WindowInfo| w.identity.is_same_window(&window.identity);
        self.windows.iter().any(|w| same(&w))
    }
}

/// Lê a janela da frente. Uma falha vira `problem`: o modelo ainda pode abrir ou
/// trazer outra janela.
pub(crate) fn look(gate: &ExecutionGate, platform: &dyn DesktopPlatform) -> View {
    // Antes de ler: um retrato começado antes de uma ação não vale depois dela.
    let ticket = gate.begin_observation();
    let mut view = View::default();
    match read(platform, &mut view) {
        Ok(Some(snapshot)) => match gate.observe(ticket, snapshot.clone()) {
            Ok(()) => view.snapshot = Some(snapshot),
            Err(error) => view.problem = Some(error.to_string()),
        },
        Ok(None) => view.problem = Some("nenhuma janela está na frente".into()),
        Err(error) => view.problem = Some(error.to_string()),
    }
    view
}

fn read(
    platform: &dyn DesktopPlatform,
    view: &mut View,
) -> Result<Option<UiSnapshot>, PlatformError> {
    view.windows = platform.windows()?;
    view.front = platform.foreground_window()?;
    let Some(front) = &view.front else {
        return Ok(None);
    };
    let snapshot = platform.ui_tree(front.identity.id)?;
    // A frente pode ter trocado de dono entre as duas leituras.
    if !snapshot.window.identity.is_same_window(&front.identity) {
        return Err(PlatformError::WindowNotFound);
    }
    Ok(Some(snapshot))
}

/// O estado de agora, para o gate decidir. Só relê a janela se o alvo depende dela.
pub(crate) fn read_live(
    platform: &dyn DesktopPlatform,
    target: &TargetSpec,
) -> Result<LiveDesktop, PlatformError> {
    let mut live = LiveDesktop {
        windows: platform.windows()?,
        foreground: platform.foreground_window()?.map(|w| w.identity),
        focus: None,
        generation: None,
    };
    if let (Some(window), Some(_)) = (target.window(), target.generation()) {
        // Sem a geração o gate recusa como passageiro, e a tela é lida de novo.
        let tree = platform.ui_tree(window.id).ok();
        live.generation = tree.map(|tree| tree.generation);
        live.focus = platform.focused_element()?;
    }
    Ok(live)
}

/// O que a comparação de antes e depois mostra que a ferramenta sozinha não viu: um
/// programa que abriu, ou um efeito que demorou.
pub(crate) fn refine(reported: Evidence, before: &View, after: &View) -> Evidence {
    if reported.confirms_change() {
        return reported;
    }
    // A ferramenta releu o elemento e ele não ficou como pedido: isso é uma falha,
    // mesmo que outra coisa tenha mudado na tela.
    if matches!(reported, Evidence::ValueObserved { .. }) {
        return reported;
    }
    let identity = |view: &View| view.front.as_ref().map(|w| w.identity.clone());
    if let Some(front) = &after.front
        && identity(before) != identity(after)
    {
        return Evidence::WindowFocused {
            window: front.identity.id,
        };
    }
    let (Some(old), Some(new)) = (&before.snapshot, &after.snapshot) else {
        return reported;
    };
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let missing = |from: &UiSnapshot, other: &UiSnapshot| {
        let gone = |id| other.nodes.iter().all(|n| n.id != id);
        count(from.nodes.iter().filter(|n| gone(n.id)).count())
    };
    let is_changed = |node: &&vereda_domain::UiNode| {
        let mut now = new.nodes.iter().filter(|n| n.id == node.id);
        now.any(|n| n != *node)
    };
    let changed = old.nodes.iter().filter(is_changed).count()
        + usize::from(old.window.title != new.window.title);
    let opened = after.windows.iter().filter(|w| !before.has_window(w));
    let evidence = Evidence::TreeChanged {
        added: missing(new, old) + count(opened.count()),
        removed: missing(old, new),
        changed: count(changed),
    };
    if evidence.confirms_change() {
        evidence
    } else {
        reported
    }
}

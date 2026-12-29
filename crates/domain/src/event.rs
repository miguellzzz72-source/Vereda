//! O que acontece numa execução. A interface só projeta estes eventos.

use serde::{Deserialize, Serialize};

use crate::ids::{ActionKey, ElementId, PlanRevision, RunId, WindowId};
use crate::model::{ProviderErrorKind, ProviderKind};
use crate::tool::{RiskTier, ToolName};
use crate::ui::{ElementHandle, Point};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunPhase {
    Idle,
    Observing,
    Planning,
    Dispatching,
    Verifying,
    Recovering,
    Done,
}

/// Onde uma ação vai agir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetRef {
    Element(ElementHandle),
    Point { window: WindowId, at: Point },
    Window(WindowId),
}

/// O que se sabe sobre a entrega de uma ação ao sistema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    NotSent,
    Delivered,
    /// Pode ou não ter chegado.
    Uncertain,
}

impl Delivery {
    /// Na dúvida, só se repete o que não muda nada.
    pub fn may_auto_retry(self, tier: RiskTier) -> bool {
        match self {
            Self::NotSent => true,
            Self::Delivered => false,
            Self::Uncertain => tier == RiskTier::ReadOnly,
        }
    }
}

/// O que foi observado depois de agir. "Executei" e "verifiquei" são coisas diferentes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Evidence {
    TreeChanged {
        added: u32,
        removed: u32,
        changed: u32,
    },
    PixelsChanged {
        tiles: u16,
        total: u16,
    },
    ValueObserved {
        element: ElementId,
        matches_expected: bool,
    },
    ElementAppeared {
        element: ElementId,
    },
    ElementDisappeared {
        element: ElementId,
    },
    WindowFocused {
        window: WindowId,
    },
    NoChange,
    Unavailable {
        reason: String,
    },
}

impl Evidence {
    pub fn confirms_change(&self) -> bool {
        match self {
            Self::TreeChanged {
                added,
                removed,
                changed,
            } => added + removed + changed > 0,
            Self::PixelsChanged { tiles, .. } => *tiles > 0,
            Self::ValueObserved {
                matches_expected, ..
            } => *matches_expected,
            Self::ElementAppeared { .. }
            | Self::ElementDisappeared { .. }
            | Self::WindowFocused { .. } => true,
            Self::NoChange | Self::Unavailable { .. } => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunOutcome {
    Completed,
    Cancelled,
    Stalled,
    /// Chegou ao limite de passos configurado.
    StepLimit,
    /// O modelo precisa de uma informação que só o usuário tem.
    NeedsUser {
        question: String,
    },
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunEvent {
    Utterance {
        text: String,
        partial: bool,
    },
    PhaseChanged {
        phase: RunPhase,
    },
    PlanUpdated {
        revision: PlanRevision,
        steps: Vec<String>,
    },
    ActionProposed {
        key: ActionKey,
        tool: ToolName,
        tier: RiskTier,
    },
    ActionFinished {
        key: ActionKey,
        delivery: Delivery,
        evidence: Evidence,
    },
    /// O gate ou a pessoa não deixou, ou a tela não permitiu. Nada foi enviado.
    ActionRefused {
        key: ActionKey,
        tool: ToolName,
        reason: String,
    },
    /// O que o modelo quer dizer ao usuário.
    Said {
        text: String,
    },
    ConsentAsked {
        key: ActionKey,
        tool: ToolName,
    },
    ConsentAnswered {
        key: ActionKey,
        granted: bool,
    },
    ModelSlow {
        waited_ms: u64,
    },
    TaskStarted {
        task: u32,
    },
    TaskPaused {
        task: u32,
    },
    TaskResumed {
        task: u32,
    },
    TaskFinished {
        task: u32,
        outcome: RunOutcome,
    },
    /// Parte antiga da conversa foi trocada por um resumo.
    ContextCompacted {
        messages: u32,
    },
    ProviderFailed {
        provider: ProviderKind,
        error: ProviderErrorKind,
    },
    /// Algo falhou sem derrubar a execução. Nenhum erro é engolido em silêncio.
    Degraded {
        component: String,
        detail: String,
    },
    RunFinished {
        outcome: RunOutcome,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceRecord {
    pub run: RunId,
    pub sequence: u64,
    /// Milissegundos desde o início da execução.
    pub at_ms: u64,
    pub event: RunEvent,
}

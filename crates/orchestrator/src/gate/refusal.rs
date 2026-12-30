//! Por que o gate não deixou passar.

use vereda_domain::ActionKey;
use vereda_policy::{AuthorizationMismatch, ConsentRequest, RiskReason, TargetMismatch};

use super::request::ProviderReadiness;

/// Resposta negativa do gate.
#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    /// Definitiva para este pedido, salvo se [`Refusal::is_passing`].
    #[error("ação recusada: {0}")]
    Rejected(#[from] Rejection),
    /// O mesmo pedido pode ser avaliado de novo quando a condição mudar.
    #[error("ação em espera: {0}")]
    Hold(#[from] Hold),
    /// Mostre o pedido ao usuário e avalie de novo com a autorização.
    #[error("a ação precisa da autorização do usuário")]
    NeedsConsent(Box<ConsentNeeded>),
}

impl Refusal {
    /// O motivo passa sozinho ou ao observar a tela de novo: o mesmo passo pode ser
    /// reavaliado sem consultar o modelo. Se havia uma autorização, o gate a guardou.
    pub fn is_passing(&self) -> bool {
        match self {
            Self::Hold(_) => true,
            Self::Rejected(Rejection::Target(mismatch)) => match mismatch {
                TargetMismatch::NoObservation
                | TargetMismatch::StaleGeneration
                | TargetMismatch::UnknownGeneration
                | TargetMismatch::WindowMoved
                | TargetMismatch::NotForeground
                | TargetMismatch::Minimized
                | TargetMismatch::FocusMoved => true,
                TargetMismatch::WindowGone
                | TargetMismatch::WindowChanged
                | TargetMismatch::OutsideWindow
                | TargetMismatch::ElementNotFound
                | TargetMismatch::AmbiguousElement => false,
            },
            Self::Rejected(_) | Self::NeedsConsent(_) => false,
        }
    }

    pub(super) fn is_about_consent(&self) -> bool {
        matches!(
            self,
            Self::Rejected(Rejection::Authorization(_) | Rejection::AuthorizationExpired)
        )
    }
}

#[derive(Debug)]
pub struct ConsentNeeded {
    pub request: ConsentRequest,
    /// Vazio quando o motivo é repetir uma ação já entregue.
    pub reasons: Vec<RiskReason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Rejection {
    #[error("a parada de emergência está ativa")]
    Halted,
    #[error("houve uma falha interna no gate")]
    Broken,
    #[error("nenhuma execução está ativa")]
    NoActiveRun,
    #[error("a ação é de outra execução")]
    WrongRun,
    #[error("a ação foi pedida antes de um cancelamento")]
    StaleCancel,
    #[error("a ação foi pedida antes de uma correção do usuário")]
    StaleIntent,
    #[error("a ação é de outra revisão do plano")]
    StaleRevision,
    #[error("esta ação já foi efetivada")]
    AlreadyCommitted,
    /// Ou a mesma ação, reapresentada com uma dica de risco menor.
    #[error("a mesma chave já identifica outra ação")]
    KeyConflict,
    #[error("o passo repete outro que já chegou pela resposta parcial")]
    Echo { original: ActionKey },
    #[error("a revisão atual do plano já tem passos demais")]
    TooManySteps,
    #[error("esta ferramenta não existe neste modo")]
    OutOfScope,
    #[error("a ferramenta não aceita esse tipo de alvo")]
    WrongTargetKind,
    #[error("os argumentos não têm o formato que a política entende")]
    UnreadableArguments,
    #[error("o alvo não é o que os argumentos citam")]
    TargetNotInArguments,
    #[error("alvo não confere: {0}")]
    Target(TargetMismatch),
    #[error("autorização não confere: {0}")]
    Authorization(AuthorizationMismatch),
    #[error("a autorização é anterior a um cancelamento, a uma correção ou a outra ação")]
    AuthorizationExpired,
    #[error("a permissão é de outro gate")]
    ForeignPermit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Hold {
    #[error("outra ação está em andamento")]
    Busy,
    #[error("o provedor do modelo não está pronto")]
    ProviderNotReady(ProviderReadiness),
    #[error("é preciso observar a tela de novo")]
    AwaitingObservation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    #[error("a parada de emergência está ativa")]
    Halted,
    #[error("já há uma execução ativa")]
    RunActive,
    #[error("nenhuma execução está ativa")]
    NoActiveRun,
    #[error("esse ID de execução já foi usado")]
    RunReused,
    #[error("a revisão do plano precisa ser maior que a atual")]
    RevisionNotNewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ObservationError {
    #[error("a captura começou antes da última ação ou navegação")]
    Superseded,
    #[error("o retrato não é mais novo que o anterior")]
    NotNewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a ação pertence a outro gate e lá foi registrada como incerta")]
pub struct ForeignAction;

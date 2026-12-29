//! Como uma tarefa e uma execução terminam.

use std::fmt;

use vereda_domain::RunOutcome;
use vereda_providers::ProviderError;

/// O que impediu a execução de seguir.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// Conexão, conta, cota e tempo chegam como o provedor os classificou.
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error("o modelo se recusou a responder")]
    ModelRefused,
    #[error("o modelo não seguiu o formato de resposta, mesmo avisado do erro")]
    UnusableReplies,
    #[error("a parada de emergência está ativa")]
    Halted,
    #[error("o pedido está vazio")]
    EmptyRequest,
    /// Defeito do próprio Vereda.
    #[error("falha interna: {0}")]
    Internal(String),
}

/// O `Debug` esconde os textos: vêm do modelo e podem citar a tela.
#[derive(Clone, PartialEq, Eq)]
pub enum Outcome {
    Completed {
        summary: String,
    },
    /// O modelo perguntou algo. A próxima chamada de `run` leva a resposta e
    /// continua a mesma tarefa.
    NeedsUser {
        question: String,
    },
    Cancelled,
    /// Vários turnos sem nada novo.
    Stalled,
    StepLimit,
    Failed(Failure),
}

impl fmt::Debug for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Completed { summary } => write!(f, "Completed(<{} bytes>)", summary.len()),
            Self::NeedsUser { question } => write!(f, "NeedsUser(<{} bytes>)", question.len()),
            Self::Cancelled => f.write_str("Cancelled"),
            Self::Stalled => f.write_str("Stalled"),
            Self::StepLimit => f.write_str("StepLimit"),
            Self::Failed(failure) => f.debug_tuple("Failed").field(failure).finish(),
        }
    }
}

impl From<&Outcome> for RunOutcome {
    fn from(outcome: &Outcome) -> Self {
        match outcome {
            Outcome::Completed { .. } => Self::Completed,
            Outcome::NeedsUser { question } => Self::NeedsUser {
                question: question.clone(),
            },
            Outcome::Cancelled => Self::Cancelled,
            Outcome::Stalled => Self::Stalled,
            Outcome::StepLimit => Self::StepLimit,
            Outcome::Failed(failure) => Self::Failed {
                reason: failure.to_string(),
            },
        }
    }
}

/// Uma tarefa que terminou, na ordem em que isso aconteceu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskReport {
    pub task: u32,
    pub outcome: Outcome,
    /// Ações executadas.
    pub steps: u32,
}

/// O resultado de uma chamada de `run`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport {
    /// O desfecho da última tarefa, que é a que o usuário pediu primeiro.
    pub outcome: Outcome,
    /// Todas as tarefas encerradas, inclusive interrupções.
    pub tasks: Vec<TaskReport>,
}

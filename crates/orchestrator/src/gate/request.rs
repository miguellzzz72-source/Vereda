//! O que se pede ao gate.

use vereda_domain::{
    ActionKey, CancelGeneration, IntentGeneration, ProviderErrorKind, RiskTier, ToolName,
};
use vereda_policy::{ActionArgs, TargetSpec};

/// Gerações em vigor quando o passo foi pedido ao modelo.
///
/// Guarde a cerca **antes** de chamar o modelo e use-a em todos os passos da
/// resposta. Ler [`super::ExecutionGate::fence`] só ao receber um passo anularia
/// a proteção: um passo antigo ganharia uma cerca nova.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fence {
    pub cancel: CancelGeneration,
    pub intent: IntentGeneration,
}

/// De que parte da resposta do modelo o passo saiu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOrigin {
    /// Extraído da resposta ainda incompleta.
    Streamed,
    /// Lido da resposta completa, que repete os passos já extraídos.
    ///
    /// Passe por aqui todos os passos dela, em ordem, inclusive os repetidos, e só
    /// depois de avaliar todos os parciais. [`super::Rejection::Echo`] diz que o
    /// passo chegou antes, não que rodou: se o original ficou em espera, é ele que
    /// deve ser reavaliado, com a chave dele.
    FinalResponse,
}

/// Se o provedor do modelo está em condições de conduzir a área de trabalho.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProviderReadiness {
    #[default]
    Unknown,
    Ready,
    Failed(ProviderErrorKind),
}

/// Uma ação concreta, com tudo o que é preciso para decidir sobre ela.
///
/// O gate lê `args` por conta própria e recusa um `target` que não corresponda a
/// eles. Depois de efetivada, a ferramenta deve executar estes mesmos `args`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRequest {
    pub key: ActionKey,
    pub fence: Fence,
    pub origin: StepOrigin,
    pub tool: ToolName,
    pub args: ActionArgs,
    pub target: TargetSpec,
    /// Risco sugerido pelo modelo; só sobe. Mantenha a mesma ao reapresentar o passo.
    pub hint: Option<RiskTier>,
}

impl ActionRequest {
    pub fn new(
        key: ActionKey,
        fence: Fence,
        origin: StepOrigin,
        tool: ToolName,
        args: ActionArgs,
        target: TargetSpec,
    ) -> Self {
        Self {
            key,
            fence,
            origin,
            tool,
            args,
            target,
            hint: None,
        }
    }
}

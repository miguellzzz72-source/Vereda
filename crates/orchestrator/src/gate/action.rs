//! Permissão e ação em andamento: valores de uso único.

use std::sync::Arc;

use std::fmt;

use vereda_domain::{ActionKey, Delivery, RiskTier, UiSnapshot};
use vereda_policy::Authorization;

use super::Shared;
use super::request::ActionRequest;

/// O gate avaliou o pedido e o deixaria passar naquele instante.
///
/// Não autoriza nada sozinha: [`super::ExecutionGate::commit`] a consome e
/// confere tudo de novo. Efetivar uma vez compila:
///
/// ```
/// use vereda_orchestrator::gate::{ExecutionGate, Permit};
/// use vereda_policy::LiveDesktop;
/// fn once(gate: &ExecutionGate, permit: Permit, live: &LiveDesktop) {
///     let _ = gate.commit(permit, live);
/// }
/// ```
///
/// Duas vezes, não:
///
/// ```compile_fail,E0382
/// use vereda_orchestrator::gate::{ExecutionGate, Permit};
/// use vereda_policy::LiveDesktop;
/// fn twice(gate: &ExecutionGate, permit: Permit, live: &LiveDesktop) {
///     let _ = gate.commit(permit, live);
///     let _ = gate.commit(permit, live);
/// }
/// ```
///
/// ```compile_fail,E0277
/// fn needs<T: Clone>() {}
/// needs::<vereda_orchestrator::gate::Permit>();
/// ```
#[derive(Debug)]
#[must_use = "sem `commit` a ação não acontece"]
pub struct Permit {
    pub(super) shared: Arc<Shared>,
    pub(super) request: ActionRequest,
    pub(super) authorization: Option<Authorization>,
}

impl Permit {
    pub fn key(&self) -> ActionKey {
        self.request.key
    }
}

/// Uma ação efetivada, que pode ser enviada ao sistema agora.
///
/// Execute o que está em [`InFlight::request`], consulte
/// [`InFlight::should_stop`] imediatamente antes de enviar e entre as partes de
/// uma ação longa, e devolva-a em [`super::ExecutionGate::finish`]. Descartada
/// sem isso, conta como entrega incerta. Depois de erro, cancelamento ou pânico,
/// quem executa precisa soltar as teclas e botões presos: o gate não alcança a
/// plataforma.
///
/// ```compile_fail,E0277
/// fn needs<T: Clone>() {}
/// needs::<vereda_orchestrator::gate::InFlight>();
/// ```
#[must_use = "descartar conta como entrega incerta; use `finish`"]
pub struct InFlight {
    pub(super) shared: Arc<Shared>,
    pub(super) request: ActionRequest,
    pub(super) tier: RiskTier,
    pub(super) snapshot: Option<UiSnapshot>,
    pub(super) settled: bool,
}

impl fmt::Debug for InFlight {
    /// O conteúdo da tela fica de fora.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InFlight")
            .field("request", &self.request)
            .field("tier", &self.tier)
            .finish_non_exhaustive()
    }
}

impl InFlight {
    /// O retrato usado na decisão. A ferramenta deve resolver elementos neste, e
    /// não em outro. Vazio quando o alvo não depende de um.
    pub fn snapshot(&self) -> Option<&UiSnapshot> {
        self.snapshot.as_ref()
    }

    pub fn key(&self) -> ActionKey {
        self.request.key
    }

    pub fn request(&self) -> &ActionRequest {
        &self.request
    }

    pub fn tier(&self) -> RiskTier {
        self.tier
    }

    /// `true` depois de um cancelamento ou correção. Não espera nenhum bloqueio.
    pub fn should_stop(&self) -> bool {
        self.shared.fence() != self.request.fence
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        if !self.settled {
            self.shared.settle(self.request.key, Delivery::Uncertain);
        }
    }
}

/// Como uma ação terminou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settled {
    pub key: ActionKey,
    pub tier: RiskTier,
    pub delivery: Delivery,
    /// Nunca `true` para ações consequentes.
    pub may_auto_retry: bool,
    /// Solte agora todas as teclas e botões: a ação não terminou como previsto.
    pub must_release_inputs: bool,
}

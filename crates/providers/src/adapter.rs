//! Contrato entre o orquestrador e um provedor.

use async_trait::async_trait;
use vereda_domain::ProviderKind;

use crate::error::ProviderError;
use crate::offer::Offer;
use crate::stream::TurnStream;
use crate::turn::Turn;

/// Um provedor de modelo. Todos os métodos precisam de um runtime do tokio.
///
/// Uma instância vale para um modelo e um endereço. Trocar de modelo ou de provedor é
/// montar outra pelo [`crate::ProviderRegistry`] e encerrar esta. Trocar de conta ou de
/// chave é chamar [`ProviderAdapter::invalidate`].
#[async_trait]
pub trait ProviderAdapter: std::fmt::Debug + Send + Sync {
    fn kind(&self) -> ProviderKind;

    /// Abre a sessão em segundo plano, já com o prompt de sistema que os turnos vão usar.
    /// Não espera nem relata falhas: elas aparecem em `readiness` ou no turno.
    fn warm_up(&self, system: &str);

    /// Confere se a sessão está aberta e a conta é aceita, sem gastar cota do modelo.
    /// Chamadas simultâneas compartilham a mesma sondagem e o resultado fica em cache.
    async fn readiness(&self) -> Result<(), ProviderError>;

    /// O que a conta oferece. Não gasta cota do modelo.
    async fn offer(&self) -> Result<Offer, ProviderError> {
        Ok(Offer::default())
    }

    /// Envia um turno. Só um por vez: com outro em andamento, devolve
    /// [`ProviderError::Busy`]. As falhas do provedor chegam pelo fluxo.
    async fn send_turn(&self, turn: Turn) -> Result<TurnStream, ProviderError>;

    /// Cancela o turno atual. O fluxo termina na hora com
    /// [`crate::StopReason::Cancelled`] e nenhum texto chega depois disso.
    fn cancel_turn(&self);

    /// A conta, a chave ou os ajustes mudaram: esquece a prontidão e a sessão aquecida.
    /// Um turno em andamento termina normalmente.
    fn invalidate(&self);

    /// Cancela o turno e fecha a sessão. O próximo turno abre outra.
    async fn disconnect(&self);

    /// Encerra de vez, esperando os processos saírem. Descartar o adaptador também os mata.
    async fn shutdown(&self);
}

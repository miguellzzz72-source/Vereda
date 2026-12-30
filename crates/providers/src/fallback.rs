//! Troca controlada de provedor.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Mutex;
use vereda_domain::ProviderKind;

use crate::active::ActiveTurn;
use crate::adapter::ProviderAdapter;
use crate::error::ProviderError;
use crate::offer::Offer;
use crate::stream::{TurnSink, TurnStream, turn_channel};
use crate::turn::{StopReason, Turn, TurnEvent};

/// Tenta o provedor reserva quando o principal falha.
///
/// A troca só acontece se a falha permitir ([`ProviderError::allows_fallback`]) e se
/// **nenhum texto** do principal tiver sido entregue: depois do primeiro texto já pode haver
/// passos executados, e recomeçar com outro modelo os repetiria.
///
/// O reserva recebe a conversa e as capturas de tela. Montar este adaptador é a escolha
/// explícita de mandá-las também para ele; nada na crate o monta sozinho.
#[derive(Debug)]
pub struct FallbackAdapter {
    primary: Arc<dyn ProviderAdapter>,
    secondary: Arc<dyn ProviderAdapter>,
    max_response_bytes: usize,
    active: Arc<ActiveTurn>,
    /// Um turno cancelado termina de soltar o provedor antes de o próximo usá-lo.
    relaying: Arc<Mutex<()>>,
}

impl FallbackAdapter {
    pub fn new(
        primary: Arc<dyn ProviderAdapter>,
        secondary: Arc<dyn ProviderAdapter>,
        limits: &crate::Limits,
    ) -> Self {
        Self {
            primary,
            secondary,
            max_response_bytes: limits.max_response_bytes,
            active: Arc::default(),
            relaying: Arc::default(),
        }
    }
}

enum Attempt {
    Done(Result<StopReason, ProviderError>),
    /// Falhou antes de qualquer texto, com um erro que permite a troca.
    Replaceable(ProviderError),
}

/// Repassa um turno. Descartar o fluxo interno, ao cancelar, cancela o provedor.
async fn relay(adapter: &dyn ProviderAdapter, turn: Turn, sink: &mut TurnSink) -> Attempt {
    let cancel = sink.cancel_token().clone();
    if cancel.is_cancelled() {
        return Attempt::Done(Ok(StopReason::Cancelled));
    }
    let mut started = false;
    let error = match adapter.send_turn(turn).await {
        Err(error) => error,
        Ok(mut stream) => loop {
            let event = tokio::select! {
                biased;
                () = cancel.cancelled() => return Attempt::Done(Ok(StopReason::Cancelled)),
                event = stream.next() => event,
            };
            match event {
                Some(Ok(TurnEvent::TextDelta(text))) => {
                    started = true;
                    if let Err(error) = sink.text(text).await {
                        return Attempt::Done(Err(error));
                    }
                }
                Some(Ok(TurnEvent::Finished(reason))) => return Attempt::Done(Ok(reason)),
                Some(Err(error)) => break error,
                None => break ProviderError::Disconnected,
            }
        },
    };
    if !started && error.allows_fallback() {
        Attempt::Replaceable(error)
    } else {
        Attempt::Done(Err(error))
    }
}

#[async_trait]
impl ProviderAdapter for FallbackAdapter {
    fn kind(&self) -> ProviderKind {
        self.primary.kind()
    }

    fn warm_up(&self, system: &str) {
        self.primary.warm_up(system);
        self.secondary.warm_up(system);
    }

    async fn offer(&self) -> Result<Offer, ProviderError> {
        self.primary.offer().await
    }

    /// Pronto se um dos dois estiver; senão, vale o erro do principal.
    async fn readiness(&self) -> Result<(), ProviderError> {
        match self.primary.readiness().await {
            Err(error) if error.allows_fallback() => {
                self.secondary.readiness().await.map_err(|_| error)
            }
            outcome => outcome,
        }
    }

    async fn send_turn(&self, turn: Turn) -> Result<TurnStream, ProviderError> {
        turn.split()?;
        let (mut sink, stream) = turn_channel(self.max_response_bytes);
        let id = self.active.begin(sink.cancel_token())?;
        let primary = Arc::clone(&self.primary);
        let secondary = Arc::clone(&self.secondary);
        let active = Arc::clone(&self.active);
        let relaying = Arc::clone(&self.relaying);
        tokio::spawn(async move {
            let turn_lock = relaying.lock().await;
            let outcome = match relay(&*primary, turn.clone(), &mut sink).await {
                Attempt::Done(outcome) => outcome,
                Attempt::Replaceable(first) => {
                    match relay(&*secondary, turn, &mut sink).await {
                        Attempt::Done(outcome) => outcome,
                        // Os dois falharam: o erro do principal é o que o usuário escolheu.
                        Attempt::Replaceable(_) => Err(first),
                    }
                }
            };
            drop(turn_lock);
            active.end(id);
            sink.finish(outcome).await;
        });
        Ok(stream)
    }

    fn cancel_turn(&self) {
        self.active.cancel();
    }

    fn invalidate(&self) {
        self.primary.invalidate();
        self.secondary.invalidate();
    }

    async fn disconnect(&self) {
        self.cancel_turn();
        self.primary.disconnect().await;
        self.secondary.disconnect().await;
    }

    async fn shutdown(&self) {
        self.active.close();
        self.primary.shutdown().await;
        self.secondary.shutdown().await;
    }
}

impl Drop for FallbackAdapter {
    fn drop(&mut self) {
        self.cancel_turn();
    }
}

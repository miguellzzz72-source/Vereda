//! A ponte entre o protocolo e a sessão.
//!
//! Para a sessão, o outro agente é só mais um provedor de modelo: recebe o que está na tela
//! e devolve o próximo passo. A diferença é que ele pode demorar o quanto quiser.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, mpsc, oneshot};
use vereda_domain::{ProviderKind, ToolName};
use vereda_providers::{
    Limits, ProviderAdapter, ProviderError, Screenshot, StopReason, Turn, TurnStream, turn_channel,
};

/// O que a sessão mostraria ao modelo depois de um passo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    pub screenshots: Vec<Screenshot>,
}

struct Call {
    tool: ToolName,
    args: Value,
    reply: oneshot::Sender<Shown>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DeskError {
    #[error("a sessão foi encerrada")]
    Closed,
}

/// Por onde o protocolo pede passos, um de cada vez.
#[derive(Debug)]
pub struct Desk {
    calls: AsyncMutex<mpsc::Sender<Call>>,
}

impl std::fmt::Debug for Call {
    /// Os argumentos podem ter texto da pessoa.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Call({})", self.tool.as_str())
    }
}

impl Desk {
    /// Faz o passo e devolve o resultado com a tela de depois.
    pub async fn call(&self, tool: ToolName, args: Value) -> Result<Shown, DeskError> {
        // Segura até a resposta: o passo seguinte precisa da tela que este deixar.
        let calls = self.calls.lock().await;
        let (reply, shown) = oneshot::channel();
        let call = Call { tool, args, reply };
        calls.send(call).await.map_err(|_| DeskError::Closed)?;
        shown.await.map_err(|_| DeskError::Closed)
    }
}

/// O provedor que espera o outro agente.
#[derive(Debug)]
pub struct Remote {
    calls: Arc<AsyncMutex<mpsc::Receiver<Call>>>,
    /// Quem está esperando o resultado do último passo.
    waiting: Arc<Mutex<Option<oneshot::Sender<Shown>>>>,
}

/// Os dois lados da ponte.
pub fn link() -> (Desk, Remote) {
    let (sender, receiver) = mpsc::channel(1);
    let desk = Desk {
        calls: AsyncMutex::new(sender),
    };
    let remote = Remote {
        calls: Arc::new(AsyncMutex::new(receiver)),
        waiting: Arc::default(),
    };
    (desk, remote)
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[async_trait]
impl ProviderAdapter for Remote {
    fn kind(&self) -> ProviderKind {
        // Só rótulo: nenhuma conta é usada.
        ProviderKind::ClaudeCode
    }

    fn warm_up(&self, _system: &str) {}

    async fn readiness(&self) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn send_turn(&self, turn: Turn) -> Result<TurnStream, ProviderError> {
        let last = turn.messages.last();
        let text = last.map(|message| message.text.clone()).unwrap_or_default();
        if let Some(reply) = lock(&self.waiting).take() {
            // Quem pediu pode ter desistido de esperar.
            let _ = reply.send(Shown {
                text,
                screenshots: turn.screenshots,
            });
        }
        let (mut sink, stream) = turn_channel(Limits::default().max_response_bytes);
        let cancel = sink.cancel_token().clone();
        let (calls, waiting) = (Arc::clone(&self.calls), Arc::clone(&self.waiting));
        tokio::spawn(async move {
            let next = async { calls.lock().await.recv().await };
            let call = tokio::select! {
                biased;
                () = cancel.cancelled() => return sink.finish(Ok(StopReason::Cancelled)).await,
                call = next => call,
            };
            let Some(Call { tool, args, reply }) = call else {
                return sink.finish(Err(ProviderError::Closed)).await;
            };
            *lock(&waiting) = Some(reply);
            let step = json!({ "steps": [{ "tool": tool.as_str(), "args": args }] });
            let outcome = sink.text(step.to_string()).await;
            sink.finish(outcome.map(|()| StopReason::Complete)).await;
        });
        Ok(stream)
    }

    fn cancel_turn(&self) {}

    fn invalidate(&self) {}

    async fn disconnect(&self) {}

    async fn shutdown(&self) {
        lock(&self.waiting).take();
    }
}

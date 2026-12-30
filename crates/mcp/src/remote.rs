//! A ponte entre o protocolo e a sessão.
//!
//! Para a sessão, o outro agente é só mais um provedor de modelo: recebe o que está na tela
//! e devolve o próximo passo. A diferença é que ele pode demorar o quanto quiser.

use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, Notify, mpsc, oneshot};
use vereda_domain::{ProviderKind, RiskTier, ToolName};
use vereda_orchestrator::SessionSettings;
use vereda_policy::baseline_tier;
use vereda_providers::{
    Limits, ProviderAdapter, ProviderError, Screenshot, StopReason, Turn, TurnStream, turn_channel,
};

use crate::guest::Guest;

/// Entre um passo e outro, quem pede está pensando. Depois disto, foi embora.
const QUIET: Duration = Duration::from_secs(60);
/// Para um passo que a pessoa demora a autorizar, por exemplo.
const PATIENCE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

const LOOK_FIRST: &str = "\
Nada foi feito ainda: esta é a tela de agora, e os números dos elementos podem ter mudado \
desde a última que você viu. Confira e peça o passo de novo.";

/// O que a sessão mostraria ao modelo depois de um passo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    pub screenshots: Vec<Screenshot>,
}

impl From<&str> for Shown {
    fn from(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            screenshots: Vec::new(),
        }
    }
}

struct Call {
    guest: Guest,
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
    pub async fn call(
        &self,
        guest: Guest,
        tool: ToolName,
        args: Value,
    ) -> Result<Shown, DeskError> {
        // Segura até a resposta: o passo seguinte precisa da tela que este deixar.
        let calls = self.calls.lock().await;
        let (reply, shown) = oneshot::channel();
        let call = Call {
            guest,
            tool,
            args,
            reply,
        };
        calls.send(call).await.map_err(|_| DeskError::Closed)?;
        shown.await.map_err(|_| DeskError::Closed)
    }
}

#[derive(Debug)]
struct Inbox {
    calls: mpsc::Receiver<Call>,
    /// O pedido que abriu a visita, ainda por fazer.
    first: Option<Call>,
}

#[derive(Debug, Default)]
struct State {
    /// Quem espera o resultado do passo em andamento.
    waiting: Option<oneshot::Sender<Shown>>,
    /// A tela do turno atual, e quem já a viu.
    screen: Option<Shown>,
    seen_by: Option<Guest>,
    leaving: bool,
    /// Recado para o próximo pedido, no lugar de fazê-lo.
    farewell: Option<String>,
}

/// O provedor que espera o outro agente.
#[derive(Debug)]
pub struct Remote {
    inbox: Arc<AsyncMutex<Inbox>>,
    state: Arc<Mutex<State>>,
    left: Arc<Notify>,
}

/// Os dois lados da ponte.
pub fn link() -> (Desk, Remote) {
    let (sender, calls) = mpsc::channel(1);
    let desk = Desk {
        calls: AsyncMutex::new(sender),
    };
    let remote = Remote {
        inbox: Arc::new(AsyncMutex::new(Inbox { calls, first: None })),
        state: Arc::default(),
        left: Arc::default(),
    };
    (desk, remote)
}

/// Os limites que contêm um modelo solto não valem aqui: quem decide parar é o outro lado.
pub fn unhurried(mut settings: SessionSettings) -> SessionSettings {
    settings.limits.max_steps = None;
    settings.limits.stall_turns = u8::MAX;
    settings.timings.model_timeout = PATIENCE;
    settings.timings.slow_model_notice = PATIENCE;
    settings
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Remote {
    /// Espera alguém pedir algo, sem fazer nada ainda. `None` quando não virá mais ninguém.
    pub async fn knock(&self) -> Option<Guest> {
        let mut inbox = self.inbox.lock().await;
        lock(&self.state).leaving = false;
        loop {
            if let Some(call) = &inbox.first {
                return Some(call.guest.clone());
            }
            let call = inbox.calls.recv().await?;
            match lock(&self.state).farewell.take() {
                // Quem pediu pode ter desistido de esperar.
                Some(text) => drop(call.reply.send(text.as_str().into())),
                None => inbox.first = Some(call),
            }
        }
    }

    /// Responde `text` a tudo o que for pedido, até o futuro ser descartado.
    pub async fn turn_away(&self, text: &str) -> Infallible {
        let mut inbox = self.inbox.lock().await;
        if let Some(call) = inbox.first.take() {
            let _ = call.reply.send(text.into());
        }
        while let Some(call) = inbox.calls.recv().await {
            let _ = call.reply.send(text.into());
        }
        std::future::pending().await
    }

    /// `true` com um passo em andamento. Entre passos, quem pede está pensando.
    pub fn is_busy(&self) -> bool {
        lock(&self.state).waiting.is_some()
    }

    /// Encerra a visita sem esperar o silêncio.
    pub fn leave(&self) {
        lock(&self.state).leaving = true;
        self.left.notify_one();
    }

    /// Conta por que a visita acabou a quem espera um passo ou, se não houver ninguém e
    /// `insist`, ao próximo que pedir algo.
    pub fn dismiss(&self, text: &str, insist: bool) {
        let mut state = lock(&self.state);
        match state.waiting.take() {
            Some(reply) => drop(reply.send(text.into())),
            None if insist => state.farewell = Some(text.to_owned()),
            None => {}
        }
    }
}

/// O próximo passo, ou `None` se a visita acabou.
async fn next_step(
    inbox: &AsyncMutex<Inbox>,
    state: &Mutex<State>,
    left: &Notify,
) -> Result<Option<Value>, ProviderError> {
    let mut inbox = inbox.lock().await;
    loop {
        let call = match inbox.first.take() {
            Some(call) => call,
            None => tokio::select! {
                biased;
                () = left.notified() => {
                    if lock(state).leaving {
                        return Ok(None);
                    }
                    // Sobra de uma visita que já tinha acabado.
                    continue;
                }
                call = tokio::time::timeout(QUIET, inbox.calls.recv()) => match call {
                    Ok(call) => call.ok_or(ProviderError::Closed)?,
                    Err(_) => return Ok(None),
                },
            },
        };
        let mut state = lock(state);
        if state.seen_by.as_ref() != Some(&call.guest) {
            state.seen_by = Some(call.guest);
            // Um número lido em outra tela poderia ser, nesta, outro botão.
            if baseline_tier(call.tool) != RiskTier::ReadOnly
                && let Some(mut screen) = state.screen.clone()
            {
                screen.text = format!("{LOOK_FIRST}\n\n{}", screen.text);
                let _ = call.reply.send(screen);
                continue;
            }
        }
        state.waiting = Some(call.reply);
        return Ok(Some(
            json!({ "tool": call.tool.as_str(), "args": call.args }),
        ));
    }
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
        let shown = Shown {
            text: last.map(|message| message.text.clone()).unwrap_or_default(),
            screenshots: turn.screenshots,
        };
        {
            let mut state = lock(&self.state);
            state.screen = Some(shown.clone());
            match state.waiting.take() {
                Some(reply) => drop(reply.send(shown)),
                None => state.seen_by = None,
            }
        }
        let (mut sink, stream) = turn_channel(Limits::default().max_response_bytes);
        let cancel = sink.cancel_token().clone();
        let (inbox, state) = (Arc::clone(&self.inbox), Arc::clone(&self.state));
        let left = Arc::clone(&self.left);
        tokio::spawn(async move {
            let step = tokio::select! {
                biased;
                () = cancel.cancelled() => return sink.finish(Ok(StopReason::Cancelled)).await,
                step = next_step(&inbox, &state, &left) => step,
            };
            let step = match step {
                Ok(step) => step.unwrap_or_else(
                    || json!({ "tool": "finish", "args": { "summary": "Visita encerrada." } }),
                ),
                Err(error) => return sink.finish(Err(error)).await,
            };
            let outcome = sink.text(json!({ "steps": [step] }).to_string()).await;
            sink.finish(outcome.map(|()| StopReason::Complete)).await;
        });
        Ok(stream)
    }

    fn cancel_turn(&self) {}

    fn invalidate(&self) {}

    async fn disconnect(&self) {}

    async fn shutdown(&self) {
        lock(&self.state).waiting.take();
    }
}

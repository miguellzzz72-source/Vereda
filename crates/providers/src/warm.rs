//! Adaptador com sessão aquecida, comum a CLIs e APIs.
//!
//! Cada família implementa só [`Driver`]. Ciclo de vida, cancelamento, prontidão, prazos e
//! limpeza ficam aqui, para valerem igual para todas.

use std::fmt::Debug;
use std::future::Future;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use vereda_domain::ProviderKind;

use crate::active::ActiveTurn;
use crate::adapter::ProviderAdapter;
use crate::error::{ProviderError, TimeoutPhase};
use crate::limits::Limits;
use crate::offer::Offer;
use crate::readiness::{ReadinessCache, lock};
use crate::stream::{TurnSink, TurnStream, turn_channel};
use crate::turn::{StopReason, Turn};

/// Sessão aberta com um provedor. Descartá-la precisa liberar tudo; `close` só faz isso
/// com calma, esperando o outro lado sair.
#[async_trait]
pub(crate) trait Session: Send + 'static {
    async fn close(self);
}

#[async_trait]
pub(crate) trait Driver: Debug + Send + Sync + 'static {
    type Session: Session;

    fn kind(&self) -> ProviderKind;

    /// Abre uma sessão. Descartar o futuro no meio precisa liberar tudo.
    async fn connect(&self, system: &str) -> Result<Self::Session, ProviderError>;

    /// `true` se a sessão ainda está viva e serve para este prompt e, se já houver um, para
    /// este turno.
    fn fits(&self, session: &Self::Session, system: &str, turn: Option<&Turn>) -> bool;

    /// Confere a conta sem gastar cota do modelo.
    async fn probe(&self, session: &mut Self::Session) -> Result<(), ProviderError>;

    /// O que a conta oferece, sem gastar cota do modelo.
    async fn offer(&self, _session: &mut Self::Session) -> Result<Offer, ProviderError> {
        Ok(Offer::default())
    }

    /// Executa um turno. `Ok` devolve a sessão ao aquecimento; `Err` a descarta.
    async fn run(
        &self,
        session: &mut Self::Session,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, ProviderError>;
}

/// Por que um turno parou antes do fim.
#[derive(Debug)]
pub(crate) enum Interrupted {
    Cancelled,
    Failed(ProviderError),
}

impl Interrupted {
    pub(crate) fn into_outcome(self) -> Result<StopReason, ProviderError> {
        match self {
            Self::Cancelled => Ok(StopReason::Cancelled),
            Self::Failed(error) => Err(error),
        }
    }
}

impl From<ProviderError> for Interrupted {
    fn from(error: ProviderError) -> Self {
        Self::Failed(error)
    }
}

/// Ritmo de um turno: cancelamento, falta de progresso e prazo total.
#[derive(Debug)]
pub(crate) struct Pace {
    cancel: CancellationToken,
    stall: std::time::Duration,
    last_progress: Instant,
    deadline: Instant,
}

impl Pace {
    fn new(limits: &Limits, cancel: CancellationToken) -> Self {
        let now = Instant::now();
        Self {
            cancel,
            stall: limits.stall,
            last_progress: now,
            deadline: now + limits.turn,
        }
    }

    /// Registra que o modelo avançou. Não chame para sinais de vida.
    pub(crate) fn progress(&mut self) {
        self.last_progress = Instant::now();
    }

    /// Espera `work`, mas não além do cancelamento ou dos prazos.
    pub(crate) async fn wait<T>(&self, work: impl Future<Output = T>) -> Result<T, Interrupted> {
        let stalled_at = self.last_progress + self.stall;
        let late = |phase| Err(ProviderError::Timeout(phase).into());
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => Err(Interrupted::Cancelled),
            () = tokio::time::sleep_until(self.deadline) => late(TimeoutPhase::Turn),
            () = tokio::time::sleep_until(stalled_at) => late(TimeoutPhase::Stall),
            done = work => Ok(done),
        }
    }
}

struct Held<S> {
    generation: u64,
    session: S,
}

struct Shared<D: Driver> {
    driver: D,
    limits: Limits,
    slot: tokio::sync::Mutex<Option<Held<D::Session>>>,
    ready: ReadinessCache,
    active: ActiveTurn,
    system: Mutex<Arc<str>>,
    closed: CancellationToken,
    /// Sessões descartadas que ainda estão saindo.
    closing: TaskTracker,
}

impl<D: Driver> Shared<D> {
    /// Tira a sessão do lugar, abrindo outra se a atual não servir.
    async fn open(
        &self,
        slot: &mut Option<Held<D::Session>>,
        system: &str,
        turn: Option<&Turn>,
    ) -> Result<Held<D::Session>, ProviderError> {
        let generation = self.ready.generation();
        if let Some(held) = slot.take() {
            let same = held.generation == generation;
            if same && self.driver.fits(&held.session, system, turn) {
                return Ok(held);
            }
            self.closing.spawn(held.session.close());
        }
        let session = tokio::select! {
            biased;
            () = self.closed.cancelled() => return Err(ProviderError::Closed),
            opened = timeout(self.limits.connect, self.driver.connect(system)) => {
                opened.map_err(|_| ProviderError::Timeout(TimeoutPhase::Connect))??
            }
        };
        Ok(Held {
            generation,
            session,
        })
    }

    async fn offer(&self) -> Result<Offer, ProviderError> {
        let mut slot = self.slot.lock().await;
        let system = Arc::clone(&lock(&self.system));
        let mut held = self.open(&mut slot, &system, None).await?;
        let asked = timeout(self.limits.connect, self.driver.offer(&mut held.session)).await;
        match asked {
            Ok(Ok(offer)) => {
                *slot = Some(held);
                Ok(offer)
            }
            // Pode ter parado no meio de uma resposta: a sessão não serve mais.
            Ok(Err(error)) => {
                self.closing.spawn(held.session.close());
                Err(error)
            }
            Err(_) => {
                self.closing.spawn(held.session.close());
                Err(ProviderError::Timeout(TimeoutPhase::Connect))
            }
        }
    }

    async fn probe(&self) -> Result<(), ProviderError> {
        let mut slot = self.slot.lock().await;
        let system = Arc::clone(&lock(&self.system));
        let mut held = self.open(&mut slot, &system, None).await?;
        let outcome = timeout(self.limits.connect, self.driver.probe(&mut held.session))
            .await
            .unwrap_or(Err(ProviderError::Timeout(TimeoutPhase::Connect)));
        if outcome.is_ok() {
            *slot = Some(held);
        } else {
            self.closing.spawn(held.session.close());
        }
        outcome
    }

    async fn play(&self, turn: &Turn, sink: &mut TurnSink) -> Result<StopReason, ProviderError> {
        let mut slot = self.slot.lock().await;
        if sink.cancel_token().is_cancelled() {
            return Ok(StopReason::Cancelled);
        }
        // Fora do lugar durante o turno: se algo der errado, a sessão é descartada junto.
        let mut held = self.open(&mut slot, &turn.system, Some(turn)).await?;
        let generation = held.generation;
        let mut pace = Pace::new(&self.limits, sink.cancel_token().clone());
        let outcome = self
            .driver
            .run(&mut held.session, turn, sink, &mut pace)
            .await;
        if outcome.is_ok() {
            *slot = Some(held);
        } else {
            self.closing.spawn(held.session.close());
        }
        if !sink.cancel_token().is_cancelled() {
            self.ready.record(generation, outcome.clone().map(drop));
        } else if slot.is_none() {
            // Quem cancelou já foi avisado; o próximo turno encontra outra sessão pronta.
            *slot = self.open(&mut None, &turn.system, None).await.ok();
        }
        outcome
    }

    /// Guarda o prompt de sistema e diz se ele mudou.
    fn remember(&self, system: &str) -> bool {
        let mut current = lock(&self.system);
        let changed = **current != *system;
        if changed {
            *current = Arc::from(system);
        }
        changed
    }
}

/// Adaptador completo sobre um [`Driver`].
pub(crate) struct WarmAdapter<D: Driver> {
    shared: Arc<Shared<D>>,
}

impl<D: Driver> WarmAdapter<D> {
    pub(crate) fn new(driver: D, limits: Limits) -> Self {
        Self {
            shared: Arc::new(Shared {
                driver,
                slot: tokio::sync::Mutex::new(None),
                ready: ReadinessCache::new(limits.ready_ttl, limits.failure_ttl),
                active: ActiveTurn::default(),
                system: Mutex::new(Arc::from("")),
                closed: CancellationToken::new(),
                closing: TaskTracker::new(),
                limits,
            }),
        }
    }

    async fn check(shared: Arc<Shared<D>>) -> Result<(), ProviderError> {
        if shared.closed.is_cancelled() {
            return Err(ProviderError::Closed);
        }
        let probe = || {
            let shared = Arc::clone(&shared);
            async move { shared.probe().await }
        };
        shared.ready.get(probe).await
    }

    async fn close_session(&self) {
        self.shared.active.cancel();
        let held = self.shared.slot.lock().await.take();
        if let Some(held) = held {
            held.session.close().await;
        }
        // Fechado, o contador deixa esperar, mas ainda aceita sessões novas.
        self.shared.closing.close();
        self.shared.closing.wait().await;
    }
}

impl<D: Driver> Debug for WarmAdapter<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("WarmAdapter")
            .field(&self.shared.driver)
            .finish()
    }
}

impl<D: Driver> Drop for WarmAdapter<D> {
    fn drop(&mut self) {
        // As tarefas em andamento soltam o que têm; a última derruba a sessão.
        self.shared.closed.cancel();
        self.shared.active.close();
    }
}

#[async_trait]
impl<D: Driver> ProviderAdapter for WarmAdapter<D> {
    fn kind(&self) -> ProviderKind {
        self.shared.driver.kind()
    }

    fn warm_up(&self, system: &str) {
        if self.shared.remember(system) {
            self.shared.ready.invalidate();
        }
        // O resultado fica no cache de prontidão.
        tokio::spawn(Self::check(Arc::clone(&self.shared)));
    }

    async fn readiness(&self) -> Result<(), ProviderError> {
        Self::check(Arc::clone(&self.shared)).await
    }

    async fn offer(&self) -> Result<Offer, ProviderError> {
        self.shared.offer().await
    }

    async fn send_turn(&self, turn: Turn) -> Result<TurnStream, ProviderError> {
        turn.split()?;
        let (mut sink, stream) = turn_channel(self.shared.limits.max_response_bytes);
        let id = self.shared.active.begin(sink.cancel_token())?;
        self.shared.remember(&turn.system);
        let shared = Arc::clone(&self.shared);
        tokio::spawn(async move {
            let outcome = shared.play(&turn, &mut sink).await;
            // Antes do evento final, para que quem o recebe já possa enviar outro turno.
            shared.active.end(id);
            sink.finish(outcome).await;
        });
        Ok(stream)
    }

    fn cancel_turn(&self) {
        self.shared.active.cancel();
    }

    fn invalidate(&self) {
        self.shared.ready.invalidate();
        // Se um turno estiver usando a sessão, ela é trocada no próximo.
        let idle = self.shared.slot.try_lock().ok().and_then(|mut s| s.take());
        if let Some(held) = idle {
            self.shared.closing.spawn(held.session.close());
        }
    }

    async fn disconnect(&self) {
        self.shared.ready.invalidate();
        self.close_session().await;
    }

    async fn shutdown(&self) {
        self.shared.closed.cancel();
        self.shared.active.close();
        self.shared.ready.invalidate();
        self.close_session().await;
    }
}

//! Cache de prontidão.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use crate::error::ProviderError;

type Outcome = Result<(), ProviderError>;

#[derive(Debug, Default)]
struct State {
    generation: u64,
    known: Option<(Instant, Outcome)>,
    probing: Option<watch::Receiver<Option<Outcome>>>,
}

/// Guarda o resultado da última sondagem e junta as que chegam ao mesmo tempo.
///
/// [`ReadinessCache::invalidate`] avança a geração: uma sondagem iniciada antes disso não
/// é mais aproveitada, nem por quem já esperava por ela.
#[derive(Debug)]
pub struct ReadinessCache {
    state: Arc<Mutex<State>>,
    ready_ttl: Duration,
    failure_ttl: Duration,
}

impl ReadinessCache {
    pub fn new(ready_ttl: Duration, failure_ttl: Duration) -> Self {
        Self {
            state: Arc::default(),
            ready_ttl,
            failure_ttl,
        }
    }

    pub fn generation(&self) -> u64 {
        lock(&self.state).generation
    }

    /// Esquece o resultado e descarta a sondagem em andamento.
    pub fn invalidate(&self) {
        let mut state = lock(&self.state);
        state.generation += 1;
        state.known = None;
        state.probing = None;
    }

    /// Devolve o resultado em cache ou o da sondagem em andamento; sem nenhum dos dois,
    /// inicia uma. A sondagem segue até o fim mesmo que quem a pediu desista.
    pub async fn get<P, F>(&self, probe: P) -> Result<(), ProviderError>
    where
        P: Fn() -> F,
        F: Future<Output = Result<(), ProviderError>> + Send + 'static,
    {
        loop {
            let (generation, mut waiting) = {
                let mut state = lock(&self.state);
                if let Some(outcome) = self.fresh(&state) {
                    return outcome;
                }
                let waiting = match &state.probing {
                    Some(waiting) => waiting.clone(),
                    None => {
                        let waiting = self.start(state.generation, probe());
                        state.probing = Some(waiting.clone());
                        waiting
                    }
                };
                (state.generation, waiting)
            };
            let outcome = match waiting.wait_for(Option::is_some).await {
                Ok(outcome) => outcome.clone().unwrap_or(Err(ProviderError::UNKNOWN)),
                Err(_) => Err(ProviderError::UNKNOWN),
            };
            if self.generation() == generation {
                return outcome;
            }
        }
    }

    /// Registra o que um uso real mostrou, se a geração ainda for a mesma.
    pub fn record(&self, generation: u64, outcome: Result<(), ProviderError>) {
        let mut state = lock(&self.state);
        if state.generation == generation {
            state.known = Some((Instant::now(), outcome));
        }
    }

    fn fresh(&self, state: &State) -> Option<Outcome> {
        let (at, outcome) = state.known.as_ref()?;
        let ttl = match outcome {
            Ok(()) => self.ready_ttl,
            Err(_) => self.failure_ttl,
        };
        (at.elapsed() < ttl).then(|| outcome.clone())
    }

    fn start(
        &self,
        generation: u64,
        probe: impl Future<Output = Outcome> + Send + 'static,
    ) -> watch::Receiver<Option<Outcome>> {
        let (done, waiting) = watch::channel(None);
        let state = Arc::clone(&self.state);
        tokio::spawn(async move {
            // Outra tarefa, para que um pânico na sondagem vire erro e não trave a fila.
            let outcome = tokio::spawn(probe)
                .await
                .unwrap_or(Err(ProviderError::UNKNOWN));
            let mut state = lock(&state);
            if state.generation == generation {
                state.known = Some((Instant::now(), outcome.clone()));
                state.probing = None;
            }
            done.send_replace(Some(outcome));
        });
        waiting
    }
}

/// O estado nunca fica pela metade, então o envenenamento por pânico pode ser ignorado.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

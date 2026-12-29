//! Garante um turno por vez e permite cancelá-lo de fora.

use std::sync::Mutex;

use tokio_util::sync::CancellationToken;

use crate::error::ProviderError;
use crate::readiness::lock;

#[derive(Debug, Default)]
struct State {
    last_id: u64,
    current: Option<(u64, CancellationToken)>,
    closed: bool,
}

#[derive(Debug, Default)]
pub(crate) struct ActiveTurn(Mutex<State>);

impl ActiveTurn {
    /// Ocupa o lugar. Um turno já cancelado não conta como ocupante.
    pub(crate) fn begin(&self, cancel: &CancellationToken) -> Result<u64, ProviderError> {
        let mut state = lock(&self.0);
        if state.closed {
            return Err(ProviderError::Closed);
        }
        if state
            .current
            .as_ref()
            .is_some_and(|(_, current)| !current.is_cancelled())
        {
            return Err(ProviderError::Busy);
        }
        state.last_id += 1;
        let id = state.last_id;
        state.current = Some((id, cancel.clone()));
        Ok(id)
    }

    /// Libera o lugar, se ainda for deste turno.
    pub(crate) fn end(&self, id: u64) {
        let mut state = lock(&self.0);
        if state
            .current
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
        {
            state.current = None;
        }
    }

    pub(crate) fn cancel(&self) {
        if let Some((_, cancel)) = lock(&self.0).current.take() {
            cancel.cancel();
        }
    }

    /// Cancela o turno atual e recusa os próximos.
    pub(crate) fn close(&self) {
        lock(&self.0).closed = true;
        self.cancel();
    }

    pub(crate) fn is_closed(&self) -> bool {
        lock(&self.0).closed
    }
}

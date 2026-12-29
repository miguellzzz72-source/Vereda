//! O último retrato válido da tela e as barreiras que o invalidam.

use std::collections::HashMap;
use std::fmt;

use vereda_domain::{SnapshotGeneration, UiSnapshot, WindowId, WindowIdentity};

use super::refusal::ObservationError;

/// Prova de quando uma captura começou. Peça-a antes de ler a tela.
#[derive(Debug)]
pub struct ObservationTicket {
    epoch: u64,
}

#[derive(Debug, Clone, Copy)]
struct Seen {
    latest: SnapshotGeneration,
    /// Depois de uma navegação, só uma geração maior que `latest` serve.
    must_advance: bool,
}

/// O sistema reaproveita IDs de janela, então o processo faz parte da chave.
type WindowKey = (WindowId, u32);

fn key(window: &WindowIdentity) -> WindowKey {
    (window.id, window.process_id)
}

#[derive(Default)]
pub(super) struct ScreenState {
    snapshot: Option<UiSnapshot>,
    seen: HashMap<WindowKey, Seen>,
    /// Muda a cada barreira; capturas começadas antes dela não valem.
    epoch: u64,
}

impl ScreenState {
    pub(super) fn snapshot(&self) -> Option<&UiSnapshot> {
        self.snapshot.as_ref()
    }

    pub(super) fn ticket(&self) -> ObservationTicket {
        ObservationTicket { epoch: self.epoch }
    }

    pub(super) fn invalidate(&mut self) {
        self.snapshot = None;
        self.epoch = self.epoch.wrapping_add(1);
    }

    pub(super) fn navigated(&mut self, window: &WindowIdentity) {
        self.invalidate();
        if let Some(seen) = self.seen.get_mut(&key(window)) {
            seen.must_advance = true;
        }
    }

    pub(super) fn observe(
        &mut self,
        ticket: ObservationTicket,
        snapshot: UiSnapshot,
    ) -> Result<(), ObservationError> {
        if ticket.epoch != self.epoch {
            return Err(ObservationError::Superseded);
        }
        let window = key(&snapshot.window.identity);
        let is_new = self.seen.get(&window).is_none_or(|seen| {
            snapshot.generation > seen.latest
                || (snapshot.generation == seen.latest && !seen.must_advance)
        });
        if !is_new {
            return Err(ObservationError::NotNewer);
        }
        self.seen.insert(
            window,
            Seen {
                latest: snapshot.generation,
                must_advance: false,
            },
        );
        self.snapshot = Some(snapshot);
        Ok(())
    }
}

impl fmt::Debug for ScreenState {
    /// O conteúdo da tela fica de fora.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScreenState")
            .field("generation", &self.snapshot.as_ref().map(|s| s.generation))
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

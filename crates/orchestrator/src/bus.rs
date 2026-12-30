//! Por onde a execução conta o que faz e recebe o que o usuário quer mudar.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::{Instant, timeout};
use vereda_domain::{RunEvent, RunId, TraceRecord};

use crate::gate::{CancelHandle, ExecutionGate};

/// Mais que a fala mais longa que a voz aceita.
const HOLD_LIMIT: Duration = Duration::from_secs(90);

/// Recebe os eventos da execução. O núcleo nunca escreve o estado da interface:
/// ela, o log e o trace são projeções daqui.
///
/// Chamado em ordem e com um bloqueio tomado: só enfileire. Não chame a sessão de
/// volta nem espere por nada.
pub trait StatusPublisher: Send + Sync {
    fn publish(&self, record: &TraceRecord);
}

/// O que o usuário pode pedir com a execução em andamento.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Correct(String),
    Interrupt(String),
    Replace(String),
    Discard,
    Cancel,
}

impl fmt::Debug for Command {
    /// O pedido é do usuário e pode ser privado.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Correct(_) => "Correct",
            Self::Interrupt(_) => "Interrupt",
            Self::Replace(_) => "Replace",
            Self::Discard => "Discard",
            Self::Cancel => "Cancel",
        })
    }
}

struct Trace {
    run: RunId,
    sequence: u64,
    started: Instant,
}

#[derive(Default)]
struct Inbox {
    open: bool,
    commands: VecDeque<Command>,
    /// A pessoa está falando: nada anda até ela terminar.
    held: bool,
}

impl Inbox {
    fn needs_attention(&self) -> bool {
        self.held || !self.commands.is_empty()
    }
}

/// Une os dois sentidos: comandos entram, eventos saem.
pub(crate) struct EventBus {
    publisher: Arc<dyn StatusPublisher>,
    trace: Mutex<Trace>,
    inbox: Mutex<Inbox>,
    arrived: Notify,
}

impl fmt::Debug for EventBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventBus")
            .field("open", &self.inbox().open)
            .finish_non_exhaustive()
    }
}

impl EventBus {
    pub(crate) fn new(publisher: Arc<dyn StatusPublisher>) -> Self {
        Self {
            publisher,
            trace: Mutex::new(Trace {
                run: RunId(0),
                sequence: 0,
                started: Instant::now(),
            }),
            inbox: Mutex::default(),
            arrived: Notify::new(),
        }
    }

    /// Começa um trace novo, do zero.
    pub(crate) fn start_trace(&self, run: RunId) {
        *self.trace() = Trace {
            run,
            sequence: 0,
            started: Instant::now(),
        };
    }

    /// Outra execução do gate dentro do mesmo trace, como a de uma interrupção.
    pub(crate) fn switch_run(&self, run: RunId) {
        self.trace().run = run;
    }

    pub(crate) fn emit(&self, event: RunEvent) {
        let mut trace = self.trace();
        let elapsed = trace.started.elapsed().as_millis();
        let record = TraceRecord {
            run: trace.run,
            sequence: trace.sequence,
            at_ms: u64::try_from(elapsed).unwrap_or(u64::MAX),
            event,
        };
        trace.sequence += 1;
        self.publisher.publish(&record);
    }

    fn trace(&self) -> MutexGuard<'_, Trace> {
        self.trace.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn inbox(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Passa a aceitar comandos, sem nenhum da execução anterior.
    pub(crate) fn open(&self) {
        *self.inbox() = Inbox {
            open: true,
            ..Inbox::default()
        };
    }

    pub(crate) fn close(&self) {
        *self.inbox() = Inbox::default();
    }

    /// Fecha se nada chegou. Assim uma correção dita no último instante não se perde.
    pub(crate) fn close_if_quiet(&self) -> bool {
        let mut inbox = self.inbox();
        inbox.open = inbox.needs_attention();
        !inbox.open
    }

    pub(crate) fn drain(&self) -> Vec<Command> {
        self.inbox().commands.drain(..).collect()
    }

    /// Há um comando à espera, ou a pessoa está falando.
    pub(crate) fn needs_attention(&self) -> bool {
        self.inbox().needs_attention()
    }

    /// Termina quando a execução precisa parar para ouvir. Não retira nada.
    pub(crate) async fn signal(&self) {
        while !self.needs_attention() {
            // A permissão do `Notify` cobre o que chegar entre as duas linhas.
            self.arrived.notified().await;
        }
    }

    pub(crate) fn is_held(&self) -> bool {
        self.inbox().held
    }

    /// Espera a pessoa terminar de falar. Se ela sumir, a execução segue.
    pub(crate) async fn released(&self) {
        let quiet = async {
            while self.is_held() {
                self.arrived.notified().await;
            }
        };
        if timeout(HOLD_LIMIT, quiet).await.is_err() {
            self.inbox().held = false;
        }
    }

    fn release(&self) {
        self.inbox().held = false;
        self.arrived.notify_one();
    }

    /// Enfileira e levanta a barreira no gate sob o mesmo bloqueio: quem retirar o
    /// comando já encontra a cerca nova.
    fn send(&self, command: Command, barrier: impl FnOnce()) -> Result<(), SteerError> {
        let mut inbox = self.inbox();
        if !inbox.open {
            return Err(SteerError::NotRunning);
        }
        inbox.commands.push_back(command);
        // Era isto que se esperava ouvir.
        inbox.held = false;
        barrier();
        drop(inbox);
        self.arrived.notify_one();
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SteerError {
    #[error("não há execução em andamento")]
    NotRunning,
    #[error("o pedido está vazio")]
    EmptyRequest,
}

/// Dirige a execução em andamento, de qualquer thread.
///
/// Nada pedido ao modelo antes da chamada chega à máquina depois dela: a barreira
/// é levantada na hora, sem esperar a execução perceber.
#[derive(Debug, Clone)]
pub struct RunHandle {
    pub(crate) bus: Arc<EventBus>,
    pub(crate) gate: Arc<ExecutionGate>,
    pub(crate) canceller: CancelHandle,
}

impl RunHandle {
    /// O usuário mudou ou completou o pedido atual. A tarefa continua a mesma.
    pub fn correct(&self, text: &str) -> Result<(), SteerError> {
        self.redirect(Command::Correct(request(text)?))
    }

    /// Para as mãos enquanto a pessoa fala. O próximo comando, ou descartar o valor
    /// devolvido, solta a execução.
    pub fn hold(&self) -> Result<Held, SteerError> {
        let mut inbox = self.bus.inbox();
        if !inbox.open {
            return Err(SteerError::NotRunning);
        }
        inbox.held = true;
        let _ = self.gate.correct_intent();
        drop(inbox);
        self.bus.arrived.notify_one();
        Ok(Held(Arc::clone(&self.bus)))
    }

    /// Faz `text` agora e depois volta à tarefa atual.
    pub fn interrupt(&self, text: &str) -> Result<(), SteerError> {
        self.redirect(Command::Interrupt(request(text)?))
    }

    /// Abandona a tarefa atual e faz `text` no lugar dela.
    pub fn replace(&self, text: &str) -> Result<(), SteerError> {
        self.redirect(Command::Replace(request(text)?))
    }

    /// Abandona a tarefa atual e volta à que ela interrompeu, se houver.
    pub fn discard(&self) -> Result<(), SteerError> {
        self.redirect(Command::Discard)
    }

    /// Para tudo, inclusive as tarefas pausadas.
    pub fn cancel(&self) -> Result<(), SteerError> {
        self.bus.send(Command::Cancel, || self.canceller.cancel())
    }

    /// Para tudo e recusa qualquer ação até [`Self::rearm`]. Vale mesmo sem uma
    /// execução em andamento.
    pub fn emergency_stop(&self) {
        let stop = || self.canceller.emergency_stop();
        if self.bus.send(Command::Cancel, stop).is_err() {
            stop();
        }
    }

    /// Libera depois de uma parada de emergência. Só por um gesto do usuário.
    pub fn rearm(&self) {
        self.gate.rearm();
    }

    fn redirect(&self, command: Command) -> Result<(), SteerError> {
        self.bus.send(command, || {
            // A execução lê a cerca de novo antes do próximo turno.
            let _ = self.gate.correct_intent();
        })
    }
}

/// Uma execução parada à espera do que a pessoa está dizendo.
#[derive(Debug)]
#[must_use = "descartar solta a execução na hora"]
pub struct Held(Arc<EventBus>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.release();
    }
}

pub(crate) fn request(text: &str) -> Result<String, SteerError> {
    let text = text.trim();
    (!text.is_empty())
        .then(|| text.to_owned())
        .ok_or(SteerError::EmptyRequest)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nobody;

    impl StatusPublisher for Nobody {
        fn publish(&self, _: &TraceRecord) {}
    }

    #[test]
    fn um_comando_no_ultimo_instante_impede_o_fechamento() {
        let bus = EventBus::new(Arc::new(Nobody));
        let refused = bus.send(Command::Discard, || panic!("sem execução não há barreira"));
        assert_eq!(refused, Err(SteerError::NotRunning));
        bus.open();
        bus.send(Command::Discard, || {}).unwrap();
        assert!(!bus.close_if_quiet());
        assert_eq!(bus.drain(), [Command::Discard]);
        assert!(bus.close_if_quiet());
        assert!(bus.send(Command::Cancel, || {}).is_err());
    }
}

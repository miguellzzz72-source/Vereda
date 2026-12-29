//! Chamadas que dependem de outros programas, sempre com prazo.
//!
//! Um programa travado não pode travar o agente. Quem espera desiste no prazo; a
//! thread presa fica para trás até o sistema soltá-la. O [`Ticket`] garante que uma
//! ação abandonada antes de começar **nunca** aconteça depois.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use vereda_platform::PlatformError;

use crate::dpi::PhysicalPixels;
use crate::failure::backend;

/// Threads vivas ao mesmo tempo antes de recusar novos pedidos.
const MAX_THREADS: usize = 32;

static THREADS: AtomicUsize = AtomicUsize::new(0);

/// Conta uma thread enquanto ela existir, até num `panic`.
struct Slot;

impl Slot {
    fn take() -> Result<Self, PlatformError> {
        let taken = THREADS.fetch_add(1, Ordering::SeqCst);
        let slot = Self;
        if taken >= MAX_THREADS {
            return Err(backend("muitos programas sem responder"));
        }
        Ok(slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        THREADS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Autorização para agir, que quem espera pode cancelar.
#[derive(Clone, Default)]
pub(crate) struct Ticket {
    /// Uma trava, e não um atômico: cancelar e começar precisam de uma ordem só.
    state: Arc<Mutex<TicketState>>,
}

#[derive(Default)]
struct TicketState {
    started: bool,
    abandoned: bool,
}

impl Ticket {
    /// Chame logo antes de **cada** pedido com efeito.
    pub(crate) fn begin(&self) -> Result<(), PlatformError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.abandoned {
            return Err(backend("o pedido expirou"));
        }
        state.started = true;
        Ok(())
    }

    /// Devolve `true` se algum efeito já podia ter começado.
    fn abandon(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.abandoned = true;
        state.started
    }
}

fn expired(ticket: &Ticket) -> PlatformError {
    backend(if ticket.abandon() {
        "o programa não respondeu a tempo; a ação pode ter acontecido"
    } else {
        "o programa não respondeu a tempo; nada foi feito"
    })
}

/// Roda `job` numa thread própria e espera no máximo `limit`.
pub(crate) fn run<R: Send + 'static>(
    limit: Duration,
    job: impl FnOnce(&Ticket) -> Result<R, PlatformError> + Send + 'static,
) -> Result<R, PlatformError> {
    let slot = Slot::take()?;
    let ticket = Ticket::default();
    let inner = ticket.clone();
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("vereda-prazo".into())
        .spawn(move || {
            let _slot = slot;
            let _pixels = PhysicalPixels::enter();
            // Quem esperava pode ter desistido: não há a quem responder.
            let _ = send.send(job(&inner));
        })
        .map_err(|_| backend("não foi possível criar uma thread"))?;
    match receive.recv_timeout(limit) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => Err(expired(&ticket)),
        Err(RecvTimeoutError::Disconnected) => Err(backend("falha interna do backend")),
    }
}

type Job<S> = Box<dyn FnOnce(Result<&S, PlatformError>) + Send>;

/// Uma thread duradoura com estado próprio, trocada por outra se travar.
pub(crate) struct Worker<S> {
    current: Mutex<Option<Lane<S>>>,
    init: fn() -> Result<S, PlatformError>,
}

struct Lane<S> {
    jobs: Sender<Job<S>>,
    /// Depois de um prazo vencido, ninguém mais manda pedidos para esta thread.
    stuck: Arc<AtomicBool>,
}

impl<S> Clone for Lane<S> {
    fn clone(&self) -> Self {
        Self {
            jobs: self.jobs.clone(),
            stuck: Arc::clone(&self.stuck),
        }
    }
}

impl<S: 'static> Worker<S> {
    /// `init` roda na thread nova; o estado nunca sai dela.
    pub(crate) fn new(init: fn() -> Result<S, PlatformError>) -> Self {
        Self {
            current: Mutex::new(None),
            init,
        }
    }

    fn lane(&self) -> Result<Lane<S>, PlatformError> {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(lane) = current
            .as_ref()
            .filter(|lane| !lane.stuck.load(Ordering::SeqCst))
        {
            return Ok(lane.clone());
        }
        let slot = Slot::take()?;
        let (jobs, inbox) = mpsc::channel::<Job<S>>();
        let init = self.init;
        std::thread::Builder::new()
            .name("vereda-uia".into())
            .spawn(move || {
                let _slot = slot;
                let _pixels = PhysicalPixels::enter();
                let state = init();
                for job in inbox {
                    job(state.as_ref().map_err(Clone::clone));
                }
            })
            .map_err(|_| backend("não foi possível criar uma thread"))?;
        let lane = Lane {
            jobs,
            stuck: Arc::default(),
        };
        *current = Some(lane.clone());
        Ok(lane)
    }

    pub(crate) fn run<R: Send + 'static>(
        &self,
        limit: Duration,
        job: impl FnOnce(&S, &Ticket) -> Result<R, PlatformError> + Send + 'static,
    ) -> Result<R, PlatformError> {
        let lane = self.lane()?;
        let give_up = |error| {
            lane.stuck.store(true, Ordering::SeqCst);
            Err(error)
        };
        let ticket = Ticket::default();
        let inner = ticket.clone();
        let (send, receive) = mpsc::sync_channel(1);
        let boxed: Job<S> = Box::new(move |state| {
            let _ = send.send(state.and_then(|state| job(state, &inner)));
        });
        if lane.jobs.send(boxed).is_err() {
            return give_up(backend("a automação parou; tente de novo"));
        }
        match receive.recv_timeout(limit) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => give_up(expired(&ticket)),
            Err(RecvTimeoutError::Disconnected) => give_up(backend("falha interna do backend")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::time::Instant;

    const SHORT: Duration = Duration::from_millis(40);
    const LONG: Duration = Duration::from_secs(5);

    #[test]
    fn quem_espera_desiste_no_prazo() {
        let start = Instant::now();
        let result = run(SHORT, |_| {
            std::thread::sleep(Duration::from_millis(1500));
            Ok(())
        });
        assert!(result.is_err());
        assert!(start.elapsed() < Duration::from_millis(1200));
    }

    #[test]
    fn acao_abandonada_antes_de_comecar_nunca_acontece() {
        let done = Arc::new(AtomicBool::new(false));
        let (tell, finished) = mpsc::channel();
        let flag = Arc::clone(&done);
        let result = run(SHORT, move |ticket| {
            std::thread::sleep(Duration::from_millis(300));
            let allowed = ticket.begin();
            if allowed.is_ok() {
                flag.store(true, Ordering::SeqCst);
            }
            tell.send(()).unwrap();
            allowed
        });
        let text = result.unwrap_err().to_string();
        assert!(text.contains("nada foi feito"), "{text}");
        finished.recv_timeout(LONG).unwrap();
        assert!(!done.load(Ordering::SeqCst));
    }

    #[test]
    fn depois_de_comecar_o_prazo_vencido_diz_que_pode_ter_acontecido() {
        let result = run(Duration::from_millis(200), |ticket| {
            ticket.begin()?;
            std::thread::sleep(Duration::from_millis(600));
            Ok(())
        });
        assert!(result.unwrap_err().to_string().contains("pode ter"));
    }

    #[test]
    fn um_passo_seguinte_nao_comeca_depois_do_prazo() {
        let ticket = Ticket::default();
        ticket.begin().unwrap();
        assert!(ticket.abandon());
        assert!(ticket.begin().is_err());
    }

    #[test]
    fn thread_travada_e_trocada_por_outra() {
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let worker: Worker<u32> = Worker::new(|| Ok(STARTS.fetch_add(1, Ordering::SeqCst)));
        assert_eq!(worker.run(LONG, |id, _| Ok(*id)).unwrap(), 0);
        let stuck = worker.run(SHORT, |_, _| {
            std::thread::sleep(Duration::from_millis(400));
            Ok(())
        });
        assert!(stuck.is_err());
        assert_eq!(worker.run(LONG, |id, _| Ok(*id)).unwrap(), 1);
    }

    #[test]
    fn panico_no_pedido_vira_erro_e_nao_derruba_o_proximo() {
        let worker: Worker<()> = Worker::new(|| Ok(()));
        let broken: Result<(), _> = worker.run(LONG, |(), _| panic!("de propósito"));
        assert!(broken.is_err());
        assert!(worker.run(LONG, |(), _| Ok(())).is_ok());
    }

    #[test]
    fn falha_ao_iniciar_chega_a_quem_pediu() {
        let worker: Worker<()> = Worker::new(|| Err(PlatformError::NoForeground));
        let result = worker.run(LONG, |(), _| Ok(()));
        assert_eq!(result, Err(PlatformError::NoForeground));
    }
}

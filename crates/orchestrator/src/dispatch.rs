//! Avaliar, efetivar e executar uma ação, de ponta a ponta e sem espera no meio.
//!
//! Tudo aqui bloqueia: rode fora do executor assíncrono. A ação fica com quem a
//! executa, então registrar a entrega e soltar as teclas não dependem de a execução
//! ainda estar esperando por ela.

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use vereda_chess::Game;
use vereda_domain::{Delivery, Evidence, RawStep, Rect, WindowId, WindowIdentity, WindowInfo};
use vereda_platform::{DesktopPlatform, Frame, PlatformError};
use vereda_policy::{Authorization, LiveDesktop};
use vereda_tools::{ToolCall, ToolContext, ToolHost};

use crate::gate::{ActionRequest, ExecutionGate, InFlight, Refusal};
use crate::observe::read_live;

/// O que pode sair da máquina.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sharing {
    pub(crate) screenshots: bool,
    pub(crate) ui_tree: bool,
}

/// O que é preciso para agir.
#[derive(Clone)]
pub(crate) struct Bench {
    pub(crate) gate: Arc<ExecutionGate>,
    pub(crate) platform: Arc<dyn DesktopPlatform>,
    pub(crate) sharing: Sharing,
    /// A partida de xadrez que está na tela.
    pub(crate) board: Arc<Mutex<Option<Game>>>,
}

impl fmt::Debug for Bench {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bench")
            .field("gate", &self.gate)
            .field("sharing", &self.sharing)
            .finish_non_exhaustive()
    }
}

/// Uma ação que chegou à ferramenta.
pub(crate) struct Executed {
    pub(crate) delivery: Delivery,
    pub(crate) evidence: Evidence,
    pub(crate) output: Option<String>,
    pub(crate) image: Option<Frame>,
    pub(crate) error: Option<String>,
}

pub(crate) enum Attempt {
    Executed(Executed),
    Refused(Refusal),
    /// Não deu para ler o estado do sistema. Nada foi enviado.
    Unreadable(PlatformError),
}

/// Solta tudo ao sair de escopo, até num pânico, enquanto estiver armada.
pub(crate) struct ReleaseGuard {
    platform: Arc<dyn DesktopPlatform>,
    armed: bool,
}

impl ReleaseGuard {
    pub(crate) fn new(platform: Arc<dyn DesktopPlatform>) -> Self {
        Self {
            platform,
            armed: true,
        }
    }

    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ReleaseGuard {
    fn drop(&mut self) {
        if self.armed {
            // Não há a quem devolver o erro aqui, e nada mais a tentar.
            let _ = self.platform.release_all();
        }
    }
}

struct Host<'a> {
    action: &'a InFlight,
    sharing: Sharing,
    board: &'a Mutex<Option<Game>>,
}

impl ToolHost for Host<'_> {
    fn pause(&self, duration: Duration) {
        std::thread::sleep(duration);
    }

    fn cancelled(&self) -> bool {
        self.action.should_stop()
    }

    fn may_send_screenshots(&self) -> bool {
        self.sharing.screenshots
    }

    fn may_send_ui_tree(&self) -> bool {
        self.sharing.ui_tree
    }

    fn chess(&self) -> Option<&Mutex<Option<Game>>> {
        Some(self.board)
    }
}

impl Bench {
    pub(crate) fn attempt(
        &self,
        request: &ActionRequest,
        authorization: Option<Authorization>,
    ) -> Attempt {
        let platform = &*self.platform;
        let live = match read_live(platform, &request.target) {
            Ok(live) => live,
            Err(error) => return Attempt::Unreadable(error),
        };
        let permit = match self.gate.evaluate(request, &live, authorization) {
            Ok(permit) => permit,
            Err(refusal) => return Attempt::Refused(refusal),
        };
        // De novo: entre avaliar e agir a tela pode ter mudado.
        let live = match read_live(platform, &request.target) {
            Ok(live) => live,
            Err(error) => return Attempt::Unreadable(error),
        };
        match self.gate.commit(permit, &live) {
            Ok(action) => Attempt::Executed(self.execute(action, &live)),
            Err(refusal) => Attempt::Refused(refusal),
        }
    }

    fn execute(&self, action: InFlight, live: &LiveDesktop) -> Executed {
        let mut release = ReleaseGuard::new(Arc::clone(&self.platform));
        let executed = self.run_tool(&action, live);
        let must_release = match self.gate.finish(action, executed.delivery) {
            Ok(settled) => settled.must_release_inputs,
            Err(_) => true,
        };
        if !must_release {
            release.disarm();
        }
        executed
    }

    /// Executa exatamente os argumentos que o gate aprovou, sobre o retrato que ele usou.
    fn run_tool(&self, action: &InFlight, live: &LiveDesktop) -> Executed {
        let request = action.request();
        let step = RawStep {
            tool: request.tool,
            args: request.args.canonical().to_owned(),
        };
        let host = Host {
            action,
            sharing: self.sharing,
            board: &self.board,
        };
        let snapshot = action.snapshot().cloned();
        let window = snapshot
            .as_ref()
            .map_or_else(|| window_for(action, live), |s| s.window.clone());
        let done = ToolCall::parse(&step).and_then(|call| {
            let context = ToolContext::new(&*self.platform, &host, window, snapshot)?;
            Ok(call.execute(&context))
        });
        match done {
            Ok(done) => Executed {
                delivery: done.delivery,
                evidence: done.evidence,
                output: done.output,
                image: done.image,
                error: done.error.map(|error| error.to_string()),
            },
            // Falhou antes de a ferramenta começar.
            Err(error) => Executed {
                delivery: Delivery::NotSent,
                evidence: Evidence::Unavailable {
                    reason: error.to_string(),
                },
                output: None,
                image: None,
                error: Some(error.to_string()),
            },
        }
    }
}

/// A janela do alvo, ou a da frente quando ele não cita uma.
fn window_for(action: &InFlight, live: &LiveDesktop) -> WindowInfo {
    let wanted = action
        .request()
        .target
        .window()
        .or(live.foreground.as_ref());
    let found = wanted.and_then(|wanted| {
        let mut windows = live.windows.iter();
        windows.find(|w| w.identity.is_same_window(wanted))
    });
    // Sem janela nenhuma: esta nunca confere com outra, então nada age sobre ela.
    found.cloned().unwrap_or_else(|| WindowInfo {
        identity: WindowIdentity {
            id: WindowId(0),
            process_id: 0,
            process_name: String::new(),
        },
        title: String::new(),
        bounds: Rect::new(0, 0, 0, 0),
        minimized: true,
    })
}

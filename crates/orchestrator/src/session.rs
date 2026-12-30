//! A sessão: o que dura entre pedidos e o laço que cumpre cada um.

use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use vereda_config::{Config, Limits, PrivacySettings, Timings};
use vereda_domain::{PlanRevision, RunEvent, RunId, RunPhase};
use vereda_platform::DesktopPlatform;
use vereda_providers::ProviderAdapter;

use crate::agenda::Agenda;
use crate::bus::{Command, EventBus, RunHandle, StatusPublisher, request};
use crate::compact::Compactor;
use crate::consent::ConsentPrompt;
use crate::conversation::Conversation;
use crate::dispatch::{Bench, ReleaseGuard, Sharing};
use crate::gate::{ExecutionGate, RunError};
use crate::manner::Manner;
use crate::observe::View;
use crate::outcome::{Failure, Outcome, RunReport, TaskReport};
use crate::progress::Progress;
use crate::prompt;
use crate::screenshot::Picture;
use crate::state::RunState;
use crate::turn::TurnEnd;

/// Conversa acima disto começa a ser resumida em segundo plano.
const COMPACT_AFTER: usize = 192 * 1024;

/// As peças que a raiz de composição monta.
pub struct SessionParts {
    /// Sempre através de `vereda_platform::Shielded`.
    pub platform: Arc<dyn DesktopPlatform>,
    pub provider: Arc<dyn ProviderAdapter>,
    /// Só desta sessão. A `ConsentAuthority` do par fica com `consent`.
    pub gate: ExecutionGate,
    pub consent: Arc<dyn ConsentPrompt>,
    pub status: Arc<dyn StatusPublisher>,
    pub compactor: Arc<dyn Compactor>,
}

impl fmt::Debug for SessionParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionParts")
            .field("provider", &self.provider)
            .field("gate", &self.gate)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSettings {
    pub limits: Limits,
    pub privacy: PrivacySettings,
    pub timings: Timings,
    pub reply_limits: vereda_stream::Limits,
    pub compact_after_bytes: usize,
    /// O mesmo escopo precisa estar no gate da sessão.
    pub manner: Manner,
}

impl From<&Config> for SessionSettings {
    fn from(config: &Config) -> Self {
        Self {
            limits: config.limits.clone(),
            privacy: config.privacy.clone(),
            timings: config.latency.timings(),
            reply_limits: vereda_stream::Limits::default(),
            compact_after_bytes: COMPACT_AFTER,
            manner: Manner::of(&config.modes),
        }
    }
}

/// Cumpre pedidos, um por vez, guardando a conversa entre eles.
pub struct Session {
    pub(crate) bench: Bench,
    pub(crate) provider: Arc<dyn ProviderAdapter>,
    pub(crate) consent: Arc<dyn ConsentPrompt>,
    pub(crate) bus: Arc<EventBus>,
    pub(crate) settings: SessionSettings,
    pub(crate) system: Arc<str>,
    pub(crate) conversation: Conversation,
    pub(crate) agenda: Agenda,
    pub(crate) revision: PlanRevision,
    /// A execução ativa no gate.
    pub(crate) run: RunId,
    /// A última leitura da tela. É a mesma que o gate tem.
    pub(crate) current: Arc<View>,
    /// Imagens que o modelo pediu, para a próxima mensagem.
    pub(crate) pictures: Vec<Picture>,
    pub(crate) provider_ready: bool,
    /// A tarefa atual acabou de ser retomada.
    pub(crate) recovering: bool,
    /// A pessoa mandou olhar a tela neste pedido.
    pub(crate) peek: bool,
    state: RunState,
    /// A última execução terminou numa pergunta.
    awaiting_answer: bool,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("state", &self.state)
            .field("agenda", &self.agenda)
            .field("conversation", &self.conversation)
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

/// Encerra a execução em qualquer saída: retorno, pânico ou futuro descartado.
struct RunGuard {
    bus: Arc<EventBus>,
    gate: Arc<ExecutionGate>,
    provider: Arc<dyn ProviderAdapter>,
    release: ReleaseGuard,
    finished: bool,
}

impl RunGuard {
    /// `is_clean` diz que nada pode ter ficado preso.
    fn finish(mut self, is_clean: bool) {
        self.finished = true;
        if is_clean {
            self.release.disarm();
        } else {
            self.provider.cancel_turn();
        }
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        self.bus.close();
        // Primeiro o gate: uma ação ainda em andamento para antes de soltar as teclas.
        self.gate.end_run();
        if !self.finished {
            self.provider.cancel_turn();
            self.bus.emit(RunEvent::RunFinished {
                outcome: vereda_domain::RunOutcome::Cancelled,
            });
        }
    }
}

impl Session {
    pub fn new(parts: SessionParts, settings: SessionSettings) -> Self {
        let sharing = Sharing {
            screenshots: settings.privacy.send_screenshots,
            ui_tree: settings.privacy.send_ui_tree,
        };
        Self {
            bench: Bench {
                gate: Arc::new(parts.gate),
                platform: parts.platform,
                sharing,
                board: Arc::default(),
            },
            provider: parts.provider,
            consent: parts.consent,
            bus: Arc::new(EventBus::new(parts.status)),
            system: prompt::system(&settings.privacy, &settings.manner).into(),
            conversation: Conversation::new(parts.compactor, settings.compact_after_bytes),
            settings,
            agenda: Agenda::default(),
            revision: PlanRevision(0),
            run: RunId(0),
            current: Arc::default(),
            pictures: Vec::new(),
            provider_ready: false,
            recovering: false,
            peek: false,
            state: RunState::default(),
            awaiting_answer: false,
        }
    }

    /// Dirige a sessão de outra thread, como a do atalho de emergência ou a da voz.
    pub fn handle(&self) -> RunHandle {
        RunHandle {
            bus: Arc::clone(&self.bus),
            canceller: self.bench.gate.canceller(),
            gate: Arc::clone(&self.bench.gate),
        }
    }

    /// Aquece o provedor com as instruções que os turnos vão usar.
    pub fn warm_up(&self) {
        self.provider.warm_up(&self.system);
    }

    pub fn state(&self) -> RunState {
        self.state
    }

    /// O próximo pedido leva a tela, mesmo num modo que não a vê.
    pub fn show_screen_once(&mut self) {
        self.peek = true;
    }

    /// Cumpre um pedido, ou responde à pergunta que encerrou a execução anterior.
    ///
    /// Descartar o futuro cancela a execução.
    pub async fn run(&mut self, text: &str) -> RunReport {
        let mut tasks = Vec::new();
        let Ok(text) = request(text) else {
            return RunReport {
                outcome: Outcome::Failed(Failure::EmptyRequest),
                tasks,
            };
        };
        self.run = new_run_id();
        self.bus.start_trace(self.run);
        self.bus.open();
        let guard = RunGuard {
            bus: Arc::clone(&self.bus),
            gate: Arc::clone(&self.bench.gate),
            provider: Arc::clone(&self.provider),
            release: ReleaseGuard::new(Arc::clone(&self.bench.platform)),
            finished: false,
        };
        self.state = RunState::default();
        self.provider_ready = false;
        self.recovering = false;
        self.bus.emit(RunEvent::Utterance {
            text: text.clone(),
            partial: false,
        });
        let answers = std::mem::take(&mut self.awaiting_answer) && !self.agenda.is_empty();
        if answers {
            self.conversation.draft.request(prompt::ANSWER, &text);
            self.forget_progress();
        } else {
            self.agenda.clear();
            self.start_task(text);
        }
        let outcome = match self.bench.gate.begin_run(self.run, self.revision) {
            Ok(_) => self.drive(&mut tasks).await,
            Err(RunError::Halted) => Outcome::Failed(Failure::Halted),
            Err(error) => Outcome::Failed(Failure::Internal(error.to_string())),
        };
        self.awaiting_answer = matches!(outcome, Outcome::NeedsUser { .. });
        while !self.awaiting_answer && !self.agenda.is_empty() {
            self.finish_task(&outcome, &mut tasks);
        }
        self.peek = false;
        self.enter(RunPhase::Done);
        self.bus.emit(RunEvent::RunFinished {
            outcome: (&outcome).into(),
        });
        guard.finish(!matches!(outcome, Outcome::Cancelled | Outcome::Failed(_)));
        RunReport { outcome, tasks }
    }

    async fn drive(&mut self, tasks: &mut Vec<TaskReport>) -> Outcome {
        loop {
            // A cerca antes dos comandos: se um chegar entre as duas linhas, ou ele é
            // visto agora, ou os passos deste turno já nascem velhos.
            let fence = self.bench.gate.fence();
            let commands = self.bus.drain();
            if !commands.is_empty() {
                for command in commands {
                    if let Some(outcome) = self.apply(command, tasks) {
                        return outcome;
                    }
                }
                continue;
            }
            if self.bus.is_held() {
                self.bus.released().await;
                continue;
            }
            let outcome = match self.turn(fence).await {
                Ok(TurnEnd::Continue) => continue,
                Ok(TurnEnd::Over(outcome)) => outcome,
                Err(failure) => return Outcome::Failed(failure),
            };
            // Terminou enquanto a pessoa falava: o que ela disser ainda vale.
            self.bus.released().await;
            let ends_run = matches!(outcome, Outcome::NeedsUser { .. } | Outcome::Cancelled)
                || !self.agenda.has_paused();
            if ends_run {
                // O usuário pode ter falado no último instante.
                if self.bus.close_if_quiet() {
                    return outcome;
                }
                continue;
            }
            if self.bus.needs_attention() {
                continue;
            }
            self.finish_task(&outcome, tasks);
            self.resume_task();
        }
    }

    /// Devolve o desfecho se o comando encerra a execução.
    fn apply(&mut self, command: Command, tasks: &mut Vec<TaskReport>) -> Option<Outcome> {
        // O que o usuário acaba de dizer pode desmentir o que se está resumindo.
        self.conversation.invalidate_summary();
        if let Command::Correct(text) | Command::Interrupt(text) | Command::Replace(text) = &command
        {
            self.bus.emit(RunEvent::Utterance {
                text: text.clone(),
                partial: false,
            });
        }
        match command {
            Command::Cancel => return Some(Outcome::Cancelled),
            Command::Correct(text) => {
                self.conversation.draft.request(prompt::CORRECTION, &text);
                self.forget_progress();
                if let Some(task) = self.agenda.current_mut() {
                    task.goal = format!("{}\nCorreção: {text}", task.goal);
                }
            }
            Command::Interrupt(text) => {
                if let Some(task) = self.agenda.current() {
                    self.bus.emit(RunEvent::TaskPaused { task: task.id });
                }
                self.conversation.draft.note(
                    "A tarefa anterior ficou pausada. Faça só o pedido abaixo; depois você \
                     será avisado para retomá-la.\n"
                        .into(),
                );
                self.recovering = false;
                self.start_task(text);
                self.switch_run();
            }
            Command::Replace(text) => {
                self.finish_task(&Outcome::Cancelled, tasks);
                self.abandon_note();
                self.recovering = false;
                self.start_task(text);
                self.switch_run();
            }
            Command::Discard => {
                self.finish_task(&Outcome::Cancelled, tasks);
                if self.agenda.is_empty() {
                    return Some(Outcome::Cancelled);
                }
                self.abandon_note();
                self.resume_task();
            }
        }
        None
    }

    fn abandon_note(&mut self) {
        self.conversation
            .draft
            .note("O usuário abandonou a tarefa anterior. Não a continue.\n".into());
    }

    fn start_task(&mut self, goal: String) {
        self.conversation.draft.request(prompt::REQUEST, &goal);
        let task = self.agenda.start(goal);
        self.bus.emit(RunEvent::TaskStarted { task });
    }

    fn finish_task(&mut self, outcome: &Outcome, tasks: &mut Vec<TaskReport>) {
        if let Some(task) = self.agenda.finish() {
            self.bus.emit(RunEvent::TaskFinished {
                task: task.id,
                outcome: outcome.into(),
            });
            tasks.push(TaskReport {
                task: task.id,
                outcome: outcome.clone(),
                steps: task.steps,
            });
        }
    }

    /// Volta à tarefa que foi interrompida. O turno seguinte confere a janela dela.
    fn resume_task(&mut self) {
        if let Some(task) = self.agenda.current() {
            self.bus.emit(RunEvent::TaskResumed { task: task.id });
        }
        self.recovering = true;
        self.enter(RunPhase::Recovering);
        self.switch_run();
    }

    /// Cada tarefa roda com seu próprio ID no gate: nada da outra vale nesta.
    fn switch_run(&mut self) {
        self.bench.gate.end_run();
        self.run = new_run_id();
        self.bus.switch_run(self.run);
        if let Err(error) = self.bench.gate.begin_run(self.run, self.revision) {
            // Uma parada de emergência: o próximo turno encontra o gate sem execução.
            self.degraded("gate", &error.to_string());
        }
    }

    fn forget_progress(&mut self) {
        if let Some(task) = self.agenda.current_mut() {
            task.progress = Progress::default();
        }
    }

    pub(crate) fn enter(&mut self, phase: RunPhase) {
        match self.state.advance(phase) {
            Ok(true) => self.bus.emit(RunEvent::PhaseChanged { phase }),
            Ok(false) => {}
            Err(error) => self.degraded("estado", &error.to_string()),
        }
    }

    pub(crate) fn degraded(&self, component: &str, detail: &str) {
        self.bus.emit(RunEvent::Degraded {
            component: component.to_owned(),
            detail: detail.to_owned(),
        });
    }
}

/// O gate só exige que o ID não se repita.
fn new_run_id() -> RunId {
    let half = || u128::from(RandomState::new().hash_one(std::time::Instant::now()));
    RunId(half() << 64 | half())
}

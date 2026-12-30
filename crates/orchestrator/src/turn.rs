//! Um turno: olhar a tela, perguntar ao modelo e cumprir a resposta.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until, timeout};
use vereda_domain::{Point, RunEvent, RunPhase};
use vereda_platform::CaptureTarget;
use vereda_providers::{ProviderError, StopReason, TimeoutPhase, Turn, TurnEvent, TurnStream};
use vereda_stream::{StreamErrorKind, StreamEvent, StreamParser};

use crate::gate::{Fence, ProviderReadiness, RunError};
use crate::outcome::{Failure, Outcome};
use crate::plan::{Halt, Plan};
use crate::progress::{Turned, screen_of};
use crate::prompt::{self, REQUEST};
use crate::session::Session;

/// Os provedores aceitam até duas imagens por mensagem.
const MAX_PICTURES: usize = 2;
const RETRY_PAUSE: Duration = Duration::from_millis(500);

const CUT: &str = "Sua resposta chegou cortada. Responda de novo, com menos passos.";
const NOT_RUN: &str = "O que não está nos resultados acima não rodou.\n";

pub(crate) enum TurnEnd {
    /// Há mais a fazer, ou o usuário falou.
    Continue,
    Over(Outcome),
}

/// Como a resposta do modelo terminou.
enum Heard {
    Complete,
    /// Fora do formato ou cortada. O texto diz ao modelo o que corrigir.
    Unusable(String),
    Interrupted,
    Refused,
    Failed(ProviderError),
}

enum Item {
    Event(Result<TurnEvent, ProviderError>),
    Signal,
    Timeout,
}

/// Lê o provedor sem parar, mesmo com uma ação em andamento: represar o fluxo
/// pareceria ao provedor um modelo travado. O tamanho da resposta já é limitado.
struct Pump {
    events: mpsc::UnboundedReceiver<Result<TurnEvent, ProviderError>>,
    task: JoinHandle<()>,
}

impl Pump {
    fn new(mut stream: TurnStream) -> Self {
        let (sender, events) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            while let Some(event) = stream.next().await {
                if sender.send(event).is_err() {
                    break;
                }
            }
        });
        Self { events, task }
    }
}

impl Drop for Pump {
    fn drop(&mut self) {
        // Descartar o fluxo cancela o turno no provedor.
        self.task.abort();
    }
}

impl Session {
    pub(crate) async fn turn(&mut self, fence: Fence) -> Result<TurnEnd, Failure> {
        if !self.provider_ready && !self.check_provider().await? {
            return Ok(TurnEnd::Continue);
        }
        self.enter(RunPhase::Observing);
        self.look().await;
        self.prepare_message().await;
        self.maintain_conversation().await;
        if self.bus.needs_attention() {
            return Ok(TurnEnd::Continue);
        }
        self.revision.0 += 1;
        match self.bench.gate.start_revision(self.revision) {
            Ok(()) => {}
            // Alguém cancelou direto no gate.
            Err(RunError::NoActiveRun | RunError::Halted) => {
                return Ok(TurnEnd::Over(Outcome::Cancelled));
            }
            Err(error) => return Err(Failure::Internal(error.to_string())),
        }
        self.enter(RunPhase::Planning);
        let seen = Arc::clone(&self.current);
        let mut plan = Plan::new(self.run, self.revision, fence, seen);
        let heard = self.converse(&mut plan).await;
        if matches!(heard, Heard::Complete) {
            self.bus.emit(RunEvent::PlanUpdated {
                revision: self.revision,
                steps: plan
                    .steps
                    .iter()
                    .map(|step| step.tool.as_str().to_owned())
                    .collect(),
            });
            self.complete(&mut plan).await;
        }
        self.conclude(plan, heard)
    }

    /// `false` se o usuário falou antes de a conferência terminar.
    async fn check_provider(&mut self) -> Result<bool, Failure> {
        let limit = self.settings.timings.model_timeout;
        let checked = tokio::select! {
            biased;
            () = self.bus.signal() => return Ok(false),
            checked = timeout(limit, self.provider.readiness()) => checked,
        };
        match checked.unwrap_or(Err(ProviderError::Timeout(TimeoutPhase::Connect))) {
            Ok(()) => {
                self.provider_ready = true;
                self.bench.gate.set_provider(ProviderReadiness::Ready);
                Ok(true)
            }
            Err(error) => Err(self.provider_failed(error)),
        }
    }

    fn provider_failed(&mut self, error: ProviderError) -> Failure {
        self.provider_ready = false;
        let readiness = ProviderReadiness::Failed(error.kind());
        self.bench.gate.set_provider(readiness);
        self.bus.emit(RunEvent::ProviderFailed {
            provider: self.provider.kind(),
            error: error.kind(),
        });
        Failure::Provider(error)
    }

    /// Põe no rascunho a tela de agora e, ao retomar uma tarefa, o que conferir.
    async fn prepare_message(&mut self) {
        let view = Arc::clone(&self.current);
        if std::mem::take(&mut self.recovering) {
            let note = self.recovery_note();
            self.conversation.draft.note(note);
        }
        if let Some(task) = self.agenda.current_mut() {
            task.window = view.front.as_ref().map(|w| w.identity.clone());
            if let Some(snapshot) = &view.snapshot {
                task.progress.saw_screen(screen_of(snapshot));
            }
        }
        let sees = !self.settings.manner.blind || self.peek;
        if sees && self.settings.privacy.send_screenshots && self.pictures.len() < MAX_PICTURES {
            self.photograph_front().await;
        }
        let mut screen = if !sees {
            "(neste modo, a tela só aparece quando o usuário manda olhar)\n".to_owned()
        } else if self.settings.privacy.send_ui_tree {
            prompt::screen(
                view.snapshot.as_ref(),
                &view.windows,
                view.problem.as_deref(),
            )
        } else {
            "(o usuário não compartilha o conteúdo da tela)\n".to_owned()
        };
        let mut images = Vec::new();
        for picture in self.pictures.drain(..).take(MAX_PICTURES) {
            images.push(picture.image);
            screen.push_str(&format!("IMAGEM {}: {}\n", images.len(), picture.caption));
        }
        self.conversation.draft.set_screen(screen, images);
    }

    async fn photograph_front(&mut self) {
        let Some(front) = self.current.front.clone() else {
            return;
        };
        let platform = Arc::clone(&self.bench.platform);
        let target = CaptureTarget::Window(front.identity.id);
        let frame = tokio::task::spawn_blocking(move || platform.capture(target)).await;
        let corner = Point {
            x: front.bounds.x,
            y: front.bounds.y,
        };
        match frame {
            Ok(Ok(frame)) => {
                self.add_picture(frame, "Janela da frente", Some(corner))
                    .await;
            }
            Ok(Err(error)) => self.degraded("captura", &error.to_string()),
            Err(_) => self.degraded("captura", "a captura falhou por dentro"),
        }
    }

    /// A janela em que se trabalhava pode ter fechado ou perdido a frente.
    fn recovery_note(&self) -> String {
        let Some(task) = self.agenda.current() else {
            return String::new();
        };
        let is_open = |id: &vereda_domain::WindowIdentity| {
            let mut windows = self.current.windows.iter();
            windows.any(|w| w.identity.is_same_window(id))
        };
        let front = self.current.front.as_ref();
        let place = match &task.window {
            None => String::new(),
            Some(id) if front.is_some_and(|w| w.identity.is_same_window(id)) => {
                "A janela em que você trabalhava está na frente, mas pode ter mudado.".into()
            }
            Some(id) if is_open(id) => format!(
                "A janela em que você trabalhava continua aberta, com o número {}, mas não está \
                 na frente.",
                id.id.0
            ),
            Some(_) => "A janela em que você trabalhava não existe mais.".into(),
        };
        format!(
            "Retomando a tarefa que estava pausada. {place} Confira o que já foi feito antes de \
             continuar.\n{REQUEST}\n{}\n",
            task.goal
        )
    }

    async fn maintain_conversation(&mut self) {
        let (messages, error) = self.conversation.maintain().await;
        if messages > 0 {
            self.bus.emit(RunEvent::ContextCompacted {
                messages: u32::try_from(messages).unwrap_or(u32::MAX),
            });
        }
        if let Some(error) = error {
            self.degraded("resumo", &error.to_string());
        }
    }

    /// Envia o turno e trata a resposta. Uma queda passageira é repetida uma vez, com
    /// a mesma revisão: o gate reconhece o que já rodou.
    async fn converse(&mut self, plan: &mut Plan) -> Heard {
        let mut turn = Turn::new(Arc::clone(&self.system), self.conversation.messages());
        turn.screenshots = self.conversation.draft.images().to_vec();
        let first = self.listen(plan, turn.clone()).await;
        let Heard::Failed(error) = first else {
            return first;
        };
        if plan.halt.is_some() || !is_transient(&error) {
            return Heard::Failed(error);
        }
        self.degraded("provedor", &error.to_string());
        self.enter(RunPhase::Recovering);
        tokio::select! {
            biased;
            () = self.bus.signal() => return Heard::Interrupted,
            () = sleep(RETRY_PAUSE) => {}
        }
        self.enter(RunPhase::Planning);
        plan.restart();
        self.listen(plan, turn).await
    }

    async fn listen(&mut self, plan: &mut Plan, turn: Turn) -> Heard {
        let limit = self.settings.timings.model_timeout;
        let sent = tokio::select! {
            biased;
            () = self.bus.signal() => return self.hang_up(),
            sent = timeout(limit, self.provider.send_turn(turn)) => sent,
        };
        let mut pump = match sent {
            Ok(Ok(stream)) => Pump::new(stream),
            Ok(Err(error)) => return Heard::Failed(error),
            Err(_) => return self.give_up(TimeoutPhase::Connect),
        };
        let mut parser = StreamParser::new(self.settings.reply_limits);
        let mut broken = None;
        let mut notified = false;
        let reason = loop {
            match self.next_item(&mut pump, &mut notified).await {
                Item::Signal => return self.hang_up(),
                Item::Timeout => return self.give_up(TimeoutPhase::Stall),
                Item::Event(Err(error)) => return Heard::Failed(error),
                Item::Event(Ok(TurnEvent::Finished(reason))) => break reason,
                Item::Event(Ok(TurnEvent::TextDelta(text))) => {
                    plan.text.push_str(&text);
                    if broken.is_some() {
                        // Segue até o fim só para a sessão do provedor não ser perdida.
                        continue;
                    }
                    let mut events = Vec::new();
                    broken = parser.push(text.as_bytes(), &mut events).err();
                    for event in events {
                        self.hear(plan, event).await;
                        if plan.halt == Some(Halt::Interrupted) {
                            return self.hang_up();
                        }
                    }
                }
            }
        };
        match reason {
            StopReason::Complete => match broken.or_else(|| parser.finish().err()) {
                None => Heard::Complete,
                Some(error) if error.kind == StreamErrorKind::Truncated => {
                    Heard::Unusable(CUT.to_owned())
                }
                Some(error) => Heard::Unusable(format!(
                    "Sua resposta não segue o formato: {error}. Responda de novo só com o objeto \
                     JSON."
                )),
            },
            StopReason::Truncated | StopReason::Other => Heard::Unusable(CUT.to_owned()),
            StopReason::Refused => Heard::Refused,
            // Ninguém daqui cancelou: é uma queda.
            StopReason::Cancelled => Heard::Failed(ProviderError::Disconnected),
        }
    }

    /// Libera o provedor já, para o próximo turno não o encontrar ocupado.
    fn hang_up(&self) -> Heard {
        self.provider.cancel_turn();
        Heard::Interrupted
    }

    fn give_up(&self, phase: TimeoutPhase) -> Heard {
        self.provider.cancel_turn();
        Heard::Failed(ProviderError::Timeout(phase))
    }

    /// O tempo conta desde agora: o que se gastou agindo não é demora do modelo.
    async fn next_item(&self, pump: &mut Pump, notified: &mut bool) -> Item {
        let timings = self.settings.timings;
        let started = Instant::now();
        loop {
            tokio::select! {
                biased;
                () = self.bus.signal() => return Item::Signal,
                event = pump.events.recv() => {
                    let event = event.unwrap_or(Err(ProviderError::Disconnected));
                    return Item::Event(event);
                }
                () = sleep_until(started + timings.model_timeout) => return Item::Timeout,
                () = sleep_until(started + timings.slow_model_notice), if !*notified => {
                    *notified = true;
                    let waited = started.elapsed().as_millis();
                    self.bus.emit(RunEvent::ModelSlow {
                        waited_ms: u64::try_from(waited).unwrap_or(u64::MAX),
                    });
                }
            }
        }
    }

    async fn hear(&mut self, plan: &mut Plan, event: StreamEvent) {
        match event {
            StreamEvent::Say(text) => {
                if !text.trim().is_empty() {
                    self.bus.emit(RunEvent::Said { text: text.clone() });
                    plan.say = Some(text);
                }
            }
            StreamEvent::Done(text) => plan.done = Some(text),
            StreamEvent::Step(raw) => self.receive(plan, raw).await,
        }
    }

    /// Conta o que houve ao modelo e decide se a tarefa continua.
    fn conclude(&mut self, plan: Plan, heard: Heard) -> Result<TurnEnd, Failure> {
        self.conversation.answered(&plan.text);
        if let Some(results) = plan.render() {
            self.conversation.draft.note(results);
        }
        let is_interrupted =
            matches!(heard, Heard::Interrupted) || plan.halt == Some(Halt::Interrupted);
        if is_interrupted {
            let note = format!("Sua resposta anterior foi interrompida pelo usuário. {NOT_RUN}");
            self.conversation.draft.note(note);
            return Ok(TurnEnd::Continue);
        }
        if plan.halt == Some(Halt::Limit) {
            return Ok(TurnEnd::Over(Outcome::StepLimit));
        }
        match heard {
            Heard::Failed(error) => {
                if !plan.text.is_empty() {
                    let note = format!("Sua resposta anterior caiu no meio. {NOT_RUN}");
                    self.conversation.draft.note(note);
                }
                return Err(self.provider_failed(error));
            }
            Heard::Refused => return Err(Failure::ModelRefused),
            Heard::Unusable(why) => {
                self.conversation.draft.note(format!("{why} {NOT_RUN}"));
                let limit = self.settings.limits.stall_turns;
                let task = self.agenda.current_mut();
                if task.is_some_and(|task| task.progress.is_hopeless(limit)) {
                    return Err(Failure::UnusableReplies);
                }
                return Ok(TurnEnd::Continue);
            }
            Heard::Complete | Heard::Interrupted => {}
        }
        self.judge(&plan)
    }

    /// Uma resposta válida: concluiu, perguntou ou avançou?
    fn judge(&mut self, plan: &Plan) -> Result<TurnEnd, Failure> {
        if let Some(summary) = &plan.done {
            if plan.halt.is_none() && !plan.unconfirmed {
                return Ok(TurnEnd::Over(Outcome::Completed {
                    summary: summary.clone(),
                }));
            }
            let note = "Você concluiu a tarefa, mas nem todos os passos rodaram ou mostraram \
                        efeito. Confira na TELA e conclua de novo, ou continue.\n";
            self.conversation.draft.note(note.into());
        } else if plan.steps.is_empty() {
            if let Some(question) = &plan.say {
                return Ok(TurnEnd::Over(Outcome::NeedsUser {
                    question: question.clone(),
                }));
            }
            let note = "Sua resposta não tinha passos, pergunta nem conclusão.\n";
            self.conversation.draft.note(note.into());
        }
        let turned = Turned {
            screen: self
                .current
                .snapshot
                .as_ref()
                .filter(|_| !plan.settled.is_empty())
                .map(screen_of),
            learned: plan.learned,
            tried_new: plan.tried_new,
        };
        let limit = self.settings.limits.stall_turns;
        let task = self.agenda.current_mut();
        let is_stalled = task.is_some_and(|task| task.progress.is_stalled_after(turned, limit));
        Ok(if is_stalled {
            TurnEnd::Over(Outcome::Stalled)
        } else {
            TurnEnd::Continue
        })
    }
}

fn is_transient(error: &ProviderError) -> bool {
    matches!(
        error,
        ProviderError::Timeout(_) | ProviderError::Disconnected | ProviderError::Unavailable
    )
}

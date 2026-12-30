//! Um passo da resposta: decidir, perguntar, executar e conferir.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::{Instant, sleep, timeout};
use vereda_domain::{ActionKey, Delivery, Point, RawStep, RiskTier, RunEvent, RunPhase, ToolName};
use vereda_policy::{Authorization, LiveDesktop, TargetSpec, baseline_tier};

use crate::aim::Prepared;
use crate::consent::ConsentView;
use crate::dispatch::{Attempt, Executed};
use crate::gate::{ActionRequest, ConsentNeeded, Refusal, Rejection, StepOrigin};
use crate::observe::{View, look, refine};
use crate::plan::{Halt, Plan, StepReport, evidence_text};
use crate::progress::hash_of;
use crate::screenshot::encode;
use crate::session::Session;

/// Leituras de tela seguidas para um passo só, quando a tela não para de mudar.
const MAX_LOOKS: u8 = 3;
/// Perguntas à pessoa para um passo só, quando a situação muda enquanto ela lê.
const MAX_QUESTIONS: u8 = 3;
/// Quanto esperar uma ação parar depois de um cancelamento.
const STOP_GRACE: Duration = Duration::from_secs(2);

/// Em que momento da resposta o passo está sendo tratado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// A resposta ainda está chegando: só o que dá para desfazer.
    Streaming,
    /// A resposta chegou inteira e é válida.
    Complete,
}

/// O que ficou de um passo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    /// Rodou agora ou numa chamada anterior.
    Settled,
    /// Precisa da pessoa, e a resposta ainda não terminou.
    Waiting,
    Halted(Halt),
}

enum Reply {
    Granted(Box<Authorization>),
    Denied,
    Interrupted,
}

/// O que uma tentativa deixou.
enum Tried {
    Attempt(Attempt),
    /// A ferramenta entrou em pânico, ou não parou a tempo de um cancelamento.
    Lost(&'static str),
}

/// Depois delas o retrato da tela não vale mais: a mesma divisão que o gate faz.
fn disturbs_screen(tool: ToolName) -> bool {
    tool == ToolName::Wait || baseline_tier(tool) != RiskTier::ReadOnly
}

impl Session {
    /// Um passo acabou de chegar pelo fluxo.
    pub(crate) async fn receive(&mut self, plan: &mut Plan, raw: RawStep) {
        let key = plan.streamed_key(plan.steps.len());
        plan.steps.push(raw.clone());
        if plan.halt.is_some() {
            plan.skip(raw.tool);
            return;
        }
        if plan.waiting {
            // O gate precisa conhecê-lo antes da resposta final, mas a vez dele é
            // depois do que está esperando.
            self.register(plan, &raw, key, StepOrigin::Streamed);
            return;
        }
        let flow = self
            .step(plan, &raw, key, StepOrigin::Streamed, Stage::Streaming)
            .await;
        self.follow(plan, flow);
        if plan.halt != Some(Halt::Interrupted) {
            self.enter(RunPhase::Planning);
        }
    }

    /// A resposta chegou inteira. Repassa todos os passos dela, na ordem: o gate
    /// reconhece os que já chegaram, e só o que ficou esperando roda.
    pub(crate) async fn complete(&mut self, plan: &mut Plan) {
        plan.waiting = false;
        if plan.halt.is_some() {
            return;
        }
        for (index, raw) in plan.steps.clone().into_iter().enumerate() {
            if plan.halt.is_some() {
                plan.skip(raw.tool);
                continue;
            }
            let own = plan.final_key(index);
            let echoed = self.register(plan, &raw, own, StepOrigin::FinalResponse);
            let (key, origin) = match echoed {
                Some(original) if plan.settled.contains(&original) => continue,
                Some(original) => (original, StepOrigin::Streamed),
                None => (own, StepOrigin::FinalResponse),
            };
            let flow = self.step(plan, &raw, key, origin, Stage::Complete).await;
            self.follow(plan, flow);
        }
    }

    fn follow(&self, plan: &mut Plan, flow: Flow) {
        match flow {
            Flow::Settled => {}
            Flow::Waiting => plan.waiting = true,
            Flow::Halted(halt) => plan.halt = Some(halt),
        }
    }

    /// Apresenta o passo ao gate sem o executar. Devolve o original, se for eco.
    fn register(
        &self,
        plan: &Plan,
        raw: &RawStep,
        key: ActionKey,
        origin: StepOrigin,
    ) -> Option<ActionKey> {
        let prepared = Prepared::from_step(raw).ok()?;
        let target = prepared.planned(&plan.seen).ok()?;
        let request = request_for(plan, &prepared, key, origin, target);
        // O registro acontece antes de olhar a área de trabalho, e a permissão que
        // porventura saia daqui é descartada.
        match self
            .bench
            .gate
            .evaluate(&request, &LiveDesktop::default(), None)
        {
            Err(Refusal::Rejected(Rejection::Echo { original })) => Some(original),
            _ => None,
        }
    }

    async fn step(
        &mut self,
        plan: &mut Plan,
        raw: &RawStep,
        key: ActionKey,
        origin: StepOrigin,
        stage: Stage,
    ) -> Flow {
        if self.bus.needs_attention() {
            return Flow::Halted(Halt::Interrupted);
        }
        let prepared = match Prepared::from_step(raw) {
            Ok(prepared) => prepared,
            Err(error) => return self.refuse(plan, key, raw.tool, &error.to_string()),
        };
        let limit = self.settings.limits.max_steps;
        let used = self.agenda.current().map_or(0, |task| task.steps);
        if limit.is_some_and(|limit| used >= u32::from(limit)) {
            plan.report(raw.tool, "não rodou: o limite de passos acabou".into());
            return Flow::Halted(Halt::Limit);
        }
        if plan.proposed.insert(key) {
            let tier = baseline_tier(raw.tool);
            self.bus.emit(RunEvent::ActionProposed {
                key,
                tool: raw.tool,
                tier: prepared.hint.map_or(tier, |hint| hint.max(tier)),
            });
        }
        self.enter(RunPhase::Dispatching);
        let (mut looks, mut questions) = (0, 0);
        let mut authorization = None;
        loop {
            let target = match prepared.aim(&plan.seen, &self.current) {
                Ok(target) => target,
                Err(error) => return self.refuse(plan, key, raw.tool, &error.to_string()),
            };
            let request = request_for(plan, &prepared, key, origin, target.clone());
            let refusal = match self.attempt(request, authorization.take()).await {
                Tried::Attempt(Attempt::Executed(executed)) => {
                    return self.settled(plan, key, &prepared, executed).await;
                }
                Tried::Attempt(Attempt::Unreadable(error)) => {
                    return self.refuse(plan, key, raw.tool, &error.to_string());
                }
                Tried::Lost(why) => return self.lost(plan, key, raw.tool, why),
                Tried::Attempt(Attempt::Refused(refusal)) => refusal,
            };
            match refusal {
                Refusal::NeedsConsent(_) if stage == Stage::Streaming => return Flow::Waiting,
                Refusal::NeedsConsent(_) if questions >= MAX_QUESTIONS => {
                    let why = "a situação mudou várias vezes enquanto o usuário decidia";
                    return self.refuse(plan, key, raw.tool, why);
                }
                Refusal::NeedsConsent(needed) => {
                    questions += 1;
                    match self.ask(key, *needed).await {
                        Reply::Granted(grant) => {
                            authorization = Some(*grant);
                            self.return_to(target).await;
                        }
                        Reply::Denied => {
                            return self.refuse(plan, key, raw.tool, "o usuário não autorizou");
                        }
                        Reply::Interrupted => return Flow::Halted(Halt::Interrupted),
                    }
                }
                // A chamada anterior caiu depois de este passo rodar.
                Refusal::Rejected(Rejection::AlreadyCommitted) => {
                    plan.settled.insert(key);
                    return Flow::Settled;
                }
                Refusal::Rejected(
                    Rejection::StaleCancel
                    | Rejection::StaleIntent
                    | Rejection::NoActiveRun
                    | Rejection::Halted,
                ) => return Flow::Halted(Halt::Interrupted),
                // Avaliar sem autorização abre um pedido novo.
                Refusal::Rejected(
                    Rejection::Authorization(_) | Rejection::AuthorizationExpired,
                ) => {}
                refusal if refusal.is_passing() && looks < MAX_LOOKS => {
                    looks += 1;
                    self.settle().await;
                }
                refusal => return self.refuse(plan, key, raw.tool, &refusal.to_string()),
            }
            if self.bus.needs_attention() {
                return Flow::Halted(Halt::Interrupted);
            }
        }
    }

    /// Roda fora do executor. Num cancelamento, solta tudo já, sem esperar a
    /// ferramenta perceber.
    async fn attempt(&self, request: ActionRequest, grant: Option<Authorization>) -> Tried {
        let bench = self.bench.clone();
        let mut task = tokio::task::spawn_blocking(move || bench.attempt(&request, grant));
        let joined = tokio::select! {
            biased;
            joined = &mut task => joined,
            () = self.bus.signal() => {
                let platform = Arc::clone(&self.bench.platform);
                // O resultado não importa: quem executa solta de novo ao parar.
                drop(tokio::task::spawn_blocking(move || platform.release_all()));
                match timeout(STOP_GRACE, task).await {
                    Ok(joined) => joined,
                    Err(_) => return Tried::Lost("a ação não parou a tempo"),
                }
            }
        };
        joined.map_or(
            Tried::Lost("a ferramenta falhou por dentro"),
            Tried::Attempt,
        )
    }

    async fn ask(&self, key: ActionKey, needed: ConsentNeeded) -> Reply {
        let view = ConsentView::of(&needed);
        let tool = view.tool;
        self.bus.emit(RunEvent::ConsentAsked { key, tool });
        let reply = tokio::select! {
            biased;
            () = self.bus.signal() => Reply::Interrupted,
            grant = self.consent.ask(view, needed.request) => {
                grant.map_or(Reply::Denied, |grant| Reply::Granted(Box::new(grant)))
            }
        };
        self.bus.emit(RunEvent::ConsentAnswered {
            key,
            granted: matches!(reply, Reply::Granted(_)),
        });
        reply
    }

    /// Devolve a frente à janela que a pessoa viu ao aprovar, se a própria pergunta
    /// a tirou de lá.
    ///
    /// É o único pedido à plataforma com efeito que não passa pelo gate: ele
    /// contaria como outra ação e derrubaria a aprovação. O gate ainda confere a
    /// janela e tudo o que há nela antes de a ação acontecer.
    async fn return_to(&self, target: TargetSpec) {
        let platform = Arc::clone(&self.bench.platform);
        let returned = tokio::task::spawn_blocking(move || {
            let (Some(window), Some(_)) = (target.window(), target.generation()) else {
                return Ok(());
            };
            let front = platform.foreground_window()?;
            if front.is_some_and(|front| front.identity.is_same_window(window)) {
                return Ok(());
            }
            platform.focus_window(window)
        });
        if let Ok(Err(error)) = returned.await {
            self.degraded("janela", &error.to_string());
        }
    }

    /// Espera a tela assentar e fica com a última leitura.
    pub(crate) async fn settle(&mut self) {
        let timings = self.settings.timings;
        let started = Instant::now();
        let mut quiet_since = started;
        self.look().await;
        while quiet_since.elapsed() < timings.settle_quiet
            && started.elapsed() < timings.settle_timeout
        {
            tokio::select! {
                biased;
                () = self.bus.signal() => return,
                () = sleep(timings.tree_debounce) => {}
            }
            let before = Arc::clone(&self.current);
            self.look().await;
            if !before.is_same_scene(&self.current) {
                quiet_since = Instant::now();
            }
        }
    }

    pub(crate) async fn look(&mut self) {
        let bench = self.bench.clone();
        let read = tokio::task::spawn_blocking(move || look(&bench.gate, &*bench.platform));
        let view = read.await.unwrap_or_else(|_| View {
            problem: Some("a leitura da tela falhou por dentro".into()),
            ..View::default()
        });
        self.current = Arc::new(view);
    }

    /// A ação chegou à ferramenta: confere o efeito e registra.
    async fn settled(
        &mut self,
        plan: &mut Plan,
        key: ActionKey,
        step: &Prepared,
        executed: Executed,
    ) -> Flow {
        plan.settled.insert(key);
        let tool = step.tool;
        let mut evidence = executed.evidence;
        if disturbs_screen(tool) {
            self.enter(RunPhase::Verifying);
            let before = Arc::clone(&self.current);
            self.settle().await;
            evidence = refine(evidence, &before, &self.current);
        }
        self.bus.emit(RunEvent::ActionFinished {
            key,
            delivery: executed.delivery,
            evidence: evidence.clone(),
        });
        let is_effect = baseline_tier(tool) != RiskTier::ReadOnly;
        if let Some(task) = self.agenda.current_mut() {
            task.steps += 1;
            if executed.delivery != Delivery::NotSent && is_effect {
                plan.tried_new |= task.progress.note(hash_of((tool, step.args.canonical())));
            }
            let read = executed.output.as_deref().map(|text| hash_of((tool, text)));
            let shot = executed.image.as_ref().map(|image| hash_of(&image.rgba));
            for fact in [read, shot].into_iter().flatten() {
                plan.learned |= task.progress.note(fact);
            }
        }
        let is_complete = executed.delivery == Delivery::Delivered && executed.error.is_none();
        let text = match (&executed.error, executed.delivery) {
            (None, Delivery::Delivered) if is_effect || tool == ToolName::Wait => {
                format!("feito; {}", evidence_text(&evidence))
            }
            (None, Delivery::Delivered) => "feito".into(),
            (error, delivery) => {
                let why = error.as_deref().unwrap_or("sem confirmação do sistema");
                match delivery {
                    Delivery::NotSent => format!("não aconteceu: {why}"),
                    _ => format!("pode ou não ter acontecido: {why}"),
                }
            }
        };
        if tool == ToolName::Finish && is_complete {
            plan.done.clone_from(&executed.output);
        }
        if let Some(frame) = executed.image {
            let (what, corner) = step.picture_of(&self.current);
            self.add_picture(frame, what, corner).await;
        }
        plan.reports.push(StepReport {
            tool,
            text,
            output: executed.output.filter(|_| tool != ToolName::Finish),
        });
        plan.unconfirmed |= is_effect && !evidence.confirms_change();
        if is_complete {
            Flow::Settled
        } else {
            Flow::Halted(Halt::Broken)
        }
    }

    /// Guarda uma imagem para a próxima mensagem.
    pub(crate) async fn add_picture(
        &mut self,
        frame: vereda_platform::Frame,
        what: &'static str,
        corner: Option<Point>,
    ) {
        let encoded = tokio::task::spawn_blocking(move || encode(&frame, what, corner)).await;
        match encoded {
            Ok(Ok(picture)) => self.pictures.push(picture),
            Ok(Err(error)) => self.degraded("captura", &error.to_string()),
            Err(_) => self.degraded("captura", "a codificação falhou por dentro"),
        }
    }

    /// O passo não chegou à máquina.
    fn refuse(&self, plan: &mut Plan, key: ActionKey, tool: ToolName, why: &str) -> Flow {
        self.bus.emit(RunEvent::ActionRefused {
            key,
            tool,
            reason: why.to_owned(),
        });
        plan.report(tool, format!("não rodou: {why}"));
        Flow::Halted(Halt::Broken)
    }

    /// Não se sabe até onde a ação foi.
    fn lost(&self, plan: &mut Plan, key: ActionKey, tool: ToolName, why: &str) -> Flow {
        plan.settled.insert(key);
        self.degraded(tool.as_str(), why);
        self.bus.emit(RunEvent::ActionFinished {
            key,
            delivery: Delivery::Uncertain,
            evidence: vereda_domain::Evidence::Unavailable { reason: why.into() },
        });
        plan.report(tool, format!("pode ou não ter acontecido: {why}"));
        Flow::Halted(Halt::Broken)
    }
}

fn request_for(
    plan: &Plan,
    step: &Prepared,
    key: ActionKey,
    origin: StepOrigin,
    target: TargetSpec,
) -> ActionRequest {
    let args = step.args.clone();
    let mut request = ActionRequest::new(key, plan.fence, origin, step.tool, args, target);
    request.hint = step.hint;
    request
}

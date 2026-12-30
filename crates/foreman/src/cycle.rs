//! O ciclo: planejar, mandar, provar, revisar, corrigir e, se preciso, mudar de plano.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde_json::json;
use vereda_providers::{ProviderAdapter, ProviderError};

use crate::brain::{Attempt, Brain, BrainError, Plan, Replan};
use crate::copy::{self, Copy, CopyError};
use crate::gatekeeper::{Gatekeeper, Notes};
use crate::job::{Check, Criterion, Found, Job, Progress, Proof, Shelf, Stage, Status};
use crate::permit::{Autonomy, Verdict, weigh};
use crate::survey;
use crate::worker::{Worker, WorkerError};

const ATTEMPTS: usize = 3;
const REPLANS: u8 = 2;
/// Quantas vezes o fim pode voltar para consertar o que não foi provado.
const REPAIRS: u8 = 2;
const PROOF_LIMIT: Duration = Duration::from_secs(20 * 60);
const REPAIR_TITLE: &str = "Consertar o que não foi provado";

#[derive(Debug, thiserror::Error)]
pub enum ForemanError {
    #[error(transparent)]
    Copy(#[from] CopyError),
    #[error("não consegui guardar o andamento: {0}")]
    Disk(#[from] std::io::Error),
    #[error(transparent)]
    Brain(#[from] BrainError),
}

/// Algo que só a pessoa libera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub what: String,
    pub details: String,
    pub installs: bool,
}

/// O andamento, para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Doing(String),
    Ordered {
        stage: String,
        attempt: usize,
        order: String,
    },
    Checked(Check),
    Problems(Vec<String>),
    StageDone(String),
    ChangedPlan(Vec<String>),
}

/// Quem pediu o trabalho.
#[async_trait]
pub trait Person: Send + Sync {
    /// `None` se ela não está para responder.
    async fn ask(&self, question: Question) -> Option<bool>;
    fn told(&self, event: Event);
}

/// Quando parar por conta própria, sempre entre uma tentativa e outra.
#[derive(Debug, Clone, Default)]
pub struct Limits {
    pub until: Option<SystemTime>,
    /// Percentual de uso da conta de quem trabalha, em qualquer janela.
    pub usage: Option<(Arc<dyn ProviderAdapter>, u8)>,
}

/// Quem conduz um trabalho.
pub struct Foreman {
    pub brain: Brain,
    pub worker: Box<dyn Worker>,
    pub person: Arc<dyn Person>,
    pub limits: Limits,
    pub shelf: Shelf,
    job: Job,
    copy: Copy,
}

impl std::fmt::Debug for Foreman {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Foreman({})", self.job.id)
    }
}

/// Como uma etapa acabou.
enum Turnout {
    Done,
    Failed(Vec<Attempt>),
    Halt(Status),
}

/// O que se vê de uma falha de quem trabalha: um limite espera, um defeito trava.
fn halt(error: &WorkerError) -> Status {
    match error {
        WorkerError::Quota => Status::Paused(error.to_string()),
        WorkerError::Auth => Status::Paused(format!("{error}; entre nela e continue")),
        _ => Status::Stuck(error.to_string()),
    }
}

fn is_test(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["test", "spec", "snap"]
        .iter()
        .any(|word| name.contains(word))
}

/// Abre um trabalho novo: a cópia e o registro. Nada é pensado nem feito ainda.
pub async fn open(
    shelf: &Shelf,
    project: &Path,
    goal: &str,
    autonomy: Autonomy,
) -> Result<(Job, Copy), ForemanError> {
    let id = shelf.new_id();
    let (copy, pending) = Copy::create(project, &shelf.copy_of(&id)?).await?;
    let base = copy.point().await?;
    let mut job = Job {
        id,
        goal: goal.to_owned(),
        project: project.to_owned(),
        inside: copy.inside().to_owned(),
        autonomy,
        point: base.clone(),
        base,
        status: Status::Planning,
        criteria: Vec::new(),
        stages: Vec::new(),
        before: Vec::new(),
        decisions: Vec::new(),
        left: Vec::new(),
        replans: 0,
    };
    if pending {
        job.leave("Suas mudanças fora de commit não entraram na cópia; confira ao juntar".into());
    }
    shelf.save(&job)?;
    Ok((job, copy))
}

impl Foreman {
    pub fn new(
        (job, copy): (Job, Copy),
        shelf: Shelf,
        brain: Brain,
        worker: Box<dyn Worker>,
        person: Arc<dyn Person>,
        limits: Limits,
    ) -> Self {
        Self {
            brain,
            worker,
            person,
            limits,
            shelf,
            job,
            copy,
        }
    }

    pub fn job(&self) -> &Job {
        &self.job
    }

    fn save(&self) -> Result<(), ForemanError> {
        Ok(self.shelf.save(&self.job)?)
    }

    fn halt(&mut self, status: Status) -> Result<(), ForemanError> {
        self.job.status = status;
        self.save()
    }

    async fn check(&self, line: &str) -> Check {
        self.person
            .told(Event::Doing(format!("Conferindo com {line}")));
        let ended = copy::run_in(&self.copy, line, PROOF_LIMIT).await;
        let check = match ended {
            Ok(ended) => Check {
                line: line.to_owned(),
                passed: ended.code == Some(0),
                tail: match ended.code {
                    Some(_) => ended.tail,
                    None => format!("{}\n[passou do tempo e foi interrompido]", ended.tail),
                },
            },
            Err(error) => Check {
                line: line.to_owned(),
                passed: false,
                tail: format!("não rodou: {error}"),
            },
        };
        self.person.told(Event::Checked(check.clone()));
        check
    }

    /// Entende o projeto, vê o que já falha e decide o que é "pronto" e como chegar lá.
    pub async fn plan(&mut self) -> Result<(), ForemanError> {
        let folder = self.copy.folder();
        let files = self.copy.files().await?;
        let known = survey::look(&folder, &files);
        for line in &known.prepare {
            self.check(line).await;
        }
        let mut before = Vec::new();
        for line in &known.checks {
            before.push(self.check(line).await);
        }
        // As provas podem deixar arquivos; o ponto de partida é o que a pessoa tinha.
        self.copy.return_to(&self.job.base).await?;
        let own = known.checks.clone();
        let allowed = allow(folder.clone(), own);
        let plan = self
            .brain
            .plan(&self.job.goal, &known, &before, &folder, &allowed)
            .await?;
        self.job.before = before;
        self.job.criteria = plan.criteria.clone();
        self.job.stages = plan.stages.clone();
        self.take(plan);
        self.halt(Status::Ready)
    }

    fn take(&mut self, plan: Plan) {
        self.job.decisions.extend(plan.decisions);
        for what in plan.left {
            self.job.leave(what);
        }
    }

    /// Vai até o fim, até um limite ou até travar. Pode ser chamado de novo para continuar.
    pub async fn run(&mut self) -> Result<Status, ForemanError> {
        if self.job.stages.is_empty() {
            self.plan().await?;
        }
        // O que ficou pela metade não é confiável: recomeça do último ponto bom.
        self.copy.return_to(&self.job.point).await?;
        self.job.status = Status::Working;
        self.save()?;
        let mut repairs = 0;
        loop {
            let next = self
                .job
                .stages
                .iter()
                .position(|stage| stage.progress != Progress::Done);
            let Some(at) = next else {
                if self.finish().await? {
                    self.halt(Status::Proven)?;
                } else if repairs < REPAIRS {
                    repairs += 1;
                    self.repair()?;
                    continue;
                } else {
                    self.halt(Status::Partial)?;
                }
                break;
            };
            let turnout = match self.stage(at).await {
                Ok(turnout) => turnout,
                Err(ForemanError::Brain(error)) => Turnout::Halt(brain_halt(&error)),
                Err(error) => return Err(error),
            };
            match turnout {
                Turnout::Done => {}
                Turnout::Failed(tried) => {
                    if let Some(status) = self.reroute(at, &tried).await? {
                        self.halt(status)?;
                        break;
                    }
                }
                Turnout::Halt(status) => {
                    self.halt(status)?;
                    break;
                }
            }
        }
        self.worker.forget().await;
        Ok(self.job.status.clone())
    }

    /// Um limite que já foi atingido.
    async fn limit(&self) -> Option<Status> {
        if self
            .limits
            .until
            .is_some_and(|until| SystemTime::now() >= until)
        {
            return Some(Status::Paused("chegou o horário combinado".into()));
        }
        let (account, most) = self.limits.usage.as_ref()?;
        // Sem saber o uso, seguir é o combinado: a própria conta avisa quando acaba.
        let offer = account.offer().await.ok()?;
        let over = offer
            .usage
            .iter()
            .find(|usage| usage.used_percent >= *most)?;
        Some(Status::Paused(format!(
            "a conta chegou a {}% de uso",
            over.used_percent
        )))
    }

    fn briefing(&self, stage: &Stage) -> String {
        let done = |stage: &&Stage| stage.progress == Progress::Done;
        let titles: Vec<_> = self
            .job
            .stages
            .iter()
            .filter(done)
            .map(|s| &s.title)
            .collect();
        let wanted: Vec<_> = self.job.criteria.iter().map(|one| &one.what).collect();
        let context = json!({"objetivo_do_trabalho": self.job.goal, "etapas_ja_feitas": titles,
            "o_que_vale_no_fim": wanted, "escolhas_feitas": self.job.decisions,
            "provas_desta_etapa": stage.proofs});
        format!(
            "Etapa: {}\n\n{}\n\nContexto, só para informar:\n{context}",
            stage.title, stage.order
        )
    }

    async fn stage(&mut self, at: usize) -> Result<Turnout, ForemanError> {
        let start = self.job.point.clone();
        self.worker.forget().await;
        self.job.stages[at].progress = Progress::Doing;
        let mut tried: Vec<Attempt> = Vec::new();
        for attempt in 1..=ATTEMPTS {
            if let Some(status) = self.limit().await {
                return Ok(Turnout::Halt(status));
            }
            let stage = self.job.stages[at].clone();
            let order = if tried.is_empty() {
                self.briefing(&stage)
            } else {
                self.brain.correct(&self.job.goal, &stage, &tried).await?
            };
            self.job.stages[at].attempts = self.job.stages[at].attempts.saturating_add(1);
            self.save()?;
            let title = stage.title.clone();
            self.person.told(Event::Ordered {
                stage: title,
                attempt,
                order: order.clone(),
            });
            let told = match self.send(&stage, &order).await {
                Ok(told) => told,
                // Uma queda isolada não encerra o trabalho; a conversa recomeça na próxima.
                Err(WorkerError::Lost | WorkerError::Stalled) if attempt < ATTEMPTS => {
                    self.worker.forget().await;
                    "O agente parou no meio; a cópia tem o que ele chegou a fazer.".to_owned()
                }
                Err(error) => return Ok(Turnout::Halt(halt(&error))),
            };
            let mut checks = Vec::new();
            for line in &stage.proofs {
                checks.push(self.check(line).await);
            }
            let mut problems = Vec::new();
            if checks.iter().all(|check| check.passed) {
                let diff = self.copy.diff(&start).await?;
                let mut tests = self.copy.touched(&start).await?;
                tests.retain(|name| is_test(name));
                let goal = &self.job.goal;
                problems = self
                    .brain
                    .review(goal, &stage, &diff, &checks, &tests)
                    .await?;
                if problems.is_empty() {
                    self.job.point = self.copy.save(&stage.title).await?;
                    self.job.stages[at].progress = Progress::Done;
                    self.save()?;
                    self.person.told(Event::StageDone(stage.title));
                    return Ok(Turnout::Done);
                }
                self.person.told(Event::Problems(problems.clone()));
            }
            tried.push(Attempt {
                order,
                told,
                checks,
                problems,
            });
        }
        Ok(Turnout::Failed(tried))
    }

    async fn send(&mut self, stage: &Stage, order: &str) -> Result<String, WorkerError> {
        let gate = Gatekeeper {
            brain: &self.brain,
            person: &*self.person,
            goal: &self.job.goal,
            stage: &stage.title,
            folder: self.copy.folder(),
            agreed: self.job.agreed(),
            autonomy: self.job.autonomy,
            notes: Mutex::new(Notes::default()),
        };
        let told = self.worker.work(order, &gate).await;
        let notes = gate
            .notes
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        self.job.decisions.extend(notes.decisions);
        for what in notes.left {
            self.job.leave(what);
        }
        told
    }

    /// Desfaz a etapa que não anda e procura outro caminho. `Some` se não há.
    async fn reroute(
        &mut self,
        at: usize,
        tried: &[Attempt],
    ) -> Result<Option<Status>, ForemanError> {
        self.copy.return_to(&self.job.point).await?;
        self.job.stages[at].progress = Progress::Todo;
        if self.job.replans >= REPLANS {
            let title = &self.job.stages[at].title;
            return Ok(Some(Status::Stuck(format!(
                "\"{title}\" não passou por nenhum caminho"
            ))));
        }
        self.job.replans += 1;
        let own = self.job.agreed();
        let allowed = allow(self.copy.folder(), own);
        let found = self
            .brain
            .replan(&self.job.goal, &self.job.stages, at, tried, &allowed)
            .await;
        match found {
            Ok(Replan::Go(plan)) => {
                self.job.stages.truncate(at);
                self.job.stages.extend(plan.stages.clone());
                let titles = plan
                    .stages
                    .iter()
                    .map(|stage| stage.title.clone())
                    .collect();
                self.take(plan);
                self.save()?;
                self.person.told(Event::ChangedPlan(titles));
                Ok(None)
            }
            Ok(Replan::Stuck(why)) => Ok(Some(Status::Stuck(why))),
            Err(error) => Ok(Some(brain_halt(&error))),
        }
    }

    /// Confere cada parte da visão do pronto. `true` se tudo foi provado.
    async fn finish(&mut self) -> Result<bool, ForemanError> {
        let mut checks: Vec<Check> = Vec::new();
        for at in 0..self.job.criteria.len() {
            let Proof::Command(line) = self.job.criteria[at].proof.clone() else {
                continue;
            };
            let known = checks.iter().find(|check| check.line == line).cloned();
            let check = match known {
                Some(check) => check,
                None => {
                    checks.push(self.check(&line).await);
                    checks[checks.len() - 1].clone()
                }
            };
            let criterion = &mut self.job.criteria[at];
            criterion.found = if check.passed {
                Found::Proven
            } else {
                Found::Failed
            };
            let last = check.tail.trim().lines().last().unwrap_or_default();
            criterion.seen = last.chars().take(200).collect();
        }
        // O que as provas geraram não faz parte do resultado.
        self.copy.return_to(&self.job.point).await?;
        let read = |one: &Criterion| one.proof == Proof::Review;
        let items: Vec<&str> = self
            .job
            .criteria
            .iter()
            .filter(|one| read(one))
            .map(|one| one.what.as_str())
            .collect();
        if !items.is_empty() {
            let diff = self.copy.diff(&self.job.base).await?;
            let seen = self
                .brain
                .finish(&self.job.goal, &items, &diff, &checks)
                .await;
            // Sem quem julgue, o item fica sem prova, e isso aparece no relatório.
            let seen = seen.unwrap_or_default();
            let open = self
                .job
                .criteria
                .iter_mut()
                .filter(|one| one.proof == Proof::Review);
            for (criterion, (is_true, why)) in open.zip(seen) {
                criterion.found = if is_true {
                    Found::Proven
                } else {
                    Found::Failed
                };
                criterion.seen = why;
            }
        }
        self.save()?;
        Ok(self
            .job
            .criteria
            .iter()
            .all(|one| one.found == Found::Proven))
    }

    /// Mais uma etapa, com o que o fim mostrou que falta.
    fn repair(&mut self) -> Result<(), ForemanError> {
        let missing: Vec<&Criterion> = self
            .job
            .criteria
            .iter()
            .filter(|one| one.found != Found::Proven)
            .collect();
        let list: Vec<String> = missing
            .iter()
            .map(|one| format!("- {}. {}", one.what, one.seen))
            .collect();
        let proofs = missing.iter().filter_map(|one| match &one.proof {
            Proof::Command(line) => Some(line.clone()),
            Proof::Review => None,
        });
        let mut proofs: Vec<String> = proofs.collect();
        proofs.dedup();
        let order = format!(
            "Na conferência final, isto ainda não é verdade. Conserte sem quebrar o resto:\n{}",
            list.join("\n")
        );
        self.job.stages.push(Stage {
            title: REPAIR_TITLE.into(),
            order,
            proofs,
            progress: Progress::Todo,
            attempts: 0,
        });
        self.save()
    }

    /// Leva o resultado ao projeto como um ramo novo e diz o nome dele.
    pub async fn bring(shelf: &Shelf, id: &str) -> Result<String, ForemanError> {
        let job = shelf.load(id)?;
        let copy = Copy::open(&shelf.copy_of(id)?, &job.inside)?;
        let branch = format!("vereda/{id}");
        copy.return_to(&job.point).await?;
        copy.bring(&job.project, &branch).await?;
        Ok(branch)
    }

    /// Reabre um trabalho guardado.
    pub fn reopen(shelf: &Shelf, id: &str) -> Result<(Job, Copy), ForemanError> {
        let job = shelf.load(id)?;
        let copy = Copy::open(&shelf.copy_of(id)?, &job.inside)?;
        Ok((job, copy))
    }

    pub fn folder(&self) -> PathBuf {
        self.copy.folder()
    }
}

/// As provas que o condutor pode combinar: nada que baixe, publique ou saia da cópia.
fn allow(folder: PathBuf, own: Vec<String>) -> impl Fn(&str) -> Result<(), String> + Sync {
    move |line| match weigh("Bash", &json!({"command": line}), &folder, &own) {
        Verdict::Allow | Verdict::Judge(_) => Ok(()),
        Verdict::Never(why) => Err(format!("`{line}` não serve de prova: {why}")),
        Verdict::Person { what, .. } => Err(format!("`{line}` não serve de prova: {what}")),
    }
}

fn brain_halt(error: &BrainError) -> Status {
    match error {
        BrainError::Provider(ProviderError::Auth) => {
            Status::Paused("a conta de quem pensa não está conectada".into())
        }
        BrainError::Provider(_) => {
            Status::Paused(format!("quem pensa parou de responder: {error}"))
        }
        BrainError::Format(_) => Status::Stuck(error.to_string()),
    }
}

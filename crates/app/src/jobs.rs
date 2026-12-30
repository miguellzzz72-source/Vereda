//! Trabalhos longos no app: um por vez, em segundo plano, com as perguntas no notch.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde::Serialize;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use vereda_foreman::{
    Autonomy, Brain, Copy, Event, Foreman, Job, Limits, Person, Question, Shelf, Status, Team,
    Ways, open,
};
use vereda_providers::{ProviderRegistry, ProviderSpec};

use crate::engine::{Engine, Shared, lock, secrets};

/// Sem resposta neste tempo, o trabalho segue sem o que foi pedido.
const PATIENCE: Duration = Duration::from_secs(10 * 60);
const LONGEST_GOAL: usize = 8_000;
const BUSY: &str = "já há um trabalho em andamento; pare ou espere ele acabar";

/// O que está acontecendo agora. Só na memória: o que importa vai para o disco pelo motor.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Now {
    id: String,
    started: u64,
    order: String,
    doing: String,
}

struct Active {
    desk: Arc<Desk>,
    task: JoinHandle<()>,
}

#[derive(Default)]
pub struct Jobs {
    active: Mutex<Option<Active>>,
}

/// O lugar da pessoa no trabalho em andamento.
struct Desk {
    shared: Arc<Shared>,
    project: String,
    now: Mutex<Now>,
    wishes: Mutex<Vec<String>>,
    pause: AtomicBool,
}

#[derive(Clone, Serialize)]
struct Ask {
    guest: &'static str,
    app: Option<String>,
    window: Option<String>,
    action: String,
    details: String,
    reasons: Vec<&'static str>,
}

/// O trabalho mudou: o caderno busca de novo.
fn changed(app: &AppHandle) {
    let _ = app.emit("jobs", ());
}

/// Fecha a pergunta mesmo se o trabalho for parado no meio dela.
struct Closing<'a>(&'a Shared);

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        *lock(&self.0.question) = None;
        let _ = self.0.app.emit("question_closed", ());
    }
}

impl Desk {
    /// A vez no notch é de uma pergunta só.
    async fn take_turn(&self) -> oneshot::Receiver<bool> {
        loop {
            {
                let mut place = lock(&self.shared.question);
                if place.as_ref().is_none_or(oneshot::Sender::is_closed) {
                    let (answer, waiting) = oneshot::channel();
                    *place = Some(answer);
                    return waiting;
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

#[async_trait]
impl Person for Desk {
    async fn ask(&self, question: Question) -> Option<bool> {
        let waiting = self.take_turn().await;
        let _closing = Closing(&self.shared);
        let ask = Ask {
            guest: "Claude Code",
            app: Some(format!("na cópia de {}", self.project)),
            window: None,
            action: question.what,
            details: question.details,
            reasons: vec!["sem resposta, o trabalho segue sem isso"],
        };
        self.shared.app.emit("question", ask).ok()?;
        tokio::time::timeout(PATIENCE, waiting).await.ok()?.ok()
    }

    fn told(&self, event: Event) {
        let mut now = lock(&self.now);
        match event {
            Event::Doing(what) => now.doing = what,
            Event::Ordered { order, .. } => {
                // O contexto que segue a ordem é para o agente, não para a pessoa.
                let own = order.split("\n\nContexto, só para informar:").next();
                own.unwrap_or_default().clone_into(&mut now.order);
            }
            Event::Checked(_) => now.doing = "Conferindo".into(),
            Event::Problems(all) => now.order = format!("A revisão achou: {}", all.join("; ")),
            Event::Remarks(_) | Event::StageDone(_) | Event::ChangedPlan(_) => {}
        }
        drop(now);
        changed(&self.shared.app);
    }

    fn heard(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.wishes))
    }

    fn wants_pause(&self) -> bool {
        self.pause.load(Ordering::SeqCst)
    }
}

fn shelf() -> Result<Shelf, String> {
    Shelf::standard().map_err(|error| error.to_string())
}

/// Planeja, ou vai até o fim se o plano já foi aceito.
async fn conduct(desk: Arc<Desk>, shelf: Shelf, parts: (Job, Copy)) -> Result<Status, String> {
    let ways = parts.0.ways.clone();
    let planned = !parts.0.stages.is_empty();
    let chosen = ProviderSpec::from_settings(&lock(&desk.shared.config).provider);
    let registry = ProviderRegistry::standard(secrets());
    let team = Team::gather(&registry, chosen, ways.reviewer).await;
    let team = team.map_err(|error| error.to_string())?;
    let limits = Limits {
        until: ways
            .max_minutes
            .map(|m| SystemTime::now() + Duration::from_secs(m * 60)),
        usage: ways.max_usage.map(|most| (Arc::clone(&team.mind), most)),
    };
    let worker = Box::new(team.worker(&parts.1.folder()));
    let brain = Brain::new(Arc::clone(&team.mind), Arc::clone(&team.critic));
    let person: Arc<dyn Person> = desk;
    let mut foreman = Foreman::new(parts, shelf, brain, worker, person, limits);
    let status = if planned {
        foreman.run().await
    } else {
        foreman.plan().await.map(|()| Status::Ready)
    };
    drop(foreman);
    team.dismiss().await;
    status.map_err(|error| error.to_string())
}

#[derive(Clone, Serialize)]
struct Ended {
    id: String,
    goal: String,
    /// `ready`, `proven`, `partial`, `paused` ou `stuck`.
    kind: Option<String>,
    why: String,
}

fn begin(app: &AppHandle, shelf: Shelf, parts: (Job, Copy)) -> Result<(), String> {
    let jobs = app.state::<Jobs>();
    let mut active = lock(&jobs.active);
    if active.is_some() {
        return Err(BUSY.into());
    }
    let (id, goal) = (parts.0.id.clone(), parts.0.goal.clone());
    let project = parts
        .0
        .project
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let desk = Arc::new(Desk {
        shared: Arc::clone(&app.state::<Engine>().shared),
        project: project.unwrap_or_default(),
        now: Mutex::new(Now {
            id: id.clone(),
            started,
            ..Now::default()
        }),
        wishes: Mutex::default(),
        pause: AtomicBool::new(false),
    });
    let (handle, own) = (app.clone(), Arc::clone(&desk));
    let task = tauri::async_runtime::spawn(async move {
        let ended = conduct(own, shelf.clone(), parts).await;
        let status = match ended {
            Ok(status) => status,
            Err(why) => {
                // O motivo fica no trabalho, para não sumir com a tela.
                if let Ok(mut job) = shelf.load(&id) {
                    job.status = Status::Paused(why.clone());
                    let _ = shelf.save(&job);
                }
                Status::Paused(why)
            }
        };
        *lock(&handle.state::<Jobs>().active) = None;
        let told = serde_json::to_value(&status).unwrap_or_default();
        let ended = Ended {
            id,
            goal,
            kind: told["kind"].as_str().map(String::from),
            why: told["why"].as_str().unwrap_or_default().to_owned(),
        };
        let _ = handle.emit("job_ended", ended);
        changed(&handle);
    });
    *active = Some(Active { desk, task });
    drop(active);
    changed(app);
    Ok(())
}

#[derive(Serialize)]
pub struct View {
    jobs: Vec<Job>,
    now: Option<Now>,
}

#[tauri::command]
pub async fn jobs(app: AppHandle) -> Result<View, String> {
    let jobs = shelf()?.all();
    let state = app.state::<Jobs>();
    let now = lock(&state.active)
        .as_ref()
        .map(|active| lock(&active.desk.now).clone());
    Ok(View { jobs, now })
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<PathBuf> {
    let (chosen, waiting) = oneshot::channel();
    app.dialog().file().pick_folder(move |folder| {
        let _ = chosen.send(folder);
    });
    waiting.await.ok()??.into_path().ok()
}

/// Copia o projeto e começa a planejar. Nada é feito antes de a pessoa aceitar o plano.
#[tauri::command]
pub async fn job_new(
    app: AppHandle,
    goal: String,
    project: PathBuf,
    installs: bool,
    ways: Ways,
) -> Result<String, String> {
    let goal = goal.trim();
    if goal.is_empty() || goal.len() > LONGEST_GOAL {
        return Err("diga o que precisa ficar pronto, em até 8 mil caracteres".into());
    }
    if !project.is_absolute() || !project.is_dir() {
        return Err("escolha a pasta do projeto".into());
    }
    if lock(&app.state::<Jobs>().active).is_some() {
        return Err(BUSY.into());
    }
    let shelf = shelf()?;
    let autonomy = if installs {
        Autonomy::CopyAndInstalls
    } else {
        Autonomy::Copy
    };
    let parts = open(&shelf, &project, goal, autonomy).await;
    let (mut job, copy) = parts.map_err(|error| error.to_string())?;
    job.ways = ways;
    shelf.save(&job).map_err(|error| error.to_string())?;
    let id = job.id.clone();
    begin(&app, shelf, (job, copy))?;
    Ok(id)
}

/// Leva como trabalho o que a pessoa pediu no modo Programação, com os limites de sempre.
#[tauri::command]
pub async fn job_from_mode(app: AppHandle, goal: String) -> Result<String, String> {
    let project = lock(&app.state::<Engine>().shared.config)
        .modes
        .project
        .clone();
    let project = project.ok_or("escolha a pasta do projeto, no modo Programação do caderno")?;
    let ways = Ways {
        max_usage: Some(80),
        ..Ways::default()
    };
    job_new(app, goal, project, false, ways).await
}

/// Aceita o plano, ou continua do último ponto bom. Com texto, acrescenta um recado antes.
#[tauri::command]
pub async fn job_go(app: AppHandle, id: String, wish: Option<String>) -> Result<(), String> {
    let shelf = shelf()?;
    let (mut job, copy) = Foreman::reopen(&shelf, &id).map_err(|error| error.to_string())?;
    if let Some(text) = wish
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
    {
        job.wish(text);
    }
    begin(&app, shelf, (job, copy))
}

fn desk(jobs: &Jobs) -> Result<Arc<Desk>, String> {
    let active = lock(&jobs.active);
    let desk = active.as_ref().map(|active| Arc::clone(&active.desk));
    desk.ok_or_else(|| "não há trabalho em andamento".into())
}

#[tauri::command]
pub fn job_wish(jobs: State<'_, Jobs>, text: String) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() || text.len() > LONGEST_GOAL {
        return Err("escreva um recado de até 8 mil caracteres".into());
    }
    lock(&desk(&jobs)?.wishes).push(text.to_owned());
    Ok(())
}

#[tauri::command]
pub fn job_pause(jobs: State<'_, Jobs>) -> Result<(), String> {
    desk(&jobs)?.pause.store(true, Ordering::SeqCst);
    Ok(())
}

/// Para já. O agente morre com a tarefa, e o último ponto bom está no disco.
#[tauri::command]
pub async fn job_stop(app: AppHandle, id: String) -> Result<(), String> {
    let active = {
        let jobs = app.state::<Jobs>();
        let mut place = lock(&jobs.active);
        let same = place
            .as_ref()
            .is_some_and(|active| lock(&active.desk.now).id == id);
        if same { place.take() } else { None }
    };
    let Some(active) = active else {
        return Ok(());
    };
    active.task.abort();
    // Só depois de ela sair de verdade é seguro mexer no registro.
    let _ = active.task.await;
    let shelf = shelf()?;
    let mut job = shelf.load(&id).map_err(|error| error.to_string())?;
    // Quem acabou na mesma hora fica como acabou.
    if matches!(job.status, Status::Working | Status::Planning) {
        job.status = Status::Paused("você parou".into());
        shelf.save(&job).map_err(|error| error.to_string())?;
    }
    changed(&app);
    Ok(())
}

fn idle(app: &AppHandle, id: &str) -> Result<(), String> {
    let jobs = app.state::<Jobs>();
    let busy = lock(&jobs.active)
        .as_ref()
        .is_some_and(|a| lock(&a.desk.now).id == id);
    if busy {
        Err("pare o trabalho antes".into())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub async fn job_diff(app: AppHandle, id: String) -> Result<String, String> {
    idle(&app, &id)?;
    let (job, copy) = Foreman::reopen(&shelf()?, &id).map_err(|error| error.to_string())?;
    copy.diff(&job.base)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn job_bring(app: AppHandle, id: String) -> Result<String, String> {
    idle(&app, &id)?;
    let brought = Foreman::bring(&shelf()?, &id).await;
    brought.map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn job_discard(app: AppHandle, id: String) -> Result<(), String> {
    idle(&app, &id)?;
    shelf()?.discard(&id).map_err(|error| error.to_string())?;
    changed(&app);
    Ok(())
}

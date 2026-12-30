//! Trabalhos longos pelo terminal: o orquestrador conduz o Claude Code numa cópia do projeto.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use clap::{Args, Subcommand};
use tokio::sync::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use vereda_domain::ProviderKind;
use vereda_foreman::{
    Autonomy, Brain, ClaudeWorker, Copy, Event, Foreman, Job, Limits, Person, Question, Shelf,
    Status, open,
};
use vereda_providers::{ProviderAdapter, ProviderRegistry, ProviderSpec, discover};

use crate::{desktop, run};

/// Planejar e revisar pedem respostas longas.
const THINKING: Duration = Duration::from_secs(900);
const SILENCE: Duration = Duration::from_secs(180);

#[derive(Debug, Subcommand)]
pub enum JobCommand {
    /// Começa um trabalho: ele planeja, faz, prova e revisa até ficar pronto.
    New {
        /// O que precisa ficar pronto.
        goal: String,
        /// Pasta do projeto, que precisa usar git.
        #[arg(long, default_value = ".")]
        project: PathBuf,
        /// Deixa instalar o que precisar, dentro da cópia, sem perguntar.
        #[arg(long)]
        installs: bool,
        #[command(flatten)]
        ways: Ways,
    },
    /// Continua um trabalho parado, do último ponto bom.
    Resume {
        id: String,
        #[command(flatten)]
        ways: Ways,
    },
    /// Mostra os trabalhos guardados.
    List,
    /// Mostra o que foi provado, o que foi decidido e o que falta você fazer.
    Report { id: String },
    /// Leva o resultado ao seu projeto como um ramo novo, sem mexer nos seus arquivos.
    Bring { id: String },
    /// Apaga um trabalho e a cópia dele. Seu projeto não é tocado.
    Discard { id: String },
}

#[derive(Debug, Args)]
pub struct Ways {
    /// Começa sem mostrar o plano antes.
    #[arg(long)]
    yes: bool,
    /// Você não vai estar aqui: ninguém é perguntado, e o que só você libera fica para depois.
    #[arg(long)]
    away: bool,
    /// Para quando a conta chegar a este percentual de uso.
    #[arg(long, default_value_t = 80, value_parser = clap::value_parser!(u8).range(1..=100))]
    max_usage: u8,
    /// Para depois deste tempo, entre uma tentativa e outra.
    #[arg(long)]
    max_minutes: Option<u64>,
    /// Quem revisa: claude_code, codex, open_code, kiro ou grok. Sem isto, ele escolhe.
    #[arg(long)]
    reviewer: Option<String>,
}

fn shelf() -> Result<Shelf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            let home = std::env::var_os("HOME")?;
            Some(PathBuf::from(home).join(".local").join("share"))
        });
    let base = base.ok_or("não achei a pasta de dados")?;
    Ok(Shelf::new(base.join("Vereda").join("trabalhos")))
}

struct Terminal {
    away: bool,
    answers: Mutex<UnboundedReceiver<String>>,
}

impl Terminal {
    fn new(away: bool) -> Self {
        let (typed, answers) = unbounded_channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                if typed.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            away,
            answers: Mutex::new(answers),
        }
    }

    /// `None` se a entrada acabou.
    async fn yes(&self, question: &str) -> Option<bool> {
        let mut answers = self.answers.lock().await;
        // O que foi digitado antes da pergunta não a responde.
        while answers.try_recv().is_ok() {}
        eprint!("{question} [s/N] ");
        let answer = answers.recv().await?;
        Some(matches!(answer.trim().to_lowercase().as_str(), "s" | "sim"))
    }
}

#[async_trait]
impl Person for Terminal {
    async fn ask(&self, question: Question) -> Option<bool> {
        if self.away {
            return None;
        }
        eprintln!("\nO agente quer {}:\n  {}", question.what, question.details);
        self.yes("Pode?").await
    }

    fn told(&self, event: Event) {
        match event {
            Event::Doing(what) => eprintln!("    {what}"),
            Event::Ordered { stage, attempt, .. } => eprintln!("\n{stage} (tentativa {attempt})"),
            Event::Checked(check) => {
                let how = if check.passed { "passou" } else { "falhou" };
                eprintln!("  {how}: {}", check.line);
            }
            Event::Problems(all) => all
                .iter()
                .for_each(|one| eprintln!("  a revisão achou: {one}")),
            Event::StageDone(title) => eprintln!("  provada: {title}"),
            Event::ChangedPlan(all) => eprintln!("\nMudei de plano: {}", all.join("; ")),
        }
    }
}

fn account(kind: ProviderKind) -> Result<Arc<dyn ProviderAdapter>, String> {
    let settings = run::saved_config()?.provider;
    let mut spec = match ProviderSpec::from_settings(&settings) {
        // O modelo escolhido nos ajustes vale para a conta dele.
        Some(spec) if spec.kind == kind => spec,
        _ => ProviderSpec::new(kind),
    };
    spec.limits.turn = THINKING;
    spec.limits.stall = SILENCE;
    let built = ProviderRegistry::standard(desktop::secrets()).build(&spec);
    built.map_err(|error| error.to_string())
}

/// Quem critica: de preferência outra conta, para um erro não passar pelo mesmo olho.
async fn critic(
    wanted: Option<&str>,
    mind: &Arc<dyn ProviderAdapter>,
) -> Result<Arc<dyn ProviderAdapter>, String> {
    if let Some(name) = wanted {
        let kind = serde_json::from_value(name.into());
        return account(kind.map_err(|_| format!("não conheço {name}"))?);
    }
    if let Ok(other) = account(ProviderKind::Codex)
        && other.readiness().await.is_ok()
    {
        return Ok(other);
    }
    Ok(Arc::clone(mind))
}

fn show_plan(job: &Job) {
    eprintln!("\nPara mim, está pronto quando:");
    for one in &job.criteria {
        eprintln!("  - {}", one.what);
    }
    eprintln!("Etapas:");
    for (at, stage) in job.stages.iter().enumerate() {
        eprintln!("  {}. {}", at + 1, stage.title);
    }
    for one in &job.decisions {
        eprintln!("Escolhi: {} ({})", one.what, one.why);
    }
}

async fn conduct(shelf: Shelf, parts: (Job, Copy), ways: Ways) -> Result<bool, String> {
    let id = parts.0.id.clone();
    let mind = account(ProviderKind::ClaudeCode)?;
    let critic = critic(ways.reviewer.as_deref(), &mind).await?;
    let known = discover()
        .into_iter()
        .find(|one| one.kind == ProviderKind::ClaudeCode);
    let program = known
        .and_then(|one| one.executable)
        .ok_or("o Claude Code não está instalado")?;
    let config = run::saved_config()?.provider;
    let own = config.kind == Some(ProviderKind::ClaudeCode);
    let model = config.model.filter(|_| own).map(String::from);
    let person = Arc::new(Terminal::new(ways.away));
    let limits = Limits {
        until: ways
            .max_minutes
            .map(|m| SystemTime::now() + Duration::from_secs(m * 60)),
        usage: Some((Arc::clone(&mind), ways.max_usage)),
    };
    let worker = Box::new(ClaudeWorker::new(program, model, &parts.1.folder()));
    let brain = Brain::new(Arc::clone(&mind), Arc::clone(&critic));
    let mut foreman = Foreman::new(parts, shelf, brain, worker, person.clone(), limits);
    eprintln!("Trabalho {id}, na cópia {}", foreman.folder().display());

    let work = async {
        if foreman.job().stages.is_empty() {
            foreman.plan().await.map_err(|error| error.to_string())?;
            show_plan(foreman.job());
            if !ways.yes && !ways.away && person.yes("\nComeço?").await != Some(true) {
                return Ok(Status::Ready);
            }
        }
        foreman.run().await.map_err(|error| error.to_string())
    };
    // Largar o trabalho mata o agente; o último ponto bom já está no disco.
    let status = tokio::select! {
        status = work => Some(status?),
        _ = tokio::signal::ctrl_c() => None,
    };
    mind.shutdown().await;
    critic.shutdown().await;
    let Some(status) = status else {
        eprintln!("\nParei. Para continuar: vereda job resume {id}");
        return Ok(false);
    };
    println!("\n{}", foreman.job().report());
    match status {
        Status::Proven | Status::Partial => eprintln!("Para trazer: vereda job bring {id}"),
        _ => eprintln!("Para continuar: vereda job resume {id}"),
    }
    Ok(status == Status::Proven)
}

pub async fn handle(command: JobCommand) -> Result<bool, String> {
    let shelf = shelf()?;
    match command {
        JobCommand::New {
            goal,
            project,
            installs,
            ways,
        } => {
            let project = std::path::absolute(&project).map_err(|e| e.to_string())?;
            let autonomy = if installs {
                Autonomy::CopyAndInstalls
            } else {
                Autonomy::Copy
            };
            let parts = open(&shelf, &project, &goal, autonomy).await;
            conduct(shelf, parts.map_err(|e| e.to_string())?, ways).await
        }
        JobCommand::Resume { id, ways } => {
            let parts = Foreman::reopen(&shelf, &id).map_err(|e| e.to_string())?;
            conduct(shelf, parts, ways).await
        }
        JobCommand::List => {
            for job in shelf.all() {
                let done = job
                    .stages
                    .iter()
                    .filter(|s| s.progress == vereda_foreman::Progress::Done);
                println!(
                    "{}  {} de {} etapas  {}",
                    job.id,
                    done.count(),
                    job.stages.len(),
                    job.goal
                );
            }
            Ok(true)
        }
        JobCommand::Report { id } => {
            println!("{}", shelf.load(&id).map_err(|e| e.to_string())?.report());
            Ok(true)
        }
        JobCommand::Bring { id } => {
            let branch = Foreman::bring(&shelf, &id)
                .await
                .map_err(|e| e.to_string())?;
            println!("O resultado está no ramo {branch} do seu projeto. Nada mais mudou.");
            Ok(true)
        }
        JobCommand::Discard { id } => {
            shelf.discard(&id).map_err(|e| e.to_string())?;
            Ok(true)
        }
    }
}

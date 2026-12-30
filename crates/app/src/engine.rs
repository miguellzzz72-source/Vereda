//! O motor em segundo plano: recebe pedidos, roda a sessão e conta o que acontece.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use vereda_config::{Config, ConfigStore, Mode};
use vereda_domain::{ProviderKind, SecretStore, TraceRecord, WindowIdentity};
use vereda_foreman::{Reader, Reply};
use vereda_mcp::{Remote, link, unhurried};
use vereda_orchestrator::gate::ExecutionGate;
use vereda_orchestrator::{
    ExtractiveCompactor, Failure, Held, Manner, Outcome, RunHandle, Session, SessionParts,
    SessionSettings,
};
use vereda_platform::{DesktopPlatform, Shielded};
use vereda_policy::{RuleSet, consent_channel};
use vereda_providers::{ProviderAdapter, ProviderRegistry, ProviderSpec, ScriptedAdapter};

use crate::guests::{self, Lobby};
use crate::shown::{Gesture, Shown};
use crate::stage::{IslandConsent, Publisher, Stage};

/// Quantos pedidos o caderno guarda enquanto o app está aberto.
const DIARY_LIMIT: usize = 50;

enum Order {
    /// Com `true`, a pessoa mandou olhar a janela da frente.
    Ask(String, bool),
    /// Outro programa, com este nome, pediu algo.
    Visit(String),
    Reload,
}

/// Um pedido no caderno. Fica só na memória.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub id: u64,
    pub request: String,
    /// Segundos desde 1970.
    pub started: u64,
    pub notes: Vec<Note>,
    pub ending: Option<Ending>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Note {
    Trace { record: TraceRecord },
    Gesture { label: String },
    Correction { text: String },
    Problem { text: String },
}

/// Como um pedido terminou, do jeito que a interface mostra.
#[derive(Debug, Clone, Serialize)]
pub struct Ending {
    pub kind: String,
    pub text: String,
}

impl Ending {
    fn new(kind: &str, text: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            text: text.to_owned(),
        }
    }
}

impl From<&Outcome> for Ending {
    fn from(outcome: &Outcome) -> Self {
        let (kind, text) = match outcome {
            Outcome::Completed { summary } => ("completed", summary.clone()),
            Outcome::NeedsUser { question } => ("question", question.clone()),
            Outcome::Cancelled => ("cancelled", String::new()),
            Outcome::Stalled => ("stalled", String::new()),
            Outcome::StepLimit => ("step_limit", String::new()),
            Outcome::Failed(Failure::Provider(error)) => {
                let kind = serde_json::to_value(error.kind()).ok();
                let kind = kind.as_ref().and_then(|k| k.as_str()).unwrap_or("unknown");
                return Self {
                    kind: kind.to_owned(),
                    text: error.to_string(),
                };
            }
            Outcome::Failed(failure) => ("failed", failure.to_string()),
        };
        Self {
            kind: kind.to_owned(),
            text,
        }
    }
}

pub struct Shared {
    pub app: AppHandle,
    pub store: ConfigStore,
    pub config: Mutex<Config>,
    /// O que impediu de ler a configuração. Enquanto existir, nada é gravado.
    pub config_error: Option<String>,
    pub question: Mutex<Option<oneshot::Sender<bool>>>,
    pub diary: Mutex<Vec<Entry>>,
    pub running: AtomicBool,
    /// Por que o atalho de chamar não funciona, se for o caso.
    pub shortcut_problem: Mutex<Option<String>>,
    /// O outro programa que está usando o computador agora, se for o caso.
    pub guest: Mutex<Option<String>>,
    /// Por que outros programas não conseguem chegar aqui, se for o caso.
    pub guest_problem: Mutex<Option<String>>,
    remote: Arc<Remote>,
    handle: Mutex<Option<RunHandle>>,
    /// Interrompe a leitura de um projeto, que não passa por uma sessão.
    reading: Mutex<Option<oneshot::Sender<()>>>,
    front: Mutex<Option<WindowIdentity>>,
    platform: Mutex<Option<Arc<dyn DesktopPlatform>>>,
}

pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    pub fn note(&self, note: Note) {
        if let Some(entry) = lock(&self.diary).last_mut() {
            entry.notes.push(note);
        }
    }

    /// Algo falhou sem impedir o pedido: fica registrado no caderno.
    pub fn degraded(&self, what: &str, why: &str) {
        self.note(Note::Problem {
            text: format!("{what}: {why}"),
        });
    }

    /// A área de trabalho protegida e a janela em que a pessoa está.
    pub fn target(&self) -> Option<(Arc<dyn DesktopPlatform>, WindowIdentity)> {
        let platform = lock(&self.platform).clone()?;
        let front = lock(&self.front).clone()?;
        Some((platform, front))
    }

    /// Devolve a frente ao programa em que a pessoa estava.
    pub fn give_back(&self) {
        if let Some((platform, front)) = self.target() {
            // Se a janela sumiu, fica a que o sistema escolher.
            let _ = platform.focus_window(&front);
        }
    }
}

pub struct Engine {
    pub shared: Arc<Shared>,
    orders: UnboundedSender<Order>,
}

pub fn config_folder() -> Result<PathBuf, String> {
    let base = std::env::var_os("APPDATA").ok_or("não achei a pasta de configuração")?;
    Ok(PathBuf::from(base).join("Vereda"))
}

impl Engine {
    pub fn start(app: AppHandle) -> Result<Self, String> {
        let store = ConfigStore::new(config_folder()?.join("config.json"));
        let (config, config_error) = match store.load() {
            Ok(loaded) => (loaded.config, None),
            Err(error) => (Config::default(), Some(error.to_string())),
        };
        let (desk, remote) = link();
        let shared = Arc::new(Shared {
            app,
            store,
            config: Mutex::new(config),
            config_error,
            question: Mutex::default(),
            diary: Mutex::default(),
            running: AtomicBool::new(false),
            shortcut_problem: Mutex::default(),
            guest: Mutex::default(),
            guest_problem: Mutex::default(),
            remote: Arc::new(remote),
            handle: Mutex::default(),
            reading: Mutex::default(),
            front: Mutex::default(),
            platform: Mutex::default(),
        });
        let (orders, inbox) = unbounded_channel();
        let worker = Arc::clone(&shared);
        // Thread própria: a sessão espera pelo sistema, e a interface não pode esperar.
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => runtime.block_on(work(worker, inbox, Lobby::new(desk))),
                Err(error) => eprintln!("o motor não iniciou: {error}"),
            }
        });
        Ok(Self { shared, orders })
    }

    /// Um pedido novo, ou uma correção se já há algo em andamento.
    pub fn ask(&self, text: String, look: bool) -> Result<(), String> {
        let handle = lock(&self.shared.handle).clone();
        if lock(&self.shared.guest).is_some() && !self.shared.remote.is_busy() {
            // O outro programa está só pensando: a vez é da pessoa.
            self.shared.remote.leave();
        } else if self.shared.running.load(Ordering::SeqCst)
            && let Some(handle) = handle
            && handle.correct(&text).is_ok()
        {
            self.shared.note(Note::Correction { text });
            self.shared.give_back();
            return Ok(());
        }
        self.orders
            .send(Order::Ask(text, look))
            .map_err(|_| "o motor parou".to_owned())
    }

    /// Para as mãos enquanto a pessoa fala, se houver algo em andamento.
    pub fn hold(&self) -> Option<Held> {
        lock(&self.shared.handle).as_ref()?.hold().ok()
    }

    pub fn stop(&self) {
        if let Some(reading) = lock(&self.shared.reading).take() {
            let _ = reading.send(());
        }
        // Sem execução não há o que parar.
        if let Some(handle) = &*lock(&self.shared.handle) {
            let _ = handle.cancel();
        }
    }

    pub fn reload(&self) {
        let _ = self.orders.send(Order::Reload);
    }
}

fn desktop(config: &Config) -> Result<Arc<dyn DesktopPlatform>, String> {
    let exclusions = config.privacy.exclusions();
    #[cfg(windows)]
    let backend = vereda_platform_windows::WindowsDesktop::new(exclusions.clone());
    #[cfg(target_os = "linux")]
    let backend =
        vereda_platform_linux::LinuxDesktop::new(exclusions.clone()).map_err(|e| e.to_string())?;
    let shielded = Shielded::new(backend, exclusions);
    // Para ensaios: restringe tudo a um único programa.
    Ok(match std::env::var("VEREDA_ONLY_APP") {
        Ok(app) => Arc::new(shielded.confined_to(&app)),
        Err(_) => Arc::new(shielded),
    })
}

/// O cofre de segredos do sistema.
pub fn secrets() -> Arc<dyn SecretStore> {
    #[cfg(windows)]
    let store = vereda_platform_windows::CredentialStore::default();
    #[cfg(target_os = "linux")]
    let store = vereda_platform_linux::SecretService;
    Arc::new(store)
}

pub fn provider(config: &Config) -> Result<Arc<dyn ProviderAdapter>, String> {
    // Para ensaios sem cota: as respostas do modelo vêm de um arquivo.
    if let Some(file) = std::env::var_os("VEREDA_REPLAY") {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        let script = ScriptedAdapter::from_json(ProviderKind::ClaudeCode, &text);
        return Ok(Arc::new(script.map_err(|e| e.to_string())?));
    }
    let spec = ProviderSpec::from_settings(&config.provider)
        .unwrap_or_else(|| ProviderSpec::new(ProviderKind::ClaudeCode));
    ProviderRegistry::standard(secrets())
        .build(&spec)
        .map_err(|e| e.to_string())
}

struct Live {
    session: Session,
    provider: Arc<dyn ProviderAdapter>,
}

/// Quem cumpre os pedidos da pessoa: uma sessão que usa o computador ou alguém que lê um projeto.
enum Own {
    Live(Box<Live>),
    Reader(Box<Reader>),
}

fn reader(config: &Config) -> Result<Own, String> {
    let folder = config.modes.project.as_ref();
    let folder = folder.ok_or("escolha a pasta do projeto, no modo Programação do caderno")?;
    let chosen = &config.provider;
    let model = chosen
        .model
        .clone()
        .filter(|_| chosen.kind == Some(ProviderKind::ClaudeCode));
    let reader = Reader::new(folder, model.map(String::from));
    Ok(Own::Reader(Box::new(
        reader.map_err(|error| error.to_string())?,
    )))
}

/// Uma sessão que a pessoa acompanha na tela, seja quem for que decida os passos.
fn session(
    shared: &Arc<Shared>,
    platform: &Arc<dyn DesktopPlatform>,
    provider: Arc<dyn ProviderAdapter>,
    settings: SessionSettings,
) -> Result<Session, String> {
    let stage = Arc::new(Stage::new(Arc::clone(shared)));
    let glide = settings.timings.cursor_glide;
    let (authority, verifier) = consent_channel();
    Ok(Session::new(
        SessionParts {
            platform: Arc::new(Shown::new(Arc::clone(platform), stage, glide)),
            provider,
            gate: ExecutionGate::within(
                settings.manner.scope,
                RuleSet::builtin().map_err(|e| e.to_string())?,
                verifier,
            ),
            consent: Arc::new(IslandConsent::new(authority, Arc::clone(shared))),
            status: Arc::new(Publisher(Arc::clone(shared))),
            compactor: Arc::new(ExtractiveCompactor),
        },
        settings,
    ))
}

/// Quem cumpre os pedidos da pessoa e quem cumpre os de outros programas. Uma conta com
/// problema não impede as visitas, que não usam nenhuma.
struct Crew {
    own: Result<Own, String>,
    visits: Result<Session, String>,
}

impl Crew {
    fn assemble(shared: &Arc<Shared>) -> Self {
        let config = lock(&shared.config).clone();
        let platform = match desktop(&config) {
            Ok(platform) => platform,
            Err(error) => {
                return Self {
                    own: Err(error.clone()),
                    visits: Err(error),
                };
            }
        };
        *lock(&shared.platform) = Some(Arc::clone(&platform));
        let settings = SessionSettings::from(&config);
        let own = if config.modes.current == Mode::Code {
            reader(&config)
        } else {
            provider(&config).and_then(|provider| {
                let session = session(shared, &platform, Arc::clone(&provider), settings.clone())?;
                session.warm_up();
                Ok(Own::Live(Box::new(Live { session, provider })))
            })
        };
        // O modo é da pessoa; outros programas são atendidos sempre do mesmo jeito.
        let settings = SessionSettings {
            manner: Manner::default(),
            ..settings
        };
        let remote = Arc::clone(&shared.remote);
        let crew = Self {
            own,
            visits: session(shared, &platform, remote, unhurried(settings)),
        };
        crew.hand_over(shared);
        crew
    }

    /// Fora de uma visita, quem a pessoa dirige é a sessão dela.
    fn hand_over(&self, shared: &Shared) {
        let handle = match &self.own {
            Ok(Own::Live(live)) => Some(live.session.handle()),
            _ => None,
        };
        *lock(&shared.handle) = handle;
    }
}

/// Lembra a última janela que não é do app: é nela que o pedido vai agir.
async fn watch_front(shared: Arc<Shared>) {
    loop {
        let platform = lock(&shared.platform).clone();
        if let Some(platform) = platform
            && let Ok(Some(window)) = platform.foreground_window()
            && window.identity.process_id != std::process::id()
        {
            *lock(&shared.front) = Some(window.identity);
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn work(shared: Arc<Shared>, mut inbox: UnboundedReceiver<Order>, mut lobby: Lobby) {
    let mut crew = Crew::assemble(&shared);
    lobby.follow(&shared).await;
    tokio::spawn(watch_front(Arc::clone(&shared)));
    loop {
        let order = tokio::select! {
            biased;
            order = inbox.recv() => match order {
                Some(order) => order,
                None => return,
            },
            Some(guest) = shared.remote.knock() => Order::Visit(guest.name().to_owned()),
        };
        match order {
            Order::Reload => {
                *lock(&shared.handle) = None;
                if let Ok(Own::Live(old)) = crew.own {
                    drop(old.session);
                    old.provider.shutdown().await;
                }
                crew = Crew::assemble(&shared);
                lobby.follow(&shared).await;
            }
            Order::Ask(text, look) => {
                begin(&shared, &text, None);
                let ending = match &mut crew.own {
                    Ok(own) => tokio::select! {
                        ending = cumprir(&shared, own, &text, look) => ending,
                        never = shared.remote.turn_away(guests::BUSY) => match never {},
                    },
                    Err(error) => Ending::new("failed", error),
                };
                end(&shared, ending);
                if crew.own.is_err() {
                    crew = Crew::assemble(&shared);
                }
            }
            Order::Visit(name) => {
                begin(&shared, &format!("Pedidos de {name}"), Some(&name));
                let ending = match &mut crew.visits {
                    Ok(session) => receive(&shared, session, name).await,
                    Err(error) => Ending::new("left", error),
                };
                // Sem isto, um defeito que se repete ocuparia o processador inteiro.
                shared.remote.dismiss(&ending.text, false);
                crew.hand_over(&shared);
                end(&shared, ending);
            }
        }
    }
}

fn end(shared: &Shared, ending: Ending) {
    if let Some(entry) = lock(&shared.diary).last_mut() {
        entry.ending = Some(ending.clone());
    }
    let _ = shared.app.emit("ended", ending);
}

#[derive(Clone, Serialize)]
struct Began<'a> {
    request: &'a str,
    guest: Option<&'a str>,
}

fn begin(shared: &Shared, text: &str, guest: Option<&str>) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let mut diary = lock(&shared.diary);
    let id = diary.last().map_or(1, |e| e.id + 1);
    if diary.len() == DIARY_LIMIT {
        diary.remove(0);
    }
    diary.push(Entry {
        id,
        request: text.to_owned(),
        started: now.map_or(0, |t| t.as_secs()),
        notes: Vec::new(),
        ending: None,
    });
    let _ = shared.app.emit(
        "began",
        Began {
            request: text,
            guest,
        },
    );
}

/// Uma execução, com a tecla de parar valendo.
async fn perform(shared: &Shared, session: &mut Session, text: &str) -> Outcome {
    shared.running.store(true, Ordering::SeqCst);
    crate::keys::arm_stop(&shared.app, true);
    let report = session.run(text).await;
    crate::keys::arm_stop(&shared.app, false);
    shared.running.store(false, Ordering::SeqCst);
    report.outcome
}

async fn cumprir(shared: &Shared, own: &mut Own, text: &str, look: bool) -> Ending {
    shared.give_back();
    let live = match own {
        Own::Live(live) => live,
        Own::Reader(reader) => return study(shared, reader, text).await,
    };
    if look {
        live.session.show_screen_once();
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    Ending::from(&perform(shared, &mut live.session, text).await)
}

/// Uma pergunta sobre o projeto, com a tecla de parar valendo.
async fn study(shared: &Shared, reader: &mut Reader, text: &str) -> Ending {
    let (stop, stopped) = oneshot::channel();
    *lock(&shared.reading) = Some(stop);
    shared.running.store(true, Ordering::SeqCst);
    crate::keys::arm_stop(&shared.app, true);
    let told = |what: String| {
        let what: String = what
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(48)
            .collect();
        shared.note(Note::Gesture {
            label: what.clone(),
        });
        let _ = shared.app.emit(
            "gesture",
            Gesture {
                label: what,
                at: None,
            },
        );
    };
    let reply = tokio::select! {
        reply = reader.ask(text, told) => Some(reply),
        _ = stopped => None,
    };
    crate::keys::arm_stop(&shared.app, false);
    shared.running.store(false, Ordering::SeqCst);
    *lock(&shared.reading) = None;
    match reply {
        None => Ending::new("cancelled", ""),
        Some(Ok(Reply::Answer(text))) => Ending::new("completed", &text),
        // A ilha pergunta se vira um trabalho; nada começa sozinho.
        Some(Ok(Reply::Work(goal))) => Ending::new("work", &goal),
        Some(Err(error)) => Ending::new("failed", &error.to_string()),
    }
}

/// Deixa outro programa usar o computador até ele ficar quieto ou a pessoa parar.
async fn receive(shared: &Shared, session: &mut Session, name: String) -> Ending {
    *lock(&shared.handle) = Some(session.handle());
    *lock(&shared.guest) = Some(name);
    let outcome = perform(shared, session, guests::REQUEST).await;
    *lock(&shared.guest) = None;
    match outcome {
        Outcome::Cancelled => {
            shared.remote.dismiss(guests::STOPPED, true);
            Ending::new("cancelled", "")
        }
        Outcome::Failed(failure) => Ending::new("left", &failure.to_string()),
        _ => Ending::new("left", ""),
    }
}

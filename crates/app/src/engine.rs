//! O motor em segundo plano: recebe pedidos, roda a sessão e conta o que acontece.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use vereda_config::{Config, ConfigStore};
use vereda_domain::{ProviderKind, SecretStore, TraceRecord, WindowIdentity};
use vereda_orchestrator::gate::ExecutionGate;
use vereda_orchestrator::{
    ExtractiveCompactor, Failure, Held, Outcome, RunHandle, Session, SessionParts, SessionSettings,
};
use vereda_platform::{DesktopPlatform, Shielded};
use vereda_policy::{RuleSet, consent_channel};
use vereda_providers::{ProviderAdapter, ProviderRegistry, ProviderSpec, ScriptedAdapter};

use crate::shown::Shown;
use crate::stage::{IslandConsent, Publisher, Stage};

/// Quantos pedidos o caderno guarda enquanto o app está aberto.
const DIARY_LIMIT: usize = 50;

enum Order {
    Ask(String),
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
    handle: Mutex<Option<RunHandle>>,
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
        let shared = Arc::new(Shared {
            app,
            store,
            config: Mutex::new(config),
            config_error,
            question: Mutex::default(),
            diary: Mutex::default(),
            running: AtomicBool::new(false),
            shortcut_problem: Mutex::default(),
            handle: Mutex::default(),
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
                Ok(runtime) => runtime.block_on(work(worker, inbox)),
                Err(error) => eprintln!("o motor não iniciou: {error}"),
            }
        });
        Ok(Self { shared, orders })
    }

    /// Um pedido novo, ou uma correção se já há algo em andamento.
    pub fn ask(&self, text: String) -> Result<(), String> {
        let handle = lock(&self.shared.handle).clone();
        if self.shared.running.load(Ordering::SeqCst)
            && let Some(handle) = handle
            && handle.correct(&text).is_ok()
        {
            self.shared.note(Note::Correction { text });
            self.shared.give_back();
            return Ok(());
        }
        self.orders
            .send(Order::Ask(text))
            .map_err(|_| "o motor parou".to_owned())
    }

    /// Para as mãos enquanto a pessoa fala, se houver algo em andamento.
    pub fn hold(&self) -> Option<Held> {
        lock(&self.shared.handle).as_ref()?.hold().ok()
    }

    pub fn stop(&self) {
        // Sem execução não há o que parar.
        if let Some(handle) = &*lock(&self.shared.handle) {
            let _ = handle.cancel();
        }
    }

    pub fn reload(&self) {
        let _ = self.orders.send(Order::Reload);
    }
}

#[cfg(windows)]
fn desktop(config: &Config) -> Result<Arc<dyn DesktopPlatform>, String> {
    let exclusions = config.privacy.exclusions();
    let backend = vereda_platform_windows::WindowsDesktop::new(exclusions.clone());
    let shielded = Shielded::new(backend, exclusions);
    // Para ensaios: restringe tudo a um único programa.
    Ok(match std::env::var("VEREDA_ONLY_APP") {
        Ok(app) => Arc::new(shielded.confined_to(&app)),
        Err(_) => Arc::new(shielded),
    })
}

#[cfg(not(windows))]
fn desktop(_: &Config) -> Result<Arc<dyn DesktopPlatform>, String> {
    Err("este sistema ainda não é suportado".into())
}

#[cfg(windows)]
pub fn secrets() -> Result<Arc<dyn SecretStore>, String> {
    Ok(Arc::new(vereda_platform_windows::CredentialStore::default()))
}

#[cfg(not(windows))]
pub fn secrets() -> Result<Arc<dyn SecretStore>, String> {
    Err("este sistema ainda não é suportado".into())
}

pub fn provider(config: &Config) -> Result<Arc<dyn ProviderAdapter>, String> {
    // Para ensaios sem cota: as respostas do modelo vêm de um arquivo.
    if let Some(file) = std::env::var_os("VEREDA_REPLAY") {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        let script = ScriptedAdapter::from_json(ProviderKind::ClaudeCode, &text);
        return Ok(Arc::new(script.map_err(|e| e.to_string())?));
    }
    let mut spec = ProviderSpec::new(config.provider.kind.unwrap_or(ProviderKind::ClaudeCode));
    spec.model = config.provider.model.clone();
    spec.base_url = config.provider.base_url.clone();
    spec.api_key = config.provider.api_key_ref.clone();
    ProviderRegistry::standard(secrets()?)
        .build(&spec)
        .map_err(|e| e.to_string())
}

struct Live {
    session: Session,
    provider: Arc<dyn ProviderAdapter>,
}

fn assemble(shared: &Arc<Shared>) -> Result<Live, String> {
    let config = lock(&shared.config).clone();
    let provider = provider(&config)?;
    let shielded = desktop(&config)?;
    let stage = Arc::new(Stage::new(Arc::clone(shared)));
    let glide = config.latency.timings().cursor_glide;
    let (authority, verifier) = consent_channel();
    let session = Session::new(
        SessionParts {
            platform: Arc::new(Shown::new(Arc::clone(&shielded), stage, glide)),
            provider: Arc::clone(&provider),
            gate: ExecutionGate::new(RuleSet::builtin().map_err(|e| e.to_string())?, verifier),
            consent: Arc::new(IslandConsent::new(authority, Arc::clone(shared))),
            status: Arc::new(Publisher(Arc::clone(shared))),
            compactor: Arc::new(ExtractiveCompactor),
        },
        SessionSettings::from(&config),
    );
    session.warm_up();
    *lock(&shared.handle) = Some(session.handle());
    *lock(&shared.platform) = Some(Arc::clone(&shielded));
    Ok(Live { session, provider })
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

async fn work(shared: Arc<Shared>, mut inbox: UnboundedReceiver<Order>) {
    let mut live = assemble(&shared);
    tokio::spawn(watch_front(Arc::clone(&shared)));
    while let Some(order) = inbox.recv().await {
        match order {
            Order::Reload => {
                *lock(&shared.handle) = None;
                if let Ok(old) = live {
                    drop(old.session);
                    old.provider.shutdown().await;
                }
                live = assemble(&shared);
            }
            Order::Ask(text) => {
                begin(&shared, &text);
                let ending = match &mut live {
                    Ok(live) => cumprir(&shared, live, &text).await,
                    Err(error) => Ending {
                        kind: "failed".into(),
                        text: error.clone(),
                    },
                };
                if let Some(entry) = lock(&shared.diary).last_mut() {
                    entry.ending = Some(ending.clone());
                }
                let _ = shared.app.emit("ended", ending);
                if live.is_err() {
                    live = assemble(&shared);
                }
            }
        }
    }
}

fn begin(shared: &Shared, text: &str) {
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
    let _ = shared.app.emit("began", text);
}

async fn cumprir(shared: &Arc<Shared>, live: &mut Live, text: &str) -> Ending {
    shared.give_back();
    tokio::time::sleep(Duration::from_millis(120)).await;
    shared.running.store(true, Ordering::SeqCst);
    crate::keys::arm_stop(&shared.app, true);
    let report = live.session.run(text).await;
    crate::keys::arm_stop(&shared.app, false);
    shared.running.store(false, Ordering::SeqCst);
    Ending::from(&report.outcome)
}

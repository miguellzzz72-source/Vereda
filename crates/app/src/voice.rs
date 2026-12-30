//! A voz no app: abre o microfone, mostra o que ouviu e entrega o pedido ao motor.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use vereda_config::Config;
use vereda_domain::{Hotkey, Key, Modifier, Modifiers};
use vereda_platform::{DesktopPlatform, InputAction};
use vereda_voice::{
    Audio, Command, Commands, Detector, DownloadError, Ending, Heard, Listening, Microphone,
    ModelStore, Progress, Recognizer, Recording, Transcriber, VoiceError, listen, match_labels,
    read_wav,
};

use crate::engine::{Engine, lock};

/// Sem uso por este tempo, o modelo sai da memória.
const KEEP_MODEL: Duration = Duration::from_secs(5 * 60);
/// A janela da pessoa precisa de um instante para voltar à frente.
const SETTLE: Duration = Duration::from_millis(150);
/// Cliques da roda do mouse por "role para baixo".
const NOTCHES: i32 = 6;
const LONGEST_LABEL: usize = 60;

/// O modelo carregado e quando foi usado pela última vez.
type Slot = Arc<Mutex<Option<(Arc<Recognizer>, Instant)>>>;

#[derive(Default)]
pub struct Voice {
    slot: Slot,
    /// O interruptor da escuta em andamento.
    listening: Mutex<Option<Arc<AtomicBool>>>,
    installing: Mutex<Option<Arc<AtomicBool>>>,
}

/// O que a ilha mostra durante a escuta.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Shown {
    Level {
        value: f32,
    },
    Partial {
        text: String,
    },
    /// A pessoa terminou; falta entender.
    Understanding,
    Said {
        text: String,
    },
    /// Um comando atendido aqui mesmo, sem o modelo.
    Did {
        text: String,
    },
    Nothing,
    Trouble {
        text: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Installing {
    Downloading { done: u64, total: u64 },
    Preparing,
    Done,
    Failed { text: String },
}

/// Para a tela de ajustes.
#[derive(Debug, Serialize)]
pub struct VoiceState {
    installed: bool,
    installing: bool,
    /// Em bytes.
    download: u64,
    microphones: Vec<String>,
}

fn store(config: &Config) -> Result<ModelStore, VoiceError> {
    let folder: Option<PathBuf> = config.speech.model_dir.clone();
    let folder = folder.or_else(ModelStore::default_folder);
    Ok(ModelStore::new(
        &folder.ok_or(DownloadError::NotInstalled)?,
    )?)
}

fn config(app: &AppHandle) -> Config {
    lock(&app.state::<Engine>().shared.config).clone()
}

/// O atalho de chamar abre o microfone?
pub fn is_on(app: &AppHandle) -> bool {
    let Some(engine) = app.try_state::<Engine>() else {
        return false;
    };
    let config = lock(&engine.shared.config).clone();
    config.speech.enabled && store(&config).is_ok_and(|s| s.is_installed())
}

pub fn state(app: &AppHandle) -> Result<VoiceState, String> {
    let store = store(&config(app)).map_err(|e| e.to_string())?;
    Ok(VoiceState {
        installed: store.is_installed(),
        installing: lock(&app.state::<Voice>().installing).is_some(),
        download: store.download_size(),
        microphones: Microphone::names(),
    })
}

/// Baixa os modelos e liga a voz. Já estando em andamento, não faz nada.
pub fn install(app: &AppHandle) -> Result<(), String> {
    let store = store(&config(app)).map_err(|e| e.to_string())?;
    let voice = app.state::<Voice>();
    let mut installing = lock(&voice.installing);
    if installing.is_some() {
        return Ok(());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    *installing = Some(Arc::clone(&cancel));
    drop(installing);
    let app = app.clone();
    thread::spawn(move || {
        let tell = |event: Installing| {
            let _ = app.emit("voice_install", event);
        };
        let mut told = Instant::now();
        let result = store.install(&cancel, |progress| match progress {
            Progress::Downloading { done, total } => {
                if told.elapsed() > Duration::from_millis(200) {
                    told = Instant::now();
                    tell(Installing::Downloading { done, total });
                }
            }
            Progress::Preparing => tell(Installing::Preparing),
        });
        *lock(&app.state::<Voice>().installing) = None;
        let result = result.map_err(|e| e.to_string());
        tell(match result.and_then(|()| turn_on(&app)) {
            Ok(()) => Installing::Done,
            Err(text) => Installing::Failed { text },
        });
    });
    Ok(())
}

pub fn cancel_install(app: &AppHandle) {
    if let Some(cancel) = &*lock(&app.state::<Voice>().installing) {
        cancel.store(true, Ordering::SeqCst);
    }
}

fn turn_on(app: &AppHandle) -> Result<(), String> {
    let mut config = config(app);
    config.speech.enabled = true;
    crate::commands::save_config(app.clone(), app.state::<Engine>(), config)
}

/// Encerra a escuta em andamento, se houver.
pub fn stop(app: &AppHandle) {
    if let Some(cancel) = lock(&app.state::<Voice>().listening).take() {
        cancel.store(true, Ordering::SeqCst);
    }
}

/// Abre o microfone. O resultado chega à ilha por eventos "voice".
pub fn start(app: &AppHandle) {
    let cancel = Arc::new(AtomicBool::new(false));
    let before = lock(&app.state::<Voice>().listening).replace(Arc::clone(&cancel));
    if let Some(before) = before {
        before.store(true, Ordering::SeqCst);
    }
    let app = app.clone();
    thread::spawn(move || {
        let ear = Ear { app, cancel };
        match ear.hear() {
            Ok(Some(event)) => ear.show(event),
            Ok(None) => {}
            Err(error) => ear.show(Shown::Trouble {
                text: error.to_string(),
            }),
        }
        let voice = ear.app.state::<Voice>();
        let mut current = lock(&voice.listening);
        if current
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, &ear.cancel))
        {
            *current = None;
        }
    });
}

/// Uma escuta, do atalho até o pedido.
struct Ear {
    app: AppHandle,
    cancel: Arc<AtomicBool>,
}

impl Ear {
    /// Uma escuta cancelada não mostra mais nada: a ilha já está em outra coisa.
    fn show(&self, event: Shown) {
        if !self.cancel.load(Ordering::SeqCst) {
            let _ = self.app.emit_to("island", "voice", event);
        }
    }

    fn hear(&self) -> Result<Option<Shown>, VoiceError> {
        let config = config(&self.app);
        // Primeiro o microfone: o que for dito enquanto o resto carrega não se perde.
        let mut audio = open(&config)?;
        let store = store(&config)?;
        let mut detector = Detector::load(&store)?;
        let commands = self.commands(&config)?;
        let slot = Arc::clone(&self.app.state::<Voice>().slot);
        let loader = Arc::clone(&slot);
        let engine = self.app.state::<Engine>();
        let mut held = None;
        let mut labels = None;
        let mut frames = 0_u32;
        let ending = listen(
            Listening {
                audio: &mut *audio,
                is_speech: &mut |window| detector.is_speech(window),
                transcriber: Box::new(move || Ok(model(&loader, &store)? as Arc<dyn Transcriber>)),
                is_complete: &|text| commands.find(text).is_some(),
                cancel: &self.cancel,
            },
            &mut |heard| match heard {
                Heard::Level(value) => {
                    frames += 1;
                    if frames.is_multiple_of(2) {
                        self.show(Shown::Level { value });
                    }
                }
                Heard::Speaking => {
                    // Quem fala no meio de uma tarefa quer mudar alguma coisa.
                    held = engine.hold();
                    labels = Some(self.read_labels(&config));
                }
                Heard::Partial(text) => self.show(Shown::Partial { text }),
                Heard::Finished => self.show(Shown::Understanding),
            },
        );
        drop(audio);
        forget_later(slot);
        let text = match ending? {
            Ending::Said(text) => text,
            Ending::Nothing => return Ok(Some(Shown::Nothing)),
            Ending::Mute => {
                return Ok(Some(Shown::Trouble {
                    text: "Não chega som nenhum do microfone. Veja se ele está ligado ou escolha \
                           outro nos ajustes."
                        .into(),
                }));
            }
            Ending::Cancelled => return Ok(None),
        };
        let command = commands.find(&text);
        if let Some(done) = command.and_then(|command| self.obey(command)) {
            return Ok(Some(done));
        }
        let labels = labels.and_then(|l| l.join().ok()).unwrap_or_default();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let text = match_labels(&text, &labels);
        // Desistir no último instante também vale.
        if self.cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        self.show(Shown::Said { text: text.clone() });
        let asked = engine.ask(text, false);
        drop(held);
        Ok(asked.err().map(|text| Shown::Trouble { text }))
    }

    fn commands(&self, config: &Config) -> Result<Commands, VoiceError> {
        let languages: Vec<&str> = config.languages.iter().map(|l| l.as_str()).collect();
        let builtin = Commands::builtin(&languages)?;
        let Ok(folder) = crate::engine::config_folder() else {
            return Ok(builtin);
        };
        // Um arquivo de idioma com defeito não tira a voz do ar.
        builtin
            .clone()
            .with_folder(&folder.join("idiomas"), &languages)
            .or_else(|error| {
                eprintln!("{error}");
                Ok(builtin)
            })
    }

    /// Os nomes na janela em que a pessoa está. Lidos aqui e usados só para acertar a
    /// grafia do que ela disse.
    fn read_labels(&self, config: &Config) -> thread::JoinHandle<Vec<String>> {
        let shared = Arc::clone(&self.app.state::<Engine>().shared);
        // Quem não compartilha o texto da tela não o quer dentro do pedido.
        let allowed = config.privacy.send_ui_tree;
        thread::spawn(move || {
            let Some((platform, front)) = shared.target().filter(|_| allowed) else {
                return Vec::new();
            };
            let nodes = platform.ui_tree(front.id).map(|tree| tree.nodes);
            let names = nodes.unwrap_or_default().into_iter().map(|node| node.name);
            names
                .filter(|name| !name.is_empty() && name.len() <= LONGEST_LABEL)
                .collect()
        })
    }

    /// Atende sem o modelo. `None` quando é melhor ele cuidar disso.
    fn obey(&self, command: Command) -> Option<Shown> {
        let engine = self.app.state::<Engine>();
        let shared = &engine.shared;
        let running = shared.running.load(Ordering::SeqCst);
        let did = |text: &str| Shown::Did { text: text.into() };
        match command {
            Command::Stop => {
                engine.stop();
                // Durante uma tarefa, o próprio fim dela avisa.
                return Some(if running {
                    did("Parando…")
                } else {
                    did("Tudo bem.")
                });
            }
            Command::Hide => {
                if let Some(island) = self.app.get_webview_window("island") {
                    let _ = island.hide();
                }
                shared.give_back();
                return Some(did(""));
            }
            // No meio de uma tarefa, mexer na mesma tela atrapalharia: vira correção.
            _ if running => return None,
            _ => {}
        }
        shared.give_back();
        thread::sleep(SETTLE);
        let (platform, _) = shared.target()?;
        let (action, text) = match command {
            Command::ScrollDown => (scroll(&*platform, NOTCHES)?, "Desci a página."),
            Command::ScrollUp => (scroll(&*platform, -NOTCHES)?, "Subi a página."),
            _ => (close_tab(&*platform)?, "Fechei a aba."),
        };
        match platform.send(&action) {
            Ok(()) => Some(did(text)),
            Err(error) if error.is_before_dispatch() => None,
            // Pode ter acontecido: pedir ao modelo faria duas vezes.
            Err(error) => Some(Shown::Trouble {
                text: format!("Não sei se deu certo: {error}"),
            }),
        }
    }
}

/// Rolar no meio da janela da frente, se nada estiver por cima dela.
fn scroll(platform: &dyn DesktopPlatform, dy: i32) -> Option<InputAction> {
    let front = platform.foreground_window().ok()??;
    let at = front.bounds.center();
    let top = platform.window_at(at).ok()??;
    top.is_same_window(&front.identity)
        .then_some(InputAction::Scroll { at, dx: 0, dy })
}

/// Fechar a aba ativa, só se a frente for um navegador e houver uma única aba ativa nele.
fn close_tab(platform: &dyn DesktopPlatform) -> Option<InputAction> {
    let front = platform.foreground_window().ok()??.identity;
    let tabs = platform.list_tabs().ok()?;
    let active = tabs.iter().filter(|t| t.window == front.id && t.active);
    if active.count() != 1 {
        return None;
    }
    // Ler as abas demora; a frente pode ter mudado nesse meio tempo.
    let now = platform.foreground_window().ok()??.identity;
    if !now.is_same_window(&front) {
        return None;
    }
    let primary = platform.primary_modifier();
    let modifiers = Modifiers {
        ctrl: primary == Modifier::Ctrl,
        meta: primary == Modifier::Meta,
        ..Modifiers::default()
    };
    let keys = Hotkey::new(modifiers, Key::Char('w')).ok()?;
    Some(InputAction::Press(keys))
}

fn open(config: &Config) -> Result<Box<dyn Audio>, VoiceError> {
    // Para ensaios sem microfone: a fala vem de um arquivo.
    if let Some(file) = std::env::var_os("VEREDA_VOICE_FILE") {
        return Ok(Box::new(Recording::new(read_wav(file.as_ref())?)));
    }
    let microphone = Microphone::open(config.speech.microphone.as_deref())?;
    Ok(Box::new(microphone))
}

/// O modelo, carregando-o se for a primeira vez. Duas escutas seguidas esperam pela
/// mesma carga.
fn model(slot: &Slot, store: &ModelStore) -> Result<Arc<Recognizer>, VoiceError> {
    let mut slot = lock(slot);
    let model = match slot.take() {
        Some((model, _)) => model,
        None => Arc::new(Recognizer::load(store)?),
    };
    *slot = Some((Arc::clone(&model), Instant::now()));
    Ok(model)
}

fn forget_later(slot: Slot) {
    thread::spawn(move || {
        thread::sleep(KEEP_MODEL);
        let mut slot = lock(&slot);
        if slot
            .as_ref()
            .is_some_and(|(_, used)| used.elapsed() >= KEEP_MODEL)
        {
            *slot = None;
        }
    });
}

#[cfg(test)]
#[path = "voice_tests.rs"]
mod tests;

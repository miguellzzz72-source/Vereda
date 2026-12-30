//! Versões novas: procura em segundo plano e instala quando a pessoa pede.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use vereda_update::{Update, UpdateError, Updater, installer_suffix};

use crate::engine::{Engine, lock};

const REPOSITORY: &str = "miguellzzz72-source/Vereda";
/// O começo do dia de quem liga o computador não é hora de baixar nada.
const FIRST: Duration = Duration::from_secs(90);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Default, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Status {
    /// Ainda não procurou.
    #[default]
    Unknown,
    Checking,
    Current,
    Downloading {
        version: String,
    },
    Ready {
        version: String,
        notes: String,
    },
    Failed {
        text: String,
    },
    /// Este sistema não tem instalador que o próprio app possa trocar.
    Unsupported,
}

#[derive(Default)]
pub struct Updates {
    status: Mutex<Status>,
    ready: Mutex<Option<Update>>,
    /// Só uma procura por vez.
    busy: AtomicBool,
}

fn updater(app: &AppHandle) -> Option<Updater> {
    let suffix = installer_suffix()?;
    let current = env!("CARGO_PKG_VERSION").parse().ok()?;
    let folder = app.path().app_local_data_dir().ok()?.join("atualizacao");
    Some(Updater::new(REPOSITORY, current, suffix, &folder))
}

fn tell(app: &AppHandle, status: Status) {
    *lock(&app.state::<Updates>().status) = status.clone();
    let _ = app.emit("update", status);
}

pub fn status(app: &AppHandle) -> Status {
    lock(&app.state::<Updates>().status).clone()
}

/// Procura sozinho de tempos em tempos, enquanto a pessoa deixar.
pub fn watch(app: &AppHandle) {
    // Quem está desenvolvendo não quer trocar a versão que acabou de compilar.
    if cfg!(debug_assertions) {
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        if let Some(updater) = updater(&app) {
            updater.clean();
        }
        thread::sleep(FIRST);
        loop {
            let automatic = lock(&app.state::<Engine>().shared.config).updates.automatic;
            if automatic {
                look(&app);
            }
            thread::sleep(EVERY);
        }
    });
}

/// Procura agora, sem prender quem chamou.
pub fn check(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || look(&app));
}

fn look(app: &AppHandle) {
    let Some(updater) = updater(app) else {
        return tell(app, Status::Unsupported);
    };
    let updates = app.state::<Updates>();
    if lock(&updates.ready).is_some() || updates.busy.swap(true, Ordering::SeqCst) {
        // Há uma pronta ou outra procura em andamento.
        return;
    }
    tell(app, Status::Checking);
    let result = search(app, &updater);
    updates.busy.store(false, Ordering::SeqCst);
    tell(
        app,
        result.unwrap_or_else(|error| Status::Failed {
            text: error.to_string(),
        }),
    );
}

fn search(app: &AppHandle, updater: &Updater) -> Result<Status, UpdateError> {
    let Some(update) = updater.check()? else {
        return Ok(Status::Current);
    };
    let version = update.version.to_string();
    tell(
        app,
        Status::Downloading {
            version: version.clone(),
        },
    );
    updater.download(&update, &AtomicBool::new(false), |_| {})?;
    let notes = update.notes.clone();
    *lock(&app.state::<Updates>().ready) = Some(update);
    Ok(Status::Ready { version, notes })
}

/// Fecha o app e troca a versão. Só por um clique da pessoa.
pub fn install(app: &AppHandle) -> Result<(), String> {
    let running = &app.state::<Engine>().shared.running;
    if running.load(Ordering::SeqCst) {
        return Err("Espere a tarefa terminar para atualizar.".into());
    }
    let updates = app.state::<Updates>();
    let update = lock(&updates.ready).clone();
    let update = update.ok_or("Não há versão nova pronta.")?;
    let updater = updater(app).ok_or("Este sistema não se atualiza sozinho.")?;
    if let Err(error) = updater.install(&update) {
        // O arquivo pode ter sido mexido: a próxima procura baixa outro.
        *lock(&updates.ready) = None;
        return Err(error.to_string());
    }
    app.exit(0);
    Ok(())
}

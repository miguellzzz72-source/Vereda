//! O que as janelas podem pedir ao app.

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use vereda_config::Config;
use vereda_domain::ProviderKind;

use crate::engine::{Engine, Entry, lock, provider};
use crate::{keys, own_key, updates, voice, windows};

const MAX_REQUEST: usize = 8_000;

#[tauri::command]
pub fn ask(engine: State<'_, Engine>, text: String) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_REQUEST {
        return Err("escreva um pedido de até 8 mil caracteres".into());
    }
    engine.ask(text.to_owned())
}

#[tauri::command]
pub fn stop(engine: State<'_, Engine>) {
    engine.stop();
}

#[tauri::command]
pub fn give_back(engine: State<'_, Engine>) {
    engine.shared.give_back();
}

/// Só a ilha, onde a pergunta aparece inteira, pode responder.
#[tauri::command]
pub fn answer(window: WebviewWindow, engine: State<'_, Engine>, yes: bool) {
    if window.label() == "island"
        && let Some(question) = lock(&engine.shared.question).take()
    {
        let _ = question.send(yes);
    }
}

/// Só as camadas são recortadas; o caderno é uma janela comum.
#[tauri::command]
pub fn shape(window: WebviewWindow, parts: Vec<[f64; 5]>) -> Result<(), String> {
    if !matches!(window.label(), "island" | "cursor") || parts.len() > 64 {
        return Err("recorte recusado".into());
    }
    windows::shape(&window, &parts).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn call_island(app: AppHandle) {
    windows::call_island(&app);
}

#[tauri::command]
pub fn hide_cursor(app: AppHandle) {
    windows::hide_cursor(&app);
}

#[tauri::command]
pub async fn open_companion(app: AppHandle, view: String) -> Result<(), String> {
    windows::companion(&app, &view).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Overview {
    config: Config,
    config_error: Option<String>,
    shortcut_problem: Option<String>,
    diary: Vec<Entry>,
    running: bool,
}

#[tauri::command]
pub fn overview(engine: State<'_, Engine>) -> Overview {
    let shared = &engine.shared;
    Overview {
        config: lock(&shared.config).clone(),
        config_error: shared.config_error.clone(),
        shortcut_problem: lock(&shared.shortcut_problem).clone(),
        diary: lock(&shared.diary).clone(),
        running: shared.running.load(Ordering::SeqCst),
    }
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    engine: State<'_, Engine>,
    config: Config,
) -> Result<(), String> {
    apply(&app, &engine, config)
}

/// Confere, grava e faz valer uma configuração.
pub fn apply(app: &AppHandle, engine: &Engine, config: Config) -> Result<(), String> {
    let shared = &engine.shared;
    if let Some(error) = &shared.config_error {
        return Err(format!("não vou sobrescrever sua configuração: {error}"));
    }
    config.validate().map_err(|e| e.to_string())?;
    let before = lock(&shared.config).clone();
    keys::change_talk(app, before.hotkeys.talk, config.hotkeys.talk)?;
    if let Err(error) = shared.store.save(&config) {
        // Sem gravar, volta a valer o atalho antigo.
        let _ = keys::change_talk(app, config.hotkeys.talk, before.hotkeys.talk);
        return Err(error.to_string());
    }
    *lock(&shared.config) = config.clone();
    if before.interface.hide_hud != config.interface.hide_hud
        && let Some(island) = app.get_webview_window("island")
    {
        let _ = if config.interface.hide_hud {
            island.hide()
        } else {
            island.show()
        };
    }
    let same_engine = before.provider == config.provider
        && before.privacy == config.privacy
        && before.latency == config.latency
        && before.limits == config.limits;
    if !same_engine {
        engine.reload();
    }
    own_key::forget_unused(&before.provider, &config.provider)
}

#[derive(Serialize)]
pub struct Availability {
    kind: ProviderKind,
    problem: Option<String>,
}

/// Confere as CLIs instaladas e o serviço com chave própria em uso, sem gastar cota do
/// modelo.
#[tauri::command]
pub async fn providers(engine: State<'_, Engine>) -> Result<Vec<Availability>, String> {
    let config = lock(&engine.shared.config).clone();
    let mut found = Vec::new();
    let own_key = config.provider.kind.filter(|kind| kind.uses_api_key());
    let installed = [
        ProviderKind::ClaudeCode,
        ProviderKind::Codex,
        ProviderKind::OpenCode,
        ProviderKind::Kiro,
    ];
    for kind in installed.into_iter().chain(own_key) {
        let mut config = config.clone();
        if config.provider.kind != Some(kind) {
            config.provider = vereda_config::ProviderSettings {
                kind: Some(kind),
                ..Default::default()
            };
        }
        let problem = match provider(&config) {
            Ok(adapter) => {
                let ready = adapter.readiness().await;
                adapter.shutdown().await;
                ready.err().map(|e| e.to_string())
            }
            Err(error) => Some(error),
        };
        found.push(Availability { kind, problem });
    }
    Ok(found)
}

/// Abre o microfone. Só a ilha, que mostra que está ouvindo, pode pedir.
#[tauri::command]
pub fn listen(app: AppHandle, window: WebviewWindow) {
    if window.label() == "island" {
        voice::start(&app);
    }
}

#[tauri::command]
pub fn stop_listening(app: AppHandle) {
    voice::stop(&app);
}

#[tauri::command]
pub async fn voice_state(app: AppHandle) -> Result<voice::VoiceState, String> {
    voice::state(&app)
}

#[tauri::command]
pub fn install_voice(app: AppHandle) -> Result<(), String> {
    voice::install(&app)
}

#[tauri::command]
pub fn cancel_voice_install(app: AppHandle) {
    voice::cancel_install(&app);
}

#[derive(Serialize)]
pub struct UpdateState {
    /// A versão que está rodando.
    current: &'static str,
    status: updates::Status,
}

#[tauri::command]
pub fn update_state(app: AppHandle) -> UpdateState {
    UpdateState {
        current: env!("CARGO_PKG_VERSION"),
        status: updates::status(&app),
    }
}

#[tauri::command]
pub fn check_update(app: AppHandle) {
    updates::check(&app);
}

#[tauri::command]
pub fn install_update(app: AppHandle) -> Result<(), String> {
    updates::install(&app)
}

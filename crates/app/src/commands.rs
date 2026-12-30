//! O que as janelas podem pedir ao app.

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use vereda_config::{Config, Mode};
use vereda_providers::{Account, ProviderRegistry, ProviderSpec, SUBSCRIPTIONS, survey};

use crate::engine::{Engine, Entry, lock, secrets};
use crate::{keys, own_key, updates, voice, windows};

const MAX_REQUEST: usize = 8_000;
/// O contorno de um mascote em cima da ilha dá perto de cem retângulos.
const MAX_PARTS: usize = 256;

#[tauri::command]
pub fn ask(engine: State<'_, Engine>, text: String, look: Option<bool>) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_REQUEST {
        return Err("escreva um pedido de até 8 mil caracteres".into());
    }
    engine.ask(text.to_owned(), look.unwrap_or(false))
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
    if !matches!(window.label(), "island" | "cursor") || parts.len() > MAX_PARTS {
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

/// Troca só o modo, para a ilha não precisar conhecer o resto da configuração.
#[tauri::command]
pub fn set_mode(app: AppHandle, engine: State<'_, Engine>, mode: Mode) -> Result<(), String> {
    let mut config = lock(&engine.shared.config).clone();
    config.modes.current = mode;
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
    if before.interface != config.interface {
        let _ = app.emit("look", &config.interface);
    }
    if before.modes.current != config.modes.current {
        let _ = app.emit("mode", config.modes.current);
    }
    let same_engine = before.provider == config.provider
        && before.privacy == config.privacy
        && before.latency == config.latency
        && before.limits == config.limits
        && before.guests == config.guests
        && before.modes == config.modes;
    if !same_engine {
        engine.reload();
    }
    own_key::forget_unused(&before.provider, &config.provider)
}

/// Confere as assinaturas instaladas e o serviço com chave própria em uso, sem gastar cota
/// do modelo.
#[tauri::command]
pub async fn providers(engine: State<'_, Engine>) -> Result<Vec<Account>, String> {
    let current = ProviderSpec::from_settings(&lock(&engine.shared.config).provider);
    let own_key = current.filter(|spec| spec.kind.uses_api_key());
    // As assinaturas são conferidas sem o modelo escolhido: um que saiu do ar não pode
    // esconder os outros.
    let all = SUBSCRIPTIONS.map(ProviderSpec::new);
    let specs: Vec<ProviderSpec> = all.into_iter().chain(own_key).collect();
    Ok(survey(&ProviderRegistry::standard(secrets()), &specs).await)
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

//! O que as janelas podem pedir ao app.

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use vereda_config::Config;
use vereda_domain::ProviderKind;

use crate::engine::{Engine, Entry, lock, provider};
use crate::windows::{self, IslandArea};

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

#[tauri::command]
pub fn island_area(area: State<'_, IslandArea>, x: f64, y: f64, w: f64, h: f64) {
    *lock(&area.0) = Some([x, y, w, h]);
}

#[tauri::command]
pub fn call_island(app: AppHandle) {
    windows::call_island(&app);
}

#[tauri::command]
pub fn hide_cursor(app: AppHandle) {
    if let Some(layer) = app.get_webview_window("cursor") {
        let _ = layer.hide();
    }
}

#[tauri::command]
pub async fn open_companion(app: AppHandle, view: String) -> Result<(), String> {
    windows::companion(&app, &view).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Overview {
    config: Config,
    config_error: Option<String>,
    diary: Vec<Entry>,
    running: bool,
}

#[tauri::command]
pub fn overview(engine: State<'_, Engine>) -> Overview {
    let shared = &engine.shared;
    Overview {
        config: lock(&shared.config).clone(),
        config_error: shared.config_error.clone(),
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
    let shared = &engine.shared;
    if let Some(error) = &shared.config_error {
        return Err(format!("não vou sobrescrever sua configuração: {error}"));
    }
    shared.store.save(&config).map_err(|e| e.to_string())?;
    let before = std::mem::replace(&mut *lock(&shared.config), config.clone());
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
    Ok(())
}

#[derive(Serialize)]
pub struct Availability {
    kind: ProviderKind,
    problem: Option<String>,
}

/// Confere as CLIs instaladas, sem gastar cota do modelo.
#[tauri::command]
pub async fn providers(engine: State<'_, Engine>) -> Result<Vec<Availability>, String> {
    let config = lock(&engine.shared.config).clone();
    let mut found = Vec::new();
    for kind in [
        ProviderKind::ClaudeCode,
        ProviderKind::Codex,
        ProviderKind::OpenCode,
    ] {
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

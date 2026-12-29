//! Atalhos globais: chamar a ilha e parar tudo.

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use vereda_domain::Hotkey;

use crate::engine::{Engine, lock};

fn name(hotkey: Hotkey) -> String {
    hotkey.to_string().replace("meta", "super")
}

/// Escuta o atalho de parar só durante uma execução: fora dela, a tecla é dos
/// outros programas.
pub fn arm_stop(app: &AppHandle, on: bool) {
    let engine = app.state::<Engine>();
    let key = name(lock(&engine.shared.config).hotkeys.stop);
    let shortcuts = app.global_shortcut();
    if on {
        let listening = shortcuts.on_shortcut(key.as_str(), |app, _, event| {
            if event.state == ShortcutState::Pressed {
                app.state::<Engine>().stop();
            }
        });
        if let Err(error) = listening {
            eprintln!("atalho de parar indisponível: {error}");
        }
    } else {
        let _ = shortcuts.unregister(key.as_str());
    }
}

/// Registra o atalho que abre a ilha para digitar.
pub fn listen(app: &AppHandle) {
    let engine = app.state::<Engine>();
    let key = name(lock(&engine.shared.config).hotkeys.talk);
    let listening = app
        .global_shortcut()
        .on_shortcut(key.as_str(), |app, _, event| {
            if event.state == ShortcutState::Pressed {
                crate::windows::call_island(app);
            }
        });
    if let Err(error) = listening {
        eprintln!("atalho {key} indisponível: {error}");
    }
}

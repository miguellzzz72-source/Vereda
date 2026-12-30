//! Atalhos globais: chamar a ilha e parar tudo.

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use vereda_domain::Hotkey;

use crate::engine::{Engine, lock};

/// O nome que o sistema de atalhos entende.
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
        // O botão de parar da ilha continua valendo.
        if let Err(error) = listening {
            engine
                .shared
                .degraded("atalho de parar", &error.to_string());
        }
    } else {
        // Desarmar o que não estava armado não é um problema.
        let _ = shortcuts.unregister(key.as_str());
    }
}

fn register_talk(app: &AppHandle, hotkey: Hotkey) -> Result<(), String> {
    let calling = app
        .global_shortcut()
        .on_shortcut(name(hotkey).as_str(), |app, _, event| {
            if event.state == ShortcutState::Pressed {
                crate::windows::call_island(app);
            }
        });
    calling.map_err(|_| "Outro programa já usa esse atalho. Escolha outro.".to_owned())
}

/// Registra o atalho que abre a ilha para digitar.
pub fn listen(app: &AppHandle) {
    let shared = &app.state::<Engine>().shared;
    let talk = lock(&shared.config).hotkeys.talk;
    *lock(&shared.shortcut_problem) = register_talk(app, talk).err();
}

/// Troca o atalho de chamar. O antigo só sai se o novo entrar.
pub fn change_talk(app: &AppHandle, old: Hotkey, new: Hotkey) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    register_talk(app, new)?;
    // Se o antigo nem chegou a ser registrado, não há o que soltar.
    let _ = app.global_shortcut().unregister(name(old).as_str());
    *lock(&app.state::<Engine>().shared.shortcut_problem) = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_global_shortcut::Shortcut;

    #[test]
    fn todo_atalho_aceito_na_configuracao_e_entendido_pelo_sistema() {
        for text in [
            "alt+q",
            "escape",
            "ctrl+alt+space",
            "ctrl+shift+f12",
            "meta+7",
            "alt+pagedown",
            "ctrl+up",
            "ctrl+enter",
            "shift+delete",
        ] {
            let hotkey: Hotkey = text.parse().unwrap();
            assert!(name(hotkey).parse::<Shortcut>().is_ok(), "{text}");
        }
    }
}

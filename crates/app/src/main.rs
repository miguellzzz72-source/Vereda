//! O app de desktop: monta o motor, as janelas, a bandeja e os atalhos.
#![windows_subsystem = "windows"]

mod commands;
mod engine;
mod guests;
mod jobs;
mod keys;
mod links;
mod own_key;
mod shown;
mod stage;
mod updates;
mod voice;
mod windows;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, WindowEvent};

use engine::{Engine, lock};

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("call", "Pedir alguma coisa")?,
            &item("diary", "Abrir o caderno")?,
            &item("settings", "Ajustes")?,
            &item("quit", "Sair")?,
        ],
    )?;
    let mut tray = TrayIconBuilder::new()
        .tooltip("Vereda")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "call" => windows::call_island(app),
            "quit" => {
                app.state::<Engine>().stop();
                guests::close();
                app.exit(0);
            }
            view => {
                if let Err(error) = windows::companion(app, view) {
                    eprintln!("não abri o caderno: {error}");
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|first| first == "mcp")
    {
        if let Err(error) = guests::carry() {
            eprintln!("erro: {error}");
            std::process::exit(1);
        }
        return;
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            windows::call_island(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::ask,
            commands::stop,
            commands::answer,
            commands::give_back,
            commands::shape,
            commands::call_island,
            commands::hide_cursor,
            commands::open_companion,
            commands::overview,
            commands::save_config,
            commands::set_mode,
            commands::providers,
            own_key::use_own_key,
            jobs::jobs,
            jobs::pick_folder,
            jobs::job_new,
            jobs::job_from_mode,
            jobs::job_go,
            jobs::job_wish,
            jobs::job_pause,
            jobs::job_stop,
            jobs::job_diff,
            jobs::job_bring,
            jobs::job_discard,
            links::links,
            links::link,
            commands::listen,
            commands::stop_listening,
            commands::voice_state,
            commands::install_voice,
            commands::cancel_voice_install,
            commands::update_state,
            commands::check_update,
            commands::install_update,
        ])
        .setup(|app| {
            let app = app.handle();
            app.manage(voice::Voice::default());
            app.manage(updates::Updates::default());
            app.manage(jobs::Jobs::default());
            app.manage(Engine::start(app.clone())?);
            windows::open(app)?;
            tray(app)?;
            keys::listen(app);
            updates::watch(app);
            // Sem provedor escolhido, é a primeira vez.
            let first = lock(&app.state::<Engine>().shared.config)
                .provider
                .kind
                .is_none();
            if first {
                windows::companion(app, "welcome")?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // O app mora na ilha e na bandeja; fechar o caderno não o encerra, a
            // menos que a ilha esteja escondida e a pessoa não queira a bandeja.
            if let WindowEvent::Destroyed = event
                && window.label() == "companion"
            {
                let app = window.app_handle();
                let interface = lock(&app.state::<Engine>().shared.config).interface.clone();
                if interface.hide_hud && !interface.close_to_tray {
                    app.exit(0);
                }
            }
        })
        .run(tauri::generate_context!());
    if let Err(error) = app {
        eprintln!("o app não abriu: {error}");
        std::process::exit(1);
    }
}

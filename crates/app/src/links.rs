//! Quem mais pode usar o computador através do Vereda: ligar e desligar cada programa.

use serde::Serialize;
use tauri::{AppHandle, State};
use vereda_connect::{Connector, Program, State as Link};

use crate::commands;
use crate::engine::{Engine, lock};

#[derive(Serialize)]
pub struct Linked {
    program: Program,
    name: &'static str,
    state: Option<Link>,
    problem: Option<String>,
}

#[derive(Serialize)]
pub struct Links {
    programs: Vec<Linked>,
    /// Para colar num programa que o Vereda não sabe ligar sozinho.
    recipe: String,
    /// Por que nenhum deles conseguiria chegar aqui, se for o caso.
    problem: Option<String>,
}

fn connector() -> Result<Connector, String> {
    let app = std::env::current_exe().map_err(|e| e.to_string())?;
    Connector::new(app).ok_or_else(|| "não achei a sua pasta de usuário".to_owned())
}

/// Só lê arquivos de ajustes; não abre programa nenhum.
#[tauri::command]
pub async fn links(engine: State<'_, Engine>) -> Result<Links, String> {
    let connector = connector()?;
    let look = |program: Program| {
        let (state, problem) = match connector.state(program) {
            Ok(state) => (Some(state), None),
            Err(error) => (None, Some(error.to_string())),
        };
        Linked {
            program,
            name: program.name(),
            state,
            problem,
        }
    };
    Ok(Links {
        programs: Program::ALL.map(look).into(),
        recipe: connector.recipe(),
        problem: lock(&engine.shared.guest_problem).clone(),
    })
}

/// Liga ou desliga um programa. Ligar o primeiro também faz o Vereda atender.
#[tauri::command]
pub async fn link(
    app: AppHandle,
    engine: State<'_, Engine>,
    program: Program,
    on: bool,
) -> Result<(), String> {
    let connector = connector()?;
    if !on {
        let done = connector.disconnect(program).await;
        return done.map_err(|e| e.to_string());
    }
    connector
        .connect(program)
        .await
        .map_err(|e| e.to_string())?;
    let mut config = lock(&engine.shared.config).clone();
    if config.guests.attend {
        return Ok(());
    }
    config.guests.attend = true;
    commands::apply(&app, &engine, config)
}

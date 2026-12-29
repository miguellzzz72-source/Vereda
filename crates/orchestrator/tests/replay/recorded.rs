//! Gravações em arquivo: o roteiro do modelo e tudo o que deve acontecer.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use vereda_domain::{RunEvent, TraceRecord};
use vereda_orchestrator::Outcome;
use vereda_providers::ScriptedTurn;

use crate::support::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recording {
    request: String,
    /// Uma resposta por turno, em pedaços.
    turns: Vec<Vec<String>>,
    #[serde(default)]
    approvals: Vec<bool>,
    /// Elementos acionados, em ordem.
    pressed: Vec<u32>,
    events: Vec<Value>,
}

fn load(name: &str) -> Recording {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/replay/recordings");
    let text = std::fs::read_to_string(folder.join(name)).unwrap();
    serde_json::from_str(&text).unwrap()
}

async fn replay(recording: &Recording) -> (Outcome, Vec<TraceRecord>, usize) {
    let answers = recording.approvals.iter();
    let answers = answers.map(|yes| if *yes { Answer::Yes } else { Answer::No });
    let turns = recording.turns.iter().cloned().map(ScriptedTurn::text);
    let mut world = Setup::answering(answers).play(turns);
    let report = world.session.run(&recording.request).await;
    let pressed = recording.pressed.iter().map(|e| world.presses(*e)).sum();
    (report.outcome, world.recorder.records(), pressed)
}

/// Tira o ID da execução, que é sorteado.
fn without_run(event: &RunEvent) -> Value {
    let mut value = serde_json::to_value(event).unwrap();
    if let Some(key) = value.get_mut("key").and_then(Value::as_object_mut) {
        key.remove("run");
    }
    value
}

async fn check(name: &str) {
    let recording = load(name);
    let (outcome, trace, pressed) = replay(&recording).await;
    let seen: Vec<Value> = trace.iter().map(|r| without_run(&r.event)).collect();
    let lines = |events: &[Value]| -> Vec<String> { events.iter().map(Value::to_string).collect() };
    assert_eq!(
        lines(&seen),
        lines(&recording.events),
        "{}",
        lines(&seen).join(",\n")
    );
    assert_eq!(pressed, recording.pressed.len());

    // De novo: mesmo desfecho, na mesma ordem e nos mesmos instantes.
    let (again, second, _) = replay(&recording).await;
    assert_eq!(outcome, again);
    let timed = |trace: &[TraceRecord]| -> Vec<(u64, u64, Value)> {
        let row = |r: &TraceRecord| (r.sequence, r.at_ms, without_run(&r.event));
        trace.iter().map(row).collect()
    };
    assert_eq!(timed(&trace), timed(&second));
}

#[tokio::test(start_paused = true)]
async fn gravacao_do_caminho_feliz() {
    check("negrito.json").await;
}

#[tokio::test(start_paused = true)]
async fn gravacao_de_um_envio_negado() {
    check("envio_negado.json").await;
}

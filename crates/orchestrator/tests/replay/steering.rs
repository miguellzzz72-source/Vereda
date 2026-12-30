//! Cancelar, corrigir, interromper e trocar a tarefa no meio da execução.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use vereda_domain::{RunEvent, RunOutcome};
use vereda_orchestrator::{Failure, Outcome, SteerError};
use vereda_platform::InputAction;
use vereda_platform::fake::FakeCall;
use vereda_providers::ScriptedTurn;

use crate::support::*;

const SOON: Duration = Duration::from_secs(5);

/// Um clique já pedido, uma pausa e outro clique que não pode acontecer.
fn cut_short() -> ScriptedTurn {
    let first = format!(r#"{{"steps":[{},"#, click(BOLD));
    paused(&first, &format!("{}]}}", click(MUTE)))
}

fn is_completed(outcome: &Outcome) -> bool {
    matches!(outcome, Outcome::Completed { .. })
}

#[tokio::test(start_paused = true)]
async fn cancelar_no_meio_da_resposta_para_na_hora_e_solta_tudo() {
    let mut world = play([cut_short()]);
    let started = tokio::time::Instant::now();
    let report = world
        .run_while("teste", SOON, |handle| handle.cancel().unwrap())
        .await;
    assert_eq!(report.outcome, Outcome::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(6));
    assert_eq!((world.presses(BOLD), world.presses(MUTE)), (1, 0));
    assert!(world.released());
    let outcome = RunOutcome::Cancelled;
    let finished = RunEvent::RunFinished { outcome };
    assert_eq!(world.events().last(), Some(&finished));
}

#[tokio::test(start_paused = true)]
async fn cancelar_com_o_pedido_de_autorizacao_aberto_o_nega() {
    let script = [reply(steps(&[click(SEND)]))];
    let mut world = Setup::answering([Answer::Silence]).play(script);
    let report = world
        .run_while("envie", SOON, |handle| handle.cancel().unwrap())
        .await;
    assert_eq!(report.outcome, Outcome::Cancelled);
    assert_eq!(world.presses(SEND), 0);
}

#[tokio::test(start_paused = true)]
async fn descartar_a_execucao_no_meio_tambem_limpa_tudo() {
    let mut world = play([cut_short(), done("de novo")]);
    {
        let run = world.session.run("teste");
        assert!(tokio::time::timeout(SOON, run).await.is_err());
    }
    assert!(world.released());
    let outcome = RunOutcome::Cancelled;
    let finished = RunEvent::RunFinished { outcome };
    assert_eq!(world.events().last(), Some(&finished));
    assert_eq!(world.handle.cancel(), Err(SteerError::NotRunning));
    let report = world.session.run("outra").await;
    assert!(is_completed(&report.outcome));
}

#[tokio::test(start_paused = true)]
async fn corrigir_no_meio_redireciona_sem_reiniciar() {
    let mut world = play([cut_short(), reply(steps(&[click(MUTE)])), done("ok")]);
    let report = world
        .run_while("ligue o negrito", SOON, |handle| {
            handle.correct("não, silencie a conversa").unwrap();
        })
        .await;
    assert!(is_completed(&report.outcome));
    // O segundo clique da primeira resposta não rodou; o da nova, sim.
    assert_eq!((world.presses(BOLD), world.presses(MUTE)), (1, 1));
    let told = world.heard(1);
    assert!(told.contains("não, silencie a conversa"), "{told}");
    assert!(told.contains("interrompida"), "{told}");
    // Tudo na mesma conversa: o pedido original continua lá.
    let turns = world.turns();
    assert!(turns[1].messages[0].text.contains("ligue o negrito"));
}

#[tokio::test(start_paused = true)]
async fn enquanto_a_pessoa_fala_nada_acontece_e_a_correcao_vale() {
    let mut world = play([cut_short(), reply(steps(&[click(MUTE)])), done("ok")]);
    let handle = world.handle.clone();
    let provider = Arc::clone(&world.provider);
    let report = world
        .run_while("ligue o negrito", SOON, move |_| {
            let held = handle.hold().unwrap();
            tokio::spawn(async move {
                let before = provider.turns().len();
                tokio::time::sleep(Duration::from_secs(20)).await;
                assert_eq!(
                    provider.turns().len(),
                    before,
                    "falou com o modelo no meio da fala"
                );
                handle.correct("não, silencie a conversa").unwrap();
                drop(held);
            });
        })
        .await;
    assert!(is_completed(&report.outcome));
    assert_eq!((world.presses(BOLD), world.presses(MUTE)), (1, 1));
    assert!(world.heard(1).contains("não, silencie a conversa"));
    // Soltar depois da correção não interrompe o turno que ela começou.
    assert_eq!(world.turns().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn se_nada_foi_dito_a_execucao_continua_sozinha() {
    let mut world = play([cut_short(), reply(steps(&[click(MUTE)])), done("ok")]);
    let report = world
        .run_while("silencie", SOON, |handle| drop(handle.hold().unwrap()))
        .await;
    assert!(is_completed(&report.outcome));
    assert_eq!(world.presses(MUTE), 1);
    assert!(world.handle.hold().is_err(), "não há execução para segurar");
}

#[tokio::test(start_paused = true)]
async fn uma_fala_esquecida_nao_prende_a_execucao_para_sempre() {
    let mut world = play([cut_short(), done("ok")]);
    let mut kept = None;
    let report = world
        .run_while("teste", SOON, |handle| kept = handle.hold().ok())
        .await;
    assert!(is_completed(&report.outcome));
    drop(kept);
}

#[tokio::test(start_paused = true)]
async fn corrigir_derruba_a_aprovacao_pendente() {
    let script = [reply(steps(&[click(SEND)])), done("Não enviei")];
    let mut world = Setup::answering([Answer::Silence]).play(script);
    let report = world
        .run_while("envie", SOON, |handle| {
            handle.correct("não envie").unwrap();
        })
        .await;
    assert!(is_completed(&report.outcome));
    assert_eq!(world.presses(SEND), 0);
}

#[tokio::test(start_paused = true)]
async fn interromper_faz_o_pedido_novo_e_retoma_o_anterior() {
    let mut world = play([
        cut_short(),
        reply(steps(&[click(MUTE)])),
        done("Silenciada"),
        done("Negrito pronto"),
    ]);
    let report = world
        .run_while("ligue o negrito", SOON, |handle| {
            handle.interrupt("antes, silencie a conversa").unwrap();
        })
        .await;
    let summary = "Negrito pronto".into();
    assert_eq!(report.outcome, Outcome::Completed { summary });
    assert_eq!(report.tasks.len(), 2);
    let back = world.heard(3);
    assert!(back.contains("Retom"), "{back}");
    assert!(back.contains("ligue o negrito"), "{back}");
    let events = world.events().into_iter();
    let marks = events.filter(|event| {
        matches!(
            event,
            RunEvent::TaskStarted { .. }
                | RunEvent::TaskPaused { .. }
                | RunEvent::TaskResumed { .. }
        )
    });
    assert_eq!(
        marks.collect::<Vec<_>>(),
        [
            RunEvent::TaskStarted { task: 1 },
            RunEvent::TaskPaused { task: 1 },
            RunEvent::TaskStarted { task: 2 },
            RunEvent::TaskResumed { task: 1 },
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn ao_retomar_a_janela_da_tarefa_e_conferida() {
    let focus = step("control_window", r#"{"action":"focus","window":2}"#);
    let mut world = play([
        cut_short(),
        reply(steps(&[focus])),
        done("Notas abertas"),
        done("ok"),
    ]);
    world
        .run_while("ligue o negrito", SOON, |handle| {
            handle.interrupt("abra as notas").unwrap();
        })
        .await;
    let back = world.heard(3);
    assert!(back.contains("não está na frente"), "{back}");
}

#[tokio::test(start_paused = true)]
async fn substituir_abandona_a_tarefa_e_descartar_volta_a_anterior() {
    let mut world = play([cut_short(), done("Outra pronta")]);
    let report = world
        .run_while("ligue o negrito", SOON, |handle| {
            handle.replace("faça outra coisa").unwrap();
        })
        .await;
    assert!(is_completed(&report.outcome));
    assert_eq!(report.tasks.len(), 2);
    assert_eq!(report.tasks[0].outcome, Outcome::Cancelled);

    let mut world = play([cut_short()]);
    let report = world
        .run_while("ligue o negrito", SOON, |handle| handle.discard().unwrap())
        .await;
    assert_eq!(report.outcome, Outcome::Cancelled);
}

#[tokio::test(start_paused = true)]
async fn a_parada_de_emergencia_trava_ate_ser_liberada() {
    let mut world = play([cut_short(), done("ok")]);
    let report = world
        .run_while("teste", SOON, |handle| handle.emergency_stop())
        .await;
    assert_eq!(report.outcome, Outcome::Cancelled);
    let report = world.session.run("de novo").await;
    assert_eq!(report.outcome, Outcome::Failed(Failure::Halted));
    world.handle.rearm();
    let report = world.session.run("de novo").await;
    assert!(is_completed(&report.outcome));
}

#[tokio::test(start_paused = true)]
async fn sem_execucao_nao_ha_o_que_corrigir() {
    let world = play([]);
    assert_eq!(world.handle.correct("x"), Err(SteerError::NotRunning));
    assert_eq!(world.handle.cancel(), Err(SteerError::NotRunning));
}

#[tokio::test(start_paused = true)]
async fn cancelar_com_uma_tecla_presa_a_solta_sem_esperar_o_tempo_dela() {
    let hold = step("hold_key", r#"{"key":"right","ms":5000}"#);
    let mut world = play([reply(steps(&[hold]))]);
    let handle = world.handle.clone();
    // Como o atalho de emergência, de outra thread e no meio da ação.
    world.desktop.after_each(move |_, call| {
        if matches!(call, FakeCall::Input(InputAction::KeyDown(_))) {
            handle.cancel().unwrap();
        }
        Ok(())
    });
    let started = std::time::Instant::now();
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, Outcome::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(world.desktop.held_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn corrigir_durante_uma_acao_a_interrompe() {
    let hold = step("hold_key", r#"{"key":"right","ms":5000}"#);
    let mut world = play([reply(steps(&[hold])), done("ok")]);
    let handle = world.handle.clone();
    world.desktop.after_each(move |_, call| {
        if matches!(call, FakeCall::Input(InputAction::KeyDown(_))) {
            handle.correct("pare de andar").unwrap();
        }
        Ok(())
    });
    let started = std::time::Instant::now();
    let report = world.session.run("teste").await;
    assert!(is_completed(&report.outcome));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(world.heard(1).contains("pare de andar"));
}

#[tokio::test(start_paused = true)]
async fn com_o_sistema_travado_o_cancelamento_solta_as_teclas_na_hora() {
    let hold = step("hold_key", r#"{"key":"right","ms":50}"#);
    let mut world = play([reply(steps(&[hold]))]);
    let handle = world.handle.clone();
    let released = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&released);
    // O pedido ao sistema não volta enquanto ninguém soltar as teclas.
    world.desktop.after_each(move |desktop, call| {
        if matches!(call, FakeCall::Input(InputAction::KeyDown(_))) {
            handle.cancel().unwrap();
            for _ in 0..150 {
                if desktop.calls().contains(&FakeCall::ReleaseAll) {
                    seen.store(true, Ordering::SeqCst);
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(())
    });
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, Outcome::Cancelled);
    assert!(released.load(Ordering::SeqCst));
}

/// A raiz de composição pode rodar a sessão em outra tarefa e dirigi-la de fora.
#[test]
fn a_execucao_pode_mudar_de_thread() {
    fn needs_send<T: Send>(_: T) {}
    let mut world = play([]);
    needs_send(world.handle.clone());
    needs_send(world.session.run("teste"));
}

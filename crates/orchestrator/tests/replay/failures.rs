//! O que acontece quando o modelo, o provedor ou a tela falham.

use std::time::Duration;

use vereda_domain::{ProviderErrorKind, RunEvent};
use vereda_orchestrator::{Failure, Outcome};
use vereda_platform::fake::FakeCall;
use vereda_platform::{InputAction, PlatformError};
use vereda_providers::{ProviderError, ScriptStep, ScriptedTurn, StopReason, TimeoutPhase};

use crate::support::*;

fn is_completed(outcome: &Outcome) -> bool {
    matches!(outcome, Outcome::Completed { .. })
}

fn provider_failure(error: ProviderError) -> Outcome {
    Outcome::Failed(Failure::Provider(error))
}

#[tokio::test(start_paused = true)]
async fn resposta_malformada_volta_ao_modelo_com_o_erro() {
    let text = format!("```json\n{}\n```", steps(&[click(BOLD)]));
    let mut world = play([reply(text), done("ok")]);
    let report = world.session.run("teste").await;
    assert!(is_completed(&report.outcome));
    assert_eq!(world.presses(BOLD), 0);
    let told = world.heard(1);
    assert!(told.contains("cerca de código Markdown"), "{told}");
}

#[tokio::test(start_paused = true)]
async fn modelo_que_nunca_segue_o_formato_falha_com_o_motivo_certo() {
    let mut world = play((0..5).map(|_| reply("Claro! Vou fazer isso.")));
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, Outcome::Failed(Failure::UnusableReplies));
    assert_eq!(world.turns().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn resposta_cortada_nao_executa_o_que_ficou_esperando() {
    // Cortada, mas declarada completa: só o parser percebe.
    let cut = format!(r#"{{"steps":[{},{},"#, click(BOLD), click(SEND));
    let mut world = play([reply(cut), done("ok")]);
    let report = world.session.run("teste").await;
    assert!(is_completed(&report.outcome));
    assert_eq!((world.presses(BOLD), world.presses(SEND)), (1, 0));
    assert!(world.heard(1).contains("cortada"));

    // Texto inteiro, mas o provedor diz que cortou.
    let whole = reply(steps(&[click(SEND)])).ending(Ok(StopReason::Truncated));
    let mut world = play([whole, done("ok")]);
    world.session.run("teste").await;
    assert_eq!(world.presses(SEND), 0);
}

#[tokio::test(start_paused = true)]
async fn argumento_invalido_e_explicado_e_o_resto_nao_roda() {
    let wrong = step("click", r#"{"elemento":"e2"}"#);
    let mut world = play([reply(steps(&[wrong, click(BOLD)])), done("ok")]);
    world.session.run("teste").await;
    assert_eq!(world.presses(BOLD), 0);
    assert!(world.heard(1).contains("campo desconhecido"));
}

#[tokio::test(start_paused = true)]
async fn falhas_do_provedor_chegam_distintas() {
    for (error, kind) in [
        (ProviderError::Auth, ProviderErrorKind::Auth),
        (ProviderError::Quota, ProviderErrorKind::Quota),
    ] {
        let failure = ScriptedTurn::failure(error.clone());
        let mut world = play([failure, done("não chega aqui")]);
        let report = world.session.run("teste").await;
        assert_eq!(report.outcome, provider_failure(error));
        assert_eq!(world.turns().len(), 1);
        let failed =
            |e: &RunEvent| matches!(e, RunEvent::ProviderFailed { error, .. } if *error == kind);
        assert!(world.events().iter().any(failed));
        assert!(world.released());
    }
}

#[tokio::test(start_paused = true)]
async fn provedor_que_nao_esta_pronto_nem_recebe_o_pedido() {
    let mut world = play([done("não chega aqui")]);
    world.provider.set_readiness(Some(ProviderError::Auth));
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, provider_failure(ProviderError::Auth));
    assert!(world.turns().is_empty());
}

#[tokio::test(start_paused = true)]
async fn queda_no_meio_repete_a_chamada_sem_repetir_a_acao() {
    let first = format!(r#"{{"steps":[{},"#, click(BOLD));
    let dropped = reply(first).ending(Err(ProviderError::Disconnected));
    let inspect = step("inspect", "{}");
    let again = reply(steps(&[click(BOLD), inspect]));
    let mut world = play([dropped, again, done("ok")]);
    let report = world.session.run("teste").await;
    assert!(is_completed(&report.outcome), "{report:?}");
    assert_eq!(world.presses(BOLD), 1);
    let turns = world.turns();
    assert_eq!(turns[0].messages, turns[1].messages);
}

#[tokio::test(start_paused = true)]
async fn repetida_a_chamada_uma_resposta_diferente_nao_roda_por_cima() {
    let first = format!(r#"{{"steps":[{},"#, click(BOLD));
    let dropped = reply(first).ending(Err(ProviderError::Disconnected));
    let other = reply(steps(&[click(MUTE)]));
    let mut world = play([dropped, other, done("ok")]);
    let report = world.session.run("teste").await;
    assert!(is_completed(&report.outcome), "{report:?}");
    assert_eq!((world.presses(BOLD), world.presses(MUTE)), (1, 0));
    assert_eq!(world.turns().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn quedas_seguidas_param_com_erro_de_conexao() {
    let failure = || ScriptedTurn::failure(ProviderError::Disconnected);
    let mut world = play([failure(), failure()]);
    let report = world.session.run("teste").await;
    let expected = provider_failure(ProviderError::Disconnected);
    assert_eq!(report.outcome, expected);
    assert_eq!(world.turns().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn modelo_lento_avisa_e_modelo_mudo_estoura_o_tempo() {
    let mut world = play([paused("", r#"{"steps":[],"done":"ok"}"#)]);
    let report = world.session.run("teste").await;
    assert!(is_completed(&report.outcome));
    let slow = |e: &&RunEvent| matches!(e, RunEvent::ModelSlow { .. });
    assert_eq!(world.events().iter().filter(slow).count(), 1);

    let mute = || ScriptedTurn {
        steps: vec![ScriptStep::Wait(Duration::from_secs(600))],
        outcome: Ok(StopReason::Complete),
    };
    let mut world = play([mute(), mute()]);
    let report = world.session.run("teste").await;
    let expected = provider_failure(ProviderError::Timeout(TimeoutPhase::Stall));
    assert_eq!(report.outcome, expected);
}

#[tokio::test(start_paused = true)]
async fn sem_progresso_a_execucao_para() {
    let inspect = || reply(steps(&[step("inspect", "{}")]));
    let mut world = play((0..20).map(|_| inspect()));
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, Outcome::Stalled);
    // O primeiro trouxe informação nova; os três seguintes, não.
    assert_eq!(world.turns().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn o_limite_de_passos_e_respeitado() {
    let mut setup = Setup::default();
    setup.config.limits.max_steps = Some(2);
    let inspect = step("inspect", "{}");
    let plan = steps(&[click(BOLD), inspect, click(MUTE)]);
    let mut world = setup.play([reply(plan)]);
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, Outcome::StepLimit);
    assert_eq!((world.presses(BOLD), world.presses(MUTE)), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn falha_no_meio_da_acao_solta_teclas_e_nao_repete() {
    let setup = Setup::default();
    setup.desktop.after_each(|_, call| match call {
        FakeCall::Input(InputAction::KeyDown(_)) => {
            Err(PlatformError::Backend("falha simulada".into()))
        }
        _ => Ok(()),
    });
    let hold = step("hold_key", r#"{"key":"right","ms":50}"#);
    let mut world = setup.play([reply(steps(&[hold, click(BOLD)])), done("ok")]);
    world.session.run("teste").await;
    assert!(world.released());
    assert_eq!(world.desktop.held_count(), 0);
    assert_eq!(world.presses(BOLD), 0);
    let told = world.heard(1);
    assert!(told.contains("pode ou não ter"), "{told}");
}

#[tokio::test(start_paused = true)]
async fn panico_numa_ferramenta_solta_teclas_e_a_execucao_continua() {
    let setup = Setup::default();
    setup.desktop.after_each(|_, call| {
        assert!(!matches!(call, FakeCall::Input(_)), "pânico simulado");
        Ok(())
    });
    let right = step("press_keys", r#"{"keys":"right"}"#);
    let mut world = setup.play([reply(steps(&[right])), done("ok")]);
    let report = world.session.run("teste").await;
    assert!(is_completed(&report.outcome));
    assert!(world.released());
    let degraded = |e: &RunEvent| matches!(e, RunEvent::Degraded { .. });
    assert!(world.events().iter().any(degraded));
}

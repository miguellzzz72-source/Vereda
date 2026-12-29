//! O caminho normal: observar, pedir, agir, conferir e terminar.

use std::time::Duration;

use vereda_domain::{Delivery, RunEvent, RunOutcome, RunPhase};
use vereda_orchestrator::Outcome;
use vereda_platform::fake::FakeCall;
use vereda_providers::MessageRole;

use crate::support::*;

fn completed(text: &str) -> Outcome {
    Outcome::Completed {
        summary: text.into(),
    }
}

#[tokio::test(start_paused = true)]
async fn um_pedido_simples_age_confere_e_termina() {
    let first = format!(r#"{{"say":"Vou aplicar.","steps":[{}]}}"#, click(BOLD));
    let mut world = play([reply(first), done("Negrito ligado")]);
    let report = world.session.run("ligue o negrito").await;
    assert_eq!(report.outcome, completed("Negrito ligado"));
    assert_eq!(world.presses(BOLD), 1);

    let events = world.events();
    let phases = events.iter().filter_map(|e| match e {
        RunEvent::PhaseChanged { phase } => Some(*phase),
        _ => None,
    });
    use RunPhase::{Dispatching, Done, Observing, Planning, Verifying};
    assert_eq!(
        phases.collect::<Vec<_>>(),
        [
            Observing,
            Planning,
            Dispatching,
            Verifying,
            Planning,
            Observing,
            Planning,
            Done
        ]
    );
    let confirmed = |e: &RunEvent| {
        matches!(e, RunEvent::ActionFinished { delivery: Delivery::Delivered, evidence, .. }
            if evidence.confirms_change())
    };
    assert!(events.iter().any(confirmed));
    let said = RunEvent::Said {
        text: "Vou aplicar.".into(),
    };
    assert!(events.contains(&said));
    let outcome = RunOutcome::Completed;
    assert_eq!(events.last(), Some(&RunEvent::RunFinished { outcome }));
}

#[tokio::test(start_paused = true)]
async fn o_modelo_recebe_o_pedido_a_tela_e_depois_o_resultado() {
    let first = steps(&[click(BOLD)]);
    let mut world = play([reply(&*first), done("ok")]);
    world.session.run("ligue o negrito").await;

    let asked = world.heard(0);
    assert!(asked.contains("ligue o negrito"), "{asked}");
    assert!(asked.contains("> e2 button \"Negrito\""), "{asked}");
    let next = world.heard(1);
    assert!(next.contains("click"), "{next}");
    assert!(next.contains("Pronto e2"), "{next}");

    // A conversa é repetida sem mudar nada, com o texto exato do modelo.
    let turns = world.turns();
    assert_eq!(turns[1].messages[..1], turns[0].messages[..]);
    assert_eq!(turns[1].messages[1].role, MessageRole::Assistant);
    assert_eq!(turns[1].messages[1].text, first);
    assert_eq!(turns[0].system, turns[1].system);
}

#[tokio::test(start_paused = true)]
async fn um_passo_reversivel_roda_antes_de_a_resposta_terminar() {
    let first = format!(r#"{{"steps":[{},"#, click(BOLD));
    let rest = format!("{}]}}", click(MUTE));
    let mut world = play([paused(&first, &rest), done("ok")]);
    let desktop = world.desktop.clone();
    let check = move |_: &_| assert_eq!(presses(&desktop, BOLD), 1);
    world
        .run_while("teste", Duration::from_secs(5), check)
        .await;
    assert_eq!(world.presses(MUTE), 1);
}

#[tokio::test(start_paused = true)]
async fn um_passo_que_envia_espera_a_resposta_inteira_e_a_pessoa() {
    let first = format!(r#"{{"steps":[{},"#, click(SEND));
    let rest = format!("{}]}}", click(BOLD));
    let script = [paused(&first, &rest), done("ok")];
    let mut world = Setup::answering([Answer::Yes]).play(script);
    let (desktop, person) = (world.desktop.clone(), world.person.clone());
    let check = move |_: &_| {
        assert!(desktop.calls().is_empty());
        assert!(person.seen().is_empty());
    };
    let report = world
        .run_while("envie", Duration::from_secs(5), check)
        .await;
    assert_eq!(report.outcome, completed("ok"));
    // Na ordem pedida, uma vez cada, mesmo com a resposta final repetindo os passos.
    let calls = world.desktop.calls();
    let pressed = calls.iter().filter_map(|call| match call {
        FakeCall::Invoke(target, _) => Some(target.id.to_string()),
        _ => None,
    });
    assert_eq!(pressed.collect::<Vec<_>>(), ["e3", "e2"]);
}

#[tokio::test(start_paused = true)]
async fn a_resposta_final_e_eco_e_nada_roda_duas_vezes() {
    // Duas teclas iguais são dois pedidos legítimos; o eco da resposta final, não.
    let right = step("press_keys", r#"{"keys":"right"}"#);
    let mut world = play([
        reply(steps(&[right.clone(), right, click(MUTE)])),
        done("ok"),
    ]);
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, completed("ok"));
    let keys = world.desktop.calls();
    let keys = keys.iter().filter(|c| matches!(c, FakeCall::Input(_)));
    assert_eq!(keys.count(), 2);
    assert_eq!(world.presses(MUTE), 1);
}

#[tokio::test(start_paused = true)]
async fn a_pessoa_ve_app_janela_acao_e_motivo_e_aprova() {
    let script = [reply(steps(&[click(SEND)])), done("Enviada")];
    let mut world = Setup::answering([Answer::Yes]).play(script);
    let report = world.session.run("envie a mensagem").await;
    assert_eq!(report.outcome, completed("Enviada"));
    assert_eq!(world.presses(SEND), 1);
    let seen = world.person.seen();
    let [view] = &seen[..] else {
        panic!("esperava um pedido só: {seen:?}")
    };
    assert_eq!(view.app.as_deref(), Some("chat.exe"));
    assert_eq!(view.window_title.as_deref(), Some("Conversa"));
    assert!(view.action.contains("Enviar"), "{}", view.action);
    assert!(!view.reasons.is_empty());
}

#[tokio::test(start_paused = true)]
async fn o_dialogo_que_toma_a_frente_nao_gasta_a_aprovacao() {
    let setup = Setup {
        meanwhile: Box::new(|desktop, _| desktop.bring_to_front(NOTES)),
        ..Setup::answering([Answer::Yes])
    };
    let mut world = setup.play([reply(steps(&[click(SEND)])), done("Enviada")]);
    let report = world.session.run("envie a mensagem").await;
    assert_eq!(report.outcome, completed("Enviada"));
    assert_eq!(world.presses(SEND), 1);
    assert_eq!(world.person.seen().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn negado_nao_roda_nem_o_que_vinha_depois() {
    let script = [
        reply(steps(&[click(SEND), click(BOLD)])),
        done("Não enviei"),
    ];
    let mut world = Setup::answering([Answer::No]).play(script);
    let report = world.session.run("envie a mensagem").await;
    assert_eq!(report.outcome, completed("Não enviei"));
    assert_eq!((world.presses(SEND), world.presses(BOLD)), (0, 0));
    let told = world.heard(1);
    assert!(told.contains("o usuário não autorizou"), "{told}");
    assert!(told.contains("não rodou"), "{told}");
}

#[tokio::test(start_paused = true)]
async fn concluir_junto_de_uma_acao_sem_efeito_visivel_exige_conferir() {
    let right = step("press_keys", r#"{"keys":"right"}"#);
    let first = format!(r#"{{"steps":[{right}],"done":"Pronto"}}"#);
    let mut world = play([reply(first), done("Conferi")]);
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, completed("Conferi"));
    assert_eq!(world.turns().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn concluir_junto_de_uma_acao_confirmada_vale_na_hora() {
    let first = format!(r#"{{"steps":[{}],"done":"Pronto"}}"#, click(BOLD));
    let mut world = play([reply(first)]);
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, completed("Pronto"));
}

#[tokio::test(start_paused = true)]
async fn a_ferramenta_finish_tambem_conclui() {
    let mut world = play([reply(steps(&[step(
        "finish",
        r#"{"summary":"Tudo certo"}"#,
    )]))]);
    let report = world.session.run("teste").await;
    assert_eq!(report.outcome, completed("Tudo certo"));
}

#[tokio::test(start_paused = true)]
async fn uma_pergunta_volta_para_a_pessoa_e_a_resposta_continua_a_tarefa() {
    let ask = reply(r#"{"say":"Qual conversa?","steps":[]}"#);
    let mut world = play([ask, done("ok")]);
    let report = world.session.run("silencie").await;
    let question = "Qual conversa?".into();
    assert_eq!(report.outcome, Outcome::NeedsUser { question });
    let report = world.session.run("a da Ana").await;
    assert_eq!(report.outcome, completed("ok"));
    assert!(world.heard(1).contains("a da Ana"));
    let started = |e: &&RunEvent| matches!(e, RunEvent::TaskStarted { .. });
    assert_eq!(world.events().iter().filter(started).count(), 1);
}

#[tokio::test(start_paused = true)]
async fn um_passo_que_depende_de_outra_tela_volta_ao_modelo() {
    // O segundo passo foi planejado para o chat, mas o primeiro trouxe as notas.
    let focus = step("control_window", r#"{"action":"focus","window":2}"#);
    let mut world = play([reply(steps(&[focus, click(BOLD)])), done("ok")]);
    world.session.run("teste").await;
    assert_eq!(world.presses(BOLD), 0);
    let told = world.heard(1);
    assert!(told.contains("Notas"), "{told}");
    assert!(told.contains("não rodou"), "{told}");
}

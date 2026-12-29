//! Tentativas de gastar um consentimento no lugar errado, de repetir ou de perder
//! um passo, e o que não deve obrigar a perguntar de novo.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use vereda_domain::{Delivery, PlanRevision, RiskTier, Role, RunId, SnapshotGeneration, ToolName};
use vereda_orchestrator::gate::{
    ActionRequest, Hold, MAX_STEPS, ProviderReadiness, Rejection, StepOrigin,
};
use vereda_policy::{ActionArgs, AuthorizationMismatch, LiveDesktop, TargetMismatch, TargetSpec};

/// Observa uma tela alterada, na geração seguinte.
fn show(desk: &mut Desk, change: impl FnOnce(&mut vereda_domain::UiSnapshot)) {
    desk.generation += 1;
    let mut snapshot = screen(desk.generation);
    change(&mut snapshot);
    let ticket = desk.gate.begin_observation();
    desk.gate.observe(ticket, snapshot).unwrap();
}

#[test]
fn a_aprovacao_nao_sobrevive_a_outra_acao_do_agente() {
    let desk = Desk::new();
    // Aprovado com uma mensagem; antes de enviar, o agente faz outra coisa.
    let grant = desk.authorize(&desk.click(0, SEND));
    desk.run(&desk.click(1, BOLD));
    let result = desk
        .gate
        .evaluate(&desk.click(0, SEND), &live(), Some(grant));
    assert_eq!(rejected(result), Rejection::AuthorizationExpired);
}

#[test]
fn dois_pedidos_aprovados_juntos_nao_enviam_duas_vezes() {
    let desk = Desk::new();
    let by_key = desk.authorize(&desk.press(1, "enter"));
    let permit = desk.authorized_permit(&desk.click(0, SEND));
    let action = desk.gate.commit(permit, &live()).unwrap();
    desk.gate.finish(action, Delivery::Delivered).unwrap();
    desk.look().unwrap();
    // O Enter enviaria a mesma mensagem que o botão acabou de enviar.
    let enter = desk.press(1, "enter");
    let result = desk.gate.evaluate(&enter, &live(), Some(by_key));
    assert_eq!(rejected(result), Rejection::AuthorizationExpired);
}

#[test]
fn tela_que_muda_sem_parar_nao_obriga_a_perguntar_de_novo() {
    let mut desk = Desk::new();
    let grant = desk.authorize(&desk.click(0, SEND));
    // O diálogo tirou o foco do campo e a geração mudou.
    show(&mut desk, |now| now.nodes[0].state.focused = false);
    let permit = desk
        .gate
        .evaluate(&desk.click(0, SEND), &desk.live(), Some(grant))
        .unwrap();
    // Mudou outra vez antes de efetivar: a permissão morre, a aprovação não.
    let late = desk.gate.commit(permit, &live_at(desk.generation + 1));
    let stale = Rejection::Target(TargetMismatch::StaleGeneration);
    assert_eq!(rejected(late), stale);
    show(&mut desk, |_| {});
    let permit = desk
        .gate
        .evaluate(&desk.click(0, SEND), &desk.live(), None)
        .unwrap();
    let action = desk.gate.commit(permit, &desk.live()).unwrap();
    assert_eq!(action.tier(), RiskTier::Consequential);
    // Usada uma vez, acabou.
    desk.gate.finish(action, Delivery::Delivered).unwrap();
    desk.look().unwrap();
    let again = desk.gate.evaluate(&desk.click(1, SEND), &desk.live(), None);
    assert!(asks(again));
}

#[test]
fn a_aprovacao_guardada_espera_o_provedor_mas_so_serve_ao_mesmo_passo() {
    let desk = Desk::new();
    let send = desk.click(0, SEND);
    let grant = desk.authorize(&send);
    desk.gate.set_provider(ProviderReadiness::Unknown);
    let result = desk.gate.evaluate(&send, &live(), Some(grant));
    let unknown = Hold::ProviderNotReady(ProviderReadiness::Unknown);
    assert_eq!(held(result), unknown);
    desk.gate.set_provider(ProviderReadiness::Ready);
    let other = desk.gate.evaluate(&desk.click(1, SEND), &live(), None);
    assert!(asks(other), "outra chave é outro passo");
    assert!(desk.gate.evaluate(&send, &live(), None).is_ok());
}

#[test]
fn a_aprovacao_guardada_morre_com_mudanca_correcao_ou_cancelamento() {
    let stash = |desk: &Desk| {
        let send = desk.click(0, SEND);
        let grant = desk.authorize(&send);
        let away = LiveDesktop {
            foreground: None,
            ..desk.live()
        };
        let result = desk.gate.evaluate(&send, &away, Some(grant));
        let away = Rejection::Target(TargetMismatch::NotForeground);
        assert_eq!(rejected(result), away);
    };
    let ask_again = |desk: &Desk| desk.gate.evaluate(&desk.click(0, SEND), &desk.live(), None);

    let desk = Desk::new();
    stash(&desk);
    assert!(ask_again(&desk).is_ok(), "nada mudou");

    // A mensagem é outra: pergunta de novo, com um pedido novo.
    let mut desk = Desk::new();
    stash(&desk);
    show(&mut desk, |now| now.nodes[0].value = Some("adeus".into()));
    assert!(asks(ask_again(&desk)));

    let mut desk = Desk::new();
    stash(&desk);
    desk.fence = desk.gate.correct_intent();
    assert!(asks(ask_again(&desk)));

    let mut desk = Desk::new();
    stash(&desk);
    desk.gate.cancel();
    desk.run = RunId(2);
    desk.fence = desk.gate.begin_run(desk.run, desk.revision).unwrap();
    desk.look().unwrap();
    assert!(asks(ask_again(&desk)));
}

#[test]
fn aprovacao_para_uma_mensagem_nao_envia_outra() {
    let mut desk = Desk::new();
    show(&mut desk, |now| now.nodes[0].value = Some("oi".into()));
    let grant = desk.authorize(&desk.click(0, SEND));
    show(&mut desk, |now| now.nodes[0].value = Some("adeus".into()));
    let result = desk
        .gate
        .evaluate(&desk.click(0, SEND), &desk.live(), Some(grant));
    let changed = Rejection::Authorization(AuthorizationMismatch::Surroundings);
    assert_eq!(rejected(result), changed);
}

#[test]
fn passo_pedido_depois_de_uma_correcao_nao_e_confundido_com_eco() {
    let mut desk = Desk::new();
    // Chegou em pedaços, mas a resposta foi cortada pela correção do usuário.
    desk.run(&desk.press(0, "tab"));
    desk.fence = desk.gate.correct_intent();
    let mut fresh = desk.press(1, "tab");
    fresh.origin = StepOrigin::FinalResponse;
    assert!(desk.gate.evaluate(&fresh, &live(), None).is_ok());
    // O que já rodou continua sem poder repetir.
    let again = desk.gate.evaluate(&desk.press(0, "tab"), &live(), None);
    assert_eq!(rejected(again), Rejection::AlreadyCommitted);
}

#[test]
fn resposta_sem_fim_nao_enche_a_memoria() {
    let desk = Desk::new();
    let evaluate = |seq| desk.gate.evaluate(&desk.press(seq, "tab"), &live(), None);
    let limit = u64::try_from(MAX_STEPS).unwrap();
    for seq in 0..limit {
        assert!(evaluate(seq).is_ok(), "{seq}");
    }
    assert_eq!(rejected(evaluate(limit)), Rejection::TooManySteps);
    // Um passo já conhecido ainda pode ser reavaliado, e replanejar libera.
    assert!(evaluate(0).is_ok());
    desk.gate.start_revision(PlanRevision(1)).unwrap();
    let mut next = desk.press(0, "tab");
    next.key.revision = PlanRevision(1);
    assert!(desk.gate.evaluate(&next, &live(), None).is_ok());
}

#[test]
fn reapresentar_o_passo_sem_a_dica_de_risco_nao_dispensa_a_pergunta() {
    let desk = Desk::new();
    let mut request = desk.click(0, BOLD);
    request.hint = Some(RiskTier::Consequential);
    assert!(asks(desk.gate.evaluate(&request, &live(), None)));
    request.hint = None;
    let result = desk.gate.evaluate(&request, &live(), None);
    assert_eq!(rejected(result), Rejection::KeyConflict);
}

#[test]
fn salvar_com_nome_de_programa_pede_autorizacao() {
    let mut desk = Desk::new();
    show(&mut desk, |now| {
        now.nodes[0].value = Some(r"C:\Users\ana\Startup\a.bat".into());
        now.nodes.push(node(5, Role::Button, "Salvar"));
    });
    let result = desk.gate.evaluate(&desk.click(0, 5), &desk.live(), None);
    assert!(asks(result));
}

#[test]
fn o_passo_escolhido_num_retrato_velho_passa_para_o_novo() {
    let mut desk = Desk::new();
    let old = desk.click(0, BOLD);
    let seen = screen(desk.generation);
    desk.screen_changed();
    let result = desk.gate.evaluate(&old, &desk.live(), None);
    let stale = Rejection::Target(TargetMismatch::StaleGeneration);
    assert_eq!(rejected(result), stale);
    let carried = ActionRequest {
        target: old
            .target
            .carry_to(&seen, &screen(desk.generation))
            .unwrap(),
        ..old
    };
    assert!(desk.gate.evaluate(&carried, &desk.live(), None).is_ok());
}

#[test]
fn enter_na_busca_do_sistema_pede_autorizacao() {
    let desk = Desk::new();
    let mut shell = window();
    shell.identity.process_name = "SearchHost.exe".into();
    let mut field = node(MESSAGE, Role::TextField, "Pesquisar");
    field.value = Some("cmd /c del x".into());
    let mut snapshot = screen(1);
    snapshot.window = shell.clone();
    snapshot.nodes = vec![field.clone()];
    let ticket = desk.gate.begin_observation();
    desk.gate.observe(ticket, snapshot).unwrap();
    let now = LiveDesktop {
        windows: vec![shell.clone()],
        foreground: Some(shell.identity.clone()),
        focus: Some(field),
        generation: Some(SnapshotGeneration(1)),
    };
    let mut request = desk.press(0, "enter");
    request.target = TargetSpec::Focus {
        window: shell.identity,
        generation: SnapshotGeneration(1),
    };
    assert!(asks(desk.gate.evaluate(&request, &now, None)));
    request.key.seq = 1;
    request.tool = ToolName::TypeText;
    request.args = ActionArgs::parse(r#"{"text":"cmd","submit":true}"#).unwrap();
    assert!(asks(desk.gate.evaluate(&request, &now, None)));
}

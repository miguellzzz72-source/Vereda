//! O gate é o único caminho até a máquina e, na dúvida, não deixa passar.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use vereda_domain::{
    ActionKey, Delivery, PlanRevision, Point, ProviderErrorKind, RiskTier, Role, RunId,
    SnapshotGeneration, ToolName,
};
use vereda_orchestrator::gate::{
    ActionRequest, Hold, ObservationError, ProviderReadiness, Rejection, RunError, StepOrigin,
};
use vereda_policy::{ActionArgs, TargetMismatch, TargetSpec};

#[test]
fn acao_reversivel_passa_uma_vez_e_leva_os_argumentos_aprovados() {
    let desk = Desk::new();
    let request = desk.click(0, BOLD);
    let action = desk.gate.commit(desk.permit(&request), &live()).unwrap();
    // A ferramenta recebe os argumentos e o retrato em que a decisão se baseou.
    assert_eq!(action.request(), &request);
    assert_eq!(action.snapshot(), Some(&screen(1)));
    assert_eq!(action.tier(), RiskTier::Reversible);
    let settled = desk.gate.finish(action, Delivery::Delivered).unwrap();
    assert_eq!((settled.key, settled.may_auto_retry), (request.key, false));
    let again = desk.gate.evaluate(&request, &live(), None);
    assert_eq!(rejected(again), Rejection::AlreadyCommitted);
}

#[test]
fn duas_permissoes_da_mesma_acao_valem_por_uma() {
    let desk = Desk::new();
    let request = desk.click(0, BOLD);
    let (first, second) = (desk.permit(&request), desk.permit(&request));
    let action = desk.gate.commit(first, &live()).unwrap();
    desk.gate.finish(action, Delivery::NotSent).unwrap();
    desk.look().unwrap();
    let again = desk.gate.commit(second, &live());
    assert_eq!(rejected(again), Rejection::AlreadyCommitted);
}

#[test]
fn cancelar_mata_o_que_ja_estava_permitido() {
    let desk = Desk::new();
    let permit = desk.permit(&desk.click(0, BOLD));
    desk.gate.canceller().cancel();
    let result = desk.gate.commit(permit, &live());
    assert_eq!(rejected(result), Rejection::StaleCancel);
    // Nem um novo pedido com a cerca antiga passa, mesmo em outra execução.
    desk.gate.begin_run(RunId(2), PlanRevision(0)).unwrap();
    let mut late = desk.click(0, BOLD);
    late.key.run = RunId(2);
    let result = desk.gate.evaluate(&late, &live(), None);
    assert_eq!(rejected(result), Rejection::StaleCancel);
}

#[test]
fn cancelar_avisa_a_acao_em_andamento_e_encerra_a_execucao() {
    let mut desk = Desk::new();
    let permit = desk.permit(&desk.click(0, BOLD));
    let action = desk.gate.commit(permit, &live()).unwrap();
    assert!(!action.should_stop());
    desk.gate.cancel();
    assert!(action.should_stop());
    desk.gate.finish(action, Delivery::Uncertain).unwrap();
    desk.fence = desk.gate.fence();
    let result = desk.gate.evaluate(&desk.click(1, BOLD), &live(), None);
    assert_eq!(rejected(result), Rejection::NoActiveRun);
    let reused = desk.gate.begin_run(desk.run, desk.revision);
    assert_eq!(reused, Err(RunError::RunReused));
}

#[test]
fn corrigir_o_pedido_mata_permissoes_e_autorizacoes() {
    let mut desk = Desk::new();
    let bold = desk.permit(&desk.click(0, BOLD));
    let grant = desk.authorize(&desk.click(1, SEND));
    let pending = desk.ask(&desk.click(1, SEND));
    desk.fence = desk.gate.correct_intent();
    let result = desk.gate.commit(bold, &live());
    assert_eq!(rejected(result), Rejection::StaleIntent);

    let request = desk.click(1, SEND);
    let result = desk.gate.evaluate(&request, &live(), Some(grant));
    assert_eq!(rejected(result), Rejection::AuthorizationExpired);
    // Aprovar depois um diálogo aberto antes da correção também não vale.
    let late = desk.authority.approve(pending).unwrap();
    let result = desk.gate.evaluate(&request, &live(), Some(late));
    assert_eq!(rejected(result), Rejection::AuthorizationExpired);
}

#[test]
fn replanejar_invalida_a_revisao_anterior() {
    let mut desk = Desk::new();
    let permit = desk.permit(&desk.click(0, BOLD));
    desk.gate.start_revision(PlanRevision(1)).unwrap();
    let result = desk.gate.commit(permit, &live());
    assert_eq!(rejected(result), Rejection::StaleRevision);
    let backwards = desk.gate.start_revision(PlanRevision(1));
    assert_eq!(backwards, Err(RunError::RevisionNotNewer));
    desk.revision = PlanRevision(1);
    let _ = desk.permit(&desk.click(0, BOLD));
}

#[test]
fn parada_de_emergencia_trava_ate_o_usuario_rearmar() {
    let desk = Desk::new();
    let permit = desk.permit(&desk.click(0, BOLD));
    desk.gate.canceller().emergency_stop();
    let result = desk.gate.commit(permit, &live());
    assert_eq!(rejected(result), Rejection::Halted);
    let next = || desk.gate.begin_run(RunId(2), PlanRevision(0));
    assert_eq!(next(), Err(RunError::Halted));
    desk.gate.rearm();
    assert!(next().is_ok());
}

#[test]
fn permissao_de_outro_gate_nao_vale() {
    let (mine, other) = (Desk::new(), Desk::new());
    let permit = other.permit(&other.click(0, BOLD));
    let result = mine.gate.commit(permit, &live());
    assert_eq!(rejected(result), Rejection::ForeignPermit);

    let permit = other.permit(&other.click(0, BOLD));
    let action = other.gate.commit(permit, &live()).unwrap();
    assert!(mine.gate.finish(action, Delivery::NotSent).is_err());
    // Devolvida ao gate errado, a ação conta como incerta no gate dela.
    other.look().unwrap();
    let _ = other.permit(&other.click(1, BOLD));
}

#[test]
fn eco_da_resposta_final_nao_repete_o_passo() {
    let desk = Desk::new();
    let request = desk.open_url(0);
    let action = desk.gate.commit(desk.permit(&request), &live()).unwrap();
    desk.gate.finish(action, Delivery::Delivered).unwrap();

    let mut echo = request.clone();
    echo.origin = StepOrigin::FinalResponse;
    let result = desk.gate.evaluate(&echo, &live(), None);
    assert_eq!(rejected(result), Rejection::AlreadyCommitted);

    // O mesmo passo renumerado, sozinho, também é reconhecido, quantas vezes vier.
    let desk = Desk::new();
    let action = desk.gate.commit(desk.permit(&desk.open_url(0)), &live());
    desk.gate
        .finish(action.unwrap(), Delivery::Delivered)
        .unwrap();
    let mut renumbered = desk.open_url(7);
    renumbered.origin = StepOrigin::FinalResponse;
    for _ in 0..2 {
        let result = desk.gate.evaluate(&renumbered, &live(), None);
        let original = desk.key(0);
        assert_eq!(rejected(result), Rejection::Echo { original });
    }
}

#[test]
fn passos_iguais_e_legitimos_rodam_os_dois() {
    let desk = Desk::new();
    let run = |mut request: ActionRequest, origin| {
        request.origin = origin;
        desk.look().unwrap();
        let action = desk.gate.commit(desk.permit(&request), &live()).unwrap();
        desk.gate.finish(action, Delivery::Delivered).unwrap();
    };
    run(desk.press(0, "tab"), StepOrigin::Streamed);
    run(desk.press(1, "tab"), StepOrigin::Streamed);
    // A resposta final repete os dois e traz um terceiro, novo.
    for seq in [0, 1] {
        let mut echo = desk.press(seq, "tab");
        echo.origin = StepOrigin::FinalResponse;
        let result = desk.gate.evaluate(&echo, &live(), None);
        assert_eq!(rejected(result), Rejection::AlreadyCommitted);
    }
    run(desk.press(2, "tab"), StepOrigin::FinalResponse);
}

#[test]
fn a_mesma_chave_com_outra_acao_e_recusada() {
    let desk = Desk::new();
    let _ = desk.permit(&desk.click(0, BOLD));
    let result = desk.gate.evaluate(&desk.click(0, SEND), &live(), None);
    assert_eq!(rejected(result), Rejection::KeyConflict);
}

#[test]
fn depois_de_agir_e_preciso_observar_de_novo() {
    let desk = Desk::new();
    let old_ticket = desk.gate.begin_observation();
    let action = desk.gate.commit(desk.permit(&desk.open_url(0)), &live());
    let during = desk.gate.begin_observation();
    desk.gate
        .finish(action.unwrap(), Delivery::Delivered)
        .unwrap();

    // Capturas começadas antes de a ação terminar não contam.
    for ticket in [old_ticket, during] {
        let result = desk.gate.observe(ticket, screen(9));
        assert_eq!(result, Err(ObservationError::Superseded));
    }
    let result = desk.gate.evaluate(&desk.click(1, BOLD), &live(), None);
    assert_eq!(held(result), Hold::AwaitingObservation);
    // O que não depende da tela continua livre.
    let mut other = desk.open_url(2);
    other.args = ActionArgs::parse(r#"{"url":"https://example.org"}"#).unwrap();
    let _ = desk.permit(&other);

    desk.look().unwrap();
    let _ = desk.permit(&desk.click(1, BOLD));
}

#[test]
fn navegacao_exige_um_retrato_mais_novo() {
    let mut desk = Desk::new();
    let permit = desk.permit(&desk.click(0, BOLD));
    desk.gate.navigated(&window().identity);
    let result = desk.gate.commit(permit, &live());
    assert_eq!(held(result), Hold::AwaitingObservation);
    // A mesma geração ainda é a página antiga.
    assert_eq!(desk.look(), Err(ObservationError::NotNewer));
    desk.screen_changed();
    let result = desk.gate.evaluate(
        &{
            let mut old = desk.click(0, BOLD);
            old.target = old_target();
            old
        },
        &live_at(2),
        None,
    );
    let stale = Rejection::Target(TargetMismatch::StaleGeneration);
    assert_eq!(rejected(result), stale);
    let _ = desk.permit(&desk.click(0, BOLD));
}

fn old_target() -> TargetSpec {
    Desk::new().click(0, BOLD).target
}

#[test]
fn retrato_novo_entre_avaliar_e_efetivar_mata_a_permissao() {
    let mut desk = Desk::new();
    let permit = desk.permit(&desk.click(0, BOLD));
    desk.screen_changed();
    let result = desk.gate.commit(permit, &live_at(2));
    let stale = Rejection::Target(TargetMismatch::StaleGeneration);
    assert_eq!(rejected(result), stale);
}

#[test]
fn janela_ou_foco_trocados_no_ultimo_instante_matam_a_permissao() {
    let desk = Desk::new();
    let commit = |request, change: &dyn Fn(&mut vereda_policy::LiveDesktop)| {
        let permit = desk.permit(request);
        let mut now = live();
        change(&mut now);
        rejected(desk.gate.commit(permit, &now))
    };
    let click = desk.click(0, BOLD);
    let result = commit(&click, &|now| now.windows[0].identity.process_id = 7);
    assert_eq!(result, Rejection::Target(TargetMismatch::WindowChanged));
    let tab = desk.press(1, "tab");
    let result = commit(&tab, &|now| now.foreground = None);
    assert_eq!(result, Rejection::Target(TargetMismatch::NotForeground));
    let result = commit(&tab, &|now| {
        now.focus = Some(node(SEND, Role::Button, "Enviar"));
    });
    assert_eq!(result, Rejection::Target(TargetMismatch::FocusMoved));
}

#[test]
fn acao_consequente_exige_a_autorizacao_certa() {
    let desk = Desk::new();
    let send = desk.click(0, SEND);
    let ask = desk.ask(&send);
    assert_eq!(ask.tool(), ToolName::Click);
    assert_eq!(ask.target().node().unwrap().name, "Enviar");
    assert_eq!(ask.args(), &send.args);

    // A autorização para excluir não serve para enviar.
    let wrong = desk.authorize(&desk.click(1, DELETE));
    let result = desk.gate.evaluate(&send, &live(), Some(wrong));
    assert!(matches!(rejected(result), Rejection::Authorization(_)));

    let permit = desk.authorized_permit(&send);
    let action = desk.gate.commit(permit, &live()).unwrap();
    assert_eq!(action.tier(), RiskTier::Consequential);
}

#[test]
fn enter_no_campo_de_mensagem_pede_autorizacao() {
    let desk = Desk::new();
    assert!(asks(desk.gate.evaluate(
        &desk.press(0, "enter"),
        &live(),
        None
    )));
}

#[test]
fn autorizacao_aberta_antes_da_entrega_nao_repete_a_acao() {
    for delivery in [Delivery::Delivered, Delivery::Uncertain] {
        let desk = Desk::new();
        let spare = desk.authorize(&desk.click(1, SEND));
        let permit = desk.authorized_permit(&desk.click(0, SEND));
        let action = desk.gate.commit(permit, &live()).unwrap();
        let settled = desk.gate.finish(action, delivery).unwrap();
        assert!(!settled.may_auto_retry);
        desk.look().unwrap();

        let again = desk.click(1, SEND);
        let result = desk.gate.evaluate(&again, &live(), Some(spare));
        assert_eq!(rejected(result), Rejection::AuthorizationExpired);
        // Perguntando de novo, pode.
        let permit = desk.authorized_permit(&again);
        drop(desk.gate.commit(permit, &live()).unwrap());
    }
}

#[test]
fn acao_consequente_nao_enviada_nao_e_repetida_sozinha() {
    let desk = Desk::new();
    let spare = desk.authorize(&desk.click(1, SEND));
    let permit = desk.authorized_permit(&desk.click(0, SEND));
    let action = desk.gate.commit(permit, &live()).unwrap();
    let settled = desk.gate.finish(action, Delivery::NotSent).unwrap();
    assert!(!settled.may_auto_retry && settled.must_release_inputs);
    desk.look().unwrap();
    // Nem uma autorização que já estava guardada serve para tentar de novo.
    let result = desk
        .gate
        .evaluate(&desk.click(1, SEND), &live(), Some(spare));
    assert_eq!(rejected(result), Rejection::AuthorizationExpired);
    assert!(asks(desk.gate.evaluate(
        &desk.click(1, SEND),
        &live(),
        None
    )));
}

#[test]
fn acao_abandonada_conta_como_incerta() {
    let desk = Desk::new();
    let spare = desk.authorize(&desk.click(1, SEND));
    let permit = desk.authorized_permit(&desk.click(0, SEND));
    drop(desk.gate.commit(permit, &live()).unwrap());
    desk.look().unwrap();
    let result = desk
        .gate
        .evaluate(&desk.click(1, SEND), &live(), Some(spare));
    assert_eq!(rejected(result), Rejection::AuthorizationExpired);
}

#[test]
fn repetir_acao_entregue_exige_autorizacao_mesmo_se_o_risco_parecer_menor() {
    let desk = Desk::new();
    // A primeira vez só foi consequente porque o modelo avisou.
    let mut first = desk.click(0, BOLD);
    first.hint = Some(RiskTier::Consequential);
    let permit = desk.authorized_permit(&first);
    let action = desk.gate.commit(permit, &live()).unwrap();
    desk.gate.finish(action, Delivery::Uncertain).unwrap();
    desk.look().unwrap();
    assert!(asks(desk.gate.evaluate(
        &desk.click(1, BOLD),
        &live(),
        None
    )));
}

#[test]
fn provedor_incerto_ou_falho_segura_acoes_na_area_de_trabalho() {
    let desk = Desk::new();
    let permit = desk.permit(&desk.click(0, BOLD));
    let failed = ProviderReadiness::Failed(ProviderErrorKind::Auth);
    desk.gate.set_provider(failed);
    let result = desk.gate.commit(permit, &live());
    assert_eq!(held(result), Hold::ProviderNotReady(failed));
    desk.gate.set_provider(ProviderReadiness::Unknown);
    let result = desk.gate.evaluate(&desk.click(0, BOLD), &live(), None);
    let unknown = Hold::ProviderNotReady(ProviderReadiness::Unknown);
    assert_eq!(held(result), unknown);
    // Encerrar a execução não toca a área de trabalho.
    let mut finish = desk.open_url(1);
    finish.tool = ToolName::Finish;
    finish.args = ActionArgs::parse(r#"{"summary":"fim"}"#).unwrap();
    let _ = desk.permit(&finish);
}

#[test]
fn o_provedor_comeca_desconhecido() {
    let (gate, _authority) = new_gate();
    let desk = Desk::new();
    let mut request = desk.open_url(0);
    request.fence = gate.begin_run(desk.run, desk.revision).unwrap();
    let result = gate.evaluate(&request, &live(), None);
    let unknown = Hold::ProviderNotReady(ProviderReadiness::Unknown);
    assert_eq!(held(result), unknown);
}

#[test]
fn so_uma_acao_por_vez() {
    let desk = Desk::new();
    let second = desk.permit(&desk.open_url(1));
    let permit = desk.permit(&desk.click(0, BOLD));
    let action = desk.gate.commit(permit, &live()).unwrap();
    assert_eq!(held(desk.gate.commit(second, &live())), Hold::Busy);
    drop(action);
    let _ = desk.permit(&desk.open_url(1));
}

#[test]
fn ferramenta_com_alvo_do_tipo_errado_e_recusada() {
    let desk = Desk::new();
    let refuse = |change: &dyn Fn(&mut ActionRequest)| {
        let mut request = desk.click(0, BOLD);
        change(&mut request);
        rejected(desk.gate.evaluate(&request, &live(), None))
    };
    // Clicar "em lugar nenhum" pularia a conferência do alvo.
    let result = refuse(&|r| r.target = TargetSpec::Desktop);
    assert_eq!(result, Rejection::WrongTargetKind);
    // Teclas vão para o foco, não para o elemento que o modelo citou.
    let result = refuse(&|r| r.tool = ToolName::PressKeys);
    assert_eq!(result, Rejection::WrongTargetKind);
}

#[test]
fn acao_interrompida_pede_para_soltar_as_teclas() {
    let desk = Desk::new();
    let action = desk
        .gate
        .commit(desk.permit(&desk.press(0, "tab")), &live());
    desk.gate.cancel();
    let settled = desk.gate.finish(action.unwrap(), Delivery::Delivered);
    assert!(settled.unwrap().must_release_inputs);
}

#[test]
fn clicar_na_figura_dentro_do_botao_enviar_pede_autorizacao() {
    let desk = Desk::new();
    let mut snapshot = screen(2);
    let mut label = node(9, Role::Text, "agora");
    label.bounds = snapshot.nodes[1].bounds;
    label.bounds.width -= 20;
    snapshot.nodes.push(label);
    let ticket = desk.gate.begin_observation();
    desk.gate.observe(ticket, snapshot).unwrap();
    let mut request = desk.click(0, SEND);
    request.args = ActionArgs::parse(r#"{"at":{"x":20,"y":90}}"#).unwrap();
    request.target = TargetSpec::Point {
        window: window().identity,
        generation: SnapshotGeneration(2),
        at: Point { x: 20, y: 90 },
    };
    assert!(asks(desk.gate.evaluate(&request, &live_at(2), None)));
}

#[test]
fn chave_de_outra_execucao_e_recusada() {
    let desk = Desk::new();
    let mut request = desk.click(0, BOLD);
    request.key = ActionKey {
        run: RunId(99),
        ..request.key
    };
    let result = desk.gate.evaluate(&request, &live(), None);
    assert_eq!(rejected(result), Rejection::WrongRun);
}

#[test]
fn o_debug_nao_mostra_texto_do_usuario() {
    let desk = Desk::new();
    let mut request = desk.click(0, MESSAGE);
    request.tool = ToolName::TypeText;
    request.args = ActionArgs::parse(r#"{"into":"e1","text":"senha123"}"#).unwrap();
    let permit = desk.permit(&request);
    let mut debug = format!("{permit:?}");
    let action = desk.gate.commit(permit, &live()).unwrap();
    debug += &format!("{action:?} {:?}", desk.gate);
    let leaked = debug.contains("senha123") || debug.contains("Mensagem");
    assert!(!leaked, "{debug}");
}

/// O texto de um cliente pode convencer o modelo; não convence o gate.
#[test]
fn o_modo_limita_as_ferramentas_e_faz_o_clique_perguntar() {
    use vereda_config::{Mode, Modes};
    use vereda_orchestrator::Manner;

    let modes = |current| Modes {
        current,
        ..Modes::default()
    };
    let desk = Desk::within(Manner::of(&modes(Mode::Sales)).scope);
    let open = desk.gate.evaluate(&desk.open_url(1), &desk.live(), None);
    assert_eq!(rejected(open), Rejection::OutOfScope);
    // Negrito passa sozinho no Geral; aqui, nenhum clique passa sem a pessoa.
    desk.ask(&desk.click(2, BOLD));
    drop(desk.authorized_permit(&desk.click(3, SEND)));

    let desk = Desk::within(Manner::of(&modes(Mode::Talk)).scope);
    for request in [desk.click(1, BOLD), desk.press(2, "tab"), desk.open_url(3)] {
        let tried = desk.gate.evaluate(&request, &desk.live(), None);
        assert_eq!(rejected(tried), Rejection::OutOfScope);
    }
}

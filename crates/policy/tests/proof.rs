//! O alvo verificado e a autorização são provas, não booleanos.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use vereda_domain::{Point, Role, SnapshotGeneration, ToolName, UiSnapshot};
use vereda_policy::{
    ActionArgs, ArgsError, AuthorizationMismatch, LiveDesktop, TargetMismatch, TargetSpec,
    VerifiedTarget, consent_channel,
};

fn args(text: &str) -> ActionArgs {
    ActionArgs::parse(text).unwrap()
}

fn screen() -> UiSnapshot {
    snapshot(5, vec![node(1, Role::Button, "Enviar")])
}

fn send_target() -> VerifiedTarget {
    VerifiedTarget::verify(&element(5, 1), Some(&screen()), &live()).unwrap()
}

fn refused(spec: &TargetSpec, live: &LiveDesktop) -> TargetMismatch {
    VerifiedTarget::verify(spec, Some(&screen()), live).unwrap_err()
}

#[test]
fn o_alvo_confere_com_o_que_esta_na_tela() {
    assert_eq!(send_target().element(), Some(id(1)));
}

#[test]
fn elemento_de_outra_geracao_ou_ausente_e_recusado() {
    let stale = TargetMismatch::StaleGeneration;
    assert_eq!(refused(&element(4, 1), &live()), stale);
    assert_eq!(refused(&element(6, 1), &live()), stale);
    let missing = refused(&element(5, 9), &live());
    assert_eq!(missing, TargetMismatch::ElementNotFound);
    let twins = snapshot(
        5,
        vec![node(1, Role::Button, "A"), node(1, Role::Button, "B")],
    );
    let result = VerifiedTarget::verify(&element(5, 1), Some(&twins), &live());
    assert_eq!(result.unwrap_err(), TargetMismatch::AmbiguousElement);
    let result = VerifiedTarget::verify(&element(5, 1), None, &live());
    assert_eq!(result.unwrap_err(), TargetMismatch::NoObservation);
}

#[test]
fn janela_reciclada_por_outro_processo_e_recusada() {
    let mut now = live();
    now.windows[0].identity.process_id = 999;
    let result = refused(&element(5, 1), &now);
    assert_eq!(result, TargetMismatch::WindowChanged);
    // A mesma janela, com a tela já diferente da que foi observada.
    let mut changed = live();
    changed.generation = Some(SnapshotGeneration(6));
    let result = refused(&element(5, 1), &changed);
    assert_eq!(result, TargetMismatch::StaleGeneration);
    changed.generation = None;
    let result = refused(&element(5, 1), &changed);
    assert_eq!(result, TargetMismatch::UnknownGeneration);
    changed = live();
    changed.foreground = None;
    let result = refused(&element(5, 1), &changed);
    assert_eq!(result, TargetMismatch::NotForeground);

    now.windows.clear();
    assert_eq!(refused(&element(5, 1), &now), TargetMismatch::WindowGone);
    // Processo desconhecido nunca confere, nem consigo mesmo.
    let mut unknown = live();
    unknown.windows[0].identity.process_name.clear();
    let spec = TargetSpec::Window {
        window: unknown.windows[0].identity.clone(),
    };
    assert_eq!(refused(&spec, &unknown), TargetMismatch::WindowChanged);
}

fn at(x: i32, y: i32) -> TargetSpec {
    TargetSpec::Point {
        window: window("chat.exe").identity,
        generation: SnapshotGeneration(5),
        at: Point { x, y },
    }
}

#[test]
fn o_ponto_precisa_estar_na_janela_da_frente() {
    let outside = refused(&at(900, 10), &live());
    assert_eq!(outside, TargetMismatch::OutsideWindow);
    let mut now = live();
    now.windows[0].bounds.x = 5;
    assert_eq!(refused(&at(20, 50), &now), TargetMismatch::WindowMoved);
    now = live();
    now.foreground = None;
    assert_eq!(refused(&at(20, 50), &now), TargetMismatch::NotForeground);
    now = live();
    now.windows[0].minimized = true;
    assert_eq!(refused(&at(20, 50), &now), TargetMismatch::Minimized);
}

#[test]
fn o_ponto_acha_o_elemento_mais_interno() {
    let mut group = node(9, Role::Group, "tudo");
    group.bounds = window("chat.exe").bounds;
    let screen = snapshot(5, vec![node(1, Role::Button, "Enviar"), group]);
    let hit = VerifiedTarget::verify(&at(20, 50), Some(&screen), &live()).unwrap();
    assert_eq!(hit.element(), Some(id(1)));
}

#[test]
fn o_foco_precisa_ser_o_do_retrato_e_foco_duplo_e_desconhecido() {
    let spec = TargetSpec::Focus {
        window: window("chat.exe").identity,
        generation: SnapshotGeneration(5),
    };
    let mut first = node(1, Role::TextField, "Mensagem");
    first.state.focused = true;
    let mut second = node(2, Role::Button, "Enviar");
    let verify = |nodes, focus| {
        let screen = snapshot(5, nodes);
        let now = LiveDesktop { focus, ..live() };
        VerifiedTarget::verify(&spec, Some(&screen), &now).map(|target| target.element())
    };
    let nodes = vec![first.clone(), second.clone()];
    let found = verify(nodes.clone(), Some(first.clone()));
    assert_eq!(found, Ok(Some(id(1))));
    // O foco foi para outro lugar, ou o texto do campo mudou, depois do retrato.
    let moved = Err(TargetMismatch::FocusMoved);
    assert_eq!(verify(nodes.clone(), Some(second.clone())), moved);
    assert_eq!(verify(nodes.clone(), None), moved);
    let mut edited = first.clone();
    edited.value = Some("outro texto".into());
    assert_eq!(verify(nodes, Some(edited)), moved);

    second.state.focused = true;
    assert_eq!(verify(vec![first, second], None), Ok(None));
}

#[test]
fn a_autorizacao_vale_so_para_o_que_foi_mostrado() {
    let (authority, verifier) = consent_channel();
    let wanted = args(r#"{"element":"e1"}"#);
    let grant = || {
        let request = verifier.request(send_target(), ToolName::Click, wanted.clone());
        authority.approve(request).unwrap()
    };
    let target = send_target();
    let result = grant().redeem(&verifier, &target, ToolName::Click, &wanted);
    assert_eq!(result, Ok(()));
    let result = grant().redeem(&verifier, &target, ToolName::Drag, &wanted);
    assert_eq!(result, Err(AuthorizationMismatch::Tool));
    let other = args(r#"{"element":"e2"}"#);
    let result = grant().redeem(&verifier, &target, ToolName::Click, &other);
    assert_eq!(result, Err(AuthorizationMismatch::Arguments));
    // O mesmo ID com outro rótulo é outro alvo.
    let renamed = snapshot(5, vec![node(1, Role::Button, "Excluir")]);
    let other = VerifiedTarget::verify(&element(5, 1), Some(&renamed), &live()).unwrap();
    let result = grant().redeem(&verifier, &other, ToolName::Click, &wanted);
    assert_eq!(result, Err(AuthorizationMismatch::Target));
}

#[test]
fn consentimento_de_outra_origem_nao_vale() {
    let (authority, verifier) = consent_channel();
    let (other_authority, other_verifier) = consent_channel();
    let ask = || verifier.request(send_target(), ToolName::Click, args("{}"));
    assert!(other_authority.approve(ask()).is_err());
    let grant = authority.approve(ask()).unwrap();
    let result = grant.redeem(
        &other_verifier,
        &send_target(),
        ToolName::Click,
        &args("{}"),
    );
    assert_eq!(result, Err(AuthorizationMismatch::Origin));
}

#[test]
fn a_ordem_dos_pedidos_e_a_de_abertura_e_nao_a_de_aprovacao() {
    let (authority, verifier) = consent_channel();
    let ask = || verifier.request(send_target(), ToolName::Click, args("{}"));
    let (first, second) = (ask(), ask());
    let latest = verifier.latest();
    let second = authority.approve(second).unwrap();
    let first = authority.approve(first).unwrap();
    assert!(first.serial() < second.serial());
    assert_eq!(second.serial(), latest);
}

#[test]
fn argumentos_iguais_tem_a_mesma_forma_canonica() {
    let spaced = args(r#" { "b" : [2, 3], "a": 1 } "#);
    assert_eq!(args(r#"{"a":1,"b":[2,3]}"#), spaced);
    assert_ne!(args(r#"{"a":[2,3]}"#), args(r#"{"a":[3,2]}"#));
    assert_ne!(args(r#"{"a":"1"}"#), args(r#"{"a":1}"#));
}

#[test]
fn argumentos_ambiguos_sao_recusados() {
    for text in [
        // Cada leitor escolheria um valor: o usuário aprovaria um e o outro rodaria.
        r#"{"to":"ana","to":"bob"}"#,
        r#"{"a":{"x":1,"x":2}}"#,
        "[1]",
        "{} {}",
        "",
        // Dois números enormes virariam o mesmo valor aproximado.
        r#"{"n":18446744073709551616}"#,
    ] {
        assert_eq!(ActionArgs::parse(text), Err(ArgsError), "{text}");
    }
}

#[test]
fn o_debug_nao_mostra_o_texto_do_usuario() {
    let (authority, verifier) = consent_channel();
    let secret = args(r#"{"text":"senha123"}"#);
    let request = verifier.request(send_target(), ToolName::TypeText, secret.clone());
    let mut debug = format!("{secret:?} {request:?}");
    debug += &format!("{:?}", authority.approve(request).unwrap());
    let leaked = debug.contains("senha123") || debug.contains("Enviar");
    assert!(!leaked, "{debug}");
}

/// Uma conversa: destinatário, mensagem, relógio, animação e o botão de enviar.
fn chat(generation: u64) -> UiSnapshot {
    let mut message = node(3, Role::TextField, "Mensagem");
    message.value = Some("oi".into());
    message.state.focused = true;
    let mut spinner = node(5, Role::Image, "");
    spinner.capabilities.clear();
    let nodes = vec![
        node(1, Role::Button, "Enviar"),
        node(2, Role::Text, "Ana"),
        message,
        node(4, Role::Text, "14:05"),
        spinner,
    ];
    snapshot(generation, nodes)
}

fn look(snapshot: &UiSnapshot) -> VerifiedTarget {
    let mut now = live();
    now.generation = Some(snapshot.generation);
    now.windows[0].title.clone_from(&snapshot.window.title);
    let spec = element(snapshot.generation.0, 1);
    VerifiedTarget::verify(&spec, Some(snapshot), &now).unwrap()
}

/// Pede sobre a tela 5, aprova e confere contra a tela 6 alterada.
fn after(change: impl FnOnce(&mut UiSnapshot)) -> Result<(), AuthorizationMismatch> {
    let (authority, verifier) = consent_channel();
    let click = args(r#"{"on":"e1"}"#);
    let request = verifier.request(look(&chat(5)), ToolName::Click, click.clone());
    let grant = authority.approve(request).unwrap();
    let mut now = chat(6);
    change(&mut now);
    grant.redeem(&verifier, &look(&now), ToolName::Click, &click)
}

#[test]
fn a_autorizacao_resiste_a_relogio_animacao_e_troca_de_foco() {
    assert_eq!(after(|_| {}), Ok(()));
    // O diálogo de consentimento tomou o foco.
    assert_eq!(after(|now| now.nodes[2].state.focused = false), Ok(()));
    assert_eq!(after(|now| now.nodes[3].name = "14:06".into()), Ok(()));
    assert_eq!(after(|now| now.nodes[4].bounds.x += 7), Ok(()));
}

#[test]
fn a_autorizacao_morre_se_o_que_a_pessoa_viu_mudou() {
    let scene = Err(AuthorizationMismatch::Surroundings);
    // Outro destinatário, outra mensagem, anexo novo, outra conversa.
    assert_eq!(after(|now| now.nodes[1].name = "Bia".into()), scene);
    let edited = after(|now| now.nodes[2].value = Some("adeus".into()));
    assert_eq!(edited, scene);
    let attached = after(|now| {
        let mut thumbnail = node(6, Role::Image, "");
        thumbnail.capabilities.clear();
        now.nodes.push(thumbnail);
    });
    assert_eq!(attached, scene);
    assert_eq!(after(|now| now.window.title = "Bia".into()), scene);
    assert_eq!(after(|now| now.nodes[3].name = "15:05".into()), scene);
    // O próprio botão mudou de nome, de lugar ou de estado.
    let target = Err(AuthorizationMismatch::Target);
    assert_eq!(after(|now| now.nodes[0].name = "Pagar".into()), target);
    assert_eq!(after(|now| now.nodes[0].bounds.y += 1), target);
    assert_eq!(after(|now| now.nodes[0].state.enabled = false), target);
}

#[test]
fn fechar_vale_para_o_documento_que_a_janela_mostrava() {
    let (authority, verifier) = consent_channel();
    let spec = TargetSpec::Window {
        window: window("chat.exe").identity,
    };
    let close = args(r#"{"action":"close"}"#);
    let look = |title: &str| {
        let mut now = live();
        now.windows[0].title = title.into();
        VerifiedTarget::verify(&spec, None, &now).unwrap()
    };
    let grant = || {
        let request = verifier.request(look("Rascunho"), ToolName::ControlWindow, close.clone());
        authority.approve(request).unwrap()
    };
    let redeem = |title| grant().redeem(&verifier, &look(title), ToolName::ControlWindow, &close);
    assert_eq!(redeem("Rascunho"), Ok(()));
    assert_eq!(redeem("Contrato"), Err(AuthorizationMismatch::Surroundings));
}

#[test]
fn o_alvo_so_passa_ao_retrato_novo_se_continua_igual() {
    let seen = chat(5);
    let carry = |spec: &TargetSpec, change: &dyn Fn(&mut UiSnapshot)| {
        let mut now = chat(6);
        change(&mut now);
        spec.carry_to(&seen, &now)
    };
    let send = element(5, 1);
    // O resto da tela pode mudar: o risco é avaliado de novo.
    let clock = carry(&send, &|now| now.nodes[3].name = "14:06".into());
    assert_eq!(clock, Ok(element(6, 1)));
    let stale = Err(TargetMismatch::StaleGeneration);
    let renamed = carry(&send, &|now| now.nodes[0].name = "Pagar".into());
    assert_eq!(renamed, stale);
    let moved = carry(&send, &|now| now.nodes[0].bounds.x += 1);
    assert_eq!(moved, stale);
    let swapped = carry(&send, &|now| {
        now.nodes[0].id = id(2);
        now.nodes[1].id = id(1);
    });
    assert_eq!(swapped, stale);
    assert_eq!(carry(&element(4, 1), &|_| {}), stale);
    let window_moved = carry(&send, &|now| now.window.bounds.x += 1);
    assert_eq!(window_moved, Err(TargetMismatch::WindowMoved));
    // Num ponto sem elemento, não se sabe se o lugar é o mesmo.
    assert_eq!(carry(&at(700, 500), &|_| {}), stale);
    assert!(carry(&at(20, 50), &|_| {}).is_ok());
    let focus = TargetSpec::Focus {
        window: window("chat.exe").identity,
        generation: SnapshotGeneration(5),
    };
    assert!(carry(&focus, &|_| {}).is_ok());
    assert_eq!(
        carry(&focus, &|now| now.nodes[2].state.focused = false),
        stale
    );
}

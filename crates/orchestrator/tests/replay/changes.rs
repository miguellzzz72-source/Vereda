//! A tela que muda enquanto o modelo responde ou a pessoa decide.

use std::time::Duration;

use vereda_domain::Role;
use vereda_platform::fake::FakeDesktop;
use vereda_providers::ScriptedTurn;

use crate::support::*;

const SOON: Duration = Duration::from_secs(5);

fn rename(desktop: &FakeDesktop, role: Role, name: &str) {
    desktop.edit_nodes(CHAT, |nodes| {
        for node in nodes.iter_mut().filter(|n| n.role == role) {
            name.clone_into(&mut node.name);
        }
    });
}

/// O passo só chega depois da pausa em que o teste mexe na tela.
fn late(element: u32) -> ScriptedTurn {
    paused(r#"{"steps":["#, &format!("{}]}}", click(element)))
}

#[tokio::test(start_paused = true)]
async fn mudanca_em_volta_do_alvo_nao_custa_outra_pergunta_ao_modelo() {
    let mut world = play([late(BOLD), done("ok")]);
    let desktop = world.desktop.clone();
    let change = move |_: &_| rename(&desktop, Role::Text, "Digitando");
    world.run_while("teste", SOON, change).await;
    assert_eq!(world.presses(BOLD), 1);
    assert_eq!(world.turns().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn alvo_que_mudou_desde_que_o_modelo_o_viu_nao_e_acionado() {
    let mut world = play([late(BOLD), done("ok")]);
    let desktop = world.desktop.clone();
    let change = move |_: &_| rename(&desktop, Role::Button, "Itálico");
    world.run_while("teste", SOON, change).await;
    assert_eq!(world.presses(BOLD), 0);
    assert!(world.heard(1).contains("não rodou"));
}

#[tokio::test(start_paused = true)]
async fn se_a_conversa_muda_durante_a_pergunta_a_pessoa_e_perguntada_de_novo() {
    let setup = Setup {
        meanwhile: Box::new(|desktop, count| {
            if count == 1 {
                rename(desktop, Role::Text, "Agora com o Bruno");
            }
        }),
        ..Setup::answering([Answer::Yes, Answer::No])
    };
    let mut world = setup.play([reply(steps(&[click(SEND)])), done("ok")]);
    world.session.run("envie").await;
    assert_eq!(world.person.seen().len(), 2);
    assert_eq!(world.presses(SEND), 0);
}

#[tokio::test(start_paused = true)]
async fn enviar_de_novo_o_que_ja_foi_enviado_pergunta_outra_vez() {
    let send = || reply(steps(&[click(SEND)]));
    let script = [send(), send(), done("ok")];
    let mut world = Setup::answering([Answer::Yes, Answer::No]).play(script);
    world.session.run("envie").await;
    assert_eq!(world.presses(SEND), 1);
    assert_eq!(world.person.seen().len(), 2);
}

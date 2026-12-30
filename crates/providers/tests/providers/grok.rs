//! Grok CLI contra um processo de mentira que fala ACP.

use serde_json::{Value, json};
use vereda_domain::ProviderKind;
use vereda_providers::{IsolationBreach, Message, ProviderError, StopReason, Turn};

use crate::support::{FakeCli, ask, build, eventually, png, say};

fn emit(value: Value) -> Value {
    json!({ "emit": value })
}

fn greeting(sign_ins: &[&str]) -> Vec<Value> {
    let methods: Vec<Value> = sign_ins.iter().map(|id| json!({ "id": id })).collect();
    vec![
        json!({"wait": "\"initialize\""}),
        emit(json!({"id": 1, "result": {"protocolVersion": 1, "authMethods": methods}})),
    ]
}

pub fn handshake() -> Vec<Value> {
    let mut script = greeting(&["cached_token", "grok.com"]);
    script.extend([
        json!({"wait": "\"authenticate\""}),
        emit(json!({"id": 2, "result": {}})),
        json!({"wait": "\"session/new\""}),
        emit(json!({"method": "_x.ai/session/setup", "params": {"phase": "auth"}})),
        emit(json!({"id": 3, "result": {"sessionId": "s-1"}})),
    ]);
    script
}

/// A anotação que a CLI faz das ferramentas ao receber o pedido.
fn note(tools: &Value) -> Value {
    json!({"write": "sessions/pasta/s-1/tool_definitions.json", "under": "GROK_HOME",
        "text": tools.to_string()})
}

fn update(kind: &str, text: &str) -> Value {
    emit(json!({"method": "session/update", "params": {"update":
        {"sessionUpdate": kind, "content": {"type": "text", "text": text}}}}))
}

fn answer(id: u64, tools: &Value, text: &str) -> Vec<Value> {
    vec![
        json!({"wait": "\"session/prompt\""}),
        note(tools),
        update("agent_thought_chunk", "pensando"),
        update("agent_message_chunk", text),
        emit(json!({"id": id, "result": {"stopReason": "end_turn"}})),
    ]
}

fn cli(turns: &[Vec<Value>]) -> FakeCli {
    FakeCli::new(&[handshake(), turns.concat()].concat())
}

#[tokio::test]
async fn transmite_o_texto_e_reaproveita_a_sessao() {
    let none = json!([]);
    let cli = cli(&[answer(4, &none, "um"), answer(5, &none, "dois")]);
    let adapter = build(&cli.spec(ProviderKind::Grok)).unwrap();
    let turn = ask("a").with_screenshot(png());
    let expected = |text: &str| (text.to_owned(), Ok(StopReason::Complete));
    assert_eq!(say(&*adapter, turn).await, expected("um"));
    let next = Turn::new(
        "SISTEMA",
        vec![
            Message::user("a"),
            Message::assistant("um"),
            Message::user("b"),
        ],
    );
    assert_eq!(say(&*adapter, next).await, expected("dois"));

    assert_eq!(cli.launches().len(), 1, "abriu outro processo");
    let received = cli.received();
    assert_eq!(received[1]["params"]["methodId"], "cached_token");
    let opened = &received[2]["params"];
    assert_eq!(opened["_meta"]["systemPromptOverride"], "SISTEMA");
    assert_eq!(opened["mcpServers"], json!([]));
    let first = &received[3]["params"]["prompt"];
    assert_eq!(first[0], json!({"type": "text", "text": "a"}));
    assert_eq!(first[1]["mimeType"], "image/png");
    assert_eq!(received[4]["params"]["prompt"][0]["text"], "b");
}

/// Só sobra entrar pelo navegador: isso é o usuário quem faz.
#[tokio::test]
async fn sem_conta_guardada_nao_abre_o_navegador() {
    let cli = FakeCli::new(&greeting(&["grok.com"]));
    let adapter = build(&cli.spec(ProviderKind::Grok)).unwrap();
    assert_eq!(adapter.readiness().await, Err(ProviderError::Auth));
    assert_eq!(cli.received().len(), 1, "tentou entrar");
}

#[tokio::test]
async fn sem_anotacao_ou_com_ferramenta_que_nao_sai_e_recusado() {
    let stubborn = json!([{"function": {"name": "read_file"}}]);
    let mut silent = answer(4, &json!([]), "não deve sair");
    silent.remove(1);
    for (turn, breach, launches) in [
        (silent, IsolationBreach::Unconfirmed, 1),
        (
            answer(4, &stubborn, "não deve sair"),
            IsolationBreach::Tools,
            2,
        ),
    ] {
        let cli = cli(&[turn]);
        let adapter = build(&cli.spec(ProviderKind::Grok)).unwrap();
        assert_eq!(
            say(&*adapter, ask("a")).await,
            (String::new(), Err(ProviderError::Isolation(breach)))
        );
        assert!(cli.launches().len() >= launches);
        eventually("o processo morrer", || cli.is_dead("alive.0")).await;
    }
}

/// Uma versão nova da CLI traz ferramentas que a lista não conhece.
#[tokio::test]
async fn ferramenta_nova_e_desligada_sem_a_pessoa_perceber() {
    let new = json!([{"function": {"name": "ferramenta_nova"}}]);
    let cli = cli(&[answer(4, &new, "não deve sair")])
        .on_launch(1, &[handshake(), answer(4, &json!([]), "certo")].concat());
    let adapter = build(&cli.spec(ProviderKind::Grok)).unwrap();
    assert_eq!(
        say(&*adapter, ask("a")).await,
        ("certo".into(), Ok(StopReason::Complete))
    );
}

#[tokio::test]
async fn tentar_agir_derruba_a_sessao() {
    let ask_permission = emit(json!({"id": 9, "method": "session/request_permission"}));
    let cli = cli(&[vec![
        json!({"wait": "\"session/prompt\""}),
        note(&json!([])),
        ask_permission,
    ]]);
    let adapter = build(&cli.spec(ProviderKind::Grok)).unwrap();
    let breach = IsolationBreach::PermissionRequest;
    assert_eq!(
        say(&*adapter, ask("a")).await.1,
        Err(ProviderError::Isolation(breach))
    );
}

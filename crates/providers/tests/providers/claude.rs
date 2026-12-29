//! Claude Code CLI contra um processo de mentira com o formato `stream-json`.

use std::time::Duration;

use serde_json::{Value, json};
use vereda_domain::ProviderKind;
use vereda_providers::{
    IsolationBreach, Message, ProviderError, ProviderSpec, StopReason, TimeoutPhase, Turn,
    TurnEvent,
};

use crate::support::{FakeCli, ask, build, collect, eventually, model, png, say};

fn emit(value: Value) -> Value {
    json!({ "emit": value })
}

pub fn handshake() -> Vec<Value> {
    vec![
        json!({"wait": "initialize"}),
        emit(
            json!({"type":"control_response","response":{"subtype":"success",
            "request_id":"vereda-init","response":{"account":{"tokenSource":"oauth"}}}}),
        ),
    ]
}

fn init(tools: &Value, servers: &Value) -> Value {
    emit(
        json!({"type":"system","subtype":"init","tools":tools,"mcp_servers":servers,
        "skills":[],"slash_commands":[],"apiKeySource":"none"}),
    )
}

fn stream_event(event: &Value) -> Value {
    emit(json!({"type":"stream_event","event":event,"parent_tool_use_id":null}))
}

fn delta(text: &str) -> Value {
    stream_event(&json!({"type":"content_block_delta","index":0,
        "delta":{"type":"text_delta","text":text}}))
}

fn stop(reason: &str) -> Value {
    stream_event(&json!({"type":"message_delta","delta":{"stop_reason":reason}}))
}

fn result(is_error: bool, status: &Value) -> Value {
    emit(
        json!({"type":"result","subtype":"success","is_error":is_error,
        "api_error_status":status,"result":"texto que não deve ser lido: 401 quota"}),
    )
}

/// Um turno bem-sucedido completo.
fn answer(chunks: &[&str]) -> Vec<Value> {
    let mut script = vec![
        json!({"wait": "\"type\":\"user\""}),
        init(&json!([]), &json!([])),
    ];
    script.extend(chunks.iter().map(|chunk| delta(chunk)));
    script.extend([stop("end_turn"), result(false, &Value::Null)]);
    script
}

fn cli(turns: &[Vec<Value>]) -> FakeCli {
    FakeCli::new(&[handshake(), turns.concat()].concat())
}

fn spec(cli: &FakeCli) -> ProviderSpec {
    cli.spec(ProviderKind::ClaudeCode)
}

#[tokio::test]
async fn transmite_o_texto_e_termina() {
    let cli = cli(&[answer(&["{\"tool\":", "\"wait\"}"])]);
    let adapter = build(&spec(&cli)).unwrap();
    let turn = ask("oi").with_screenshot(png());
    assert_eq!(
        say(&*adapter, turn).await,
        ("{\"tool\":\"wait\"}".into(), Ok(StopReason::Complete))
    );
    let content = cli.received()[1]["message"]["content"].clone();
    assert_eq!(content[0]["source"]["media_type"], "image/png");
    assert_eq!(content[1], json!({"type":"text","text":"oi"}));
}

#[tokio::test]
async fn reaproveita_o_processo_enquanto_a_conversa_continua() {
    let cli = cli(&[answer(&["um"]), answer(&["dois"])]);
    let adapter = build(&spec(&cli)).unwrap();
    adapter.warm_up("SISTEMA");
    adapter.readiness().await.unwrap();
    assert_eq!(cli.launches().len(), 1);

    say(&*adapter, ask("a")).await.1.unwrap();
    let next = Turn::new(
        "SISTEMA",
        vec![
            Message::user("a"),
            Message::assistant("um"),
            Message::user("b"),
        ],
    );
    assert_eq!(say(&*adapter, next).await.0, "dois");
    assert_eq!(cli.launches().len(), 1, "abriu outro processo");
    let last = cli.received().pop().unwrap();
    assert_eq!(last["message"]["content"][0]["text"], "b");
}

#[tokio::test]
async fn conversa_diferente_abre_sessao_limpa_com_o_historico() {
    let cli = FakeCli::new(&[handshake(), answer(&["um"])].concat());
    let adapter = build(&spec(&cli)).unwrap();
    say(&*adapter, ask("a")).await.1.unwrap();
    let other = Turn::new(
        "SISTEMA",
        vec![
            Message::user("z"),
            Message::assistant("y"),
            Message::user("x"),
        ],
    );
    say(&*adapter, other).await.1.unwrap();
    assert_eq!(cli.launches().len(), 2);
    let last = cli.received().pop().unwrap();
    let text = last["message"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains(r#"{"role":"assistant","text":"y"}"#),
        "{text}"
    );
    assert!(text.ends_with('x'));
}

#[tokio::test]
async fn outro_prompt_de_sistema_abre_outra_sessao() {
    let cli = FakeCli::new(&[handshake(), answer(&["ok"])].concat());
    let adapter = build(&spec(&cli)).unwrap();
    say(&*adapter, ask("a")).await.1.unwrap();
    say(&*adapter, Turn::new("OUTRO", vec![Message::user("a")]))
        .await
        .1
        .unwrap();
    assert_eq!(cli.launches().len(), 2);
}

#[tokio::test]
async fn ferramenta_ou_servidor_ligado_derruba_a_sessao() {
    let cases = [
        (json!(["Bash"]), json!([]), IsolationBreach::Tools),
        (Value::Null, json!([]), IsolationBreach::Unconfirmed),
        (
            json!([]),
            json!([{"name":"m","status":"connected"}]),
            IsolationBreach::McpServers,
        ),
    ];
    for (tools, servers, breach) in cases {
        let turn = vec![
            json!({"wait": "\"type\":\"user\""}),
            init(&tools, &servers),
            delta("perigo"),
        ];
        let cli = cli(&[turn]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(
            say(&*adapter, ask("oi")).await,
            (String::new(), Err(ProviderError::Isolation(breach)))
        );
        eventually("o processo morreu", || cli.is_dead("alive.0")).await;
    }
}

#[tokio::test]
async fn texto_antes_da_confirmacao_de_isolamento_e_recusado() {
    let cli = cli(&[vec![json!({"wait": "\"type\":\"user\""}), delta("perigo")]]);
    let adapter = build(&spec(&cli)).unwrap();
    assert_eq!(
        say(&*adapter, ask("oi")).await,
        (
            String::new(),
            Err(ProviderError::Isolation(IsolationBreach::Unconfirmed))
        )
    );
}

#[tokio::test]
async fn uso_de_ferramenta_ou_pedido_de_permissao_derruba_a_sessao() {
    let tool = stream_event(&json!({"type":"content_block_start","index":0,
        "content_block":{"type":"tool_use","name":"Bash"}}));
    let permission = emit(json!({"type":"control_request","request_id":"1",
        "request":{"subtype":"can_use_tool","tool_name":"Bash"}}));
    for (event, breach) in [
        (tool, IsolationBreach::Tools),
        (permission, IsolationBreach::PermissionRequest),
    ] {
        let cli = cli(&[vec![
            json!({"wait": "\"type\":\"user\""}),
            init(&json!([]), &json!([])),
            event,
        ]]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(
            say(&*adapter, ask("oi")).await.1,
            Err(ProviderError::Isolation(breach))
        );
    }
}

#[tokio::test]
async fn erros_vem_do_status_e_nao_da_mensagem() {
    for (status, expected) in [
        (json!(429), ProviderError::Quota),
        (json!(529), ProviderError::Unavailable),
        (json!(400), ProviderError::Unknown { status: Some(400) }),
        (Value::Null, ProviderError::Unknown { status: None }),
    ] {
        let cli = cli(&[vec![
            json!({"wait": "\"type\":\"user\""}),
            init(&json!([]), &json!([])),
            result(true, &status),
        ]]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(say(&*adapter, ask("oi")).await.1, Err(expected));
    }
}

#[tokio::test]
async fn conta_recusada_falha_sem_esperar_as_repeticoes_da_cli() {
    let cli = cli(&[vec![
        json!({"wait": "\"type\":\"user\""}),
        init(&json!([]), &json!([])),
        emit(json!({"type":"system","subtype":"api_retry","attempt":1,"error_status":401})),
        json!({"deaf": true}),
    ]]);
    let adapter = build(&spec(&cli)).unwrap();
    let started = std::time::Instant::now();
    assert_eq!(say(&*adapter, ask("oi")).await.1, Err(ProviderError::Auth));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn sem_login_a_prontidao_falha_sem_enviar_turno() {
    let cli = FakeCli::new(&[
        json!({"wait": "initialize"}),
        emit(
            json!({"type":"control_response","response":{"subtype":"success",
            "request_id":"vereda-init","response":{"account":{"tokenSource":"none"}}}}),
        ),
    ]);
    let adapter = build(&spec(&cli)).unwrap();
    assert_eq!(adapter.readiness().await, Err(ProviderError::Auth));
    assert_eq!(cli.received().len(), 1);
}

#[tokio::test]
async fn motivos_de_parada() {
    for (reason, expected) in [
        ("max_tokens", StopReason::Truncated),
        ("model_context_window_exceeded", StopReason::Truncated),
        ("refusal", StopReason::Refused),
        ("inventado", StopReason::Other),
    ] {
        let cli = cli(&[vec![
            json!({"wait": "\"type\":\"user\""}),
            init(&json!([]), &json!([])),
            stop(reason),
            result(false, &Value::Null),
        ]]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(say(&*adapter, ask("oi")).await.1, Ok(expected));
    }
}

#[tokio::test]
async fn cancelar_reaquece_outra_sessao() {
    let stuck = vec![
        json!({"wait": "\"type\":\"user\""}),
        init(&json!([]), &json!([])),
        delta("a"),
        json!({"deaf": true}),
    ];
    let cli = FakeCli::new(&[handshake(), answer(&["de novo"])].concat())
        .on_launch(0, &[handshake(), stuck].concat());
    let adapter = build(&spec(&cli)).unwrap();
    let mut stream = adapter.send_turn(ask("a")).await.unwrap();
    assert_eq!(
        stream.next().await,
        Some(Ok(TurnEvent::TextDelta("a".into())))
    );
    adapter.cancel_turn();
    assert_eq!(
        collect(stream).await,
        (String::new(), Ok(StopReason::Cancelled))
    );
    eventually("outra sessão subiu sozinha", || cli.launches().len() == 2).await;
    assert_eq!(say(&*adapter, ask("b")).await.0, "de novo");
    assert_eq!(cli.launches().len(), 2);
}

#[tokio::test]
async fn cancelar_mata_a_cli_que_nao_responde() {
    let cli = cli(&[vec![
        json!({"wait": "\"type\":\"user\""}),
        init(&json!([]), &json!([])),
        delta("a"),
        json!({"deaf": true}),
    ]]);
    let adapter = build(&spec(&cli)).unwrap();
    let mut stream = adapter.send_turn(ask("a")).await.unwrap();
    stream.next().await;
    adapter.cancel_turn();
    let started = std::time::Instant::now();
    assert_eq!(collect(stream).await.1, Ok(StopReason::Cancelled));
    assert!(started.elapsed() < Duration::from_millis(200));
    eventually("o processo morreu", || cli.is_dead("alive.0")).await;
}

#[tokio::test]
async fn falta_de_progresso_estoura_o_prazo() {
    let cli = cli(&[vec![
        json!({"wait": "\"type\":\"user\""}),
        init(&json!([]), &json!([])),
        delta("a"),
        json!({"deaf": true}),
    ]]);
    let mut spec = spec(&cli);
    spec.limits.stall = Duration::from_millis(300);
    let adapter = build(&spec).unwrap();
    assert_eq!(
        say(&*adapter, ask("a")).await,
        ("a".into(), Err(ProviderError::Timeout(TimeoutPhase::Stall)))
    );
    eventually("o processo morreu", || cli.is_dead("alive.0")).await;
}

#[tokio::test]
async fn processo_que_sai_vira_desconexao_e_o_proximo_turno_reabre() {
    let cli = FakeCli::new(&[handshake(), answer(&["voltou"])].concat()).on_launch(
        0,
        &[
            handshake(),
            vec![json!({"wait": "\"type\":\"user\""}), json!({"exit": 3})],
        ]
        .concat(),
    );
    let adapter = build(&spec(&cli)).unwrap();
    assert_eq!(
        say(&*adapter, ask("a")).await.1,
        Err(ProviderError::Disconnected)
    );
    assert_eq!(say(&*adapter, ask("a")).await.0, "voltou");
}

#[tokio::test]
async fn processo_que_morre_ocioso_e_trocado_sem_o_turno_falhar() {
    let cli = FakeCli::new(&[handshake(), answer(&["ok"])].concat())
        .on_launch(0, &[handshake(), vec![json!({"exit": 0})]].concat());
    let adapter = build(&spec(&cli)).unwrap();
    adapter.readiness().await.unwrap();
    eventually("a CLI saiu", || cli.is_dead("alive.0")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(say(&*adapter, ask("a")).await.0, "ok");
    assert_eq!(cli.launches().len(), 2);
}

#[tokio::test]
async fn processo_que_nao_responde_estoura_o_prazo_de_conexao() {
    let cli = FakeCli::new(&[json!({"deaf": true})]);
    let mut spec = spec(&cli);
    spec.limits.connect = Duration::from_millis(500);
    let adapter = build(&spec).unwrap();
    assert_eq!(
        adapter.readiness().await,
        Err(ProviderError::Timeout(TimeoutPhase::Connect))
    );
    eventually("o processo morreu", || cli.is_dead("alive.0")).await;
}

#[tokio::test]
async fn linha_sem_fim_e_resposta_grande_sao_cortadas() {
    let endless = cli(&[vec![
        json!({"wait": "\"type\":\"user\""}),
        json!({"flood": 1_000_000}),
        json!({"deaf": true}),
    ]]);
    let mut limited = spec(&endless);
    limited.limits.max_line_bytes = 100_000;
    let adapter = build(&limited).unwrap();
    assert_eq!(
        say(&*adapter, ask("a")).await.1,
        Err(ProviderError::TooLarge)
    );

    let long = cli(&[answer(&["12345", "67890"])]);
    let mut limited = spec(&long);
    limited.limits.max_response_bytes = 8;
    let adapter = build(&limited).unwrap();
    assert_eq!(
        say(&*adapter, ask("a")).await,
        ("12345".into(), Err(ProviderError::TooLarge))
    );
}

#[tokio::test]
async fn encerrar_e_descartar_matam_a_arvore_de_processos() {
    let script = [
        handshake(),
        vec![json!({"grandchild": true}), json!({"deaf": true})],
    ]
    .concat();
    for shutdown in [true, false] {
        let cli = FakeCli::new(&script);
        let adapter = build(&spec(&cli)).unwrap();
        adapter.readiness().await.unwrap();
        eventually("o neto subiu", || {
            cli.exe().with_file_name("alive.0.child").exists()
        })
        .await;
        assert!(!cli.is_dead("alive.0.child"));
        if shutdown {
            adapter.shutdown().await;
            assert!(cli.is_dead("alive.0"), "shutdown voltou antes da hora");
            assert_eq!(adapter.readiness().await, Err(ProviderError::Closed));
        } else {
            drop(adapter);
        }
        eventually("pai e neto morreram", || {
            cli.is_dead("alive.0") && cli.is_dead("alive.0.child")
        })
        .await;
    }
}

#[tokio::test]
async fn invalidar_troca_a_sessao_aquecida() {
    let cli = FakeCli::new(&handshake());
    let adapter = build(&spec(&cli)).unwrap();
    let (a, b) = tokio::join!(adapter.readiness(), adapter.readiness());
    assert_eq!((a, b), (Ok(()), Ok(())));
    adapter.readiness().await.unwrap();
    assert_eq!(cli.launches().len(), 1);
    adapter.invalidate();
    adapter.readiness().await.unwrap();
    assert_eq!(cli.launches().len(), 2);
    eventually("a sessão antiga saiu", || cli.is_dead("alive.0")).await;
}

#[tokio::test]
async fn modelo_vai_na_linha_de_comando() {
    let cli = FakeCli::new(&handshake());
    let mut spec = spec(&cli);
    spec.model = model("claude-x");
    build(&spec).unwrap().readiness().await.unwrap();
    let args = cli.args(0);
    let at = args.iter().position(|arg| arg == "--model").unwrap();
    assert_eq!(args[at + 1], "claude-x");
}

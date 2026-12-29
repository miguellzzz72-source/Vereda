//! Codex CLI contra um processo de mentira que fala o protocolo do `app-server`.

use serde_json::{Value, json};
use vereda_domain::ProviderKind;
use vereda_providers::{
    IsolationBreach, Message, ProviderError, ProviderSpec, StopReason, Turn, TurnEvent,
};

use crate::support::{FakeCli, ask, build, collect, model, png, say};

fn emit(value: Value) -> Value {
    json!({ "emit": value })
}

fn wait(method: &str) -> Value {
    json!({ "wait": format!("\"method\":\"{method}\"") })
}

fn thread_result(id: u64, changes: &Value) -> Value {
    let mut result = json!({"thread":{"id":"t1","environments":[]},"model":"gpt-a",
        "instructionSources":[],"sandbox":{"type":"readOnly","networkAccess":false}});
    for (key, value) in changes.as_object().unwrap() {
        result[key] = value.clone();
    }
    emit(json!({"id":id,"result":result}))
}

pub fn handshake_with(account: &Value, thread: &Value) -> Vec<Value> {
    vec![
        wait("initialize"),
        emit(json!({"id":1,"result":{"userAgent":"x"}})),
        wait("account/read"),
        emit(json!({"id":2,"result":account})),
        wait("config/read"),
        emit(json!({"id":3,"result":{"config":{"mcp_servers":
            {"meu.servidor":{"command":"cmd","env":{"SEGREDO":"x"}}}}}})),
        wait("thread/start"),
        thread_result(4, thread),
    ]
}

pub fn handshake() -> Vec<Value> {
    handshake_with(
        &json!({"account":{"type":"chatgpt"},"requiresOpenaiAuth":true}),
        &json!({}),
    )
}

fn notify(method: &str, mut params: Value) -> Value {
    params["threadId"] = json!("t1");
    emit(json!({"method":method,"params":params}))
}

fn started(id: u64) -> Vec<Value> {
    vec![
        wait("turn/start"),
        emit(json!({"id":id,"result":{"turn":{"id":"u1","status":"inProgress"}}})),
    ]
}

fn item(kind: &str, id: &str, phase: &Value) -> Value {
    notify(
        "item/started",
        json!({"turnId":"u1","item":{"type":kind,"id":id,"phase":phase}}),
    )
}

fn delta(id: &str, text: &str) -> Value {
    notify(
        "item/agentMessage/delta",
        json!({"turnId":"u1","itemId":id,"delta":text}),
    )
}

fn completed(status: &str, error: &Value) -> Value {
    notify(
        "turn/completed",
        json!({"turn":{"id":"u1","status":status,"error":error}}),
    )
}

fn answer(id: u64, text: &str) -> Vec<Value> {
    let mut script = started(id);
    script.extend([
        item("userMessage", "m0", &Value::Null),
        item("agentMessage", "m1", &Value::Null),
        delta("m1", text),
        completed("completed", &Value::Null),
    ]);
    script
}

fn cli(script: &[Vec<Value>]) -> FakeCli {
    let cli = FakeCli::new(&script.concat());
    let catalog = json!({"models":[{"slug":"gpt-a","tool_mode":"code_mode_only",
        "apply_patch_tool_type":"freeform","experimental_supported_tools":["clock"],
        "multi_agent_version":"v2","supports_search_tool":true,"shell_type":"unified_exec",
        "node_repl_disabled":false,"context_window":272_000}]});
    cli.write("catalog.json", &catalog.to_string());
    cli
}

fn spec(cli: &FakeCli) -> ProviderSpec {
    ProviderSpec {
        model: model("gpt-a"),
        ..cli.spec(ProviderKind::Codex)
    }
}

fn sent(cli: &FakeCli, method: &str) -> Vec<Value> {
    let mut messages = cli.received();
    messages.retain(|message| message["method"] == method);
    messages
}

#[tokio::test]
async fn transmite_o_texto_e_reaproveita_a_thread() {
    let cli = cli(&[handshake(), answer(5, "um"), answer(6, "dois")]);
    let adapter = build(&spec(&cli)).unwrap();
    let first = ask("a").with_screenshot(png());
    assert_eq!(
        say(&*adapter, first).await,
        ("um".into(), Ok(StopReason::Complete))
    );
    let next = Turn::new(
        "SISTEMA",
        vec![
            Message::user("a"),
            Message::assistant("um"),
            Message::user("b"),
        ],
    );
    assert_eq!(say(&*adapter, next).await.0, "dois");
    assert_eq!(sent(&cli, "thread/start").len(), 1);
    let turns = sent(&cli, "turn/start");
    let input = &turns[0]["params"]["input"];
    assert!(
        input[0]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert_eq!(input[1]["text"], "a");
    assert_eq!(turns[0]["params"]["environments"], json!([]));
    assert_eq!(turns[1]["params"]["input"][0]["text"], "b");
}

#[tokio::test]
async fn thread_nasce_sem_ferramentas_nem_ajustes_do_usuario() {
    let cli = cli(&[handshake()]);
    build(&spec(&cli)).unwrap().readiness().await.unwrap();
    let params = sent(&cli, "thread/start")[0]["params"].clone();
    assert_eq!(params["environments"], json!([]));
    assert_eq!(params["ephemeral"], true);
    assert_eq!(params["sandbox"], "read-only");
    assert_eq!(params["approvalPolicy"], "never");
    let config = &params["config"];
    assert_eq!(
        config["mcp_servers"],
        json!({"meu.servidor":{"enabled":false}})
    );
    assert_eq!(config["notify"], json!([]));
    assert_eq!(config["web_search"], "disabled");
    assert_eq!(config["project_doc_max_bytes"], 0);
    assert_eq!(config["skills"]["include_instructions"], false);
    assert_eq!(
        config["tools"]["experimental_request_user_input"]["enabled"],
        false
    );
}

#[tokio::test]
async fn conversa_nova_abre_outra_thread_no_mesmo_processo() {
    let cli = cli(&[
        handshake(),
        answer(5, "um"),
        vec![wait("thread/start"), thread_result(6, &json!({}))],
        answer(7, "dois"),
    ]);
    let adapter = build(&spec(&cli)).unwrap();
    say(&*adapter, ask("a")).await.1.unwrap();
    let other = Turn::new("OUTRO", vec![Message::user("z")]);
    assert_eq!(say(&*adapter, other).await.0, "dois");
    assert_eq!(cli.launches().len(), 1);
    assert_eq!(
        sent(&cli, "thread/start")[1]["params"]["baseInstructions"],
        "OUTRO"
    );
}

#[tokio::test]
async fn thread_sem_isolamento_confirmado_e_recusada() {
    let account = json!({"account":{"type":"apiKey"},"requiresOpenaiAuth":true});
    for (changes, breach) in [
        (
            json!({"instructionSources":["C:/x/AGENTS.md"]}),
            IsolationBreach::UserContext,
        ),
        (
            json!({"instructionSources":null}),
            IsolationBreach::Unconfirmed,
        ),
        (
            json!({"thread":{"id":"t1","environments":[{"id":"local"}]}}),
            IsolationBreach::Tools,
        ),
        (
            json!({"model":"fora-do-catalogo"}),
            IsolationBreach::Unconfirmed,
        ),
        (
            json!({"sandbox":{"type":"workspaceWrite"}}),
            IsolationBreach::Unconfirmed,
        ),
    ] {
        let cli = cli(&[handshake_with(&account, &changes)]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(
            adapter.readiness().await,
            Err(ProviderError::Isolation(breach)),
            "{changes}"
        );
    }
}

#[tokio::test]
async fn sinais_de_acao_derrubam_a_sessao() {
    let request = emit(
        json!({"id":0,"method":"item/commandExecution/requestApproval",
        "params":{"threadId":"t1"}}),
    );
    let server = notify("mcpServer/startupStatus/updated", json!({"name":"m"}));
    for (event, breach) in [
        (
            item("commandExecution", "c", &Value::Null),
            IsolationBreach::Tools,
        ),
        (request, IsolationBreach::PermissionRequest),
        (server, IsolationBreach::McpServers),
        (
            notify("hook/started", json!({})),
            IsolationBreach::UserContext,
        ),
    ] {
        let cli = cli(&[handshake(), started(5), vec![event]]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(
            say(&*adapter, ask("a")).await.1,
            Err(ProviderError::Isolation(breach))
        );
    }
}

#[tokio::test]
async fn sem_conta_a_prontidao_falha() {
    let cli = cli(&[handshake_with(
        &json!({"account":null,"requiresOpenaiAuth":true}),
        &json!({}),
    )]);
    let adapter = build(&spec(&cli)).unwrap();
    assert_eq!(adapter.readiness().await, Err(ProviderError::Auth));
    assert!(sent(&cli, "thread/start").is_empty());
}

#[tokio::test]
async fn modelo_fora_do_catalogo_nem_abre_o_processo() {
    let cli = cli(&[handshake()]);
    let mut spec = spec(&cli);
    spec.model = model("gpt-desconhecido");
    let adapter = build(&spec).unwrap();
    assert!(matches!(
        adapter.readiness().await,
        Err(ProviderError::InvalidConfig(_))
    ));
    assert!(cli.launches().is_empty());
}

#[tokio::test]
async fn erros_vem_do_campo_estruturado() {
    let http = |status: u16| json!({"responseStreamDisconnected":{"httpStatusCode":status}});
    for (info, expected) in [
        (json!("usageLimitExceeded"), ProviderError::Quota),
        (json!("unauthorized"), ProviderError::Auth),
        (json!("serverOverloaded"), ProviderError::Unavailable),
        (http(401), ProviderError::Auth),
        (http(503), ProviderError::Unavailable),
        (Value::Null, ProviderError::Unknown { status: None }),
        (json!("other"), ProviderError::Unknown { status: None }),
    ] {
        let error = json!({"message":"401 quota timeout","codexErrorInfo":info});
        let cli = cli(&[handshake(), started(5), vec![completed("failed", &error)]]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(say(&*adapter, ask("a")).await.1, Err(expected));
    }
}

#[tokio::test]
async fn conta_recusada_falha_sem_esperar_as_repeticoes() {
    let error = notify(
        "error",
        json!({"turnId":"u1","willRetry":true,"error":{"message":"Reconnecting",
            "codexErrorInfo":{"responseStreamDisconnected":{"httpStatusCode":401}}}}),
    );
    let cli = cli(&[handshake(), started(5), vec![error, json!({"deaf":true})]]);
    let adapter = build(&spec(&cli)).unwrap();
    assert_eq!(say(&*adapter, ask("a")).await.1, Err(ProviderError::Auth));
}

#[tokio::test]
async fn comentario_do_modelo_nao_entra_na_resposta() {
    let mut turn = started(5);
    turn.extend([
        item("agentMessage", "c", &json!("commentary")),
        delta("c", "vou pensar"),
        item("agentMessage", "f", &json!("final_answer")),
        delta("f", "{}"),
        completed("completed", &Value::Null),
    ]);
    let cli = cli(&[handshake(), turn]);
    let adapter = build(&spec(&cli)).unwrap();
    assert_eq!(say(&*adapter, ask("a")).await.0, "{}");
}

#[tokio::test]
async fn cancelar_interrompe_pelo_protocolo() {
    let mut turn = started(5);
    turn.extend([
        item("agentMessage", "m1", &Value::Null),
        delta("m1", "a"),
        wait("turn/interrupt"),
        emit(json!({"id":6,"result":{}})),
        completed("interrupted", &Value::Null),
        wait("thread/start"),
        thread_result(7, &json!({})),
    ]);
    let cli = cli(&[handshake(), turn, answer(8, "de novo")]);
    let adapter = build(&spec(&cli)).unwrap();
    let mut stream = adapter.send_turn(ask("a")).await.unwrap();
    assert_eq!(
        stream.next().await,
        Some(Ok(TurnEvent::TextDelta("a".into())))
    );
    adapter.cancel_turn();
    assert_eq!(collect(stream).await.1, Ok(StopReason::Cancelled));
    assert_eq!(say(&*adapter, ask("b")).await.0, "de novo");
    assert_eq!(cli.launches().len(), 1);
    assert_eq!(
        sent(&cli, "turn/interrupt")[0]["params"],
        json!({"threadId":"t1","turnId":"u1"})
    );
}

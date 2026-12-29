//! OpenCode CLI: um processo de mentira anuncia o endereço e o servidor de teste responde.

use serde_json::{Value, json};
use vereda_domain::ProviderKind;
use vereda_providers::{
    IsolationBreach, Message, ProviderError, ProviderSpec, StopReason, Turn, TurnEvent,
};

use crate::http::{Part, Reply, Request, Server};
use crate::support::{FakeCli, ask, build, collect, eventually, model, png, say};

fn event(kind: &str, mut data: Value) -> Value {
    data["sessionID"] = json!("ses_1");
    json!({"type":kind,"data":data})
}

fn text(delta: &str) -> Value {
    event("session.text.delta", json!({"delta":delta}))
}

fn connected() -> Value {
    json!({"type":"server.connected","data":{}})
}

fn answer(delta: &str) -> Vec<Value> {
    vec![
        connected(),
        event("session.step.started", json!({"agent":"vereda"})),
        json!({"type":"session.text.delta","data":{"sessionID":"ses_outra","delta":"alheio"}}),
        text(delta),
        event("session.step.ended", json!({"finish":"stop"})),
        event("session.execution.succeeded", json!({})),
    ]
}

fn session(agent: &str, effect: &str) -> Reply {
    Reply::json(
        200,
        &json!({"data":{"id":"ses_1","agent":agent,"permissions":
            [{"action":"*","resource":"*","effect":effect}]}}),
    )
}

fn route(request: &Request, events: &Reply) -> Reply {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/api/info") => Reply::json(200, &json!({"version":"x"})),
        ("GET", "/api/event") => events.clone(),
        ("POST", "/api/session") => session("vereda", "deny"),
        _ => Reply::json(200, &json!({"data":{}})),
    }
}

async fn serving(events: Reply) -> (Server, FakeCli) {
    let server = Server::start(move |request| route(request, &events)).await;
    let cli = FakeCli::new(&[json!({"emit":{"url":server.url}})]);
    (server, cli)
}

fn spec(cli: &FakeCli) -> ProviderSpec {
    ProviderSpec {
        model: model("casa/modelo-x"),
        ..cli.spec(ProviderKind::OpenCode)
    }
}

fn prompts(server: &Server) -> Vec<Request> {
    let mut requests = server.posts();
    requests.retain(|request| request.path.ends_with("/prompt"));
    requests
}

#[tokio::test]
async fn transmite_so_o_texto_da_propria_sessao() {
    let (server, cli) = serving(Reply::events(&answer("ok"))).await;
    let adapter = build(&spec(&cli)).unwrap();
    let turn = ask("oi").with_screenshot(png());
    assert_eq!(
        say(&*adapter, turn).await,
        ("ok".into(), Ok(StopReason::Complete))
    );
    let body = &prompts(&server)[0].body;
    assert_eq!(body["text"], "oi");
    assert!(
        body["files"][0]["uri"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    let created = server
        .posts()
        .into_iter()
        .find(|request| request.path == "/api/session")
        .unwrap();
    assert_eq!(
        created.body["model"],
        json!({"providerID":"casa","id":"modelo-x"})
    );
    // Com título pronto, o OpenCode não gasta uma chamada ao modelo para inventar um.
    assert!(created.body["title"].is_string());
    assert_eq!(
        created.body["permissions"],
        json!([{"action":"*","resource":"*","effect":"deny"}])
    );
}

#[tokio::test]
async fn senha_e_aleatoria_e_so_viaja_no_ambiente_e_no_cabecalho() {
    let (server, cli) = serving(Reply::events(&answer("ok"))).await;
    build(&spec(&cli)).unwrap().readiness().await.unwrap();
    build(&spec(&cli)).unwrap().readiness().await.unwrap();
    let launches = cli.launches();
    let password = |n: usize| launches[n]["env"]["OPENCODE_PASSWORD"].as_str().unwrap();
    assert!(password(0).len() >= 32);
    assert_ne!(password(0), password(1));
    assert!(!cli.args(0).iter().any(|arg| arg.contains(password(0))));
    assert!(
        server
            .requests()
            .iter()
            .all(|r| r.header("authorization").unwrap().starts_with("Basic "))
    );
}

#[tokio::test]
async fn conversa_que_continua_usa_a_mesma_sessao() {
    let (server, cli) = serving(Reply::events(&answer("um"))).await;
    let adapter = build(&spec(&cli)).unwrap();
    say(&*adapter, ask("a")).await.1.unwrap();
    let next = Turn::new(
        "SISTEMA",
        vec![
            Message::user("a"),
            Message::assistant("um"),
            Message::user("b"),
        ],
    );
    say(&*adapter, next).await.1.unwrap();
    let sessions = server.posts();
    assert_eq!(
        sessions.iter().filter(|r| r.path == "/api/session").count(),
        1
    );
    assert_eq!(prompts(&server)[1].body["text"], "b");
    say(&*adapter, ask("outra conversa")).await.1.unwrap();
    assert_eq!(
        server
            .posts()
            .iter()
            .filter(|r| r.path == "/api/session")
            .count(),
        2
    );
    assert_eq!(cli.launches().len(), 1);
}

#[tokio::test]
async fn sessao_sem_isolamento_confirmado_nao_recebe_o_pedido() {
    for (agent, effect) in [("build", "deny"), ("vereda", "allow")] {
        let server = Server::start(move |request| match request.path.as_str() {
            "/api/session" => session(agent, effect),
            _ => route(request, &Reply::events(&answer("x"))),
        })
        .await;
        let cli = FakeCli::new(&[json!({"emit":{"url":server.url}})]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(
            say(&*adapter, ask("a")).await.1,
            Err(ProviderError::Isolation(IsolationBreach::Unconfirmed))
        );
        assert!(prompts(&server).is_empty());
    }
}

#[tokio::test]
async fn sinais_de_acao_derrubam_a_sessao() {
    for (signal, breach) in [
        (
            event("session.tool.called", json!({})),
            IsolationBreach::Tools,
        ),
        (
            event("session.shell.started", json!({})),
            IsolationBreach::Tools,
        ),
        (
            event("permission.asked", json!({})),
            IsolationBreach::PermissionRequest,
        ),
        (
            event("session.step.started", json!({"agent":"build"})),
            IsolationBreach::Unconfirmed,
        ),
    ] {
        let (_server, cli) = serving(Reply::events(&[connected(), signal])).await;
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(
            say(&*adapter, ask("a")).await.1,
            Err(ProviderError::Isolation(breach))
        );
        eventually("o processo morreu", || cli.is_dead("alive.0")).await;
    }
}

#[tokio::test]
async fn erros_vem_do_tipo_e_do_status() {
    for (error, expected) in [
        (json!({"type":"provider.auth"}), ProviderError::Auth),
        (json!({"type":"provider.quota"}), ProviderError::Quota),
        (
            json!({"type":"provider.unknown","status":429}),
            ProviderError::Quota,
        ),
        (
            json!({"type":"unknown","message":"401 quota"}),
            ProviderError::Unknown { status: None },
        ),
    ] {
        let failed = event("session.execution.failed", json!({"error":error}));
        let (_server, cli) = serving(Reply::events(&[connected(), failed])).await;
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(say(&*adapter, ask("a")).await.1, Err(expected));
    }
}

#[tokio::test]
async fn cancelar_interrompe_no_servidor() {
    let events = Reply::events(&[connected(), text("a")]).then(Part::Hang);
    let (server, cli) = serving(events).await;
    let adapter = build(&spec(&cli)).unwrap();
    let mut stream = adapter.send_turn(ask("a")).await.unwrap();
    assert_eq!(
        stream.next().await,
        Some(Ok(TurnEvent::TextDelta("a".into())))
    );
    adapter.cancel_turn();
    assert_eq!(collect(stream).await.1, Ok(StopReason::Cancelled));
    eventually("o servidor foi avisado", || {
        server
            .posts()
            .iter()
            .any(|r| r.path.ends_with("/interrupt"))
    })
    .await;
}

#[tokio::test]
async fn endereco_fora_da_maquina_e_recusado() {
    for url in ["http://exemplo.com:80", "https://10.0.0.1", "file:///x"] {
        let cli = FakeCli::new(&[json!({"emit":{"url":url}})]);
        let adapter = build(&spec(&cli)).unwrap();
        assert_eq!(
            adapter.readiness().await,
            Err(ProviderError::Isolation(IsolationBreach::Unconfirmed))
        );
    }
}

#[test]
fn modelo_precisa_do_provedor() {
    let cli = FakeCli::new(&[]);
    let mut spec = spec(&cli);
    spec.model = model("so-o-modelo");
    assert!(matches!(
        build(&spec).err(),
        Some(ProviderError::InvalidConfig(_))
    ));
}

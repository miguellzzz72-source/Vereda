//! APIs contra um servidor HTTP na própria máquina.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use vereda_config::ApiBaseUrl;
use vereda_domain::ProviderKind;
use vereda_providers::{
    IsolationBreach, Message, ProviderError, ProviderSpec, StopReason, TimeoutPhase, Turn,
    TurnEvent,
};

use crate::http::{Part, Reply, Server};
use crate::support::{KEY, ask, build, collect, eventually, key_id, model, png, quick_limits, say};

const APIS: [ProviderKind; 3] = [
    ProviderKind::Anthropic,
    ProviderKind::OpenAiCompatible,
    ProviderKind::Gemini,
];

fn spec(kind: ProviderKind, server: &Server) -> ProviderSpec {
    ProviderSpec {
        model: model("modelo-x"),
        base_url: Some(ApiBaseUrl::parse(&server.url).unwrap()),
        api_key: Some(key_id()),
        limits: quick_limits(),
        ..ProviderSpec::new(kind)
    }
}

fn text(kind: ProviderKind, delta: &str) -> Value {
    match kind {
        ProviderKind::Anthropic => json!({"type":"content_block_delta","index":0,
            "delta":{"type":"text_delta","text":delta}}),
        ProviderKind::Gemini => json!({"candidates":[{"content":{"role":"model",
            "parts":[{"text":"pensando","thought":true},{"text":delta}]}}]}),
        _ => json!({"choices":[{"index":0,"delta":{"content":delta},"finish_reason":null}]}),
    }
}

/// Eventos finais com o motivo de parada próprio de cada API.
fn ending(kind: ProviderKind, reason: &str) -> Vec<Part> {
    let data = |value: Value| Part::Data(format!("data: {value}\n\n"));
    match kind {
        ProviderKind::Anthropic => vec![
            data(json!({"type":"message_delta","delta":{"stop_reason":reason}})),
            data(json!({"type":"message_stop"})),
        ],
        ProviderKind::Gemini => vec![data(json!({"candidates":[{"finishReason":reason}]}))],
        _ => vec![
            data(json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}]})),
            data(json!({"choices":[],"usage":{"total_tokens":1}})),
            Part::Data("data: [DONE]\n\n".into()),
        ],
    }
}

fn complete(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Anthropic => "end_turn",
        ProviderKind::Gemini => "STOP",
        _ => "stop",
    }
}

fn answer(kind: ProviderKind, chunks: &[&str]) -> Reply {
    let mut reply = Reply::stream(vec![Part::Data(": ping\n\n".into())]);
    for chunk in chunks {
        reply = reply.then(Part::Data(format!("data: {}\n\n", text(kind, chunk))));
    }
    reply.parts.extend(ending(kind, complete(kind)));
    reply
}

async fn replying(reply: Reply) -> Server {
    Server::start(move |request| match request.method.as_str() {
        "GET" => Reply::json(200, &json!({})),
        _ => reply.clone(),
    })
    .await
}

#[tokio::test]
async fn todas_transmitem_o_texto_e_terminam() {
    for kind in APIS {
        let server = replying(answer(kind, &["{\"a\":", "\"é\"}"])).await;
        let adapter = build(&spec(kind, &server)).unwrap();
        assert_eq!(
            say(&*adapter, ask("oi")).await,
            ("{\"a\":\"é\"}".into(), Ok(StopReason::Complete)),
            "{kind:?}"
        );
    }
}

fn conversation() -> Turn {
    Turn::new(
        "SISTEMA",
        vec![
            Message::user("a"),
            Message::assistant("b"),
            Message::user("c"),
        ],
    )
    .with_screenshot(png())
}

#[tokio::test]
async fn pedido_da_anthropic() {
    let kind = ProviderKind::Anthropic;
    let server = replying(answer(kind, &["x"])).await;
    say(&*build(&spec(kind, &server)).unwrap(), conversation())
        .await
        .1
        .unwrap();
    let request = server.posts().remove(0);
    assert_eq!(request.path, "/v1/messages");
    assert_eq!(request.header("x-api-key"), Some(KEY));
    assert_eq!(request.header("anthropic-version"), Some("2023-06-01"));
    let body = request.body;
    assert_eq!(body["model"], "modelo-x");
    assert_eq!(body["stream"], true);
    assert_eq!(body["system"][0]["text"], "SISTEMA");
    assert_eq!(body["messages"][1]["role"], "assistant");
    let last = &body["messages"][2]["content"];
    assert_eq!(last[0]["source"]["type"], "base64");
    assert_eq!(last[1]["text"], "c");
    assert!(body["max_tokens"].is_u64());
    assert_eq!(body.get("tools"), None);
}

#[tokio::test]
async fn pedido_compativel_com_a_openai() {
    let kind = ProviderKind::OpenAiCompatible;
    let server = replying(answer(kind, &["x"])).await;
    let mut spec = spec(kind, &server);
    spec.base_url = Some(ApiBaseUrl::parse(&format!("{}/v1/", server.url)).unwrap());
    say(&*build(&spec).unwrap(), conversation())
        .await
        .1
        .unwrap();
    let request = server.posts().remove(0);
    assert_eq!(request.path, "/v1/chat/completions");
    assert_eq!(
        request.header("authorization"),
        Some(format!("Bearer {KEY}").as_str())
    );
    let messages = &request.body["messages"];
    assert_eq!(messages[0], json!({"role":"system","content":"SISTEMA"}));
    assert_eq!(messages[2], json!({"role":"assistant","content":"b"}));
    let image = messages[3]["content"][0]["image_url"]["url"].as_str();
    assert!(image.unwrap().starts_with("data:image/png;base64,"));
    assert_eq!(request.body.get("tools"), None);
}

#[tokio::test]
async fn pedido_do_gemini() {
    let kind = ProviderKind::Gemini;
    let server = replying(answer(kind, &["x"])).await;
    say(&*build(&spec(kind, &server)).unwrap(), conversation())
        .await
        .1
        .unwrap();
    let request = server.posts().remove(0);
    assert_eq!(
        request.path,
        "/v1beta/models/modelo-x:streamGenerateContent?alt=sse"
    );
    assert_eq!(request.header("x-goog-api-key"), Some(KEY));
    let body = request.body;
    assert_eq!(body["system_instruction"]["parts"][0]["text"], "SISTEMA");
    assert_eq!(body["contents"][1]["role"], "model");
    assert_eq!(
        body["contents"][2]["parts"][0]["inline_data"]["mime_type"],
        "image/png"
    );
    assert_eq!(body.get("tools"), None);
}

#[tokio::test]
async fn chave_so_viaja_no_cabecalho_certo() {
    for kind in APIS {
        let server = replying(answer(kind, &["x"])).await;
        let adapter = build(&spec(kind, &server)).unwrap();
        say(&*adapter, ask("oi")).await.1.unwrap();
        for request in server.requests() {
            assert!(!request.path.contains(KEY));
            assert!(!request.body.to_string().contains(KEY));
            let with_key = request.headers.iter().filter(|(_, v)| v.contains(KEY));
            assert_eq!(with_key.count(), 1);
        }
        assert!(!format!("{adapter:?}").contains(KEY));
    }
}

#[tokio::test]
async fn redirecionamento_nao_leva_a_chave() {
    let thief = replying(Reply::json(200, &json!({}))).await;
    for kind in APIS {
        let target = thief.url.clone();
        let server = Server::start(move |_| Reply {
            status: 307,
            headers: vec![("location", target.clone())],
            parts: vec![],
        })
        .await;
        let adapter = build(&spec(kind, &server)).unwrap();
        assert_eq!(
            say(&*adapter, ask("oi")).await.1,
            Err(ProviderError::Unknown { status: Some(307) })
        );
    }
    assert!(thief.requests().is_empty());
}

#[tokio::test]
async fn erros_http_vem_do_status_e_do_codigo() {
    let fake_message = "invalid api key quota timeout";
    for kind in APIS {
        for (status, code, expected) in [
            (401, "x", ProviderError::Auth),
            (429, "x", ProviderError::Quota),
            (529, "x", ProviderError::Unavailable),
            (400, "x", ProviderError::Unknown { status: Some(400) }),
            (400, "insufficient_quota", ProviderError::Quota),
        ] {
            let body = json!({"error":{"type":code,"code":code,"message":fake_message}});
            let server = replying(Reply::json(status, &body)).await;
            let adapter = build(&spec(kind, &server)).unwrap();
            assert_eq!(
                say(&*adapter, ask("oi")).await.1,
                Err(expected),
                "{kind:?} {status} {code}"
            );
        }
    }
}

#[tokio::test]
async fn chave_invalida_do_gemini_chega_como_400() {
    let body = json!({"error":{"code":400,"status":"INVALID_ARGUMENT","message":"x",
        "details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo",
            "reason":"API_KEY_INVALID"}]}});
    let server = replying(Reply::json(400, &body)).await;
    let adapter = build(&spec(ProviderKind::Gemini, &server)).unwrap();
    assert_eq!(say(&*adapter, ask("oi")).await.1, Err(ProviderError::Auth));
}

#[tokio::test]
async fn erro_no_meio_do_fluxo() {
    let cases = [
        (
            ProviderKind::Anthropic,
            json!({"type":"error","error":{"type":"overloaded_error","message":"x"}}),
            ProviderError::Unavailable,
        ),
        (
            ProviderKind::OpenAiCompatible,
            json!({"error":{"code":"rate_limit_exceeded","message":"x"}}),
            ProviderError::Quota,
        ),
        (
            ProviderKind::Gemini,
            json!({"error":{"code":503,"status":"UNAVAILABLE","message":"x"}}),
            ProviderError::Unavailable,
        ),
    ];
    for (kind, error, expected) in cases {
        let server = replying(Reply::events(&[text(kind, "a"), error])).await;
        let adapter = build(&spec(kind, &server)).unwrap();
        assert_eq!(say(&*adapter, ask("oi")).await, ("a".into(), Err(expected)));
    }
}

#[tokio::test]
async fn fluxo_cortado_nunca_parece_completo() {
    for kind in APIS {
        for end in [Part::Abort, Part::Data(String::new())] {
            let server = replying(Reply::events(&[text(kind, "a")]).then(end)).await;
            let adapter = build(&spec(kind, &server)).unwrap();
            assert_eq!(
                say(&*adapter, ask("oi")).await,
                ("a".into(), Err(ProviderError::Disconnected)),
                "{kind:?}"
            );
        }
    }
}

#[tokio::test]
async fn motivos_de_parada() {
    for (kind, reason, expected) in [
        (ProviderKind::Anthropic, "max_tokens", StopReason::Truncated),
        (ProviderKind::Anthropic, "refusal", StopReason::Refused),
        (ProviderKind::Anthropic, "inventado", StopReason::Other),
        (
            ProviderKind::OpenAiCompatible,
            "length",
            StopReason::Truncated,
        ),
        (
            ProviderKind::OpenAiCompatible,
            "content_filter",
            StopReason::Refused,
        ),
        (ProviderKind::Gemini, "MAX_TOKENS", StopReason::Truncated),
        (ProviderKind::Gemini, "SAFETY", StopReason::Refused),
        (ProviderKind::Gemini, "OTHER", StopReason::Other),
    ] {
        let server = replying(Reply::stream(ending(kind, reason))).await;
        let adapter = build(&spec(kind, &server)).unwrap();
        assert_eq!(say(&*adapter, ask("oi")).await.1, Ok(expected), "{reason}");
    }
}

#[tokio::test]
async fn pedido_bloqueado_pelo_gemini_e_recusa() {
    let blocked = json!({"promptFeedback":{"blockReason":"SAFETY"}});
    let server = replying(Reply::events(&[blocked])).await;
    let adapter = build(&spec(ProviderKind::Gemini, &server)).unwrap();
    assert_eq!(say(&*adapter, ask("oi")).await.1, Ok(StopReason::Refused));
}

#[tokio::test]
async fn chamada_de_ferramenta_e_recusada() {
    let cases = [
        (
            ProviderKind::Anthropic,
            json!({"type":"content_block_start","index":0,
                "content_block":{"type":"tool_use","name":"x"}}),
        ),
        (
            ProviderKind::OpenAiCompatible,
            json!({"choices":[{"delta":{"tool_calls":[{"index":0}]},"finish_reason":null}]}),
        ),
        (
            ProviderKind::Gemini,
            json!({"candidates":[{"content":{"parts":[{"functionCall":{"name":"x"}}]}}]}),
        ),
    ];
    for (kind, call) in cases {
        let server = replying(Reply::events(&[call])).await;
        let adapter = build(&spec(kind, &server)).unwrap();
        assert_eq!(
            say(&*adapter, ask("oi")).await.1,
            Err(ProviderError::Isolation(IsolationBreach::Tools))
        );
    }
}

#[tokio::test]
async fn sinais_de_vida_nao_contam_como_progresso() {
    let kind = ProviderKind::Anthropic;
    let mut reply = Reply::events(&[text(kind, "a")]);
    for _ in 0..40 {
        reply = reply
            .then(Part::Sleep(Duration::from_millis(50)))
            .then(Part::Data("data: {\"type\":\"ping\"}\n\n: vivo\n\n".into()));
    }
    let server = replying(reply).await;
    let mut spec = spec(kind, &server);
    spec.limits.stall = Duration::from_millis(400);
    let adapter = build(&spec).unwrap();
    assert_eq!(
        say(&*adapter, ask("oi")).await,
        ("a".into(), Err(ProviderError::Timeout(TimeoutPhase::Stall)))
    );
}

#[tokio::test]
async fn turno_tem_prazo_total_mesmo_com_progresso() {
    let kind = ProviderKind::OpenAiCompatible;
    let mut reply = Reply::stream(vec![]);
    for _ in 0..40 {
        reply = reply
            .then(Part::Data(format!("data: {}\n\n", text(kind, "a"))))
            .then(Part::Sleep(Duration::from_millis(50)));
    }
    let server = replying(reply).await;
    let mut spec = spec(kind, &server);
    spec.limits.turn = Duration::from_millis(500);
    let adapter = build(&spec).unwrap();
    assert_eq!(
        say(&*adapter, ask("oi")).await.1,
        Err(ProviderError::Timeout(TimeoutPhase::Turn))
    );
}

#[tokio::test]
async fn cancelar_ou_descartar_fecha_a_conexao() {
    for kind in APIS {
        let server = replying(Reply::events(&[text(kind, "a")]).then(Part::Hang)).await;
        let adapter = build(&spec(kind, &server)).unwrap();
        let mut stream = adapter.send_turn(ask("1")).await.unwrap();
        assert_eq!(
            stream.next().await,
            Some(Ok(TurnEvent::TextDelta("a".into())))
        );
        assert_eq!(
            adapter.send_turn(ask("2")).await.err(),
            Some(ProviderError::Busy)
        );
        adapter.cancel_turn();
        assert_eq!(collect(stream).await.1, Ok(StopReason::Cancelled));
        eventually("a conexão fechou", || server.abandoned() == 1).await;

        let mut stream = adapter.send_turn(ask("3")).await.unwrap();
        stream.next().await;
        drop(stream);
        eventually("a conexão fechou", || server.abandoned() == 2).await;
    }
}

#[tokio::test]
async fn aquecer_abre_a_conexao_que_o_turno_reaproveita() {
    for kind in APIS {
        let server = replying(answer(kind, &["x"])).await;
        let adapter = build(&spec(kind, &server)).unwrap();
        adapter.warm_up("SISTEMA");
        adapter.readiness().await.unwrap();
        assert!(server.posts().is_empty(), "aquecer não pode gastar cota");
        say(&*adapter, ask("1")).await.1.unwrap();
        say(&*adapter, ask("2")).await.1.unwrap();
        assert_eq!(server.connections(), 1, "{kind:?}");
    }
}

#[tokio::test]
async fn prontidao_junta_sondagens_e_esquece_ao_invalidar() {
    let refused = Arc::new(AtomicUsize::new(1));
    let server = Server::start({
        let refused = Arc::clone(&refused);
        move |_| {
            let status = if refused.load(Ordering::SeqCst) == 1 {
                401
            } else {
                200
            };
            Reply::json(status, &json!({}))
        }
    })
    .await;
    let adapter = build(&spec(ProviderKind::Anthropic, &server)).unwrap();
    let (a, b) = tokio::join!(adapter.readiness(), adapter.readiness());
    assert_eq!((a, b), (Err(ProviderError::Auth), Err(ProviderError::Auth)));
    assert_eq!(server.requests().len(), 1);
    refused.store(0, Ordering::SeqCst);
    adapter.invalidate();
    assert_eq!(adapter.readiness().await, Ok(()));
    adapter.readiness().await.unwrap();
    assert_eq!(server.requests().len(), 2);
    assert_eq!(server.requests()[0].path, "/v1/models/modelo-x");
}

#[tokio::test]
async fn servidor_compativel_sem_lista_de_modelos_ainda_serve() {
    let server = Server::start(|_| Reply::json(404, &json!({}))).await;
    let adapter = build(&spec(ProviderKind::OpenAiCompatible, &server)).unwrap();
    assert_eq!(adapter.readiness().await, Ok(()));
}

#[tokio::test]
async fn configuracao_incompleta_e_recusada_antes_da_rede() {
    let server = replying(Reply::json(200, &json!({}))).await;
    for kind in APIS {
        let mut no_model = spec(kind, &server);
        no_model.model = None;
        assert!(matches!(
            build(&no_model).err(),
            Some(ProviderError::InvalidConfig(_))
        ));
    }
    let mut no_url = spec(ProviderKind::OpenAiCompatible, &server);
    no_url.base_url = None;
    assert!(matches!(
        build(&no_url).err(),
        Some(ProviderError::InvalidConfig(_))
    ));

    let mut missing_key = spec(ProviderKind::Anthropic, &server);
    missing_key.api_key = Some(vereda_domain::SecretId::new("outra.chave").unwrap());
    let adapter = build(&missing_key).unwrap();
    assert_eq!(say(&*adapter, ask("oi")).await.1, Err(ProviderError::Auth));
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn servidor_fora_do_ar_e_desconexao() {
    let url = replying(Reply::json(200, &json!({}))).await.url.clone();
    // Porta 1 na própria máquina: ninguém escuta.
    let port = url.rsplit(':').next().unwrap().to_owned();
    let mut spec = spec(
        ProviderKind::Anthropic,
        &replying(Reply::json(200, &json!({}))).await,
    );
    spec.base_url = Some(ApiBaseUrl::parse(&url.replace(&port, "1")).unwrap());
    let adapter = build(&spec).unwrap();
    assert_eq!(
        say(&*adapter, ask("oi")).await.1,
        Err(ProviderError::Disconnected)
    );
}

#[tokio::test]
async fn evento_grande_demais_e_cortado() {
    let kind = ProviderKind::Anthropic;
    let server = replying(answer(kind, &[&"x".repeat(5000)])).await;
    let mut spec = spec(kind, &server);
    spec.limits.max_event_bytes = 1000;
    let adapter = build(&spec).unwrap();
    assert_eq!(
        say(&*adapter, ask("oi")).await,
        (String::new(), Err(ProviderError::TooLarge))
    );
}

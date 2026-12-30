//! Plano, modelos, esforço e uso do limite, com as mesmas CLIs de mentira.

use serde_json::{Value, json};
use vereda_domain::{Effort, ProviderKind};
use vereda_providers::{Moment, Offer, ProviderSpec, Usage};

use crate::http::{Reply, Server};
use crate::support::{FakeCli, ask, build, model, say};

fn emit(value: Value) -> Value {
    json!({ "emit": value })
}

async fn offer(spec: &ProviderSpec) -> Offer {
    let adapter = build(spec).unwrap();
    adapter.readiness().await.unwrap();
    let offer = adapter.offer().await.unwrap();
    adapter.shutdown().await;
    offer
}

fn shown(offer: &Offer) -> Vec<(&str, &str, usize)> {
    let one = |m: &'_ vereda_providers::ModelChoice| m.efforts.len();
    offer
        .models
        .iter()
        .map(|m| (m.id.as_str(), m.name.as_str(), one(m)))
        .collect()
}

fn claude(usage: &Value) -> FakeCli {
    let greeting = json!({
        "account": {"subscriptionType": "pro"},
        "models": [
            {"value": "default", "displayName": "Default", "resolvedModel": "m-1"},
            {"value": "grande", "displayName": "Grande 1", "resolvedModel": "m-1",
                "supportedEffortLevels": ["low", "max", "um-novo"]},
            {"value": "pequeno", "displayName": "Pequeno 1", "resolvedModel": "m-2"},
        ],
    });
    FakeCli::new(&[
        json!({"wait": "initialize"}),
        emit(
            json!({"type": "control_response", "response": {"subtype": "success",
            "request_id": "vereda-init", "response": greeting}}),
        ),
        json!({"wait": "get_usage"}),
        // Algo no meio não pode confundir a espera.
        emit(json!({"type": "rate_limit_event"})),
        emit(json!({"type": "control_response", "response": usage})),
    ])
}

#[tokio::test]
async fn claude_conta_o_plano_os_modelos_e_o_uso() {
    let cli = claude(&json!({"subtype": "success", "request_id": "vereda-usage",
    "response": {"rate_limits": {
        "five_hour": {"utilization": 39.6, "resets_at": "2027-01-01T10:00:00Z"},
        "seven_day": {"utilization": 250, "resets_at": null},
    }}}));
    let offer = offer(&cli.spec(ProviderKind::ClaudeCode)).await;
    assert_eq!(offer.plan.as_deref(), Some("pro"));
    assert_eq!(offer.default_model.as_deref(), Some("Grande 1"));
    let models = [("grande", "Grande 1", 2), ("pequeno", "Pequeno 1", 0)];
    assert_eq!(shown(&offer), models);
    let usage = |window_minutes, used_percent, resets_at| Usage {
        window_minutes,
        used_percent,
        resets_at,
    };
    let morning = Moment::Text("2027-01-01T10:00:00Z".into());
    assert_eq!(
        offer.usage,
        [usage(300, 40, Some(morning)), usage(10_080, 100, None)]
    );
}

/// Uma versão antiga não conhece a pergunta; o resto continua valendo.
#[tokio::test]
async fn sem_o_uso_o_claude_ainda_oferece_os_modelos() {
    let cli = claude(&json!({"subtype": "error", "request_id": "vereda-usage",
        "error": "Unsupported control request"}));
    let offer = offer(&cli.spec(ProviderKind::ClaudeCode)).await;
    assert_eq!((offer.usage.len(), offer.models.len()), (0, 2));
}

#[tokio::test]
async fn codex_conta_o_que_a_conta_e_o_catalogo_tem() {
    let method = |name: &str| json!({ "wait": format!("\"method\":\"{name}\"") });
    let mut script = crate::codex::handshake_with(
        &json!({"account": {"type": "chatgpt", "planType": "plus"}, "requiresOpenaiAuth": true}),
        &json!({}),
    );
    let levels = json!([{"reasoningEffort": "low"}, {"reasoningEffort": "high"}]);
    script.extend([
        method("model/list"),
        emit(json!({"id": 5, "result": {"data": [
            {"id": "gpt-a", "displayName": "GPT A", "isDefault": true,
                "supportedReasoningEfforts": levels},
            {"id": "gpt-fora", "displayName": "Fora do catálogo"},
            {"id": "gpt-a", "displayName": "Escondido", "hidden": true},
        ]}})),
        method("account/rateLimits/read"),
        emit(json!({"id": 6, "result": {"rateLimits": {
            "primary": {"usedPercent": 48, "windowDurationMins": 300, "resetsAt": 1_800_000_000},
            "secondary": null,
        }}})),
    ]);
    let cli = FakeCli::new(&script);
    cli.write(
        "catalog.json",
        &json!({"models": [{"slug": "gpt-a"}]}).to_string(),
    );
    let offer = offer(&cli.spec(ProviderKind::Codex)).await;
    assert_eq!(offer.plan.as_deref(), Some("plus"));
    assert_eq!(offer.default_model.as_deref(), Some("GPT A"));
    assert_eq!(shown(&offer), [("gpt-a", "GPT A", 2)]);
    let resets_at = Some(Moment::Unix(1_800_000_000));
    let session = Usage {
        window_minutes: 300,
        used_percent: 48,
        resets_at,
    };
    assert_eq!(offer.usage, [session]);
}

#[tokio::test]
async fn opencode_mostra_so_os_modelos_que_conversam() {
    let talks = json!({"input": ["text", "image"], "output": ["text"]});
    let list = json!({"data": [
        {"id": "x", "providerID": "casa", "name": "X", "capabilities": talks,
            "variants": [{"id": "none"}, {"id": "high"}], "request": {"apiKey": "segredo"}},
        {"id": "desenho", "providerID": "casa", "name": "Desenho",
            "capabilities": {"input": ["text"], "output": ["image"]}},
        {"id": "off", "providerID": "casa", "name": "Off", "capabilities": talks,
            "enabled": false},
    ]});
    let server = Server::start(move |request| {
        let body = match request.path.as_str() {
            "/api/model" => list.clone(),
            "/api/model/default" => json!({"data": {"name": "X"}}),
            _ => json!({"version": "x", "data": {}}),
        };
        Reply::json(200, &body)
    })
    .await;
    let cli = FakeCli::new(&[emit(json!({"url": server.url}))]);
    let offer = offer(&cli.spec(ProviderKind::OpenCode)).await;
    assert_eq!(shown(&offer), [("casa/x", "casa: X", 1)]);
    assert_eq!(offer.default_model.as_deref(), Some("X"));
    let all = serde_json::to_string(&offer).unwrap();
    assert!(!all.contains("segredo"), "{all}");
}

#[tokio::test]
async fn o_esforco_escolhido_chega_a_cada_cli() {
    let spec = |cli: &FakeCli, kind| ProviderSpec {
        effort: Some(Effort::Xhigh),
        model: model("gpt-a"),
        ..cli.spec(kind)
    };
    let cli = FakeCli::new(&crate::claude::handshake());
    let adapter = build(&spec(&cli, ProviderKind::ClaudeCode)).unwrap();
    adapter.readiness().await.unwrap();
    let args = cli.args(0);
    let place = args.iter().position(|arg| arg == "--effort").unwrap();
    assert_eq!(args[place + 1], "xhigh");

    let cli = FakeCli::new(&crate::codex::handshake());
    cli.write(
        "catalog.json",
        &json!({"models": [{"slug": "gpt-a"}]}).to_string(),
    );
    let adapter = build(&spec(&cli, ProviderKind::Codex)).unwrap();
    // O roteiro acaba aqui; só interessa o que foi pedido.
    say(&*adapter, ask("oi")).await.1.unwrap_err();
    let started = cli.received();
    let turn = started.iter().find(|m| m["method"] == "turn/start");
    assert_eq!(turn.unwrap()["params"]["effort"], "xhigh");
}

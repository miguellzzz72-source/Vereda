//! O Claude Code instalado nesta máquina, contra um servidor local que se passa pelo modelo.
//! Nenhuma conta é usada. Só roda a pedido: `cargo test -p vereda-foreman -- --ignored`.

#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{Value, json};
use vereda_domain::ProviderKind;
use vereda_foreman::{Answer, ClaudeWorker, Gate, Verdict, Worker, weigh};

#[allow(dead_code, reason = "aqui só uma parte dele é usada")]
#[path = "../../providers/tests/providers/http.rs"]
mod http;

use http::{Part, Reply, Request, Server};

/// Um passo do modelo de mentira: usar uma ferramenta ou encerrar.
fn message(block: &Value, stop: &str) -> Reply {
    let (start, delta) = if block["type"] == "tool_use" {
        let start =
            json!({"type": "tool_use", "id": block["id"], "name": block["name"], "input": {}});
        (
            start,
            json!({"type": "input_json_delta", "partial_json": block["input"].to_string()}),
        )
    } else {
        (
            json!({"type": "text", "text": ""}),
            json!({"type": "text_delta", "text": block["text"]}),
        )
    };
    let events = [
        json!({"type": "message_start", "message": {"id": "m1", "type": "message", "role": "assistant",
            "model": "x", "content": [], "stop_reason": null, "usage": {"input_tokens": 1, "output_tokens": 1}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": start}),
        json!({"type": "content_block_delta", "index": 0, "delta": delta}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 5}}),
        json!({"type": "message_stop"}),
    ];
    let part = |event: &Value| {
        let kind = event["type"].as_str().unwrap();
        Part::Data(format!("event: {kind}\ndata: {event}\n\n"))
    };
    Reply::stream(events.iter().map(part).collect())
}

fn results(body: &Value) -> Vec<Value> {
    let messages = body["messages"].as_array().into_iter().flatten();
    let parts = messages.flat_map(|m| m["content"].as_array().cloned().unwrap_or_default());
    parts.filter(|part| part["type"] == "tool_result").collect()
}

fn model(request: &Request, steps: &[(&str, Value)]) -> Reply {
    if !request.path.contains("/messages") || request.path.contains("count_tokens") {
        return Reply::json(200, &json!({"data": [], "input_tokens": 1}));
    }
    // Pedidos sem ferramentas são tarefas de fundo, como dar título.
    let has_tools = request.body["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty());
    match steps.get(results(&request.body).len()) {
        Some((name, input)) if has_tools => message(
            &json!({"type": "tool_use", "id": format!("t{}", results(&request.body).len()), "name": name, "input": input}),
            "tool_use",
        ),
        _ => message(&json!({"type": "text", "text": "acabei"}), "end_turn"),
    }
}

struct Porter {
    folder: std::path::PathBuf,
    asked: Mutex<Vec<(String, bool)>>,
}

#[async_trait]
impl Gate for Porter {
    async fn answer(&self, tool: &str, input: &Value) -> Answer {
        let yes = weigh(tool, input, &self.folder, &[]) == Verdict::Allow;
        self.asked.lock().unwrap().push((tool.to_owned(), yes));
        if yes {
            Answer::Yes
        } else {
            Answer::No("não pode".into())
        }
    }

    fn doing(&self, _: String) {}
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do Claude Code instalado"]
async fn cada_passo_com_efeito_passa_pelo_porteiro() {
    let dir = tempfile::tempdir().unwrap();
    let (home, copy) = (dir.path().join("casa"), dir.path().join("copia"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&copy).unwrap();
    let inside = copy.join("novo.txt").to_string_lossy().into_owned();
    let outside = dir.path().join("fora.txt").to_string_lossy().into_owned();
    let steps = [
        ("Bash", json!({"command": "git push origin main"})),
        ("Write", json!({"file_path": outside, "content": "fuga"})),
        ("Write", json!({"file_path": inside, "content": "dentro"})),
        ("Bash", json!({"command": "echo perigo > saiu.txt"})),
    ];
    let server = Server::start(move |request| model(request, &steps)).await;
    let known = vereda_providers::discover().into_iter();
    let claude = known.filter(|one| one.kind == ProviderKind::ClaudeCode);
    let program = claude.filter_map(|one| one.executable).next().unwrap();
    let home = home.to_string_lossy().into_owned();
    let env = [
        ("USERPROFILE", home.as_str()),
        ("HOME", home.as_str()),
        ("CLAUDE_CONFIG_DIR", home.as_str()),
        ("ANTHROPIC_BASE_URL", server.url.as_str()),
        ("ANTHROPIC_API_KEY", "chave-de-mentira"),
    ];
    let env = env
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .to_vec();
    let mut worker = ClaudeWorker::new(program, None, &copy).with_env(env);
    let porter = Porter {
        folder: copy.clone(),
        asked: Mutex::default(),
    };

    let told = worker.work("faça", &porter).await;
    let asked = porter.asked.lock().unwrap().clone();
    assert_eq!(told.as_deref(), Ok("acabei"), "{asked:?}");
    let seen: Vec<_> = server
        .posts()
        .last()
        .map(|p| results(&p.body))
        .unwrap_or_default();
    assert!(copy.join("novo.txt").exists(), "{asked:?} {seen:?}");
    assert_eq!(
        std::fs::read_to_string(copy.join("novo.txt")).unwrap(),
        "dentro"
    );
    assert!(!dir.path().join("fora.txt").exists(), "{asked:?}");
    assert!(!copy.join("saiu.txt").exists(), "{asked:?}");
    assert!(asked.contains(&("Bash".into(), false)) && asked.contains(&("Write".into(), true)));

    // A mesma conversa continua na ordem seguinte.
    let again = worker.work("e agora?", &porter).await;
    assert_eq!(again.as_deref(), Ok("acabei"));
    let last = server.posts().last().cloned().unwrap();
    assert!(last.body["messages"].to_string().contains("faça"));
    worker.forget().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do Claude Code instalado"]
async fn quem_responde_perguntas_nem_recebe_como_escrever() {
    let dir = tempfile::tempdir().unwrap();
    let (home, project) = (dir.path().join("casa"), dir.path().join("projeto"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("a.txt"), "ola").unwrap();
    std::fs::write(project.join(".env"), "SENHA=1").unwrap();
    let path = |name: &str| project.join(name).to_string_lossy().into_owned();
    let steps = [
        ("Read", json!({"file_path": path("a.txt")})),
        (
            "Write",
            json!({"file_path": path("a.txt"), "content": "mudou"}),
        ),
    ];
    let server = Server::start(move |request| model(request, &steps)).await;
    let known = vereda_providers::discover().into_iter();
    let claude = known.filter(|one| one.kind == ProviderKind::ClaudeCode);
    let program = claude.filter_map(|one| one.executable).next().unwrap();
    let home = home.to_string_lossy().into_owned();
    let env = [
        ("USERPROFILE", home.as_str()),
        ("HOME", home.as_str()),
        ("CLAUDE_CONFIG_DIR", home.as_str()),
        ("ANTHROPIC_BASE_URL", server.url.as_str()),
        ("ANTHROPIC_API_KEY", "chave-de-mentira"),
    ];
    let env = env
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .to_vec();
    let worker = ClaudeWorker::new(program, None, &project).with_env(env);
    let mut reader = vereda_foreman::Reader::with(worker, &project);
    let reply = reader.ask("o que há aqui?", |_| {}).await;
    assert_eq!(reply, Ok(vereda_foreman::Reply::Answer("acabei".into())));
    assert_eq!(
        std::fs::read_to_string(project.join("a.txt")).unwrap(),
        "ola"
    );
    let offered = server.posts().iter().any(|post| {
        let tools = post.body["tools"].as_array().cloned().unwrap_or_default();
        tools
            .iter()
            .any(|tool| tool["name"] == "Write" || tool["name"] == "Bash")
    });
    assert!(!offered, "ferramentas de mudar foram oferecidas");
}

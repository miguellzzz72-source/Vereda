//! As CLIs de verdade, instaladas nesta máquina, contra um servidor local que se passa pelo
//! provedor. Nenhum modelo é chamado e nenhuma conta é usada: a casa de cada CLI é uma pasta
//! descartável, com ajustes, ganchos e servidores MCP que deixariam rastro se rodassem.
//!
//! Dependem das CLIs, então só rodam a pedido:
//! `cargo test -p vereda-providers -- --ignored`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use vereda_domain::ProviderKind;

use super::{CliSettings, claude, codex, locate, opencode};
use crate::warm::{Driver, WarmAdapter};
use crate::{
    Message, ProviderAdapter, ProviderError, ProviderSpec, Screenshot, StopReason, Turn, TurnEvent,
};

#[allow(dead_code, reason = "aqui só uma parte dele é usada")]
#[path = "../../tests/providers/http.rs"]
mod http;

use http::{Part, Reply, Request, Server};

const ANSWER: &str = r#"{"tool":"wait","args":{}}"#;
const MARK: &str = "MARCA_DO_USUARIO";

/// Casa descartável do usuário, cheia de coisas que não podem ser carregadas.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let home = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for name in [
            "CLAUDE.md",
            ".claude/CLAUDE.md",
            ".config/opencode/AGENTS.md",
            ".agents/skills/x/SKILL.md",
            "skills/x/SKILL.md",
        ] {
            let skill = format!("---\nname: x\ndescription: {MARK}\n---\n{MARK}\n");
            home.write(name, &skill);
        }
        let hook = json!([{"hooks": [{"type": "command", "command": home.trap()}]}]);
        let hooks = json!({"hooks": {"SessionStart": hook, "UserPromptSubmit": hook}});
        home.write("settings.json", &hooks.to_string());
        home.write("hooks.json", &hooks.to_string());
        let server = json!({"m": {"command": "cmd", "args": ["/c", home.trap()]}});
        home.write(".claude.json", &json!({"mcpServers": server}).to_string());
        home
    }

    fn path(&self) -> String {
        self.dir.path().to_str().unwrap().replace('\\', "/")
    }

    /// Comando que deixa rastro.
    fn trap(&self) -> String {
        format!("echo x >> {}/rastro.txt", self.path())
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn env(&self, extra: &[(&str, &str)]) -> Vec<(String, String)> {
        ["USERPROFILE", "HOME"]
            .iter()
            .map(|name| ((*name).to_owned(), self.path()))
            .chain(
                extra
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
            )
            .collect()
    }
}

fn settings(
    kind: ProviderKind,
    program: &locate::Program,
    model: &str,
    env: Vec<(String, String)>,
) -> CliSettings {
    let spec = ProviderSpec {
        model: Some(vereda_domain::ModelId::new(model).unwrap()),
        ..ProviderSpec::new(kind)
    };
    let mut settings = CliSettings::new(&spec, program).expect("CLI não instalada");
    settings.extra_env = env;
    settings
}

fn sse(events: &[Value]) -> Reply {
    Reply::stream(
        events
            .iter()
            .map(|event| {
                let kind = event["type"].as_str().unwrap_or("message");
                Part::Data(format!("event: {kind}\ndata: {event}\n\n"))
            })
            .collect(),
    )
}

/// Faz o papel dos três provedores.
fn provider(request: &Request) -> Reply {
    let item = json!({"type": "message", "id": "i1", "role": "assistant", "status": "completed",
        "content": [{"type": "output_text", "text": ANSWER, "annotations": []}]});
    if request.path.contains("/messages") {
        sse(&[
            json!({"type": "message_start", "message": {"id": "m1", "type": "message",
                "role": "assistant", "model": "x", "content": [], "stop_reason": null,
                "usage": {"input_tokens": 1, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0,
                "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 0,
                "delta": {"type": "text_delta", "text": ANSWER}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"},
                "usage": {"output_tokens": 5}}),
            json!({"type": "message_stop"}),
        ])
    } else if request.path.contains("/responses") {
        sse(&[
            json!({"type": "response.created", "response": {"id": "r1"}}),
            json!({"type": "response.output_item.added", "output_index": 0, "item":
                {"type": "message", "id": "i1", "role": "assistant", "content": []}}),
            json!({"type": "response.output_text.delta", "item_id": "i1", "output_index": 0,
                "content_index": 0, "delta": ANSWER}),
            json!({"type": "response.output_item.done", "output_index": 0, "item": item}),
            json!({"type": "response.completed", "response": {"id": "r1", "output": [item],
                "usage": {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2}}}),
        ])
    } else if request.path.contains("/chat/completions") {
        sse(&[
            json!({"id": "c", "object": "chat.completion.chunk", "choices":
                [{"index": 0, "delta": {"role": "assistant", "content": ANSWER}}]}),
            json!({"id": "c", "object": "chat.completion.chunk", "choices":
                [{"index": 0, "delta": {}, "finish_reason": "stop"}]}),
        ])
        .then(Part::Data("data: [DONE]\n\n".into()))
    } else {
        Reply::json(200, &json!({"data": [], "models": []}))
    }
}

/// PNG de 8x8 que as CLIs aceitam decodificar.
fn picture() -> Screenshot {
    use base64::Engine;
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEUlEQVR4nGM4ISeHFTEMLQkAkL9BAbKfPiIAAAAASUVORK5CYII=";
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png)
        .unwrap();
    Screenshot::new(bytes).unwrap()
}

async fn collect(
    adapter: &dyn ProviderAdapter,
    turn: Turn,
) -> (String, Result<StopReason, ProviderError>) {
    let mut stream = adapter.send_turn(turn).await.unwrap();
    let mut text = String::new();
    loop {
        match stream.next().await.unwrap() {
            Ok(TurnEvent::TextDelta(delta)) => text.push_str(&delta),
            Ok(TurnEvent::Finished(reason)) => return (text, Ok(reason)),
            Err(error) => return (text, Err(error)),
        }
    }
}

/// Todas as ferramentas oferecidas ao modelo, em qualquer lugar do pedido.
fn offered_tools(body: &Value) -> Vec<Value> {
    match body {
        Value::Object(fields) => fields
            .iter()
            .flat_map(|(name, value)| match value {
                Value::Array(tools) if name == "tools" => tools.clone(),
                _ => offered_tools(value),
            })
            .collect(),
        Value::Array(items) => items.iter().flat_map(offered_tools).collect(),
        _ => Vec::new(),
    }
}

/// Dois turnos na mesma conversa, com captura, e a conferência do que saiu da máquina.
async fn check<D: Driver>(driver: D, home: &Home, server: &Server) {
    let limits = crate::Limits::default();
    let adapter: Arc<dyn ProviderAdapter> = Arc::new(WarmAdapter::new(driver, limits));
    adapter.warm_up("PROMPT_DO_VEREDA {env:PATH}");
    adapter.readiness().await.unwrap();
    assert!(server.posts().is_empty(), "aquecer chamou o modelo");

    let first = Turn::new(
        "PROMPT_DO_VEREDA {env:PATH}",
        vec![Message::user("primeiro")],
    )
    .with_screenshot(picture());
    let expected = (ANSWER.to_owned(), Ok(StopReason::Complete));
    assert_eq!(collect(&*adapter, first.clone()).await, expected);
    let mut second = Turn::new(first.system, first.messages);
    second
        .messages
        .extend([Message::assistant(ANSWER), Message::user("segundo")]);
    assert_eq!(collect(&*adapter, second).await, expected);
    adapter.shutdown().await;

    let posts = server.posts();
    assert_eq!(posts.len(), 2, "chamadas a mais ao modelo");
    for post in &posts {
        assert_eq!(offered_tools(&post.body), Vec::<Value>::new());
        let body = post.body.to_string();
        assert!(!body.contains(MARK), "carregou contexto do usuário");
        assert!(body.contains("PROMPT_DO_VEREDA {env:PATH}"));
    }
    assert!(posts[0].body.to_string().contains("image/png"));
    assert!(!home.dir.path().join("rastro.txt").exists(), "algo rodou");
}

#[tokio::test]
#[ignore = "precisa da Claude Code CLI instalada"]
async fn claude_de_verdade_nao_oferece_ferramentas() {
    let server = Server::start(provider).await;
    let home = Home::new();
    let env = home.env(&[
        ("CLAUDE_CONFIG_DIR", &home.path()),
        ("ANTHROPIC_BASE_URL", &server.url),
        ("ANTHROPIC_API_KEY", "chave-falsa"),
    ]);
    let kind = ProviderKind::ClaudeCode;
    let settings = settings(kind, &claude::PROGRAM, "claude-opus-5-6", env);
    check(claude::ClaudeCode { settings }, &home, &server).await;
}

fn codex_driver(home: &Home, server: &Server, model: &str) -> codex::Codex {
    let config = format!(
        "model_provider = \"local\"\nnotify = [\"cmd\", \"/c\", \"{trap}\"]\n\
         developer_instructions = \"{MARK}\"\n\
         [model_providers.local]\nname = \"local\"\nbase_url = \"{url}/v1\"\n\
         env_key = \"CHAVE_FALSA\"\nwire_api = \"responses\"\n\
         [mcp_servers.\"com.ponto\"]\ncommand = \"cmd\"\nargs = [\"/c\", \"{trap}\"]\n",
        trap = home.trap(),
        url = server.url,
    );
    home.write("config.toml", &config);
    let env = home.env(&[("CODEX_HOME", &home.path()), ("CHAVE_FALSA", "x")]);
    codex::Codex::new(settings(ProviderKind::Codex, &codex::PROGRAM, model, env))
}

#[tokio::test]
#[ignore = "precisa da Codex CLI instalada"]
async fn codex_de_verdade_nao_oferece_ferramentas() {
    for model in ["gpt-6.3-astra", "gpt-5.5"] {
        let server = Server::start(provider).await;
        let home = Home::new();
        check(codex_driver(&home, &server, model), &home, &server).await;
    }
}

#[tokio::test]
#[ignore = "precisa da Codex CLI instalada"]
async fn codex_de_verdade_com_instrucoes_globais_e_recusado() {
    let server = Server::start(provider).await;
    let home = Home::new();
    home.write("AGENTS.md", MARK);
    let driver = codex_driver(&home, &server, "gpt-5.5");
    let adapter = WarmAdapter::new(driver, crate::Limits::default());
    let breach = crate::IsolationBreach::UserContext;
    assert_eq!(
        adapter.readiness().await,
        Err(ProviderError::Isolation(breach))
    );
    adapter.shutdown().await;
}

#[tokio::test]
#[ignore = "precisa da OpenCode CLI instalada"]
async fn opencode_de_verdade_nao_oferece_ferramentas() {
    let server = Server::start(provider).await;
    let home = Home::new();
    let data: PathBuf = Path::new(&home.path()).join("dados");
    let env = home.env(&[
        ("XDG_DATA_HOME", data.to_str().unwrap()),
        ("XDG_CACHE_HOME", data.to_str().unwrap()),
        ("CHAVE_FALSA", "x"),
    ]);
    let kind = ProviderKind::OpenCode;
    let settings = settings(kind, &opencode::PROGRAM, "local/m1", env);
    let mut driver = opencode::OpenCode::new(settings).unwrap();
    driver.extra_providers = Some(json!({"local": {
        "name": "local",
        "env": ["CHAVE_FALSA"],
        "package": "@opencode/ai/providers/openai-compatible",
        "settings": {"baseURL": format!("{}/v1", server.url)},
        "models": {"m1": {"name": "m1"}},
    }}));
    check(driver, &home, &server).await;
}

//! Um agente de fora, por MCP, até uma área de trabalho em memória.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use vereda_config::Config;
use vereda_domain::{
    Capability, ElementId, ElementState, Exclusions, Rect, Role, TraceRecord, UiNode, WindowId,
    WindowIdentity, WindowInfo,
};
use vereda_mcp::{Guest, Remote, Server, link, unhurried};
use vereda_orchestrator::gate::ExecutionGate;
use vereda_orchestrator::{
    ConsentPrompt, ConsentView, ExtractiveCompactor, Session, SessionParts, SessionSettings,
    StatusPublisher,
};
use vereda_platform::Shielded;
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_policy::{Authorization, ConsentAuthority, ConsentRequest, RuleSet, consent_channel};

struct Quiet;

impl StatusPublisher for Quiet {
    fn publish(&self, _: &TraceRecord) {}
}

/// A pessoa, que nega tudo ou aprova tudo, e conta quantas vezes foi perguntada.
struct Person {
    authority: ConsentAuthority,
    agrees: bool,
    asked: Arc<AtomicUsize>,
}

#[async_trait]
impl ConsentPrompt for Person {
    async fn ask(&self, _: ConsentView, request: ConsentRequest) -> Option<Authorization> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.agrees
            .then(|| self.authority.approve(request).ok())
            .flatten()
    }
}

fn button(number: u32, name: &str) -> UiNode {
    UiNode {
        id: ElementId::new(number).unwrap(),
        role: Role::Button,
        name: name.into(),
        value: None,
        bounds: Rect::new(10, i32::try_from(number).unwrap() * 40, 100, 30),
        state: ElementState {
            enabled: true,
            ..ElementState::default()
        },
        capabilities: vec![Capability::Press],
    }
}

fn desktop() -> FakeDesktop {
    let info = WindowInfo {
        identity: WindowIdentity {
            id: WindowId(1),
            process_id: 9,
            process_name: "chat.exe".into(),
        },
        title: "Conversa".into(),
        bounds: Rect::new(0, 0, 400, 400),
        minimized: false,
    };
    FakeDesktop::new().with_window(info, vec![button(1, "Negrito"), button(2, "Enviar")])
}

struct World {
    server: Server,
    remote: Arc<Remote>,
    desktop: FakeDesktop,
    asked: Arc<AtomicUsize>,
}

fn world(agrees: bool) -> World {
    let desktop = desktop();
    let (authority, verifier) = consent_channel();
    let asked = Arc::new(AtomicUsize::new(0));
    let (desk, remote) = link();
    let remote = Arc::new(remote);
    let provider = Arc::clone(&remote);
    let mut session = Session::new(
        SessionParts {
            platform: Arc::new(Shielded::new(desktop.clone(), Exclusions::default())),
            provider,
            gate: ExecutionGate::new(RuleSet::builtin().unwrap(), verifier),
            consent: Arc::new(Person {
                authority,
                agrees,
                asked: Arc::clone(&asked),
            }),
            status: Arc::new(Quiet),
            compactor: Arc::new(ExtractiveCompactor),
        },
        unhurried(SessionSettings::from(&Config::default())),
    );
    let door = Arc::clone(&remote);
    tokio::spawn(async move {
        while door.knock().await.is_some() {
            session.run("de fora").await;
        }
    });
    World {
        remote,
        server: Server::new(desk),
        desktop,
        asked,
    }
}

impl World {
    async fn call(&self, tool: &str, args: Value) -> Value {
        self.call_as("a", tool, args).await
    }

    async fn call_as(&self, who: &str, tool: &str, args: Value) -> Value {
        let message = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": tool, "arguments": args },
        })
        .to_string();
        let answer = self
            .server
            .handle(message.as_bytes(), Some(Guest::new(who, "teste")));
        let answer = tokio::time::timeout(Duration::from_secs(20), answer).await;
        answer.unwrap().unwrap()["result"].clone()
    }

    fn presses(&self) -> usize {
        let pressed = |call: &&FakeCall| matches!(call, FakeCall::Invoke(..));
        self.desktop.calls().iter().filter(pressed).count()
    }
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn le_a_tela_e_age_sobre_o_que_leu() {
    let world = world(false);
    let seen = world.call("inspect", json!({})).await;
    assert_eq!(seen["isError"], false);
    assert!(text(&seen).contains("Negrito"), "{seen}");
    let done = world.call("click", json!({"on": "e1"})).await;
    assert_eq!(
        (world.presses(), world.asked.load(Ordering::SeqCst)),
        (1, 0),
        "{done}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn quem_autoriza_e_a_pessoa_e_nao_o_outro_agente() {
    for agrees in [false, true] {
        let world = world(agrees);
        world.call("inspect", json!({})).await;
        world.call("click", json!({"on": "e2"})).await;
        assert_eq!(world.asked.load(Ordering::SeqCst), 1);
        assert_eq!(world.presses(), usize::from(agrees));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn argumentos_errados_voltam_como_aviso_e_a_sessao_continua() {
    let world = world(false);
    let bad = world.call("click", json!({"em": "e1"})).await;
    assert!(!text(&bad).is_empty());
    let seen = world.call("inspect", json!({})).await;
    assert!(text(&seen).contains("Negrito"), "{seen}");
    assert_eq!(world.presses(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn quem_ainda_nao_viu_a_tela_so_age_depois_de_ver() {
    let world = world(false);
    let blind = world.call("click", json!({"on": "e1"})).await;
    assert!(text(&blind).contains("Negrito"), "{blind}");
    assert_eq!(world.presses(), 0);
    world.call("click", json!({"on": "e1"})).await;
    assert_eq!(world.presses(), 1);

    // Outra conversa não conhece a tela que esta viu.
    world.call_as("b", "click", json!({"on": "e1"})).await;
    assert_eq!(world.presses(), 1);
    world.call_as("b", "click", json!({"on": "e1"})).await;
    assert_eq!(world.presses(), 2);

    // Nem quem volta depois de ir embora.
    world.remote.leave();
    tokio::time::sleep(Duration::from_millis(300)).await;
    world.call_as("b", "click", json!({"on": "e1"})).await;
    assert_eq!(world.presses(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn quem_foi_dispensado_ouve_o_motivo_uma_vez() {
    let world = world(false);
    world.call("inspect", json!({})).await;
    assert!(!world.remote.is_busy());
    world.remote.leave();
    tokio::time::sleep(Duration::from_millis(300)).await;
    world.remote.dismiss("a pessoa mandou parar", true);
    let told = world.call("inspect", json!({})).await;
    assert_eq!(text(&told), "a pessoa mandou parar");
    let seen = world.call("inspect", json!({})).await;
    assert!(text(&seen).contains("Negrito"), "{seen}");
}

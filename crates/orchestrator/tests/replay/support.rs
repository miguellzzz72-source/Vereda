//! O mundo em que as gravações rodam.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use vereda_config::Config;
use vereda_domain::{
    Capability, ElementId, ElementState, Exclusions, ProviderKind, Rect, Role, RunEvent,
    TraceRecord, UiNode, WindowId, WindowIdentity, WindowInfo,
};
use vereda_orchestrator::gate::ExecutionGate;
use vereda_orchestrator::{
    ConsentPrompt, ConsentView, ExtractiveCompactor, RunHandle, RunReport, Session, SessionParts,
    SessionSettings, StatusPublisher,
};
use vereda_platform::Shielded;
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_policy::{Authorization, ConsentAuthority, ConsentRequest, RuleSet, consent_channel};
use vereda_providers::{ProviderAdapter, ScriptStep, ScriptedAdapter, ScriptedTurn, Turn};

pub const CHAT: WindowId = WindowId(1);
pub const NOTES: WindowId = WindowId(2);
pub const MESSAGE: u32 = 1;
pub const BOLD: u32 = 2;
pub const SEND: u32 = 3;
pub const MUTE: u32 = 4;

pub fn window(id: WindowId, process: &str, title: &str) -> WindowInfo {
    WindowInfo {
        identity: WindowIdentity {
            id,
            process_id: 100 + u32::try_from(id.0).unwrap(),
            process_name: process.into(),
        },
        title: title.into(),
        bounds: Rect::new(0, 0, 800, 600),
        minimized: false,
    }
}

pub fn node(number: u32, role: Role, name: &str) -> UiNode {
    UiNode {
        id: ElementId::new(number).unwrap(),
        role,
        name: name.into(),
        value: None,
        bounds: Rect::new(10, i32::try_from(number).unwrap() * 40, 100, 30),
        state: ElementState {
            enabled: true,
            focused: number == MESSAGE,
            ..ElementState::default()
        },
        capabilities: match role {
            Role::TextField => vec![Capability::SetValue],
            Role::Text => vec![],
            _ => vec![Capability::Press],
        },
    }
}

/// Um chat e um bloco de notas. Apertar um botão do chat troca a linha de estado.
pub fn desktop() -> FakeDesktop {
    let desktop = FakeDesktop::new()
        .with_window(
            window(CHAT, "chat.exe", "Conversa"),
            vec![
                node(MESSAGE, Role::TextField, "Mensagem"),
                node(BOLD, Role::Button, "Negrito"),
                node(SEND, Role::Button, "Enviar"),
                node(MUTE, Role::Button, "Silenciar"),
                node(9, Role::Text, "Pronto"),
            ],
        )
        .with_window(
            window(NOTES, "notas.exe", "Notas"),
            vec![node(MESSAGE, Role::TextField, "Texto")],
        );
    desktop.after_each(|desktop, call| {
        if let FakeCall::Invoke(target, _) = call {
            desktop.edit_nodes(target.window, |nodes| {
                if let Some(line) = nodes.iter_mut().find(|n| n.role == Role::Text) {
                    line.name = format!("{} {}", line.name, target.id);
                }
            });
        }
        Ok(())
    });
    desktop
}

#[derive(Default)]
pub struct Recorder(Mutex<Vec<TraceRecord>>);

impl StatusPublisher for Recorder {
    fn publish(&self, record: &TraceRecord) {
        self.0.lock().unwrap().push(record.clone());
    }
}

impl Recorder {
    pub fn records(&self) -> Vec<TraceRecord> {
        self.0.lock().unwrap().clone()
    }
}

/// A pessoa: aprova, nega ou não responde nunca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    Silence,
}

/// Recebe a tela e quantas perguntas já foram feitas.
pub type Meanwhile = Box<dyn Fn(&FakeDesktop, usize) + Send + Sync>;

pub struct Person {
    authority: ConsentAuthority,
    answers: Mutex<VecDeque<Answer>>,
    seen: Mutex<Vec<ConsentView>>,
    /// O que acontece na tela enquanto a pergunta está aberta.
    meanwhile: Meanwhile,
    desktop: FakeDesktop,
}

impl Person {
    pub fn seen(&self) -> Vec<ConsentView> {
        self.seen.lock().unwrap().clone()
    }
}

#[async_trait]
impl ConsentPrompt for Person {
    async fn ask(&self, view: ConsentView, request: ConsentRequest) -> Option<Authorization> {
        let count = {
            let mut seen = self.seen.lock().unwrap();
            seen.push(view);
            seen.len()
        };
        (self.meanwhile)(&self.desktop, count);
        let answer = self.answers.lock().unwrap().pop_front();
        match answer.expect("o teste não previu este pedido") {
            Answer::Yes => self.authority.approve(request).ok(),
            Answer::No => None,
            Answer::Silence => std::future::pending().await,
        }
    }
}

pub struct World {
    pub desktop: FakeDesktop,
    pub provider: Arc<ScriptedAdapter>,
    pub person: Arc<Person>,
    pub recorder: Arc<Recorder>,
    pub session: Session,
    pub handle: RunHandle,
}

pub struct Setup {
    pub config: Config,
    pub desktop: FakeDesktop,
    pub answers: Vec<Answer>,
    pub meanwhile: Meanwhile,
    pub compact_after: Option<usize>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            config: Config::default(),
            desktop: desktop(),
            answers: Vec::new(),
            meanwhile: Box::new(|_, _| {}),
            compact_after: None,
        }
    }
}

impl Setup {
    pub fn answering(answers: impl IntoIterator<Item = Answer>) -> Self {
        Self {
            answers: answers.into_iter().collect(),
            ..Self::default()
        }
    }

    pub fn play(self, script: impl IntoIterator<Item = ScriptedTurn>) -> World {
        let (authority, verifier) = consent_channel();
        let gate = ExecutionGate::new(RuleSet::builtin().unwrap(), verifier);
        let provider = Arc::new(ScriptedAdapter::new(ProviderKind::ClaudeCode, script));
        let person = Arc::new(Person {
            authority,
            answers: Mutex::new(self.answers.into()),
            seen: Mutex::default(),
            meanwhile: self.meanwhile,
            desktop: self.desktop.clone(),
        });
        let recorder = Arc::new(Recorder::default());
        let mut settings = SessionSettings::from(&self.config);
        if let Some(bytes) = self.compact_after {
            settings.compact_after_bytes = bytes;
        }
        let session = Session::new(
            SessionParts {
                platform: Arc::new(Shielded::new(self.desktop.clone(), Exclusions::default())),
                provider: Arc::clone(&provider) as Arc<dyn ProviderAdapter>,
                gate,
                consent: Arc::clone(&person) as Arc<dyn ConsentPrompt>,
                status: Arc::clone(&recorder) as Arc<dyn StatusPublisher>,
                compactor: Arc::new(ExtractiveCompactor),
            },
            settings,
        );
        World {
            handle: session.handle(),
            desktop: self.desktop,
            provider,
            person,
            recorder,
            session,
        }
    }
}

pub fn play(script: impl IntoIterator<Item = ScriptedTurn>) -> World {
    Setup::default().play(script)
}

impl World {
    pub fn presses(&self, element: u32) -> usize {
        presses(&self.desktop, element)
    }

    pub fn released(&self) -> bool {
        self.desktop.calls().contains(&FakeCall::ReleaseAll)
    }

    pub fn events(&self) -> Vec<RunEvent> {
        let records = self.recorder.records();
        records.into_iter().map(|record| record.event).collect()
    }

    /// O texto que o modelo recebeu no turno `index`, sem o histórico.
    pub fn heard(&self, index: usize) -> String {
        self.turns()[index].messages.last().unwrap().text.clone()
    }

    pub fn turns(&self) -> Vec<Turn> {
        self.provider.turns()
    }

    /// Roda e chama `during` depois de `after`, com a execução em andamento.
    pub async fn run_while(
        &mut self,
        request: &str,
        after: Duration,
        during: impl FnOnce(&RunHandle),
    ) -> RunReport {
        let handle = self.handle.clone();
        let run = self.session.run(request);
        tokio::pin!(run);
        tokio::select! {
            biased;
            report = &mut run => panic!("terminou cedo demais: {report:?}"),
            () = tokio::time::sleep(after) => {}
        }
        during(&handle);
        run.await
    }
}

pub fn presses(desktop: &FakeDesktop, element: u32) -> usize {
    let target = ElementId::new(element).unwrap();
    let hit = |call: &&FakeCall| matches!(call, FakeCall::Invoke(h, _) if h.id == target);
    desktop.calls().iter().filter(hit).count()
}

pub fn click(element: u32) -> String {
    format!(r#"{{"tool":"click","args":{{"on":"e{element}"}}}}"#)
}

pub fn step(tool: &str, args: &str) -> String {
    format!(r#"{{"tool":"{tool}","args":{args}}}"#)
}

pub fn steps(steps: &[String]) -> String {
    format!(r#"{{"steps":[{}]}}"#, steps.join(","))
}

pub fn done(text: &str) -> ScriptedTurn {
    reply(format!(r#"{{"steps":[],"done":"{text}"}}"#))
}

pub fn reply(text: impl Into<String>) -> ScriptedTurn {
    ScriptedTurn::text([text.into()])
}

/// `before`, uma pausa longa e `after`.
pub fn paused(before: &str, after: &str) -> ScriptedTurn {
    let mut turn = reply(before);
    turn.steps.push(ScriptStep::Wait(Duration::from_secs(20)));
    turn.steps.push(ScriptStep::Text(after.into()));
    turn
}

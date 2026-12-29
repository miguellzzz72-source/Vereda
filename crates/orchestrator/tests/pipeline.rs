//! Ponta a ponta: resposta do modelo em pedaços → parser → gate → ferramenta →
//! desktop falso. É o caminho que o orchestrator da próxima fatia vai seguir.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use vereda_domain::{
    ActionKey, Capability, Delivery, ElementHandle, ElementId, ElementState, Exclusions,
    PlanRevision, RawStep, Rect, Role, RunId, UiNode, WindowId, WindowIdentity, WindowInfo,
};
use vereda_orchestrator::gate::{
    ActionRequest, ExecutionGate, Fence, ProviderReadiness, Refusal, StepOrigin,
};
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_platform::{Accessibility, Shielded, WindowManager};
use vereda_policy::{
    ActionArgs, ConsentAuthority, LiveDesktop, RuleSet, TargetSpec, consent_channel,
};
use vereda_stream::{Limits, StreamEvent, StreamParser};
use vereda_tools::{ToolCall, ToolContext, ToolHost};

const APP: WindowId = WindowId(1);
const BOLD: u32 = 2;
const SEND: u32 = 3;

struct Host;

impl ToolHost for Host {
    fn pause(&self, _: Duration) {}
    fn cancelled(&self) -> bool {
        false
    }
    fn may_send_screenshots(&self) -> bool {
        false
    }
    fn may_send_ui_tree(&self) -> bool {
        true
    }
}

fn node(number: u32, role: Role, name: &str) -> UiNode {
    UiNode {
        id: ElementId::new(number).unwrap(),
        role,
        name: name.into(),
        value: None,
        bounds: Rect::new(10, i32::try_from(number).unwrap() * 40, 100, 30),
        state: ElementState {
            enabled: true,
            focused: number == 1,
            ..ElementState::default()
        },
        capabilities: vec![Capability::Press],
    }
}

struct World {
    raw: FakeDesktop,
    platform: Shielded<FakeDesktop>,
    gate: ExecutionGate,
    authority: ConsentAuthority,
    fence: Fence,
}

impl World {
    fn new() -> Self {
        let info = WindowInfo {
            identity: WindowIdentity {
                id: APP,
                process_id: 101,
                process_name: "chat.exe".into(),
            },
            title: "Conversa".into(),
            bounds: Rect::new(0, 0, 800, 600),
            minimized: false,
        };
        let nodes = vec![
            node(1, Role::TextField, "Mensagem"),
            node(BOLD, Role::Button, "Negrito"),
            node(SEND, Role::Button, "Enviar"),
        ];
        let raw = FakeDesktop::new().with_window(info, nodes);
        let (authority, verifier) = consent_channel();
        let gate = ExecutionGate::new(RuleSet::builtin().unwrap(), verifier);
        let fence = gate.begin_run(RunId(1), PlanRevision(0)).unwrap();
        gate.set_provider(ProviderReadiness::Ready);
        Self {
            platform: Shielded::new(raw.clone(), Exclusions::default()),
            raw,
            gate,
            authority,
            fence,
        }
    }

    fn window(&self) -> WindowInfo {
        self.platform.windows().unwrap()[0].clone()
    }

    fn observe(&self) {
        let ticket = self.gate.begin_observation();
        let snapshot = self.platform.ui_tree(APP).unwrap();
        self.gate.observe(ticket, snapshot).unwrap();
    }

    fn live(&self) -> LiveDesktop {
        LiveDesktop {
            windows: self.platform.windows().unwrap(),
            foreground: self
                .platform
                .foreground_window()
                .unwrap()
                .map(|w| w.identity),
            focus: self.platform.focused_element().unwrap(),
            generation: Some(self.platform.ui_tree(APP).unwrap().generation),
        }
    }

    fn request(&self, step: &RawStep, seq: u64, origin: StepOrigin) -> ActionRequest {
        let element = ToolCall::parse(step).unwrap().element().unwrap();
        let generation = self.platform.ui_tree(APP).unwrap().generation;
        ActionRequest::new(
            ActionKey {
                run: RunId(1),
                revision: PlanRevision(0),
                seq,
            },
            self.fence,
            origin,
            step.tool,
            ActionArgs::parse(&step.args).unwrap(),
            TargetSpec::Element {
                window: self.window().identity,
                handle: ElementHandle {
                    window: APP,
                    generation,
                    id: element,
                },
            },
        )
    }

    /// Efetiva uma ação já avaliada e a executa exatamente como o gate a viu.
    fn carry_out(&self, permit: vereda_orchestrator::gate::Permit) -> Delivery {
        let action = self.gate.commit(permit, &self.live()).unwrap();
        let call = ToolCall::parse(&RawStep {
            tool: action.request().tool,
            args: action.request().args.canonical().to_owned(),
        })
        .unwrap();
        let context = ToolContext::new(
            &self.platform,
            &Host,
            self.window(),
            action.snapshot().cloned(),
        )
        .unwrap();
        let done = call.execute(&context);
        assert!(done.error.is_none(), "{done:?}");
        self.gate.finish(action, done.delivery).unwrap().delivery
    }

    fn presses(&self, element: u32) -> usize {
        let target = ElementId::new(element).unwrap();
        self.raw
            .calls()
            .iter()
            .filter(|c| matches!(c, FakeCall::Invoke(handle, _) if handle.id == target))
            .count()
    }
}

/// A resposta do modelo, entregue em pedaços de 7 bytes como numa conexão lenta.
fn reply() -> Vec<RawStep> {
    let text = r#"{"say":"Vou enviar.","steps":[
        {"tool":"click","args":{"on":"e2"}},
        {"tool":"click","args":{"on":"e3"}}]}"#;
    let mut parser = StreamParser::new(Limits::default());
    let mut events = Vec::new();
    for chunk in text.as_bytes().chunks(7) {
        parser.push(chunk, &mut events).unwrap();
    }
    parser.finish().unwrap();
    events
        .into_iter()
        .filter_map(|event| match event {
            StreamEvent::Step(step) => Some(step),
            _ => None,
        })
        .collect()
}

#[test]
fn a_harmless_step_runs_and_sending_waits_for_the_user() {
    let world = World::new();
    let steps = reply();
    assert_eq!(steps.len(), 2);

    world.observe();
    let bold = world.request(&steps[0], 1, StepOrigin::Streamed);
    let permit = world.gate.evaluate(&bold, &world.live(), None).unwrap();
    assert_eq!(world.carry_out(permit), Delivery::Delivered);

    world.observe();
    let send = world.request(&steps[1], 2, StepOrigin::Streamed);
    let Err(Refusal::NeedsConsent(needed)) = world.gate.evaluate(&send, &world.live(), None) else {
        panic!("enviar deveria pedir consentimento");
    };
    assert_eq!(world.presses(SEND), 0);

    let grant = world.authority.approve(needed.request).unwrap();
    let permit = world
        .gate
        .evaluate(&send, &world.live(), Some(grant))
        .unwrap();
    assert_eq!(world.carry_out(permit), Delivery::Delivered);
    assert_eq!(world.presses(SEND), 1);

    // A resposta completa repete os passos: nada roda de novo.
    world.observe();
    for (index, step) in steps.iter().enumerate() {
        let seq = u64::try_from(index).unwrap() + 1;
        let echo = world.request(step, seq, StepOrigin::FinalResponse);
        assert!(world.gate.evaluate(&echo, &world.live(), None).is_err());
    }
    assert_eq!((world.presses(BOLD), world.presses(SEND)), (1, 1));
}

#[test]
fn stopping_between_the_decision_and_the_action_stops_it() {
    let world = World::new();
    let steps = reply();
    world.observe();
    let bold = world.request(&steps[0], 1, StepOrigin::Streamed);
    let permit = world.gate.evaluate(&bold, &world.live(), None).unwrap();
    world.gate.cancel();
    assert!(world.gate.commit(permit, &world.live()).is_err());
    assert!(world.raw.calls().is_empty());
}

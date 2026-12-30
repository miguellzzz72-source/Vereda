//! Um gate com uma tela de conversa: campo de mensagem, enviar, negrito e excluir.

#![allow(clippy::unwrap_used, dead_code)]

use vereda_domain::{
    ActionKey, Capability, Delivery, ElementHandle, ElementId, ElementState, PlanRevision, Rect,
    Role, RunId, SnapshotGeneration, ToolName, UiNode, UiSnapshot, WindowId, WindowIdentity,
    WindowInfo,
};
use vereda_orchestrator::gate::{
    ActionRequest, ExecutionGate, Fence, Hold, ObservationError, Permit, ProviderReadiness,
    Refusal, Rejection, Scope, StepOrigin,
};
use vereda_policy::{
    ActionArgs, Authorization, ConsentAuthority, ConsentRequest, LiveDesktop, RuleSet, TargetSpec,
    consent_channel,
};

pub const MESSAGE: u32 = 1;
pub const SEND: u32 = 2;
pub const BOLD: u32 = 3;
pub const DELETE: u32 = 4;

pub fn window() -> WindowInfo {
    WindowInfo {
        identity: WindowIdentity {
            id: WindowId(1),
            process_id: 101,
            process_name: "chat.exe".into(),
        },
        title: "Conversa".into(),
        bounds: Rect::new(0, 0, 800, 600),
        minimized: false,
    }
}

pub fn node(number: u32, role: Role, name: &str) -> UiNode {
    let row = i32::try_from(number).unwrap() * 40;
    UiNode {
        id: ElementId::new(number).unwrap(),
        role,
        name: name.into(),
        value: None,
        bounds: Rect::new(10, row, 100, 30),
        state: ElementState {
            enabled: true,
            focused: number == MESSAGE,
            ..ElementState::default()
        },
        capabilities: match role {
            Role::TextField => vec![Capability::Press, Capability::SetValue],
            _ => vec![Capability::Press],
        },
    }
}

pub fn screen(generation: u64) -> UiSnapshot {
    UiSnapshot {
        generation: SnapshotGeneration(generation),
        window: window(),
        nodes: vec![
            node(MESSAGE, Role::TextField, "Mensagem"),
            node(SEND, Role::Button, "Enviar"),
            node(BOLD, Role::Button, "Negrito"),
            node(DELETE, Role::Button, "Excluir"),
        ],
    }
}

pub fn live() -> LiveDesktop {
    live_at(1)
}

pub fn live_at(generation: u64) -> LiveDesktop {
    LiveDesktop {
        foreground: Some(window().identity),
        windows: vec![window()],
        focus: Some(node(MESSAGE, Role::TextField, "Mensagem")),
        generation: Some(SnapshotGeneration(generation)),
    }
}

pub fn new_gate() -> (ExecutionGate, ConsentAuthority) {
    gate_within(Scope::default())
}

pub fn gate_within(scope: Scope) -> (ExecutionGate, ConsentAuthority) {
    let (authority, verifier) = consent_channel();
    let gate = ExecutionGate::within(scope, RuleSet::builtin().unwrap(), verifier);
    (gate, authority)
}

pub struct Desk {
    pub gate: ExecutionGate,
    pub authority: ConsentAuthority,
    pub fence: Fence,
    pub run: RunId,
    pub revision: PlanRevision,
    pub generation: u64,
    /// O texto no campo de mensagem, se algum já foi escrito.
    pub message: Option<String>,
}

impl Desk {
    /// Execução iniciada, provedor pronto e tela observada na geração 1.
    pub fn new() -> Self {
        Self::within(Scope::default())
    }

    /// O mesmo, com o alcance de um modo.
    pub fn within(scope: Scope) -> Self {
        let (gate, authority) = gate_within(scope);
        let (run, revision) = (RunId(1), PlanRevision(0));
        let fence = gate.begin_run(run, revision).unwrap();
        gate.set_provider(ProviderReadiness::Ready);
        let desk = Self {
            gate,
            authority,
            fence,
            run,
            revision,
            generation: 1,
            message: None,
        };
        desk.look().unwrap();
        desk
    }

    /// Lê a tela de novo, sem que ela tenha mudado.
    pub fn look(&self) -> Result<(), ObservationError> {
        let ticket = self.gate.begin_observation();
        let mut snapshot = screen(self.generation);
        snapshot.nodes[0].value.clone_from(&self.message);
        self.gate.observe(ticket, snapshot)
    }

    pub fn screen_changed(&mut self) {
        self.generation += 1;
        self.look().unwrap();
    }

    pub fn key(&self, seq: u64) -> ActionKey {
        ActionKey {
            run: self.run,
            revision: self.revision,
            seq,
        }
    }

    pub fn click(&self, seq: u64, element: u32) -> ActionRequest {
        ActionRequest::new(
            self.key(seq),
            self.fence,
            StepOrigin::Streamed,
            ToolName::Click,
            ActionArgs::parse(&format!(r#"{{"on":"e{element}"}}"#)).unwrap(),
            TargetSpec::Element {
                window: window().identity,
                handle: ElementHandle {
                    window: window().identity.id,
                    generation: SnapshotGeneration(self.generation),
                    id: ElementId::new(element).unwrap(),
                },
            },
        )
    }

    pub fn open_url(&self, seq: u64) -> ActionRequest {
        ActionRequest::new(
            self.key(seq),
            self.fence,
            StepOrigin::Streamed,
            ToolName::OpenUrl,
            ActionArgs::parse(r#"{"url":"https://example.com"}"#).unwrap(),
            TargetSpec::Desktop,
        )
    }

    pub fn press(&self, seq: u64, hotkey: &str) -> ActionRequest {
        ActionRequest::new(
            self.key(seq),
            self.fence,
            StepOrigin::Streamed,
            ToolName::PressKeys,
            ActionArgs::parse(&format!(r#"{{"keys":"{hotkey}"}}"#)).unwrap(),
            TargetSpec::Focus {
                window: window().identity,
                generation: SnapshotGeneration(self.generation),
            },
        )
    }

    /// O pedido com outra ferramenta e outros argumentos, sobre o foco.
    pub fn on_focus(&self, seq: u64, tool: ToolName, args: &str) -> ActionRequest {
        let mut request = self.press(seq, "tab");
        request.tool = tool;
        request.args = ActionArgs::parse(args).unwrap();
        request
    }

    pub fn live(&self) -> LiveDesktop {
        live_at(self.generation)
    }

    /// Efetiva e entrega, observando a tela antes.
    pub fn run(&self, request: &ActionRequest) {
        self.look().unwrap();
        let action = self.gate.commit(self.permit(request), &self.live());
        let settled = self.gate.finish(action.unwrap(), Delivery::Delivered);
        assert!(!settled.unwrap().must_release_inputs);
        self.look().unwrap();
    }

    pub fn ask(&self, request: &ActionRequest) -> ConsentRequest {
        match self.gate.evaluate(request, &self.live(), None) {
            Err(Refusal::NeedsConsent(needed)) => needed.request,
            other => panic!("esperava um pedido de consentimento: {other:?}"),
        }
    }

    pub fn authorize(&self, request: &ActionRequest) -> Authorization {
        self.authority.approve(self.ask(request)).unwrap()
    }

    pub fn permit(&self, request: &ActionRequest) -> Permit {
        self.gate.evaluate(request, &self.live(), None).unwrap()
    }

    pub fn authorized_permit(&self, request: &ActionRequest) -> Permit {
        let grant = self.authorize(request);
        self.gate
            .evaluate(request, &self.live(), Some(grant))
            .unwrap()
    }
}

pub fn rejected<T: std::fmt::Debug>(result: Result<T, Refusal>) -> Rejection {
    match result {
        Err(Refusal::Rejected(rejection)) => rejection,
        other => panic!("esperava uma recusa: {other:?}"),
    }
}

pub fn held<T: std::fmt::Debug>(result: Result<T, Refusal>) -> Hold {
    match result {
        Err(Refusal::Hold(hold)) => hold,
        other => panic!("esperava uma espera: {other:?}"),
    }
}

pub fn asks<T: std::fmt::Debug>(result: Result<T, Refusal>) -> bool {
    matches!(result, Err(Refusal::NeedsConsent(_)))
}

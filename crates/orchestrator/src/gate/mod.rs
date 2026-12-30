//! O único caminho pelo qual uma ação chega à máquina.
//!
//! 1. [`ExecutionGate::evaluate`] responde com uma [`Permit`], uma espera, uma
//!    recusa ou um pedido de consentimento.
//! 2. [`ExecutionGate::commit`] consome a permissão, confere tudo de novo e
//!    devolve um [`InFlight`]. Só quem tem um `InFlight` deve agir.
//! 3. [`ExecutionGate::finish`] registra o que se sabe da entrega.
//!
//! Uma autorização vale para uma ação, na situação em que a pessoa aprovou. Ela
//! morre com um cancelamento, uma correção, qualquer ação do agente que mexa na
//! tela, dois minutos de espera ou uma mudança no que a pessoa viu. Uma tela que
//! só trocou de geração não a mata: se a recusa for passageira, o gate a guarda
//! para o mesmo passo, e basta observar de novo e avaliar sem autorização.
//!
//! O estado fica sob um bloqueio curto, sem IO, então cancelar nunca espera uma
//! ação terminar. Se o gate falhar por dentro, tudo passa a ser recusado.

mod action;
mod decide;
mod facts;
mod ledger;
mod refusal;
mod request;
mod scope;
mod screen;

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use vereda_domain::{
    ActionKey, CancelGeneration, Delivery, IntentGeneration, PlanRevision, RiskTier, RunId,
    ToolName, UiSnapshot, WindowIdentity,
};
use vereda_policy::{
    Authorization, CallDetails, ClipboardState, ConsentSerial, ConsentVerifier, LiveDesktop,
    RuleSet,
};

pub use action::{InFlight, Permit, Settled};
pub use ledger::MAX_STEPS;
pub use refusal::{
    ConsentNeeded, ForeignAction, Hold, ObservationError, Refusal, Rejection, RunError,
};
pub use request::{ActionRequest, Fence, ProviderReadiness, StepOrigin};
pub use scope::Scope;
pub use screen::ObservationTicket;

use ledger::{Journal, StepLog};
use screen::ScreenState;

#[derive(Debug)]
struct ActiveRun {
    id: RunId,
    revision: PlanRevision,
}

/// A ação em andamento e o que muda quando ela terminar.
#[derive(Debug)]
struct Current {
    key: ActionKey,
    disturbs_screen: bool,
    /// Substitui o que havia na área de transferência por um texto comum.
    copies_plain_text: bool,
}

#[derive(Debug)]
struct State {
    run: Option<ActiveRun>,
    used_runs: HashSet<RunId>,
    halted: bool,
    provider: ProviderReadiness,
    screen: ScreenState,
    steps: StepLog,
    committed: HashSet<ActionKey>,
    in_flight: Option<Current>,
    clipboard: ClipboardState,
    journal: Journal,
    /// Consentimentos pedidos até aqui não valem mais.
    consent_floor: ConsentSerial,
    /// Aprovação cuja ação foi recusada por um motivo passageiro.
    kept: Option<(ActionKey, Authorization)>,
}

impl State {
    /// Nada do que a pessoa aprovou até agora vale daqui em diante.
    fn expire_consents(&mut self, latest: ConsentSerial) {
        self.consent_floor = latest;
        self.kept = None;
    }

    /// Guarda a aprovação se tentar de novo faz sentido. Ela é conferida outra vez
    /// ao ser usada, como qualquer outra.
    fn keep(&mut self, key: ActionKey, grant: Option<Authorization>, refusal: &Refusal) {
        if let Some(grant) = grant.filter(|_| refusal.is_passing()) {
            self.kept = Some((key, grant));
        }
    }
}

/// Estado comum ao gate, às permissões e ao cancelador. O endereço dele é a
/// identidade do gate.
#[derive(Debug)]
struct Shared {
    scope: Scope,
    rules: RuleSet,
    verifier: ConsentVerifier,
    cancel: AtomicU64,
    intent: AtomicU64,
    state: Mutex<State>,
}

impl Shared {
    fn fence(&self) -> Fence {
        Fence {
            cancel: CancelGeneration(self.cancel.load(Ordering::SeqCst)),
            intent: IntentGeneration(self.intent.load(Ordering::SeqCst)),
        }
    }

    /// Para decidir: um gate que falhou no meio de uma mudança não é confiável.
    fn sound(&self) -> Result<MutexGuard<'_, State>, Rejection> {
        self.state.lock().map_err(|_| Rejection::Broken)
    }

    /// Para cancelar e registrar, que precisam funcionar mesmo num gate quebrado.
    fn any(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cancel(&self, halt: bool) {
        // Antes do bloqueio, para que uma ação em andamento perceba na hora.
        self.cancel.fetch_add(1, Ordering::SeqCst);
        let mut state = self.any();
        state.run = None;
        state.halted |= halt;
        state.expire_consents(self.verifier.latest());
    }

    fn settle(&self, key: ActionKey, delivery: Delivery) {
        let mut state = self.any();
        let Some(current) = state.in_flight.take_if(|current| current.key == key) else {
            return;
        };
        if current.disturbs_screen {
            // Capturas feitas durante a ação podem ser de antes do efeito dela.
            state.screen.invalidate();
        }
        if current.copies_plain_text && delivery == Delivery::Delivered {
            state.clipboard = ClipboardState::Plain;
        }
    }
}

/// Cancela de qualquer thread, como a do atalho de emergência.
#[derive(Debug, Clone)]
pub struct CancelHandle(Arc<Shared>);

impl CancelHandle {
    /// Encerra a execução. Nada pedido, permitido ou autorizado antes é efetivado.
    pub fn cancel(&self) {
        self.0.cancel(false);
    }

    /// Cancela e trava o gate até [`ExecutionGate::rearm`].
    pub fn emergency_stop(&self) {
        self.0.cancel(true);
    }
}

#[derive(Debug)]
pub struct ExecutionGate {
    shared: Arc<Shared>,
}

impl ExecutionGate {
    /// Começa sem execução ativa, sem tela observada e com o provedor desconhecido.
    ///
    /// A autoridade do mesmo canal de `verifier` deve ficar só com a interface.
    pub fn new(rules: RuleSet, verifier: ConsentVerifier) -> Self {
        Self::within(Scope::default(), rules, verifier)
    }

    /// Um gate que só conhece as ferramentas de um modo.
    pub fn within(scope: Scope, rules: RuleSet, verifier: ConsentVerifier) -> Self {
        let state = State {
            run: None,
            used_runs: HashSet::new(),
            halted: false,
            provider: ProviderReadiness::Unknown,
            screen: ScreenState::default(),
            steps: StepLog::default(),
            committed: HashSet::new(),
            in_flight: None,
            clipboard: ClipboardState::Unknown,
            journal: Journal::default(),
            consent_floor: verifier.latest(),
            kept: None,
        };
        Self {
            shared: Arc::new(Shared {
                scope,
                rules,
                verifier,
                cancel: AtomicU64::new(0),
                intent: AtomicU64::new(0),
                state: Mutex::new(state),
            }),
        }
    }

    /// As gerações em vigor. Leia antes de chamar o modelo; ver [`Fence`].
    pub fn fence(&self) -> Fence {
        self.shared.fence()
    }

    /// Inicia uma execução. O ID nunca pode ter sido usado neste gate.
    pub fn begin_run(&self, id: RunId, revision: PlanRevision) -> Result<Fence, RunError> {
        let mut state = self.shared.any();
        if state.halted {
            return Err(RunError::Halted);
        }
        if state.run.is_some() {
            return Err(RunError::RunActive);
        }
        if !state.used_runs.insert(id) {
            return Err(RunError::RunReused);
        }
        state.run = Some(ActiveRun { id, revision });
        state.steps.clear();
        state.committed.clear();
        state.screen.invalidate();
        state.expire_consents(self.shared.verifier.latest());
        Ok(self.shared.fence())
    }

    /// Encerra a execução normalmente. As ações dela deixam de ser aceitas.
    pub fn end_run(&self) {
        self.shared.cancel(false);
    }

    /// O modelo replanejou. Permissões da revisão anterior deixam de valer.
    ///
    /// Chame também antes de cada nova resposta do modelo: o gate reconhece a
    /// resposta final como repetição da parcial só dentro da mesma revisão, e um
    /// passo igual da resposta seguinte seria tomado por eco. Ao repetir uma
    /// chamada interrompida, mantenha a revisão e numere os passos do início.
    pub fn start_revision(&self, revision: PlanRevision) -> Result<(), RunError> {
        let mut state = self.shared.any();
        let run = state.run.as_mut().ok_or(RunError::NoActiveRun)?;
        if revision <= run.revision {
            return Err(RunError::RevisionNotNewer);
        }
        run.revision = revision;
        state.steps.clear();
        Ok(())
    }

    /// O usuário corrigiu ou redirecionou o pedido. Devolve a nova cerca.
    ///
    /// Os passos da resposta corrigida são esquecidos, mas as chaves já efetivadas
    /// continuam gastas: chame [`Self::start_revision`] ou use números novos.
    #[must_use = "os próximos passos precisam da nova cerca"]
    pub fn correct_intent(&self) -> Fence {
        self.shared.intent.fetch_add(1, Ordering::SeqCst);
        let mut state = self.shared.any();
        state.expire_consents(self.shared.verifier.latest());
        // Eles têm a cerca antiga e não voltam: não podem engolir passos novos.
        state.steps.clear();
        self.shared.fence()
    }

    /// Ver [`CancelHandle::cancel`].
    pub fn cancel(&self) {
        self.shared.cancel(false);
    }

    pub fn canceller(&self) -> CancelHandle {
        CancelHandle(Arc::clone(&self.shared))
    }

    /// Libera o gate depois de uma parada de emergência. Só por um gesto do usuário.
    pub fn rearm(&self) {
        self.shared.any().halted = false;
    }

    pub fn set_provider(&self, readiness: ProviderReadiness) {
        self.shared.any().provider = readiness;
    }

    /// Chame antes de começar a ler a tela.
    pub fn begin_observation(&self) -> ObservationTicket {
        self.shared.any().screen.ticket()
    }

    /// Entrega o retrato lido. Um erro mantém o que já se sabia.
    pub fn observe(
        &self,
        ticket: ObservationTicket,
        snapshot: UiSnapshot,
    ) -> Result<(), ObservationError> {
        self.shared.any().screen.observe(ticket, snapshot)
    }

    /// A janela navegou, por nossa ação ou não. Alvos dela só voltam a valer com
    /// um retrato de geração maior.
    pub fn navigated(&self, window: &WindowIdentity) {
        self.shared.any().screen.navigated(window);
    }

    /// Diz se a ação passaria agora. Não muda nada na máquina.
    ///
    /// `live` deve ser lido do sistema imediatamente antes.
    ///
    /// Se [`Refusal::is_passing`], a autorização entregue fica guardada para esta
    /// chave: observe a tela, atualize o alvo com [`TargetSpec::carry_to`] e avalie
    /// de novo com `None`. Em qualquer outra recusa ela se perde, e avaliar com
    /// `None` abre um pedido novo.
    ///
    /// [`TargetSpec::carry_to`]: vereda_policy::TargetSpec::carry_to
    pub fn evaluate(
        &self,
        request: &ActionRequest,
        live: &LiveDesktop,
        authorization: Option<Authorization>,
    ) -> Result<Permit, Refusal> {
        let mut state = self.shared.sound()?;
        decide::is_current(&self.shared, &state, request)?;
        state.steps.admit(request)?;
        let kept = state.kept.take_if(|(key, _)| *key == request.key);
        let is_kept = authorization.is_none();
        let mut authorization = authorization.or(kept.map(|(_, grant)| grant));
        let decide = |state: &State, grant: Option<&Authorization>| {
            decide::decide(&self.shared, state, request, live, grant).map(drop)
        };
        let mut result = decide(&state, authorization.as_ref());
        if is_kept && matches!(&result, Err(refusal) if refusal.is_about_consent()) {
            // Quem chama nem sabe que ela existia: é só perguntar de novo.
            authorization = None;
            result = decide(&state, None);
        }
        if let Err(refusal) = result {
            state.keep(request.key, authorization, &refusal);
            return Err(refusal);
        }
        Ok(Permit {
            shared: Arc::clone(&self.shared),
            request: request.clone(),
            authorization,
        })
    }

    /// Consome a permissão e confere tudo de novo, contra o estado de agora.
    ///
    /// `live` deve ser lido outra vez, não reaproveitado de `evaluate`. Uma
    /// recusa também gasta a permissão; a autorização dela tem o mesmo destino que
    /// em [`Self::evaluate`].
    pub fn commit(&self, permit: Permit, live: &LiveDesktop) -> Result<InFlight, Refusal> {
        if !Arc::ptr_eq(&self.shared, &permit.shared) {
            return Err(Rejection::ForeignPermit.into());
        }
        let Permit {
            shared,
            request,
            authorization,
        } = permit;
        let mut state = shared.sound()?;
        decide::is_current(&shared, &state, &request)?;
        let decision = decide::decide(&shared, &state, &request, live, authorization.as_ref());
        let decision = match decision {
            Ok(decision) => decision,
            Err(refusal) => {
                state.keep(request.key, authorization, &refusal);
                return Err(refusal);
            }
        };
        let (target, tier) = (decision.target, decision.tier);
        if let Some(grant) = authorization {
            grant
                .redeem(&shared.verifier, &target, request.tool, &request.args)
                .map_err(Rejection::Authorization)?;
        }
        state.committed.insert(request.key);
        let copied = copied_by(request.tool, &decision.details);
        let disturbs_screen = facts::disturbs_screen(request.tool);
        state.in_flight = Some(Current {
            key: request.key,
            disturbs_screen,
            copies_plain_text: copied == Some(ClipboardState::Plain),
        });
        // O perigoso vale desde já; o inofensivo, só depois de confirmada a cópia.
        if let Some(copied) = copied.filter(|state| *state != ClipboardState::Plain) {
            state.clipboard = copied;
        }
        if tier == RiskTier::Consequential {
            state.journal.record(&request, &target);
        }
        if disturbs_screen || tier == RiskTier::Consequential {
            // O que a pessoa aprovou antes supunha a situação anterior: a mensagem
            // pode ser outra, ou já ter sido enviada por outro caminho.
            state.expire_consents(shared.verifier.latest());
        }
        let snapshot = decide::relevant(state.screen.snapshot(), &request).cloned();
        drop(state);
        Ok(InFlight {
            shared,
            request,
            tier,
            snapshot,
            settled: false,
        })
    }

    /// Registra a entrega. Na dúvida, informe [`Delivery::Uncertain`].
    pub fn finish(
        &self,
        mut action: InFlight,
        delivery: Delivery,
    ) -> Result<Settled, ForeignAction> {
        if !Arc::ptr_eq(&self.shared, &action.shared) {
            return Err(ForeignAction);
        }
        self.shared.settle(action.key(), delivery);
        action.settled = true;
        let tier = action.tier;
        Ok(Settled {
            key: action.key(),
            tier,
            delivery,
            must_release_inputs: delivery != Delivery::Delivered || action.should_stop(),
            may_auto_retry: tier != RiskTier::Consequential && delivery.may_auto_retry(tier),
        })
    }
}

fn copied_by(tool: ToolName, details: &CallDetails) -> Option<ClipboardState> {
    match tool {
        ToolName::WriteClipboard if details.types_control_keys => Some(ClipboardState::ControlKeys),
        ToolName::WriteClipboard => Some(ClipboardState::Plain),
        ToolName::CopyFiles => Some(ClipboardState::Files),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_que_falhou_por_dentro_recusa_tudo_mas_ainda_cancela() {
        let (_authority, verifier) = vereda_policy::consent_channel();
        let gate = ExecutionGate::new(RuleSet::builtin().unwrap(), verifier);
        let fence = gate.begin_run(RunId(1), PlanRevision(0)).unwrap();
        let shared = Arc::clone(&gate.shared);
        let crashed = std::thread::spawn(move || {
            let _guard = shared.state.lock().unwrap();
            panic!("falha simulada");
        });
        assert!(crashed.join().is_err());

        let request = ActionRequest::new(
            ActionKey {
                run: RunId(1),
                revision: PlanRevision(0),
                seq: 0,
            },
            fence,
            StepOrigin::Streamed,
            vereda_domain::ToolName::Finish,
            vereda_policy::ActionArgs::parse(r#"{"summary":"fim"}"#).unwrap(),
            vereda_policy::TargetSpec::Desktop,
        );
        let result = gate.evaluate(&request, &LiveDesktop::default(), None);
        assert!(matches!(result, Err(Refusal::Rejected(Rejection::Broken))));
        gate.canceller().emergency_stop();
        assert_ne!(gate.fence(), fence);
    }
}

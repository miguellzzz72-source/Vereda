//! Sequências aleatórias de operações, conferidas por um modelo independente.
//!
//! O modelo não consulta o gate para saber o que deveria acontecer: ele anota o
//! instante de cada cancelamento, correção, observação, aprovação e entrega, e
//! toda efetivação aceita precisa ser explicada por essas anotações.

#![allow(clippy::unwrap_used)]

mod common;

use std::cell::Cell;
use std::collections::HashSet;

use common::*;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use vereda_domain::{ActionKey, Delivery, PlanRevision, RunId};
use vereda_orchestrator::gate::{
    ActionRequest, InFlight, Permit, ProviderReadiness, Refusal, StepOrigin,
};
use vereda_policy::{Authorization, ConsentRequest};

#[derive(Debug, Clone)]
enum Op {
    Cancel,
    EmergencyAndRearm,
    BeginRun,
    Correct,
    Revise,
    Navigate,
    /// Só a geração muda, como com um relógio ou uma animação.
    ScreenChanges,
    /// O texto a enviar passa a ser outro.
    MessageChanges,
    Look,
    Provider(bool),
    Evaluate {
        seq: u64,
        element: u32,
        is_final: bool,
        /// Usa a cerca de antes do último cancelamento ou correção.
        old_fence: bool,
        with_grant: bool,
    },
    Approve,
    /// Aprova o último pedido e já reapresenta a ação com a autorização.
    ApproveAndRetry {
        seq: u64,
    },
    /// O mesmo, mas a tela muda de geração antes de efetivar. Depois observa e
    /// tenta outra vez sem apresentar a autorização.
    ApproveAndFlicker {
        seq: u64,
    },
    Commit(prop::sample::Index),
    Finish(Delivery),
    Abandon,
}

fn op() -> impl Strategy<Value = Op> {
    let delivery = prop::sample::select(vec![
        Delivery::NotSent,
        Delivery::Delivered,
        Delivery::Uncertain,
    ]);
    let element = prop::sample::select(vec![BOLD, SEND, DELETE]);
    let flag = |weight| prop::bool::weighted(weight);
    let evaluate = (0..12u64, element, flag(0.2), flag(0.1), flag(0.7)).prop_map(
        |(seq, element, is_final, old_fence, with_grant)| Op::Evaluate {
            seq,
            element,
            is_final,
            old_fence,
            with_grant,
        },
    );
    prop_oneof![
        1 => Just(Op::Cancel),
        1 => Just(Op::EmergencyAndRearm),
        12 => Just(Op::BeginRun),
        1 => Just(Op::Correct),
        1 => Just(Op::Revise),
        1 => Just(Op::Navigate),
        6 => Just(Op::ScreenChanges),
        1 => Just(Op::MessageChanges),
        16 => Just(Op::Look),
        1 => prop::bool::weighted(0.8).prop_map(Op::Provider),
        24 => evaluate,
        6 => Just(Op::Approve),
        14 => (0..12u64).prop_map(|seq| Op::ApproveAndRetry { seq }),
        8 => (0..12u64).prop_map(|seq| Op::ApproveAndFlicker { seq }),
        14 => any::<prop::sample::Index>().prop_map(Op::Commit),
        14 => delivery.prop_map(Op::Finish),
        1 => Just(Op::Abandon),
    ]
}

/// O que a pessoa aprovou, e quando o pedido foi aberto.
#[derive(Debug, Clone, Copy)]
struct Approval {
    element: u32,
    message: u64,
    generation: u64,
    opened_at: u64,
}

struct Issued {
    permit: Permit,
    request: ActionRequest,
    element: u32,
    generation: u64,
    issued_at: u64,
    approval: Option<Approval>,
}

struct Pending {
    request: ConsentRequest,
    approval: Approval,
}

struct World {
    desk: Desk,
    now: u64,
    runs: u128,
    old_fence: vereda_orchestrator::gate::Fence,
    run_active: bool,
    provider_ready: bool,
    screen_known: bool,
    last_cancel: u64,
    last_correction: u64,
    last_revision: u64,
    last_action: u64,
    message: u64,
    /// Aprovações já usadas, pelo instante do pedido.
    spent: HashSet<u64>,
    /// A aprovação que o gate deveria estar guardando, e para que passo.
    kept: Option<(ActionKey, Approval)>,
    /// Última entrega possível de cada botão, por elemento.
    delivered: [Option<u64>; 5],
    committed: HashSet<ActionKey>,
    pending: Vec<Pending>,
    grants: Vec<(Authorization, Approval)>,
    permits: Vec<Issued>,
    action: Option<(InFlight, u32)>,
}

#[derive(Default)]
struct Coverage {
    reversible: Cell<u32>,
    consequential: Cell<u32>,
    repeated: Cell<u32>,
    kept: Cell<u32>,
    carried: Cell<u32>,
    refused: Cell<u32>,
}

fn bump(counter: &Cell<u32>) {
    counter.set(counter.get() + 1);
}

impl World {
    fn new() -> Self {
        let desk = Desk::new();
        Self {
            old_fence: desk.fence,
            desk,
            now: 1,
            runs: 1,
            run_active: true,
            provider_ready: true,
            screen_known: true,
            last_cancel: 0,
            last_correction: 0,
            last_revision: 0,
            last_action: 0,
            message: 0,
            spent: HashSet::new(),
            kept: None,
            delivered: [None; 5],
            committed: HashSet::new(),
            pending: Vec::new(),
            grants: Vec::new(),
            permits: Vec::new(),
            action: None,
        }
    }

    fn step(&mut self, op: Op, coverage: &Coverage) -> Result<(), TestCaseError> {
        self.now += 1;
        match op {
            Op::Cancel => {
                self.desk.gate.cancel();
                self.cancelled();
            }
            Op::EmergencyAndRearm => {
                self.desk.gate.canceller().emergency_stop();
                self.desk.gate.rearm();
                self.cancelled();
            }
            Op::BeginRun => {
                if !self.run_active {
                    self.runs += 1;
                    self.desk.run = RunId(self.runs);
                    self.desk.revision = PlanRevision(0);
                    let begun = self.desk.gate.begin_run(self.desk.run, PlanRevision(0));
                    self.desk.fence = begun.unwrap();
                    self.run_active = true;
                    self.screen_known = false;
                }
            }
            Op::Correct => {
                self.old_fence = self.desk.fence;
                self.desk.fence = self.desk.gate.correct_intent();
                self.last_correction = self.now;
            }
            Op::Revise => {
                if self.run_active {
                    self.desk.revision.0 += 1;
                    let started = self.desk.gate.start_revision(self.desk.revision);
                    prop_assert!(started.is_ok());
                    self.last_revision = self.now;
                }
            }
            Op::Navigate => {
                self.desk.gate.navigated(&window().identity);
                self.screen_known = false;
                // A página antiga, sem mudança, não pode ser aceita.
                prop_assert!(self.desk.look().is_err());
            }
            Op::ScreenChanges => {
                self.desk.generation += 1;
                self.look();
            }
            Op::MessageChanges => {
                self.message += 1;
                self.desk.message = Some(format!("mensagem {}", self.message));
                self.desk.generation += 1;
                self.look();
            }
            Op::Look => self.look(),
            Op::Provider(ready) => {
                self.provider_ready = ready;
                self.desk.gate.set_provider(if ready {
                    ProviderReadiness::Ready
                } else {
                    ProviderReadiness::Unknown
                });
            }
            Op::Evaluate {
                seq,
                element,
                is_final,
                old_fence,
                with_grant,
            } => self.evaluate(seq, element, is_final, old_fence, with_grant, coverage),
            Op::Approve => {
                self.approve();
            }
            Op::ApproveAndRetry { seq } => {
                if let Some(element) = self.approve() {
                    self.evaluate(seq, element, false, false, true, coverage);
                }
            }
            Op::ApproveAndFlicker { seq } => {
                if let Some(element) = self.approve() {
                    let before = self.permits.len();
                    self.evaluate(seq, element, false, false, true, coverage);
                    self.desk.generation += 1;
                    if self.permits.len() > before
                        && let Some(issued) = self.permits.pop()
                    {
                        self.commit(issued, coverage)?;
                    }
                    self.look();
                    self.now += 1;
                    self.evaluate(seq, element, false, false, false, coverage);
                }
            }
            Op::Commit(index) => {
                if !self.permits.is_empty() {
                    let chosen = index.index(self.permits.len());
                    let issued = self.permits.swap_remove(chosen);
                    self.commit(issued, coverage)?;
                }
            }
            Op::Finish(delivery) => {
                if let Some((action, element)) = self.action.take() {
                    self.desk.gate.finish(action, delivery).unwrap();
                    self.settled(element);
                }
            }
            Op::Abandon => {
                if let Some((action, element)) = self.action.take() {
                    drop(action);
                    self.settled(element);
                }
            }
        }
        Ok(())
    }

    fn approve(&mut self) -> Option<u32> {
        let pending = self.pending.pop()?;
        let grant = self.desk.authority.approve(pending.request).unwrap();
        self.grants.push((grant, pending.approval));
        Some(pending.approval.element)
    }

    fn cancelled(&mut self) {
        self.old_fence = self.desk.fence;
        self.desk.fence = self.desk.gate.fence();
        self.last_cancel = self.now;
        self.run_active = false;
    }

    fn look(&mut self) {
        if self.desk.look().is_ok() {
            self.screen_known = true;
        }
    }

    fn settled(&mut self, element: u32) {
        self.screen_known = false;
        // Mesmo "não enviada": só um pedido novo autoriza outra tentativa.
        self.delivered[element as usize] = Some(self.now);
    }

    fn evaluate(
        &mut self,
        seq: u64,
        element: u32,
        is_final: bool,
        old_fence: bool,
        with_grant: bool,
        coverage: &Coverage,
    ) {
        let mut request = self.desk.click(seq, element);
        if is_final {
            request.origin = StepOrigin::FinalResponse;
        }
        if old_fence {
            request.fence = self.old_fence;
        }
        // Qualquer autorização guardada, não só a que serve.
        let grant = with_grant.then(|| self.grants.pop()).flatten();
        // Só some daqui ao ser usada: se ela já não podia valer, `commit` acusa.
        let kept = self
            .kept
            .filter(|(key, approval)| *key == request.key && approval.element == element)
            .map(|(_, approval)| approval);
        let approval = grant.as_ref().map(|(_, approval)| *approval).or(kept);
        let was_kept = grant.is_none() && kept.is_some();
        let grant = grant.map(|(grant, _)| grant);
        let generation = self.desk.generation;
        match self.desk.gate.evaluate(&request, &self.desk.live(), grant) {
            Ok(permit) => {
                if was_kept {
                    self.kept = None;
                    bump(&coverage.kept);
                }
                self.permits.push(Issued {
                    permit,
                    request,
                    element,
                    generation,
                    issued_at: self.now,
                    approval,
                });
            }
            Err(Refusal::NeedsConsent(needed)) => self.pending.push(Pending {
                request: needed.request,
                approval: Approval {
                    element,
                    message: self.message,
                    generation,
                    opened_at: self.now,
                },
            }),
            Err(refusal) => self.remember(&refusal, request.key, approval),
        }
    }

    fn remember(&mut self, refusal: &Refusal, key: ActionKey, approval: Option<Approval>) {
        if let Some(approval) = approval.filter(|_| refusal.is_passing()) {
            self.kept = Some((key, approval));
        }
    }

    fn commit(&mut self, issued: Issued, coverage: &Coverage) -> Result<(), TestCaseError> {
        let Issued {
            permit,
            request,
            element,
            generation,
            issued_at,
            approval,
        } = issued;
        let action = match self.desk.gate.commit(permit, &self.desk.live()) {
            Ok(action) => action,
            Err(refusal) => {
                self.remember(&refusal, request.key, approval);
                bump(&coverage.refused);
                return Ok(());
            }
        };
        prop_assert!(self.action.is_none(), "duas ações ao mesmo tempo");
        prop_assert!(self.committed.insert(request.key), "chave repetida");
        prop_assert_eq!(request.fence, self.desk.gate.fence(), "cerca antiga");
        prop_assert!(issued_at > self.last_cancel, "permissão sobreviveu");
        prop_assert!(issued_at > self.last_correction, "permissão sobreviveu");
        prop_assert!(issued_at > self.last_revision, "revisão antiga");
        prop_assert!(self.run_active && self.provider_ready);
        prop_assert!(self.screen_known, "tela não observada");
        prop_assert_eq!(generation, self.desk.generation, "retrato antigo");
        if element == BOLD {
            bump(&coverage.reversible);
        } else {
            let approval = approval.ok_or_else(|| TestCaseError::fail("sem autorização"))?;
            prop_assert_eq!(approval.element, element, "autorização de outro botão");
            prop_assert_eq!(approval.message, self.message, "a mensagem é outra");
            prop_assert!(self.spent.insert(approval.opened_at), "aprovação reusada");
            prop_assert!(approval.opened_at > self.last_action, "houve outra ação");
            if approval.generation != generation {
                bump(&coverage.carried);
            }
            prop_assert!(approval.opened_at > self.last_cancel);
            prop_assert!(approval.opened_at > self.last_correction);
            if let Some(delivered) = self.delivered[element as usize] {
                prop_assert!(approval.opened_at > delivered, "repetição sem perguntar");
                bump(&coverage.repeated);
            }
            bump(&coverage.consequential);
        }
        self.last_action = self.now;
        self.action = Some((action, element));
        Ok(())
    }
}

/// Invariantes verificadas a cada efetivação: nenhuma chave duas vezes; nada com
/// cerca, revisão ou retrato antigos; nada permitido antes de um cancelamento;
/// ação consequente só com autorização própria, nova, usada uma vez, dada para a
/// mesma mensagem e sem outra ação do agente no meio.
#[test]
fn nenhuma_sequencia_quebra_as_invariantes() {
    let coverage = Coverage::default();
    let mut runner = TestRunner::new(Config {
        cases: 500,
        failure_persistence: None,
        ..Config::default()
    });
    runner
        .run(&prop::collection::vec(op(), 1..240), |ops| {
            let mut world = World::new();
            for op in ops {
                world.step(op, &coverage)?;
            }
            Ok(())
        })
        .unwrap();
    // Sem isto, um gate que recusa tudo passaria no teste.
    let seen = [
        coverage.reversible.get(),
        coverage.consequential.get(),
        coverage.repeated.get(),
        coverage.kept.get(),
        coverage.carried.get(),
        coverage.refused.get(),
    ];
    println!("cobertura: {seen:?}");
    assert!(seen.iter().all(|count| *count > 20), "{seen:?}");
}

/// Depois que `cancel` retorna, nenhuma outra thread consegue efetivar.
#[test]
fn cancelar_de_outra_thread_vale_na_hora() {
    use std::sync::atomic::{AtomicBool, Ordering};

    for _ in 0..50 {
        let desk = Desk::new();
        let canceller = desk.gate.canceller();
        let cancelled = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::yield_now();
                canceller.cancel();
                cancelled.store(true, Ordering::SeqCst);
            });
            for seq in 0.. {
                let was_cancelled = cancelled.load(Ordering::SeqCst);
                let request = desk.open_url(seq);
                let result = desk
                    .gate
                    .evaluate(&request, &live(), None)
                    .and_then(|permit| desk.gate.commit(permit, &live()));
                assert!(!(was_cancelled && result.is_ok()));
                if was_cancelled {
                    break;
                }
            }
        });
    }
}

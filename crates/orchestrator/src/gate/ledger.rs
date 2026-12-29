//! Memória do gate: passos recebidos e ações consequentes já entregues.

use std::fmt;

use vereda_domain::{ActionKey, RiskTier, Role, ToolName, WindowIdentity};
use vereda_policy::{ActionArgs, ActionFingerprint, VerifiedTarget};

use super::facts::is_addressed_by_element;
use super::refusal::Rejection;
use super::request::{ActionRequest, StepOrigin};

/// Passos aceitos por revisão do plano. Uma resposta sã fica muito abaixo.
pub const MAX_STEPS: usize = 1_000;

#[derive(Debug)]
struct Step {
    key: ActionKey,
    fingerprint: ActionFingerprint,
    hint: Option<RiskTier>,
    origin: StepOrigin,
    /// A resposta final já repetiu este passo.
    confirmed: bool,
    /// Preenchido quando este é só a repetição de outro.
    echo_of: Option<ActionKey>,
}

/// Passos recebidos na revisão atual do plano.
#[derive(Debug, Default)]
pub(super) struct StepLog(Vec<Step>);

impl StepLog {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// Registra o passo ou o recusa como repetição.
    ///
    /// Chaves diferentes com a mesma ação são passos legítimos ("Tab" duas vezes).
    /// A exceção é a resposta final: cada passo dela consome um passo parcial
    /// igual que ainda não tenha sido repetido, e só o excedente é novo.
    pub(super) fn admit(&mut self, request: &ActionRequest) -> Result<(), Rejection> {
        let fingerprint = ActionFingerprint {
            tool: request.tool,
            args: request.args.clone(),
        };
        let is_final = request.origin == StepOrigin::FinalResponse;
        if let Some(step) = self.0.iter_mut().find(|step| step.key == request.key) {
            // Sem a dica de antes, uma ação que pediu consentimento passaria direto.
            if step.fingerprint != fingerprint || step.hint > request.hint {
                return Err(Rejection::KeyConflict);
            }
            if let Some(original) = step.echo_of {
                return Err(Rejection::Echo { original });
            }
            step.confirmed |= is_final;
            return Ok(());
        }
        if self.0.len() >= MAX_STEPS {
            return Err(Rejection::TooManySteps);
        }
        let original = self.0.iter_mut().find(|step| {
            is_final
                && step.origin == StepOrigin::Streamed
                && !step.confirmed
                && step.fingerprint == fingerprint
        });
        let echo_of = original.map(|step| {
            step.confirmed = true;
            step.key
        });
        self.0.push(Step {
            key: request.key,
            fingerprint,
            hint: request.hint,
            origin: request.origin,
            confirmed: is_final,
            echo_of,
        });
        match echo_of {
            Some(original) => Err(Rejection::Echo { original }),
            None => Ok(()),
        }
    }
}

/// O elemento que recebeu a ação, reconhecível em outro retrato.
#[derive(PartialEq, Eq)]
struct Subject {
    window: Option<WindowIdentity>,
    element: Option<(Role, String)>,
}

impl Subject {
    fn of(target: &VerifiedTarget) -> Self {
        Self {
            window: target.spec().window().cloned(),
            element: target.node().map(|node| (node.role, node.name.clone())),
        }
    }
}

struct Entry {
    key: ActionKey,
    tool: ToolName,
    args: ActionArgs,
    subject: Subject,
}

/// Ações consequentes que chegaram, ou podem ter chegado, ao sistema.
/// Atravessa execuções: um cancelamento não desfaz um envio.
#[derive(Default)]
pub(super) struct Journal(Vec<Entry>);

impl Journal {
    /// Registrada já ao efetivar e nunca retirada: "não enviada" pode vir de um
    /// erro no meio, e perguntar de novo custa menos que enviar duas vezes.
    pub(super) fn record(&mut self, request: &ActionRequest, target: &VerifiedTarget) {
        // A repetição não ocupa mais memória: basta uma entrada para reconhecê-la.
        if !self.repeats(request, target) {
            self.0.push(Entry {
                key: request.key,
                tool: request.tool,
                args: request.args.clone(),
                subject: Subject::of(target),
            });
        }
    }

    /// A ação repete uma já entregue.
    pub(super) fn repeats(&self, request: &ActionRequest, target: &VerifiedTarget) -> bool {
        let subject = Subject::of(target);
        self.0.iter().any(|entry| {
            entry.tool == request.tool
                && if is_addressed_by_element(request.tool) {
                    entry.subject == subject
                } else {
                    entry.args == request.args
                }
        })
    }
}

impl fmt::Debug for Journal {
    /// Rótulos da tela podem ter texto do usuário.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keys = self.0.iter().map(|entry| (entry.key, entry.tool));
        f.debug_list().entries(keys).finish()
    }
}

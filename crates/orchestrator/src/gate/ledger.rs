//! Memória do gate: passos recebidos e ações consequentes já entregues.

use std::fmt;

use vereda_domain::{ActionKey, Role, ToolName, WindowIdentity};
use vereda_policy::{ActionArgs, ActionFingerprint, ConsentSerial, VerifiedTarget};

use super::facts::is_addressed_by_element;
use super::refusal::Rejection;
use super::request::{ActionRequest, StepOrigin};

#[derive(Debug)]
struct Step {
    key: ActionKey,
    fingerprint: ActionFingerprint,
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
            if step.fingerprint != fingerprint {
                return Err(Rejection::KeyConflict);
            }
            if let Some(original) = step.echo_of {
                return Err(Rejection::Echo { original });
            }
            step.confirmed |= is_final;
            return Ok(());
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
    /// Pedidos de consentimento abertos até aqui não valem para repetir a ação.
    until: ConsentSerial,
}

/// Ações consequentes que chegaram, ou podem ter chegado, ao sistema.
/// Atravessa execuções: um cancelamento não desfaz um envio.
#[derive(Default)]
pub(super) struct Journal(Vec<Entry>);

impl Journal {
    /// Registrada já ao efetivar e nunca retirada: "não enviada" pode vir de um
    /// erro no meio, e perguntar de novo custa menos que enviar duas vezes.
    pub(super) fn record(
        &mut self,
        request: &ActionRequest,
        target: &VerifiedTarget,
        until: ConsentSerial,
    ) {
        self.0.push(Entry {
            key: request.key,
            tool: request.tool,
            args: request.args.clone(),
            subject: Subject::of(target),
            until,
        });
    }

    /// Se a ação repete uma entregue, até que pedido as autorizações são velhas.
    pub(super) fn last_delivery(
        &self,
        request: &ActionRequest,
        target: &VerifiedTarget,
    ) -> Option<ConsentSerial> {
        let subject = Subject::of(target);
        let repeats = |entry: &&Entry| {
            entry.tool == request.tool
                && if is_addressed_by_element(request.tool) {
                    entry.subject == subject
                } else {
                    entry.args == request.args
                }
        };
        self.0.iter().filter(repeats).map(|entry| entry.until).max()
    }
}

impl fmt::Debug for Journal {
    /// Rótulos da tela podem ter texto do usuário.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keys = self.0.iter().map(|entry| (entry.key, entry.tool));
        f.debug_list().entries(keys).finish()
    }
}

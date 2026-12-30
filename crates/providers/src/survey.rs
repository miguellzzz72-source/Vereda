//! Confere várias contas de uma vez, sem gastar cota do modelo.

use std::sync::Arc;

use serde::Serialize;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use vereda_domain::ProviderKind;

use crate::adapter::ProviderAdapter;
use crate::error::ProviderError;
use crate::offer::Offer;
use crate::registry::{ProviderRegistry, ProviderSpec};

/// As assinaturas que o Vereda usa, na ordem em que são mostradas.
pub const SUBSCRIPTIONS: [ProviderKind; 5] = [
    ProviderKind::ClaudeCode,
    ProviderKind::Codex,
    ProviderKind::OpenCode,
    ProviderKind::Kiro,
    ProviderKind::Grok,
];
/// Cada CLI ocupa centenas de megabytes enquanto abre.
const AT_ONCE: usize = 2;

/// Uma conta conferida.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Account {
    pub kind: ProviderKind,
    /// Por que não dá para usar.
    pub problem: Option<String>,
    pub offer: Offer,
}

/// O que rodar no terminal para entrar na conta de cada uma.
const fn sign_in(kind: ProviderKind) -> Option<&'static str> {
    Some(match kind {
        ProviderKind::ClaudeCode => "claude auth login",
        ProviderKind::Codex => "codex login",
        ProviderKind::OpenCode => "opencode auth login",
        ProviderKind::Kiro => "kiro-cli login",
        ProviderKind::Grok => "grok login",
        _ => return None,
    })
}

fn explain(kind: ProviderKind, error: &ProviderError) -> String {
    match (error, sign_in(kind)) {
        (ProviderError::Auth, Some(command)) => {
            format!("Falta entrar na conta: rode `{command}` no terminal.")
        }
        _ => error.to_string(),
    }
}

async fn examine(adapter: &dyn ProviderAdapter) -> Result<Offer, ProviderError> {
    adapter.readiness().await?;
    // Uma versão que não conta o que oferece ainda serve para trabalhar.
    Ok(adapter.offer().await.unwrap_or_default())
}

/// Abre cada uma, pergunta o que oferece e fecha. A resposta vem na ordem pedida.
pub async fn survey(registry: &ProviderRegistry, specs: &[ProviderSpec]) -> Vec<Account> {
    let gate = Arc::new(Semaphore::new(AT_ONCE));
    let mut working = JoinSet::new();
    for (place, spec) in specs.iter().enumerate() {
        let (kind, built, gate) = (spec.kind, registry.build(spec), Arc::clone(&gate));
        working.spawn(async move {
            let _turn = gate.acquire().await;
            let found = match built {
                Ok(adapter) => {
                    let found = examine(adapter.as_ref()).await;
                    adapter.shutdown().await;
                    found
                }
                Err(error) => Err(error),
            };
            let (offer, problem) = match found {
                Ok(offer) => (offer, None),
                Err(error) => (Offer::default(), Some(explain(kind, &error))),
            };
            let account = Account {
                kind,
                problem,
                offer,
            };
            (place, account)
        });
    }
    let mut found = working.join_all().await;
    found.sort_by_key(|(place, _)| *place);
    found.into_iter().map(|(_, account)| account).collect()
}

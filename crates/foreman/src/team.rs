//! Quem participa: a conta que pensa, a que critica e o agente que faz.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use vereda_domain::ProviderKind;
use vereda_providers::{ProviderAdapter, ProviderError, ProviderRegistry, ProviderSpec, discover};

use crate::worker::ClaudeWorker;

/// Planejar e revisar pedem respostas longas.
const THINKING: Duration = Duration::from_secs(900);
const SILENCE: Duration = Duration::from_secs(180);

#[derive(Debug)]
pub struct Team {
    pub mind: Arc<dyn ProviderAdapter>,
    pub critic: Arc<dyn ProviderAdapter>,
    program: PathBuf,
    model: Option<String>,
}

impl Team {
    /// `chosen` é a conta dos ajustes: o modelo dela vale se for a mesma daqui. Sem revisor
    /// escolhido, prefere outra conta, para um erro não passar pelo mesmo olho.
    pub async fn gather(
        registry: &ProviderRegistry,
        chosen: Option<ProviderSpec>,
        reviewer: Option<ProviderKind>,
    ) -> Result<Self, ProviderError> {
        let spec = |kind: ProviderKind| {
            let same = chosen.clone().filter(|spec| spec.kind == kind);
            let mut spec = same.unwrap_or_else(|| ProviderSpec::new(kind));
            spec.limits.turn = THINKING;
            spec.limits.stall = SILENCE;
            spec
        };
        let mine = spec(ProviderKind::ClaudeCode);
        let mind = registry.build(&mine)?;
        let critic = match reviewer {
            Some(ProviderKind::ClaudeCode) => Arc::clone(&mind),
            Some(kind) => registry.build(&spec(kind))?,
            None => match registry.build(&spec(ProviderKind::Codex)) {
                Ok(other) if other.readiness().await.is_ok() => other,
                _ => Arc::clone(&mind),
            },
        };
        let known = discover().into_iter();
        let program = known
            .filter(|one| one.kind == ProviderKind::ClaudeCode)
            .find_map(|one| one.executable)
            .ok_or(ProviderError::NotInstalled(ProviderKind::ClaudeCode))?;
        let model = mine.model.map(String::from);
        Ok(Self {
            mind,
            critic,
            program,
            model,
        })
    }

    pub fn worker(&self, folder: &Path) -> ClaudeWorker {
        ClaudeWorker::new(self.program.clone(), self.model.clone(), folder)
    }

    pub async fn dismiss(self) {
        self.mind.shutdown().await;
        self.critic.shutdown().await;
    }
}

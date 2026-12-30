//! Mapa de estratégias: uma função de montagem por família de provedor.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use vereda_config::{ApiBaseUrl, ProviderSettings};
use vereda_domain::{Effort, ModelId, ProviderKind, SecretId, SecretStore};

use crate::adapter::ProviderAdapter;
use crate::error::ProviderError;
use crate::limits::Limits;
use crate::{api, cli};

/// O que define um adaptador. Não contém segredos, só a referência no cofre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSpec {
    pub kind: ProviderKind,
    /// Obrigatório nas APIs. Nas CLIs, sem valor vale o padrão da conta. No OpenCode o
    /// formato é `provedor/modelo`.
    pub model: Option<ModelId>,
    /// Só para CLIs que deixam escolher. Sem valor, vale o padrão da conta.
    pub effort: Option<Effort>,
    /// Só para APIs. Obrigatório em [`ProviderKind::OpenAiCompatible`].
    pub base_url: Option<ApiBaseUrl>,
    pub api_key: Option<SecretId>,
    /// Caminho absoluto do programa da CLI. Sem valor, procura no `PATH`.
    pub executable: Option<PathBuf>,
    pub limits: Limits,
}

impl ProviderSpec {
    pub fn new(kind: ProviderKind) -> Self {
        Self {
            kind,
            model: None,
            effort: None,
            base_url: None,
            api_key: None,
            executable: None,
            limits: Limits::default(),
        }
    }

    /// `None` enquanto o usuário não escolheu um provedor.
    pub fn from_settings(settings: &ProviderSettings) -> Option<Self> {
        Some(Self {
            model: settings.model.clone(),
            effort: settings.effort,
            base_url: settings.base_url.clone(),
            api_key: settings.api_key_ref.clone(),
            ..Self::new(settings.kind?)
        })
    }
}

/// Monta o adaptador de uma família.
pub type AdapterBuilder = Arc<
    dyn Fn(&ProviderSpec, &Arc<dyn SecretStore>) -> Result<Arc<dyn ProviderAdapter>, ProviderError>
        + Send
        + Sync,
>;

pub struct ProviderRegistry {
    builders: HashMap<ProviderKind, AdapterBuilder>,
    secrets: Arc<dyn SecretStore>,
}

impl ProviderRegistry {
    /// As famílias suportadas hoje. As demais devolvem [`ProviderError::NotSupported`].
    pub fn standard(secrets: Arc<dyn SecretStore>) -> Self {
        let mut registry = Self {
            builders: HashMap::new(),
            secrets,
        };
        registry.register(ProviderKind::ClaudeCode, Arc::new(cli::claude::build));
        registry.register(ProviderKind::Codex, Arc::new(cli::codex::build));
        registry.register(ProviderKind::OpenCode, Arc::new(cli::opencode::build));
        registry.register(ProviderKind::Kiro, Arc::new(cli::kiro::build));
        registry.register(ProviderKind::Grok, Arc::new(cli::grok::build));
        registry.register(ProviderKind::Anthropic, Arc::new(api::anthropic::build));
        registry.register(ProviderKind::OpenAiCompatible, Arc::new(api::openai::build));
        registry.register(ProviderKind::Gemini, Arc::new(api::gemini::build));
        registry
    }

    /// Troca ou acrescenta uma família, por exemplo com um [`crate::ScriptedAdapter`].
    pub fn register(&mut self, kind: ProviderKind, builder: AdapterBuilder) {
        self.builders.insert(kind, builder);
    }

    pub fn supports(&self, kind: ProviderKind) -> bool {
        self.builders.contains_key(&kind)
    }

    /// Monta o adaptador sem abrir sessão nem conexão.
    pub fn build(&self, spec: &ProviderSpec) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
        let builder = self
            .builders
            .get(&spec.kind)
            .ok_or(ProviderError::NotSupported(spec.kind))?;
        builder(spec, &self.secrets)
    }
}

impl std::fmt::Debug for ProviderRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRegistry")
            .field("kinds", &self.builders.keys())
            .finish_non_exhaustive()
    }
}

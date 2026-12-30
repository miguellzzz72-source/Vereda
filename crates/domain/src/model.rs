//! Modelos e provedores.

use serde::{Deserialize, Serialize};

const MAX_MODEL_ID_LEN: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("ID de modelo vazio, longo demais ou com espaços")]
pub struct ModelIdError;

/// ID de modelo como o provedor o conhece.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct ModelId(String);

impl ModelId {
    pub fn new(text: impl Into<String>) -> Result<Self, ModelIdError> {
        let text = text.into();
        let valid = !text.is_empty()
            && text.len() <= MAX_MODEL_ID_LEN
            && !text.chars().any(|c| c.is_whitespace() || c.is_control());
        valid.then_some(Self(text)).ok_or(ModelIdError)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<ModelId> for String {
    fn from(id: ModelId) -> Self {
        id.0
    }
}

impl TryFrom<String> for ModelId {
    type Error = ModelIdError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

/// Famílias de provedor suportadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Codex,
    ClaudeCode,
    Antigravity,
    Cursor,
    OpenCode,
    Grok,
    Kiro,
    Pi,
    OpenAiCompatible,
    Anthropic,
    Gemini,
    Freebuff,
}

impl ProviderKind {
    /// `true` quando o acesso é por API com chave própria, não por uma CLI já logada.
    pub fn uses_api_key(self) -> bool {
        matches!(
            self,
            Self::OpenAiCompatible | Self::Anthropic | Self::Gemini | Self::Freebuff
        )
    }
}

/// Quanto o modelo pensa antes de responder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub const ALL: [Self; 5] = [Self::Low, Self::Medium, Self::High, Self::Xhigh, Self::Max];

    /// O nome que todos os provedores usam.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == name)
    }
}

/// Classe de falha de um provedor, decidida por dados estruturados, nunca por trechos de texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderErrorKind {
    Timeout,
    Auth,
    Quota,
    /// O provedor limita os modelos gratuitos quando usados por outro programa.
    FreeLimit,
    Disconnected,
    /// O provedor não disse o que houve de forma estruturada.
    Unknown,
}

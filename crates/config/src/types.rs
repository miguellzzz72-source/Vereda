//! Valores de configuração que se validam ao serem construídos.

use serde::{Deserialize, Serialize};
use vereda_domain::WebUrl;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("idioma deve ser como `pt-BR`")]
pub struct LanguageTagError;

/// Idioma no formato `ll-RR`. O registro de regras de cada idioma fica em arquivos.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct LanguageTag(pub(crate) String);

impl LanguageTag {
    pub fn new(text: impl Into<String>) -> Result<Self, LanguageTagError> {
        let text = text.into();
        let valid = text.split_once('-').is_some_and(|(language, region)| {
            (2..=3).contains(&language.len())
                && language.bytes().all(|b| b.is_ascii_lowercase())
                && region.len() == 2
                && region.bytes().all(|b| b.is_ascii_uppercase())
        });
        valid.then_some(Self(text)).ok_or(LanguageTagError)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<LanguageTag> for String {
    fn from(tag: LanguageTag) -> Self {
        tag.0
    }
}

impl TryFrom<String> for LanguageTag {
    type Error = LanguageTagError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("endpoint deve ser https (ou http local), sem usuário, consulta ou fragmento")]
pub struct ApiBaseUrlError;

/// Endpoint de API. Chaves viajam no cabeçalho, então texto puro só na própria máquina.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct ApiBaseUrl(WebUrl);

impl ApiBaseUrl {
    pub fn parse(text: &str) -> Result<Self, ApiBaseUrlError> {
        let url = WebUrl::parse(text).map_err(|_| ApiBaseUrlError)?;
        let parts = url.as_url();
        let encrypted = parts.scheme() == "https" || url.is_loopback();
        let clean = parts.query().is_none() && parts.fragment().is_none();
        (encrypted && clean)
            .then_some(Self(url))
            .ok_or(ApiBaseUrlError)
    }

    pub fn url(&self) -> &WebUrl {
        &self.0
    }
}

impl From<ApiBaseUrl> for String {
    fn from(base: ApiBaseUrl) -> Self {
        base.0.into()
    }
}

impl TryFrom<String> for ApiBaseUrl {
    type Error = ApiBaseUrlError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

/// A especialidade em uso.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    General,
    /// Só conversa: não mexe em nada.
    Talk,
    /// Responde clientes com o que está na ficha.
    Sales,
    /// Lê um projeto e propõe trabalhos.
    Code,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::General, Self::Talk, Self::Sales, Self::Code];

    /// O mesmo nome que vai na configuração e que a interface usa.
    pub const fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Talk => "talk",
            Self::Sales => "sales",
            Self::Code => "code",
        }
    }
}

/// Com que nome, mascote e cores o app aparece.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    #[default]
    Vereda,
    Claude,
    Codex,
    OpenCode,
}

impl Face {
    pub const ALL: [Self; 4] = [Self::Vereda, Self::Claude, Self::Codex, Self::OpenCode];

    /// O mesmo nome que vai na configuração e que a interface usa.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Vereda => "vereda",
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "open_code",
        }
    }
}

/// Claro ou escuro.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// Segue a preferência de movimento reduzido do sistema.
    #[default]
    System,
    Reduced,
    Full,
}

impl Motion {
    pub const ALL: [Self; 3] = [Self::System, Self::Reduced, Self::Full];

    /// O mesmo nome que vai na configuração e que a interface usa.
    pub const fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Reduced => "reduced",
            Self::Full => "full",
        }
    }
}

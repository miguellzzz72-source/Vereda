//! Segredos: nunca aparecem em `Debug` e não têm como ser serializados.

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const MAX_SECRET_ID_LEN: usize = 128;

/// Valor secreto, apagado da memória ao sair de escopo.
#[derive(Clone)]
pub struct SecretString(Zeroizing<String>);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    /// Única forma de ler o valor. Procure por `expose` para auditar os usos.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString(<oculto>)")
    }
}

/// Texto digitado ou copiado em nome do usuário. Pode ser privado, então o
/// `Debug` mostra só o tamanho.
#[derive(Clone, PartialEq, Eq)]
pub struct TypedText(String);

impl TypedText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for TypedText {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl fmt::Debug for TypedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TypedText(<{} caracteres>)", self.0.chars().count())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("referência de segredo inválida: use o formato `grupo.nome` (a-z, 0-9, _)")]
pub struct SecretIdError;

/// Nome sob o qual um segredo fica guardado no cofre do sistema.
///
/// O formato exige um ponto e recusa `-`, para que uma chave de API colada por
/// engano não seja aceita como referência.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct SecretId(String);

impl SecretId {
    pub fn new(text: impl Into<String>) -> Result<Self, SecretIdError> {
        let text = text.into();
        let allowed =
            |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.');
        let valid = text.len() <= MAX_SECRET_ID_LEN
            && text.chars().all(allowed)
            && text.contains('.')
            && text.split('.').all(|part| !part.is_empty());
        valid.then_some(Self(text)).ok_or(SecretIdError)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<SecretId> for String {
    fn from(id: SecretId) -> Self {
        id.0
    }
}

impl TryFrom<String> for SecretId {
    type Error = SecretIdError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretStoreError {
    #[error("cofre de segredos indisponível: {0}")]
    Unavailable(String),
    #[error("acesso ao cofre de segredos negado")]
    AccessDenied,
}

/// Cofre de segredos do sistema (Credential Manager, Keychain, libsecret).
pub trait SecretStore: Send + Sync {
    fn get(&self, id: &SecretId) -> Result<Option<SecretString>, SecretStoreError>;
    fn set(&self, id: &SecretId, value: SecretString) -> Result<(), SecretStoreError>;
    fn delete(&self, id: &SecretId) -> Result<(), SecretStoreError>;
}

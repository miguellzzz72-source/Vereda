//! O que a conta em uso oferece: plano, modelos, níveis de esforço e quanto do limite já foi.
//! Vem dos próprios programas, sem gastar cota do modelo.

use serde::Serialize;
use serde_json::Value;
use vereda_domain::{Effort, ModelId};

/// Um modelo que a conta pode usar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelChoice {
    pub id: ModelId,
    pub name: String,
    /// Vazio quando o programa não deixa escolher.
    pub efforts: Vec<Effort>,
}

/// Quando um limite volta, do jeito que o programa informa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Moment {
    /// Segundos desde 1970.
    Unix(i64),
    /// Data e hora em RFC 3339.
    Text(String),
}

/// Quanto já foi usado de um limite que se renova.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub window_minutes: u32,
    pub used_percent: u8,
    pub resets_at: Option<Moment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub plan: Option<String>,
    /// Nome do modelo usado quando a pessoa não escolhe um.
    pub default_model: Option<String>,
    pub models: Vec<ModelChoice>,
    pub usage: Vec<Usage>,
}

impl ModelChoice {
    /// `None` se o ID não serve para a configuração.
    pub(crate) fn new(id: impl Into<String>, name: &Value, efforts: Vec<Effort>) -> Option<Self> {
        let id = ModelId::new(id).ok()?;
        let name = name.as_str().filter(|name| !name.trim().is_empty());
        Some(Self {
            name: name.unwrap_or(id.as_str()).to_owned(),
            id,
            efforts,
        })
    }
}

/// Os níveis conhecidos de uma lista, cada um lido por `name`. Os que o Vereda não conhece
/// ficam de fora.
pub(crate) fn efforts(list: &Value, name: impl Fn(&Value) -> Option<&str>) -> Vec<Effort> {
    let all = list.as_array().into_iter().flatten();
    all.filter_map(|one| Effort::parse(name(one)?)).collect()
}

/// Porcentagem de um número qualquer do protocolo, de 0 a 100.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "limitado de 0 a 100 antes da conversão"
)]
pub(crate) fn percent(value: &Value) -> Option<u8> {
    Some(value.as_f64()?.clamp(0.0, 100.0).round() as u8)
}

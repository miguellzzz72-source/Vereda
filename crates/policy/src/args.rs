//! Argumentos de uma ação em forma canônica.
//!
//! O texto inteiro é guardado e comparado, em vez de um hash: assim não existe
//! colisão que troque o que o usuário aprovou por outra coisa.

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use vereda_domain::ToolName;

/// Acima disto, inteiros diferentes viram o mesmo número aproximado.
const MAX_EXACT_FLOAT: f64 = 9_007_199_254_740_992.0;

/// O erro não repete o texto recebido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("argumentos inválidos: é preciso um objeto JSON sem chaves repetidas nem números inexatos")]
pub struct ArgsError;

/// Objeto JSON dos argumentos, com chaves em ordem e sem ambiguidade.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ActionArgs(String);

impl ActionArgs {
    /// Recusa chave repetida: quem mostra e quem executa poderiam ler valores diferentes.
    pub fn parse(text: &str) -> Result<Self, ArgsError> {
        let Strict(value) = serde_json::from_str(text).map_err(|_| ArgsError)?;
        value
            .is_object()
            .then(|| Self(value.to_string()))
            .ok_or(ArgsError)
    }

    /// O JSON canônico. É ele que a tela de consentimento deve mostrar e que a
    /// ferramenta deve executar. Pode conter texto do usuário.
    pub fn canonical(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ActionArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ActionArgs(<{} bytes>)", self.0.len())
    }
}

/// Ferramenta e argumentos exatos: o que identifica um pedido repetido.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ActionFingerprint {
    pub tool: ToolName,
    pub args: ActionArgs,
}

/// Valor JSON que recusa ambiguidades.
struct Strict(Value);

impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(StrictVisitor)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Strict;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("um valor JSON")
    }

    fn visit_unit<E: Error>(self) -> Result<Strict, E> {
        Ok(Strict(Value::Null))
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<Strict, E> {
        Ok(Strict(value.into()))
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<Strict, E> {
        Ok(Strict(value.into()))
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<Strict, E> {
        Ok(Strict(value.into()))
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<Strict, E> {
        if value.abs() < MAX_EXACT_FLOAT {
            Ok(Strict(value.into()))
        } else {
            Err(E::custom("número inexato"))
        }
    }

    fn visit_str<E: Error>(self, value: &str) -> Result<Strict, E> {
        Ok(Strict(value.into()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Strict, A::Error> {
        let mut out = Vec::new();
        while let Some(Strict(value)) = items.next_element()? {
            out.push(value);
        }
        Ok(Strict(Value::Array(out)))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Strict, A::Error> {
        let mut out = BTreeMap::new();
        while let Some((key, Strict(value))) = entries.next_entry::<String, Strict>()? {
            if out.insert(key, value).is_some() {
                return Err(A::Error::custom("chave repetida"));
            }
        }
        Ok(Strict(Value::Object(out.into_iter().collect())))
    }
}

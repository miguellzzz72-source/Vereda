//! Cadeia de migrações numeradas. Cada passo leva da versão `from` para `from + 1`.

use serde_json::{Map, Value};

use crate::error::ConfigError;

#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub from: u32,
    pub apply: fn(&mut Map<String, Value>) -> Result<(), &'static str>,
}

/// Migrações do produto. A versão 1 é a primeira, então ainda não há nenhuma.
pub const MIGRATIONS: &[Migration] = &[];

pub(crate) fn run(
    doc: &mut Map<String, Value>,
    from: u32,
    to: u32,
    chain: &[Migration],
) -> Result<(), ConfigError> {
    for version in from..to {
        let failed = |reason| ConfigError::Migration {
            from: version,
            reason,
        };
        let step = chain
            .iter()
            .find(|m| m.from == version)
            .ok_or_else(|| failed("não há migração para esta versão"))?;
        (step.apply)(doc).map_err(failed)?;
        doc.insert("schema_version".into(), Value::from(version + 1));
    }
    Ok(())
}

//! Erros de configuração. Nenhum deles repete valores lidos do arquivo.

use std::fmt;
use std::io;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Violation {
    pub field: &'static str,
    pub message: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violations(pub Vec<Violation>);

impl fmt::Display for Violations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, violation) in self.0.iter().enumerate() {
            let separator = if index == 0 { "" } else { "; " };
            write!(f, "{separator}{}: {}", violation.field, violation.message)?;
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("não foi possível ler {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("não foi possível gravar {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{path} não é uma configuração válida: {detail}")]
    Parse { path: PathBuf, detail: String },
    #[error("{path} não informa `schema_version`")]
    MissingVersion { path: PathBuf },
    #[error("{path} é da versão {found}; este programa entende até a {supported}")]
    FutureVersion {
        path: PathBuf,
        found: u64,
        supported: u32,
    },
    #[error("falha ao migrar a partir da versão {from}: {reason}")]
    Migration { from: u32, reason: &'static str },
    #[error("configuração inválida: {0}")]
    Invalid(Violations),
}

/// Descreve um erro do `serde_json` sem repetir o conteúdo do arquivo, que pode
/// ter um segredo colado no lugar errado.
pub(crate) fn describe(error: &serde_json::Error) -> String {
    use serde_json::error::Category;

    let message = error.to_string();
    let only_names_fields = ["unknown field", "duplicate field", "missing field"]
        .iter()
        .any(|prefix| message.starts_with(prefix));
    match error.classify() {
        Category::Data if !only_names_fields => format!(
            "valor inválido (linha {}, coluna {})",
            error.line(),
            error.column()
        ),
        _ => message,
    }
}

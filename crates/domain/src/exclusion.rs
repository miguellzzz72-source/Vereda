//! Apps que o agente não lê, não captura e não controla.

use std::collections::BTreeSet;

const PASSWORD_MANAGERS: &[&str] = &[
    "1password",
    "bitwarden",
    "dashlane",
    "enpass",
    "keepass",
    "keepassxc",
    "keeperpasswordmanager",
    "keychain access",
    "kwalletmanager",
    "kwalletmanager5",
    "lastpass",
    "nordpass",
    "passwords",
    "proton-pass",
    "protonpass",
    "qtpass",
    "roboform",
    "seahorse",
];

/// Conjunto de processos excluídos. A comparação é por nome inteiro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusions {
    names: BTreeSet<String>,
}

impl Default for Exclusions {
    /// Já exclui os gerenciadores de senha conhecidos.
    fn default() -> Self {
        PASSWORD_MANAGERS
            .iter()
            .fold(Self::empty(), |set, name| set.with_app(name))
    }
}

impl Exclusions {
    pub fn empty() -> Self {
        Self {
            names: BTreeSet::new(),
        }
    }

    #[must_use]
    pub fn with_app(mut self, process_name: &str) -> Self {
        let name = normalize(process_name);
        if !name.is_empty() {
            self.names.insert(name);
        }
        self
    }

    pub fn matches(&self, process_name: &str) -> bool {
        self.names.contains(&normalize(process_name))
    }
}

/// Terminações que não mudam qual app o nome indica.
const SUFFIXES: &[&str] = &[".exe", ".app", ".lnk", ".url", ".desktop", ".appimage"];

fn normalize(process_name: &str) -> String {
    let lower = process_name.trim().to_lowercase();
    // O Windows aceita `app.exe::$DATA` e ignora ponto e espaço no fim.
    let mut stem = lower.split("::").next().unwrap_or(&lower);
    loop {
        stem = stem.trim_end_matches(['.', ' ']);
        match SUFFIXES.iter().find_map(|s| stem.strip_suffix(s)) {
            Some(shorter) => stem = shorter,
            None => break,
        }
    }
    stem.chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_'))
        .collect()
}

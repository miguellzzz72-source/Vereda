//! O que há instalado nesta máquina, usável ou não.

use std::path::PathBuf;

use vereda_domain::ProviderKind;

use crate::cli::{claude, codex, grok, kiro, locate, opencode};

/// Se o Vereda usa este programa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Yes,
    /// Conhecido, mas fora por este motivo.
    No(&'static str),
}

/// Uma CLI de assinatura que o Vereda conhece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    pub kind: ProviderKind,
    pub name: &'static str,
    pub executable: Option<PathBuf>,
    pub support: Support,
}

const fn program(name: &'static str) -> locate::Program {
    locate::Program { name, npm: &[] }
}

/// Uma CLI só serve se dá para desligar as ferramentas dela e conferir que desligaram: sem
/// isso, ela agiria no computador por fora do gate.
const NO_PROOF: &str = "não há como confirmar que as ferramentas dela estão desligadas";
/// Em novembro de 2026 o Cursor trocou a CLI própria pela do Grok, que aceita as contas dele.
const NOW_GROK: &str = "a conta do Cursor agora entra pela CLI do Grok";
const NO_INTERFACE: &str = "só funciona numa conversa pelo terminal";

/// Um script no `PATH`. Não serve para rodar, mas mostra que a CLI está instalada.
fn script(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let names = [name.to_owned(), format!("{name}.cmd")];
    std::env::split_paths(&path)
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| names.clone().map(|name| folder.join(name)))
        .find(|file| file.is_file())
}

/// Procura todas as CLIs conhecidas. Não roda nenhuma.
pub fn discover() -> Vec<Discovery> {
    let known = [
        (
            ProviderKind::ClaudeCode,
            "Claude Code",
            &claude::PROGRAM,
            Support::Yes,
        ),
        (ProviderKind::Codex, "Codex", &codex::PROGRAM, Support::Yes),
        (
            ProviderKind::OpenCode,
            "OpenCode",
            &opencode::PROGRAM,
            Support::Yes,
        ),
        (ProviderKind::Kiro, "Kiro", &kiro::PROGRAM, Support::Yes),
        (ProviderKind::Grok, "Grok", &grok::PROGRAM, Support::Yes),
        (
            ProviderKind::Cursor,
            "Cursor",
            &program("cursor-agent"),
            Support::No(NOW_GROK),
        ),
        (
            ProviderKind::Antigravity,
            "Antigravity",
            &program("agy"),
            Support::No(NO_PROOF),
        ),
        (
            ProviderKind::Pi,
            "Pi",
            &program("pi"),
            Support::No(NO_PROOF),
        ),
        (
            ProviderKind::Freebuff,
            "Freebuff",
            &program("freebuff"),
            Support::No(NO_INTERFACE),
        ),
    ];
    let look = |(kind, name, program, support): (_, _, &locate::Program, _)| Discovery {
        kind,
        name,
        executable: locate::find(program, None).or_else(|| script(program.name)),
        support,
    };
    known.into_iter().map(look).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ProviderRegistry;

    /// A lista e o que o registro monta não podem discordar.
    #[test]
    fn so_e_dito_usavel_o_que_o_registro_monta() {
        struct Nothing;
        impl vereda_domain::SecretStore for Nothing {
            fn get(
                &self,
                _: &vereda_domain::SecretId,
            ) -> Result<Option<vereda_domain::SecretString>, vereda_domain::SecretStoreError>
            {
                Ok(None)
            }
            fn set(
                &self,
                _: &vereda_domain::SecretId,
                _: vereda_domain::SecretString,
            ) -> Result<(), vereda_domain::SecretStoreError> {
                Ok(())
            }
            fn delete(
                &self,
                _: &vereda_domain::SecretId,
            ) -> Result<(), vereda_domain::SecretStoreError> {
                Ok(())
            }
        }
        let registry = ProviderRegistry::standard(Arc::new(Nothing));
        for found in discover() {
            assert_eq!(
                registry.supports(found.kind),
                found.support == Support::Yes,
                "{found:?}"
            );
        }
    }
}

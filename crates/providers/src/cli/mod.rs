//! CLIs de programação usadas como meros geradores de texto.
//!
//! Todas rodam com a própria conta do usuário, sem ferramentas, sem MCP e sem ajustes,
//! instruções ou ganchos dele, numa pasta privada e vazia, com o ambiente reduzido ao
//! necessário. O isolamento é pedido na linha de comando e conferido no que a CLI responde:
//! sem confirmação, a sessão é derrubada.

mod acp;
pub(crate) mod claude;
pub(crate) mod codex;
mod codex_isolation;
pub(crate) mod grok;
pub(crate) mod kiro;
pub(crate) mod locate;
pub(crate) mod opencode;
mod process;
#[cfg(test)]
mod real_tests;
mod workspace;

use std::path::PathBuf;

use serde_json::json;
use vereda_domain::Effort;

use crate::error::ProviderError;
use crate::limits::Limits;
use crate::registry::ProviderSpec;
use crate::turn::{Message, MessageRole, Turn};

/// O que toda CLI precisa saber para subir.
#[derive(Debug, Clone)]
pub(crate) struct CliSettings {
    pub(crate) executable: PathBuf,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<Effort>,
    pub(crate) limits: Limits,
    /// Só os testes com as CLIs de verdade usam, para apontá-las para um servidor local.
    pub(crate) extra_env: Vec<(String, String)>,
}

impl CliSettings {
    pub(crate) fn new(
        spec: &ProviderSpec,
        program: &locate::Program,
    ) -> Result<Self, ProviderError> {
        Ok(Self {
            executable: locate::find(program, spec.executable.as_deref())
                .ok_or(ProviderError::NotInstalled(spec.kind))?,
            model: spec.model.clone().map(String::from),
            effort: spec.effort,
            limits: spec.limits.clone(),
            extra_env: Vec::new(),
        })
    }
}

/// O que a sessão da CLI já ouviu e respondeu.
#[derive(Debug, Default)]
pub(crate) struct Dialogue(Vec<Message>);

impl Dialogue {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `true` se o turno só acrescenta uma mensagem do usuário ao que a sessão conhece.
    pub(crate) fn continues_into(&self, turn: &Turn) -> bool {
        turn.messages.len() == self.0.len() + 1 && turn.messages.starts_with(&self.0)
    }

    pub(crate) fn record(&mut self, turn: &Turn, answer: String) {
        self.0.clone_from(&turn.messages);
        self.0.push(Message::assistant(answer));
    }
}

/// Texto a enviar: só a última mensagem se a sessão conhece o resto; numa sessão nova, o
/// histórico vai junto, em JSON, para que nenhuma mensagem consiga se passar por outra.
pub(crate) fn prompt_text(turn: &Turn, session_is_new: bool) -> Result<String, ProviderError> {
    let (history, last) = turn.split()?;
    if !session_is_new || history.is_empty() {
        return Ok(last.text.clone());
    }
    let lines: String = history
        .iter()
        .map(|message| {
            let role = match message.role {
                MessageRole::User => "user",
                MessageRole::Assistant => "assistant",
            };
            format!("{}\n", json!({"role": role, "text": message.text}))
        })
        .collect();
    Ok(format!(
        "Conversa até aqui, uma mensagem JSON por linha:\n{lines}\nMensagem atual:\n{}",
        last.text
    ))
}

/// Nome do diretório e do agente que o Vereda cria.
pub(crate) const NAME: &str = "vereda";

//! Provedor de mentira, com roteiro, para testes determinísticos do orquestrador.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use vereda_domain::ProviderKind;

use crate::active::ActiveTurn;
use crate::adapter::ProviderAdapter;
use crate::error::ProviderError;
use crate::limits::Limits;
use crate::readiness::lock;
use crate::stream::{TurnStream, turn_channel};
use crate::turn::{StopReason, Turn};

/// Um passo do roteiro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptStep {
    /// Entrega um pedaço de texto.
    Text(String),
    /// Espera no relógio do tokio, que os testes podem pausar.
    Wait(Duration),
}

/// Resposta roteirizada a um turno.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptedTurn {
    pub steps: Vec<ScriptStep>,
    pub outcome: Result<StopReason, ProviderError>,
}

impl ScriptedTurn {
    /// Resposta completa, entregue nos pedaços dados.
    pub fn text<T: Into<String>>(chunks: impl IntoIterator<Item = T>) -> Self {
        Self {
            steps: chunks
                .into_iter()
                .map(|chunk| ScriptStep::Text(chunk.into()))
                .collect(),
            outcome: Ok(StopReason::Complete),
        }
    }

    pub fn failure(error: ProviderError) -> Self {
        Self {
            steps: Vec::new(),
            outcome: Err(error),
        }
    }

    /// Troca o desfecho, por exemplo para falhar depois de parte do texto.
    pub fn ending(mut self, outcome: Result<StopReason, ProviderError>) -> Self {
        self.outcome = outcome;
        self
    }
}

#[derive(Debug, Default)]
struct State {
    script: VecDeque<ScriptedTurn>,
    seen: Vec<Turn>,
    readiness: Option<ProviderError>,
}

/// Responde cada turno com o próximo item do roteiro e guarda o que recebeu. Segue as
/// mesmas regras dos adaptadores reais: um turno por vez, cancelamento imediato e nada
/// depois de encerrado. Acabado o roteiro, os turnos falham com
/// [`ProviderError::Disconnected`].
#[derive(Debug)]
pub struct ScriptedAdapter {
    kind: ProviderKind,
    state: Mutex<State>,
    active: Arc<ActiveTurn>,
}

impl ScriptedAdapter {
    pub fn new(kind: ProviderKind, script: impl IntoIterator<Item = ScriptedTurn>) -> Self {
        let state = State {
            script: script.into_iter().collect(),
            ..State::default()
        };
        Self {
            kind,
            state: Mutex::new(state),
            active: Arc::default(),
        }
    }

    /// Monta o roteiro a partir de uma lista JSON. Cada resposta é um texto, ou
    /// `{"wait_ms": 800, "text": "…"}` para o modelo demorar antes de responder.
    pub fn from_json(kind: ProviderKind, json: &str) -> Result<Self, serde_json::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Reply {
            Text(String),
            Slow { wait_ms: u64, text: String },
        }
        // O Bloco de Notas grava uma marca invisível no começo do arquivo.
        let replies: Vec<Reply> = serde_json::from_str(json.trim_start_matches('\u{feff}'))?;
        let turns = replies.into_iter().map(|reply| match reply {
            Reply::Text(text) => ScriptedTurn::text([text]),
            Reply::Slow { wait_ms, text } => ScriptedTurn {
                steps: vec![
                    ScriptStep::Wait(Duration::from_millis(wait_ms)),
                    ScriptStep::Text(text),
                ],
                outcome: Ok(StopReason::Complete),
            },
        });
        Ok(Self::new(kind, turns))
    }

    /// Faz `readiness` falhar com este erro, ou voltar a passar com `None`.
    pub fn set_readiness(&self, failure: Option<ProviderError>) {
        lock(&self.state).readiness = failure;
    }

    /// Turnos recebidos até agora, na ordem.
    pub fn turns(&self) -> Vec<Turn> {
        lock(&self.state).seen.clone()
    }
}

impl Drop for ScriptedAdapter {
    fn drop(&mut self) {
        self.active.cancel();
    }
}

#[async_trait]
impl ProviderAdapter for ScriptedAdapter {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn warm_up(&self, _system: &str) {}

    async fn readiness(&self) -> Result<(), ProviderError> {
        if self.active.is_closed() {
            return Err(ProviderError::Closed);
        }
        lock(&self.state).readiness.clone().map_or(Ok(()), Err)
    }

    async fn send_turn(&self, turn: Turn) -> Result<TurnStream, ProviderError> {
        turn.split()?;
        let (mut sink, stream) = turn_channel(Limits::default().max_response_bytes);
        let cancel = sink.cancel_token().clone();
        let id = self.active.begin(&cancel)?;
        let scripted = {
            let mut state = lock(&self.state);
            state.seen.push(turn);
            state
                .script
                .pop_front()
                .unwrap_or_else(|| ScriptedTurn::failure(ProviderError::Disconnected))
        };
        let active = Arc::clone(&self.active);
        tokio::spawn(async move {
            let mut outcome = scripted.outcome;
            for step in scripted.steps {
                let played = match step {
                    ScriptStep::Text(text) => sink.text(text).await,
                    ScriptStep::Wait(time) => {
                        tokio::select! {
                            () = cancel.cancelled() => {}
                            () = tokio::time::sleep(time) => {}
                        }
                        Ok(())
                    }
                };
                if let Err(error) = played {
                    outcome = Err(error);
                    break;
                }
                if cancel.is_cancelled() {
                    break;
                }
            }
            active.end(id);
            sink.finish(outcome).await;
        });
        Ok(stream)
    }

    fn cancel_turn(&self) {
        self.active.cancel();
    }

    fn invalidate(&self) {}

    async fn disconnect(&self) {
        self.active.cancel();
    }

    async fn shutdown(&self) {
        self.active.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_roteiro_aceita_textos_e_respostas_demoradas() {
        let json = "\u{feff}[\"um\", {\"wait_ms\": 800, \"text\": \"dois\"}]";
        let script = ScriptedAdapter::from_json(ProviderKind::ClaudeCode, json).unwrap();
        let turns: Vec<_> = lock(&script.state).script.iter().cloned().collect();
        assert_eq!(turns[0], ScriptedTurn::text(["um"]));
        let wait = ScriptStep::Wait(Duration::from_millis(800));
        assert_eq!(turns[1].steps, [wait, ScriptStep::Text("dois".into())]);
        assert!(ScriptedAdapter::from_json(ProviderKind::ClaudeCode, "{}").is_err());
    }
}

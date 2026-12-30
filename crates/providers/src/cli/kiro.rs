//! Kiro CLI, pelo protocolo ACP: JSON-RPC, uma mensagem por linha.
//!
//! O Vereda cria um agente sem ferramentas na pasta de trabalho e pede só ele. A CLI anuncia
//! o agente em uso, as ferramentas e os servidores MCP antes do primeiro turno, e nada é
//! enviado enquanto esse anúncio não mostrar tudo vazio.

use std::ffi::OsString;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};
use vereda_domain::{ProviderKind, SecretStore};

use super::acp::{self, Piece, answer_to, breach, hello, prompt, request, stop_reason};
use super::process::CliProcess;
use super::workspace::Workspace;
use super::{CliSettings, Dialogue, NAME, locate, prompt_text};
use crate::adapter::ProviderAdapter;
use crate::error::{IsolationBreach, ProviderError};
use crate::offer::Offer;
use crate::registry::ProviderSpec;
use crate::stream::TurnSink;
use crate::turn::{StopReason, Turn};
use crate::warm::{Driver, Interrupted, Pace, Session, WarmAdapter};

pub(crate) const PROGRAM: locate::Program = locate::Program {
    name: "kiro-cli",
    npm: &[],
};
const INITIALIZE: u64 = 1;
const NEW_SESSION: u64 = 2;

#[derive(Debug)]
pub(crate) struct Kiro {
    pub(crate) settings: CliSettings,
}

pub(crate) struct KiroSession {
    process: CliProcess,
    id: String,
    next_request: u64,
    system: String,
    dialogue: Dialogue,
    offer: Offer,
}

#[async_trait]
impl Session for KiroSession {
    async fn close(self) {
        self.process.close().await;
    }
}

pub(crate) fn build(
    spec: &ProviderSpec,
    _secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    let settings = CliSettings::new(spec, &PROGRAM)?;
    let driver = Kiro { settings };
    Ok(Arc::new(WarmAdapter::new(driver, spec.limits.clone())))
}

/// O agente: só o texto do sistema, sem nada que o usuário tenha configurado.
fn agent(system: &str) -> Value {
    json!({
        "name": NAME,
        "description": "Só texto",
        "prompt": system,
        "tools": [],
        "allowedTools": [],
        "mcpServers": {},
        "includeMcpJson": false,
        "resources": [],
        "hooks": {},
    })
}

fn arguments(model: Option<&str>) -> Vec<OsString> {
    let mut args = ["acp", "--agent", NAME, "--trust-tools="]
        .map(OsString::from)
        .to_vec();
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    args
}

/// Confere o anúncio das ferramentas. `None` se a mensagem é outra coisa.
fn announced(message: &Value) -> Option<Result<(), ProviderError>> {
    if message["method"] != "_kiro.dev/commands/available" {
        return None;
    }
    for (field, kind) in [
        ("tools", IsolationBreach::Tools),
        ("mcpServers", IsolationBreach::McpServers),
    ] {
        match message["params"][field].as_array() {
            Some(items) if items.is_empty() => {}
            Some(_) => return Some(Err(breach(kind))),
            None => return Some(Err(breach(IsolationBreach::Unconfirmed))),
        }
    }
    Some(Ok(()))
}

/// Como [`acp::read`], mais o que só esta CLI anuncia.
fn read(message: &Value) -> Result<Piece, ProviderError> {
    if let Some(checked) = announced(message) {
        return checked.map(|()| Piece::Nothing);
    }
    let update = &message["params"]["update"];
    if update["sessionUpdate"] == "current_mode_update" && update["currentModeId"] != NAME {
        return Err(breach(IsolationBreach::Unconfirmed));
    }
    acp::read(message)
}

impl KiroSession {
    async fn follow(
        &mut self,
        id: u64,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<(StopReason, String), Interrupted> {
        let mut answer = String::new();
        loop {
            let message = pace.wait(self.process.receive()).await??;
            if let Some(result) = answer_to(&message, id) {
                return Ok((stop_reason(result?), answer));
            }
            match read(&message)? {
                Piece::Text(text) => {
                    answer.push_str(&text);
                    sink.text(text).await?;
                    pace.progress();
                }
                Piece::Progress => pace.progress(),
                Piece::Nothing => {}
            }
        }
    }
}

#[async_trait]
impl Driver for Kiro {
    type Session = KiroSession;

    fn kind(&self) -> ProviderKind {
        ProviderKind::Kiro
    }

    async fn connect(&self, system: &str) -> Result<KiroSession, ProviderError> {
        let workspace = Workspace::create()?;
        let folder = workspace.work_dir();
        workspace.write("work/.kiro/agents/vereda.json", &agent(system).to_string())?;
        let args = arguments(self.settings.model.as_deref());
        let mut process = CliProcess::spawn(&self.settings, "kiro-cli", workspace, &args, &[])?;
        process
            .send(&request(INITIALIZE, "initialize", &hello()))
            .await?;
        while answer_to(&process.receive().await?, INITIALIZE)
            .transpose()?
            .is_none()
        {}

        let place = json!({"cwd": folder, "mcpServers": []});
        process
            .send(&request(NEW_SESSION, "session/new", &place))
            .await?;
        let (mut id, mut bare, mut offer) = (None, false, Offer::default());
        while id.is_none() || !bare {
            let message = process.receive().await?;
            if let Some(checked) = announced(&message) {
                checked?;
                bare = true;
            } else if let Some(result) = answer_to(&message, NEW_SESSION) {
                let result = result?;
                if result["modes"]["currentModeId"] != NAME {
                    return Err(breach(IsolationBreach::Unconfirmed));
                }
                let opened = result["sessionId"].as_str().ok_or(ProviderError::UNKNOWN)?;
                id = Some(opened.to_owned());
                offer = acp::offer(result);
            }
        }
        Ok(KiroSession {
            process,
            id: id.ok_or(ProviderError::UNKNOWN)?,
            next_request: NEW_SESSION + 1,
            system: system.to_owned(),
            dialogue: Dialogue::default(),
            offer,
        })
    }

    fn fits(&self, session: &KiroSession, system: &str, turn: Option<&Turn>) -> bool {
        let known = &session.dialogue;
        session.process.is_alive()
            && session.system == system
            && (known.is_empty() || turn.is_none_or(|turn| known.continues_into(turn)))
    }

    /// Sem conta, a sessão não teria aberto; se ela ainda é aceita, só um turno diz.
    async fn probe(&self, _session: &mut KiroSession) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn offer(&self, session: &mut KiroSession) -> Result<Offer, ProviderError> {
        Ok(session.offer.clone())
    }

    async fn run(
        &self,
        session: &mut KiroSession,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, ProviderError> {
        let text = prompt_text(turn, session.dialogue.is_empty())?;
        let id = session.next_request;
        session.next_request += 1;
        let message = request(id, "session/prompt", &prompt(&session.id, &text, turn));
        let played = match pace.wait(session.process.send(&message)).await {
            Ok(Ok(())) => session.follow(id, sink, pace).await,
            Ok(Err(error)) => Err(error.into()),
            Err(interrupted) => Err(interrupted),
        };
        match played {
            Ok((reason, answer)) => {
                session.dialogue.record(turn, answer);
                Ok(reason)
            }
            // A conversa interrompida não serve mais: o processo morre já, e com ele o
            // consumo da cota.
            Err(Interrupted::Cancelled) => {
                session.process.kill();
                Err(ProviderError::Disconnected)
            }
            Err(Interrupted::Failed(error)) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(body: Value) -> Value {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"update": body}})
    }

    #[test]
    fn trocar_de_agente_derruba_a_sessao() {
        let switched = json!({"sessionUpdate": "current_mode_update", "currentModeId": "x"});
        assert_eq!(
            read(&update(switched)),
            Err(breach(IsolationBreach::Unconfirmed))
        );
    }

    #[test]
    fn o_anuncio_precisa_mostrar_tudo_vazio() {
        let say =
            |params: Value| json!({"method": "_kiro.dev/commands/available", "params": params});
        for (params, expected) in [
            (json!({"tools": [], "mcpServers": []}), Ok(())),
            (
                json!({"tools": ["shell"], "mcpServers": []}),
                Err(IsolationBreach::Tools),
            ),
            (
                json!({"tools": [], "mcpServers": ["x"]}),
                Err(IsolationBreach::McpServers),
            ),
            (json!({"tools": []}), Err(IsolationBreach::Unconfirmed)),
        ] {
            assert_eq!(announced(&say(params)), Some(expected.map_err(breach)));
        }
        assert_eq!(announced(&update(json!({}))), None);
    }
}

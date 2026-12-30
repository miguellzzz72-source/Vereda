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

use super::process::CliProcess;
use super::workspace::Workspace;
use super::{CliSettings, Dialogue, NAME, locate, prompt_text};
use crate::adapter::ProviderAdapter;
use crate::error::{IsolationBreach, ProviderError};
use crate::registry::ProviderSpec;
use crate::stream::TurnSink;
use crate::turn::{StopReason, Turn};
use crate::warm::{Driver, Interrupted, Pace, Session, WarmAdapter};

pub(crate) const PROGRAM: locate::Program = locate::Program {
    name: "kiro-cli",
    npm: &[],
};
/// O protocolo reserva este código para conta ausente.
const AUTH_REQUIRED: i64 = -32_000;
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

fn request(id: u64, method: &str, params: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn breach(kind: IsolationBreach) -> ProviderError {
    ProviderError::Isolation(kind)
}

/// O resultado de um pedido nosso. `None` se a mensagem é outra coisa.
fn answer_to(message: &Value, id: u64) -> Option<Result<&Value, ProviderError>> {
    if message["id"] != id || message.get("method").is_some() {
        return None;
    }
    Some(match message.get("error") {
        Some(error) if error["code"] == AUTH_REQUIRED => Err(ProviderError::Auth),
        Some(_) => Err(ProviderError::UNKNOWN),
        None => Ok(&message["result"]),
    })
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

/// Um pedaço de um turno.
#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    Progress,
    Nothing,
}

/// Lê uma mensagem que chega durante o turno. Qualquer sinal de que a CLI quer agir a
/// derruba: ela não tem ferramentas, então não deveria acontecer.
fn read(message: &Value) -> Result<Piece, ProviderError> {
    if let Some(checked) = announced(message) {
        return checked.map(|()| Piece::Nothing);
    }
    // Só a CLI faz pedidos com número e método: permissão, arquivo ou terminal.
    if message.get("id").is_some() && message.get("method").is_some() {
        return Err(breach(IsolationBreach::PermissionRequest));
    }
    if message["method"] != "session/update" {
        return Ok(Piece::Nothing);
    }
    let update = &message["params"]["update"];
    Ok(match update["sessionUpdate"].as_str() {
        Some("agent_message_chunk") => match update["content"]["text"].as_str() {
            Some(text) => Piece::Text(text.to_owned()),
            None => Piece::Progress,
        },
        Some("agent_thought_chunk") => Piece::Progress,
        Some("tool_call" | "tool_call_update") => return Err(breach(IsolationBreach::Tools)),
        Some("current_mode_update") if update["currentModeId"] != NAME => {
            return Err(breach(IsolationBreach::Unconfirmed));
        }
        _ => Piece::Nothing,
    })
}

fn stop_reason(result: &Value) -> StopReason {
    match result["stopReason"].as_str() {
        Some("end_turn") => StopReason::Complete,
        Some("max_tokens") => StopReason::Truncated,
        Some("refusal") => StopReason::Refused,
        Some("cancelled") => StopReason::Cancelled,
        _ => StopReason::Other,
    }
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
        let hello = json!({
            "protocolVersion": 1,
            "clientCapabilities": {
                "fs": {"readTextFile": false, "writeTextFile": false},
                "terminal": false,
            },
            "clientInfo": {"name": NAME, "version": env!("CARGO_PKG_VERSION")},
        });
        process
            .send(&request(INITIALIZE, "initialize", &hello))
            .await?;
        while answer_to(&process.receive().await?, INITIALIZE)
            .transpose()?
            .is_none()
        {}

        let place = json!({"cwd": folder, "mcpServers": []});
        process
            .send(&request(NEW_SESSION, "session/new", &place))
            .await?;
        let (mut id, mut bare) = (None, false);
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
            }
        }
        Ok(KiroSession {
            process,
            id: id.ok_or(ProviderError::UNKNOWN)?,
            next_request: NEW_SESSION + 1,
            system: system.to_owned(),
            dialogue: Dialogue::default(),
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

    async fn run(
        &self,
        session: &mut KiroSession,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, ProviderError> {
        let text = prompt_text(turn, session.dialogue.is_empty())?;
        let mut prompt = vec![json!({"type": "text", "text": text})];
        prompt.extend(turn.screenshots.iter().map(|shot| {
            json!({"type": "image", "mimeType": shot.format().mime(), "data": shot.base64()})
        }));
        let id = session.next_request;
        session.next_request += 1;
        let message = request(
            id,
            "session/prompt",
            &json!({"sessionId": session.id, "prompt": prompt}),
        );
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
    fn so_o_texto_passa() {
        let text = json!({"type": "text", "text": "oi"});
        for (kind, expected) in [
            ("agent_message_chunk", Piece::Text("oi".into())),
            ("agent_thought_chunk", Piece::Progress),
            ("available_commands_update", Piece::Nothing),
        ] {
            let message = update(json!({"sessionUpdate": kind, "content": text}));
            assert_eq!(read(&message), Ok(expected));
        }
    }

    #[test]
    fn qualquer_tentativa_de_agir_derruba_a_sessao() {
        let ask = |method: &str| json!({"jsonrpc": "2.0", "id": 9, "method": method});
        for (message, kind) in [
            (
                update(json!({"sessionUpdate": "tool_call"})),
                IsolationBreach::Tools,
            ),
            (
                ask("session/request_permission"),
                IsolationBreach::PermissionRequest,
            ),
            (ask("fs/read_text_file"), IsolationBreach::PermissionRequest),
            (ask("terminal/create"), IsolationBreach::PermissionRequest),
            (
                update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "x"})),
                IsolationBreach::Unconfirmed,
            ),
        ] {
            assert_eq!(read(&message), Err(breach(kind)), "{message}");
        }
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

    #[test]
    fn respostas_e_erros_se_reconhecem_pelo_numero_e_pelo_codigo() {
        let ok = json!({"id": 3, "result": {"stopReason": "end_turn"}});
        let result = answer_to(&ok, 3).unwrap().unwrap();
        assert_eq!(stop_reason(result), StopReason::Complete);
        assert_eq!(answer_to(&ok, 4), None);
        let failed = |code: i64| json!({"id": 3, "error": {"code": code, "message": "?"}});
        assert_eq!(
            answer_to(&failed(-32_000), 3),
            Some(Err(ProviderError::Auth))
        );
        assert_eq!(
            answer_to(&failed(-32_603), 3),
            Some(Err(ProviderError::UNKNOWN))
        );
    }
}

//! Claude Code CLI, num processo persistente com `stream-json` nos dois sentidos.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};
use vereda_domain::{Effort, ProviderKind, SecretStore};

use super::process::CliProcess;
use super::workspace::Workspace;
use super::{CliSettings, Dialogue, locate, prompt_text};
use crate::adapter::ProviderAdapter;
use crate::api::EventReader;
use crate::api::anthropic::{AnthropicReader, user_content};
use crate::error::{IsolationBreach, ProviderError};
use crate::offer::{ModelChoice, Moment, Offer, Usage, efforts, percent};
use crate::registry::ProviderSpec;
use crate::status;
use crate::stream::TurnSink;
use crate::turn::{StopReason, Turn};
use crate::warm::{Driver, Interrupted, Pace, Session, WarmAdapter};

pub(crate) const PROGRAM: locate::Program = locate::Program {
    name: "claude",
    npm: &["@anthropic-ai/claude-code/bin/claude.exe"],
};
const INIT_ID: &str = "vereda-init";
const USAGE_ID: &str = "vereda-usage";

#[derive(Debug)]
pub(crate) struct ClaudeCode {
    pub(crate) settings: CliSettings,
}

pub(crate) struct ClaudeSession {
    process: CliProcess,
    system: String,
    dialogue: Dialogue,
    /// O que veio no aperto de mão. O uso do limite é perguntado à parte.
    offer: Offer,
}

#[async_trait]
impl Session for ClaudeSession {
    async fn close(self) {
        self.process.close().await;
    }
}

pub(crate) fn build(
    spec: &ProviderSpec,
    _secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    let settings = CliSettings::new(spec, &PROGRAM)?;
    let driver = ClaudeCode { settings };
    Ok(Arc::new(WarmAdapter::new(driver, spec.limits.clone())))
}

/// Linha de comando completa. O prompt de sistema vai por arquivo: argumentos são visíveis
/// para outros programas da máquina.
fn arguments(model: Option<&str>, effort: Option<Effort>, system_file: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "--print",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        // Nenhuma ferramenta embutida.
        "--tools",
        "",
        // Nenhum servidor MCP, nem os do usuário nem os da conta.
        "--strict-mcp-config",
        // Nenhum ajuste, memória, gancho, habilidade ou plugin do usuário.
        "--setting-sources",
        "",
        "--safe-mode",
        "--restricted",
        "--disable-slash-commands",
        "--no-chrome",
        // Nada gravado em disco.
        "--no-session-persistence",
        // Se algo ainda pedisse permissão, a resposta seria não.
        "--permission-mode",
        "dontAsk",
        "--permission-prompts",
        "none",
        "--system-prompt-file",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    args.push(system_file.into());
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    if let Some(effort) = effort {
        args.extend(["--effort".into(), effort.as_str().into()]);
    }
    args
}

/// Os modelos e o plano que a CLI informa ao abrir.
fn offer(greeting: &Value) -> Offer {
    let list = greeting["models"].as_array();
    let models = || list.into_iter().flatten();
    let is_default = |model: &&Value| model["value"] == "default";
    let default = models().find(is_default).map(|one| &one["resolvedModel"]);
    let same = |model: &&Value| !is_default(model) && Some(&model["resolvedModel"]) == default;
    Offer {
        plan: greeting["account"]["subscriptionType"]
            .as_str()
            .map(String::from),
        default_model: models()
            .find(same)
            .and_then(|model| model["displayName"].as_str())
            .map(String::from),
        models: models()
            .filter(|model| !is_default(model))
            .filter_map(|model| {
                let levels = efforts(&model["supportedEffortLevels"], Value::as_str);
                ModelChoice::new(model["value"].as_str()?, &model["displayName"], levels)
            })
            .collect(),
        usage: Vec::new(),
    }
}

/// Os dois limites de toda assinatura: o da sessão e o da semana.
fn usage(limits: &Value) -> Vec<Usage> {
    [("five_hour", 5 * 60), ("seven_day", 7 * 24 * 60)]
        .into_iter()
        .filter_map(|(name, window_minutes)| {
            let limit = &limits[name];
            Some(Usage {
                window_minutes,
                used_percent: percent(&limit["utilization"])?,
                resets_at: limit["resets_at"]
                    .as_str()
                    .map(|at| Moment::Text(at.to_owned())),
            })
        })
        .collect()
}

/// Confere o anúncio que a CLI faz antes de cada turno.
fn confirm_isolation(init: &Value) -> Result<(), ProviderError> {
    for (field, breach) in [
        ("tools", IsolationBreach::Tools),
        ("mcp_servers", IsolationBreach::McpServers),
        ("skills", IsolationBreach::UserContext),
        ("slash_commands", IsolationBreach::UserContext),
    ] {
        match init[field].as_array() {
            Some(items) if items.is_empty() => {}
            Some(_) => return Err(ProviderError::Isolation(breach)),
            None => return Err(ProviderError::Isolation(IsolationBreach::Unconfirmed)),
        }
    }
    Ok(())
}

fn http_status(value: &Value) -> Option<u16> {
    u16::try_from(value.as_u64()?).ok()
}

/// Falha descrita no evento `result`, só pelo status HTTP.
fn turn_failure(result: &Value) -> ProviderError {
    http_status(&result["api_error_status"]).map_or(ProviderError::UNKNOWN, status::from_http)
}

impl ClaudeCode {
    /// Lê o turno até o evento `result` e devolve também o texto, para a sessão continuar.
    async fn follow(
        &self,
        session: &mut ClaudeSession,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<(StopReason, String), Interrupted> {
        let mut confirmed = false;
        let mut reader = AnthropicReader::default();
        let mut answer = String::new();
        loop {
            let event = pace.wait(session.process.receive()).await??;
            match event["type"].as_str() {
                Some("system") if event["subtype"] == "init" => {
                    confirm_isolation(&event)?;
                    confirmed = true;
                    pace.progress();
                }
                Some("system") if event["subtype"] == "api_retry" => {
                    // A CLI insiste dez vezes, mas uma conta recusada não vai mudar.
                    let failure = http_status(&event["error_status"]).map(status::from_http);
                    if let Some(ProviderError::Auth) = failure {
                        return Err(ProviderError::Auth.into());
                    }
                }
                Some("stream_event") => {
                    if !confirmed {
                        let breach = IsolationBreach::Unconfirmed;
                        return Err(ProviderError::Isolation(breach).into());
                    }
                    let delta = reader.read(&event["event"])?;
                    if !delta.text.is_empty() {
                        answer.push_str(&delta.text);
                        sink.text(delta.text).await?;
                    }
                    if delta.progress {
                        pace.progress();
                    }
                }
                Some("control_request") => {
                    let breach = IsolationBreach::PermissionRequest;
                    return Err(ProviderError::Isolation(breach).into());
                }
                Some("result") => {
                    if event["is_error"] != false {
                        return Err(turn_failure(&event).into());
                    }
                    if !confirmed {
                        let breach = IsolationBreach::Unconfirmed;
                        return Err(ProviderError::Isolation(breach).into());
                    }
                    return Ok((reader.reason().unwrap_or(StopReason::Other), answer));
                }
                _ => {}
            }
        }
    }
}

#[async_trait]
impl Driver for ClaudeCode {
    type Session = ClaudeSession;

    fn kind(&self) -> ProviderKind {
        ProviderKind::ClaudeCode
    }

    async fn connect(&self, system: &str) -> Result<ClaudeSession, ProviderError> {
        let workspace = Workspace::create()?;
        let system_file = workspace.write("system.txt", system)?;
        let args = arguments(
            self.settings.model.as_deref(),
            self.settings.effort,
            &system_file,
        );
        let env = [
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()),
            ("DISABLE_AUTOUPDATER", "1".into()),
        ];
        let mut process = CliProcess::spawn(&self.settings, "claude", workspace, &args, &env)?;
        process
            .send(&json!({
                "type": "control_request",
                "request_id": INIT_ID,
                "request": {"subtype": "initialize"},
            }))
            .await?;
        loop {
            let event = process.receive().await?;
            let response = &event["response"];
            if event["type"] != "control_response" || response["request_id"] != INIT_ID {
                continue;
            }
            if response["subtype"] != "success" {
                return Err(ProviderError::UNKNOWN);
            }
            if response["response"]["account"]["tokenSource"] == "none"
                && response["response"]["account"]["apiKeySource"].is_null()
            {
                return Err(ProviderError::Auth);
            }
            return Ok(ClaudeSession {
                process,
                system: system.to_owned(),
                dialogue: Dialogue::default(),
                offer: offer(&response["response"]),
            });
        }
    }

    fn fits(&self, session: &ClaudeSession, system: &str, turn: Option<&Turn>) -> bool {
        let known = &session.dialogue;
        session.process.is_alive()
            && session.system == system
            && (known.is_empty() || turn.is_none_or(|turn| known.continues_into(turn)))
    }

    /// O aperto de mão já mostrou que há uma conta; se ela é aceita, só um turno diz.
    async fn probe(&self, _session: &mut ClaudeSession) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn offer(&self, session: &mut ClaudeSession) -> Result<Offer, ProviderError> {
        session
            .process
            .send(&json!({
                "type": "control_request",
                "request_id": USAGE_ID,
                "request": {"subtype": "get_usage"},
            }))
            .await?;
        loop {
            let event = session.process.receive().await?;
            let response = &event["response"];
            if event["type"] == "control_response" && response["request_id"] == USAGE_ID {
                // Uma versão que não conhece a pergunta responde com erro, sem os campos.
                return Ok(Offer {
                    usage: usage(&response["response"]["rate_limits"]),
                    ..session.offer.clone()
                });
            }
        }
    }

    async fn run(
        &self,
        session: &mut ClaudeSession,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, ProviderError> {
        let text = prompt_text(turn, session.dialogue.is_empty())?;
        let message = json!({"type": "user", "message": {
            "role": "user",
            "content": user_content(&text, &turn.screenshots),
        }});
        let played = match pace.wait(session.process.send(&message)).await {
            Ok(Ok(())) => self.follow(session, sink, pace).await,
            Ok(Err(error)) => Err(error.into()),
            Err(interrupted) => Err(interrupted),
        };
        match played {
            Ok((reason, answer)) => {
                session.dialogue.record(turn, answer);
                Ok(reason)
            }
            // A conversa interrompida não serve mais, então o processo morre já, e com ele o
            // consumo da cota.
            Err(Interrupted::Cancelled) => {
                session.process.kill();
                Err(ProviderError::Disconnected)
            }
            Err(Interrupted::Failed(error)) => Err(error),
        }
    }
}

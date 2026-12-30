//! OpenCode CLI: um servidor privado na própria máquina, só do Vereda.

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap};
use reqwest::{Client, RequestBuilder, Response};
use serde_json::{Value, json};
use tokio::time::timeout;
use url::Url;
use vereda_domain::{ProviderKind, SecretStore, SecretString, WebUrl};

use super::process::CliProcess;
use super::workspace::Workspace;
use super::{CliSettings, Dialogue, NAME, locate, prompt_text};
use crate::adapter::ProviderAdapter;
use crate::api::{endpoint, http_client, read_body, secret_header, transport_error};
use crate::error::{IsolationBreach, ProviderError, TimeoutPhase};
use crate::offer::{ModelChoice, Offer, efforts};
use crate::registry::ProviderSpec;
use crate::sse::SseDecoder;
use crate::status;
use crate::stream::TurnSink;
use crate::turn::{StopReason, Turn};
use crate::warm::{Driver, Interrupted, Pace, Session, WarmAdapter};

pub(crate) const PROGRAM: locate::Program = locate::Program {
    name: "opencode",
    npm: &["@opencode/cli/bin/opencode.exe"],
};
/// Só a lista de modelos chega perto: centenas deles passam de 300 KB.
const MAX_REPLY: usize = 4 * 1024 * 1024;
const FAREWELL: Duration = Duration::from_millis(500);

#[derive(Debug)]
pub(crate) struct OpenCode {
    settings: CliSettings,
    /// Provedor e modelo, como em `anthropic/claude-x`.
    model: Option<(String, String)>,
    /// Só os testes com a CLI de verdade usam, para declarar um provedor local.
    pub(crate) extra_providers: Option<Value>,
}

/// Conversa aberta no servidor. Fica no banco do OpenCode até ser apagada.
struct Conversation {
    id: String,
    dialogue: Dialogue,
}

/// Acesso HTTP ao servidor privado.
struct Api {
    client: Client,
    base: Url,
    headers: HeaderMap,
}

pub(crate) struct OpenCodeSession {
    process: CliProcess,
    api: Api,
    system: String,
    conversation: Option<Conversation>,
}

#[async_trait]
impl Session for OpenCodeSession {
    async fn close(self) {
        if let Some(conversation) = &self.conversation {
            self.api.delete(&conversation.id).await;
        }
        self.process.close().await;
    }
}

pub(crate) fn build(
    spec: &ProviderSpec,
    _secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    let settings = CliSettings::new(spec, &PROGRAM)?;
    let driver = OpenCode::new(settings)?;
    Ok(Arc::new(WarmAdapter::new(driver, spec.limits.clone())))
}

fn deny_all() -> Value {
    json!([{"action": "*", "resource": "*", "effect": "deny"}])
}

fn unconfirmed() -> ProviderError {
    ProviderError::Isolation(IsolationBreach::Unconfirmed)
}

/// Configuração completa do servidor: um agente que não pode nada.
fn configuration(system: &str, extra_providers: Option<&Value>) -> String {
    let mut config = json!({
        "permissions": deny_all(),
        "default_agent": NAME,
        "agents": {
            NAME: {"mode": "primary", "system": system, "permissions": deny_all()},
            // Gastaria uma chamada ao modelo só para dar título à conversa.
            "title": {"disabled": true},
        },
    });
    if let Some(providers) = extra_providers {
        config["providers"] = providers.clone();
    }
    // O OpenCode troca `{env:X}` e `{file:x}` por conteúdo antes de ler o JSON. Escapada, a
    // chave do texto não é reconhecida, e o prompt não consegue puxar arquivos nem segredos.
    let escaped = Value::from(system).to_string();
    config
        .to_string()
        .replace(&escaped, &escaped.replace('{', "\\u007b"))
}

/// Senha do servidor, para que outros programas da máquina não o usem.
fn random_password() -> Result<SecretString, ProviderError> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| ProviderError::UNKNOWN)?;
    Ok(SecretString::new(
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>(),
    ))
}

/// Os modelos que conversam por texto. A lista traz também endereços e chaves dos
/// provedores, que ficam por aqui mesmo.
fn models(list: &Value) -> Vec<ModelChoice> {
    let all = list["data"].as_array().into_iter().flatten();
    let talks = |side: &Value| {
        let kinds = side.as_array();
        kinds.is_some_and(|kinds| kinds.iter().any(|kind| kind == "text"))
    };
    all.filter(|model| {
        let can = &model["capabilities"];
        model["enabled"] != false && talks(&can["input"]) && talks(&can["output"])
    })
    .filter_map(|model| {
        let provider = model["providerID"].as_str()?;
        let id = format!("{provider}/{}", model["id"].as_str()?);
        let name = format!("{provider}: {}", model["name"].as_str()?);
        let levels = efforts(&model["variants"], |variant| variant["id"].as_str());
        ModelChoice::new(id, &name.into(), levels)
    })
    .collect()
}

/// Falha descrita nos campos `type` e `status` do OpenCode.
fn structured_failure(error: &Value) -> ProviderError {
    match error["type"].as_str() {
        Some("provider.auth") => ProviderError::Auth,
        Some("provider.quota") => ProviderError::Quota,
        Some("provider.free-limit") => ProviderError::FreeLimit,
        Some("provider.timeout") => ProviderError::Timeout(TimeoutPhase::Provider),
        Some("provider.transport") => ProviderError::Disconnected,
        Some("provider.internal") => ProviderError::Unavailable,
        _ => error["status"]
            .as_u64()
            .and_then(|status| u16::try_from(status).ok())
            .map_or(ProviderError::UNKNOWN, status::from_http),
    }
}

/// Recusa eventos que mostrem o OpenCode agindo. Valem para qualquer conversa: o servidor
/// é só do Vereda.
fn check_event(kind: &str, data: &Value) -> Result<(), ProviderError> {
    let has_prefix = |prefixes: &[&str]| prefixes.iter().any(|prefix| kind.starts_with(prefix));
    let breach = if has_prefix(&["session.tool.", "session.shell.", "shell.", "tool."]) {
        IsolationBreach::Tools
    } else if has_prefix(&["permission.", "form."]) {
        IsolationBreach::PermissionRequest
    } else if kind == "mcp.tools.changed" {
        IsolationBreach::McpServers
    } else if kind == "session.skill.activated" {
        IsolationBreach::UserContext
    } else if kind == "session.step.started" && data["agent"] != NAME {
        IsolationBreach::Unconfirmed
    } else {
        return Ok(());
    };
    Err(ProviderError::Isolation(breach))
}

impl Api {
    fn url(&self, segments: &[&str]) -> Result<Url, ProviderError> {
        endpoint(&self.base, segments)
    }

    fn get(&self, segments: &[&str]) -> Result<RequestBuilder, ProviderError> {
        Ok(self
            .client
            .get(self.url(segments)?)
            .headers(self.headers.clone()))
    }

    async fn post(&self, segments: &[&str], body: &Value) -> Result<Value, ProviderError> {
        let request = self
            .client
            .post(self.url(segments)?)
            .headers(self.headers.clone())
            .header(CONTENT_TYPE, "application/json")
            .body(body.to_string());
        let mut response = send(request).await?;
        let body = read_body(&mut response, MAX_REPLY).await;
        // Alguns pedidos não têm corpo de resposta.
        Ok(serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn read(&self, segments: &[&str]) -> Result<Value, ProviderError> {
        let mut response = send(self.get(segments)?).await?;
        let body = read_body(&mut response, MAX_REPLY).await;
        serde_json::from_slice(&body).map_err(|_| ProviderError::UNKNOWN)
    }

    /// Apaga a conversa do banco do usuário. Sem garantia: a CLI pode já ter saído.
    async fn delete(&self, id: &str) {
        if let Ok(url) = self.url(&["api", "session", id]) {
            let request = self.client.delete(url).headers(self.headers.clone());
            let _ = timeout(FAREWELL, request.send()).await;
        }
    }
}

async fn send(request: RequestBuilder) -> Result<Response, ProviderError> {
    let response = request.send().await.map_err(|e| transport_error(&e))?;
    let status = response.status();
    if status.is_success() {
        Ok(response)
    } else {
        Err(status::from_http(status.as_u16()))
    }
}

/// Eventos do servidor, a partir do momento em que a escuta começou.
struct Events {
    response: Response,
    decoder: SseDecoder,
    ready: std::collections::VecDeque<String>,
}

impl Events {
    async fn next(&mut self) -> Result<Value, ProviderError> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return serde_json::from_str(&event).map_err(|_| ProviderError::UNKNOWN);
            }
            let chunk = self
                .response
                .chunk()
                .await
                .map_err(|error| transport_error(&error))?
                .ok_or(ProviderError::Disconnected)?;
            self.ready.extend(self.decoder.push(&chunk)?);
        }
    }
}

impl OpenCode {
    pub(crate) fn new(settings: CliSettings) -> Result<Self, ProviderError> {
        let model = settings
            .model
            .as_deref()
            .map(|model| {
                model
                    .split_once('/')
                    .filter(|(provider, id)| !provider.is_empty() && !id.is_empty())
                    .map(|(provider, id)| (provider.to_owned(), id.to_owned()))
                    .ok_or(ProviderError::InvalidConfig(
                        "no OpenCode o modelo é `provedor/modelo`",
                    ))
            })
            .transpose()?;
        Ok(Self {
            settings,
            model,
            extra_providers: None,
        })
    }

    /// Começa a ouvir. Só volta depois que o servidor confirma, para nada se perder.
    async fn listen(&self, api: &Api) -> Result<Events, ProviderError> {
        let mut events = Events {
            response: send(api.get(&["api", "event"])?).await?,
            // Os eventos ecoam as capturas enviadas.
            decoder: SseDecoder::new(self.settings.limits.max_line_bytes),
            ready: std::collections::VecDeque::new(),
        };
        while events.next().await?["type"] != "server.connected" {}
        Ok(events)
    }

    async fn open_conversation(
        &self,
        session: &OpenCodeSession,
    ) -> Result<Conversation, ProviderError> {
        let mut body = json!({
            "title": "Vereda",
            "agent": NAME,
            "location": {"directory": session.process.workspace().work_dir()},
            "permissions": deny_all(),
        });
        if let Some((provider, id)) = &self.model {
            body["model"] = json!({"providerID": provider, "id": id});
            if let Some(effort) = self.settings.effort {
                body["model"]["variant"] = effort.as_str().into();
            }
        }
        let reply = session.api.post(&["api", "session"], &body).await?;
        let created = &reply["data"];
        match created["id"].as_str() {
            Some(id) if created["agent"] == NAME && created["permissions"] == deny_all() => {
                Ok(Conversation {
                    id: id.to_owned(),
                    dialogue: Dialogue::default(),
                })
            }
            _ => Err(unconfirmed()),
        }
    }

    async fn follow(
        &self,
        api: &Api,
        conversation: &Conversation,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<(StopReason, String), Interrupted> {
        let id = conversation.id.as_str();
        let files: Vec<Value> = turn
            .screenshots
            .iter()
            .map(|shot| json!({"uri": shot.data_url(), "name": "tela"}))
            .collect();
        let text = prompt_text(turn, conversation.dialogue.is_empty())?;
        let prompt = json!({"text": text, "files": files});
        let mut events = pace.wait(self.listen(api)).await??;
        pace.wait(api.post(&["api", "session", id, "prompt"], &prompt))
            .await??;
        let mut answer = String::new();
        let mut reason = StopReason::Other;
        loop {
            let event = pace.wait(events.next()).await??;
            let (kind, data) = (event["type"].as_str().unwrap_or(""), &event["data"]);
            check_event(kind, data)?;
            if data["sessionID"] != id {
                continue;
            }
            match kind {
                "session.text.delta" => {
                    let delta = data["delta"].as_str().unwrap_or("");
                    answer.push_str(delta);
                    sink.text(delta.to_owned()).await?;
                    pace.progress();
                }
                "session.step.started"
                | "session.text.started"
                | "session.text.ended"
                | "session.step.streamed" => pace.progress(),
                "session.step.ended" => {
                    pace.progress();
                    reason = match data["finish"].as_str() {
                        Some("stop") => StopReason::Complete,
                        Some("length") => StopReason::Truncated,
                        Some("content-filter") => StopReason::Refused,
                        Some("tool-calls") => {
                            let breach = IsolationBreach::Tools;
                            return Err(ProviderError::Isolation(breach).into());
                        }
                        _ => StopReason::Other,
                    };
                }
                "session.execution.succeeded" => return Ok((reason, answer)),
                "session.execution.failed" => {
                    return Err(structured_failure(&data["error"]).into());
                }
                "session.execution.interrupted" => return Ok((StopReason::Other, answer)),
                _ if kind.starts_with("session.reasoning.") => pace.progress(),
                _ => {}
            }
        }
    }
}

#[async_trait]
impl Driver for OpenCode {
    type Session = OpenCodeSession;

    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenCode
    }

    async fn connect(&self, system: &str) -> Result<OpenCodeSession, ProviderError> {
        let workspace = Workspace::create()?;
        let config = configuration(system, self.extra_providers.as_ref());
        workspace.write("config/opencode/opencode.json", &config)?;
        let password = random_password()?;
        let mut env: Vec<(&str, OsString)> = vec![
            ("XDG_CONFIG_HOME", workspace.path("config").into()),
            ("XDG_STATE_HOME", workspace.path("state").into()),
            ("OPENCODE_PASSWORD", password.expose().into()),
        ];
        for name in [
            "OPENCODE_DISABLE_PROJECT_CONFIG",
            "OPENCODE_CONFIG_PROJECT_DISABLE",
            "OPENCODE_DISABLE_CLAUDE_CODE",
            "OPENCODE_DISABLE_CLAUDE_CODE_SKILLS",
            "OPENCODE_DISABLE_AUTOUPDATE",
            "OPENCODE_DISABLE_FILEWATCHER",
        ] {
            env.push((name, "1".into()));
        }
        // Com `--stdio` o servidor sai quando a entrada fecha, mesmo se o Vereda cair.
        let args =
            ["serve", "--stdio", "--hostname", "127.0.0.1", "--port", "0"].map(OsString::from);
        let mut process = CliProcess::spawn(&self.settings, "opencode", workspace, &args, &env)?;
        let address = loop {
            if let Some(url) = process.receive().await?["url"].as_str() {
                break WebUrl::parse(url).map_err(|_| unconfirmed())?;
            }
        };
        if !address.is_loopback() {
            return Err(unconfirmed());
        }

        let basic = {
            use base64::Engine;
            let pair = SecretString::new(format!("opencode:{}", password.expose()));
            let encoded = base64::engine::general_purpose::STANDARD.encode(pair.expose());
            SecretString::new(format!("Basic {encoded}"))
        };
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, secret_header(basic.expose())?);
        let api = Api {
            client: http_client(false, &self.settings.limits)?,
            base: address.as_url().clone(),
            headers,
        };
        let mut info = send(api.get(&["api", "info"])?).await?;
        read_body(&mut info, MAX_REPLY).await;
        Ok(OpenCodeSession {
            process,
            api,
            system: system.to_owned(),
            conversation: None,
        })
    }

    fn fits(&self, session: &OpenCodeSession, system: &str, _turn: Option<&Turn>) -> bool {
        session.process.is_alive() && session.system == system
    }

    /// O servidor já respondeu com a nossa senha; se a conta é aceita, só um turno diz.
    async fn probe(&self, _session: &mut OpenCodeSession) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn offer(&self, session: &mut OpenCodeSession) -> Result<Offer, ProviderError> {
        let list = session.api.read(&["api", "model"]).await?;
        let default = session.api.read(&["api", "model", "default"]).await;
        let default = default.ok().and_then(|reply| {
            let name = reply["data"]["name"].as_str();
            name.map(String::from)
        });
        Ok(Offer {
            default_model: default,
            models: models(&list),
            ..Offer::default()
        })
    }

    async fn run(
        &self,
        session: &mut OpenCodeSession,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, ProviderError> {
        let continues = session.conversation.as_ref().is_some_and(|conversation| {
            conversation.dialogue.is_empty() || conversation.dialogue.continues_into(turn)
        });
        if !continues {
            if let Some(old) = session.conversation.take() {
                session.api.delete(&old.id).await;
            }
            match pace.wait(self.open_conversation(session)).await {
                Ok(opened) => session.conversation = Some(opened?),
                Err(interrupted) => return interrupted.into_outcome(),
            }
        }
        let Some(conversation) = &mut session.conversation else {
            return Err(ProviderError::UNKNOWN);
        };
        match self
            .follow(&session.api, conversation, turn, sink, pace)
            .await
        {
            Ok((reason, answer)) => {
                conversation.dialogue.record(turn, answer);
                Ok(reason)
            }
            Err(Interrupted::Failed(error)) => Err(error),
            Err(Interrupted::Cancelled) => {
                let id = conversation.id.clone();
                session.conversation = None;
                let path = ["api", "session", &id, "interrupt"];
                let nothing = json!({});
                let stopping = session.api.post(&path, &nothing);
                let outcome = timeout(self.settings.limits.grace, stopping)
                    .await
                    .unwrap_or(Err(ProviderError::Disconnected));
                session.api.delete(&id).await;
                outcome.map(|_| StopReason::Cancelled)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_nao_consegue_puxar_arquivo_nem_variavel() {
        let system = r#"use {"tool":"x"} e {file:C:\segredo} {env:TOKEN}"#;
        let text = configuration(system, None);
        assert!(
            !text.contains("{file:") && !text.contains("{env:"),
            "{text}"
        );
        let config: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(config["agents"][NAME]["system"], system);
        assert_eq!(config["agents"][NAME]["permissions"], deny_all());
        assert_eq!(config["permissions"], deny_all());
    }
}

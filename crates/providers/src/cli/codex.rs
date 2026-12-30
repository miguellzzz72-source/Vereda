//! Codex CLI, pelo protocolo JSON-RPC do `app-server`, num processo persistente.

use std::collections::HashSet;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use tokio::time::timeout;
use vereda_domain::{ProviderKind, SecretStore};

use super::codex_isolation::{Catalog, arguments, check_message, confirm_thread, thread_params};
use super::process::CliProcess;
use super::workspace::Workspace;
use super::{CliSettings, Dialogue, NAME, locate, prompt_text};
use crate::adapter::ProviderAdapter;
use crate::error::{IsolationBreach, ProviderError};
use crate::offer::{ModelChoice, Moment, Offer, Usage, efforts, percent};
use crate::registry::ProviderSpec;
use crate::status;
use crate::stream::TurnSink;
use crate::turn::{StopReason, Turn};
use crate::warm::{Driver, Interrupted, Pace, Session, WarmAdapter};

pub(crate) const PROGRAM: locate::Program = locate::Program {
    name: "codex",
    npm: &[
        "@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
        "@openai/codex/node_modules/@openai/codex-win32-arm64/vendor/aarch64-pc-windows-msvc/bin/codex.exe",
    ],
};
const MAX_CATALOG: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Codex {
    settings: CliSettings,
    catalog: OnceCell<Catalog>,
}

/// Conversa aberta na CLI.
struct Thread {
    id: String,
    system: String,
    dialogue: Dialogue,
}

pub(crate) struct CodexSession {
    process: CliProcess,
    last_id: u64,
    /// Só os nomes dos servidores MCP; o resto da configuração é descartado.
    user_config: Value,
    plan: Option<String>,
    thread: Option<Thread>,
}

#[async_trait]
impl Session for CodexSession {
    async fn close(self) {
        self.process.close().await;
    }
}

pub(crate) fn build(
    spec: &ProviderSpec,
    _secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    let driver = Codex::new(CliSettings::new(spec, &PROGRAM)?);
    Ok(Arc::new(WarmAdapter::new(driver, spec.limits.clone())))
}

impl CodexSession {
    async fn request(&mut self, method: &str, params: Value) -> Result<u64, ProviderError> {
        self.last_id += 1;
        let request = json!({"id": self.last_id, "method": method, "params": params});
        self.process.send(&request).await?;
        Ok(self.last_id)
    }

    /// Envia um pedido e espera a resposta dele, conferindo o que chegar no caminho.
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, ProviderError> {
        let id = self.request(method, params).await?;
        loop {
            let message = self.process.receive().await?;
            check_message(&message)?;
            if message["id"] == id {
                return response(&message);
            }
        }
    }
}

fn response(message: &Value) -> Result<Value, ProviderError> {
    // O protocolo só dá um texto livre nas falhas de pedido.
    message.get("result").cloned().ok_or(ProviderError::UNKNOWN)
}

/// Os modelos à mostra na conta. Os que o catálogo da CLI não tem seriam recusados.
fn models(list: &Value, catalog: &Catalog) -> Vec<ModelChoice> {
    let all = list["data"].as_array().into_iter().flatten();
    all.filter(|model| model["hidden"] != true)
        .filter_map(|model| {
            let id = model["id"].as_str().filter(|id| catalog.contains(id))?;
            let levels = efforts(&model["supportedReasoningEfforts"], |level| {
                level["reasoningEffort"].as_str()
            });
            ModelChoice::new(id, &model["displayName"], levels)
        })
        .collect()
}

fn usage(limits: &Value) -> Vec<Usage> {
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|name| {
            let limit = &limits["rateLimits"][name];
            Some(Usage {
                window_minutes: u32::try_from(limit["windowDurationMins"].as_u64()?).ok()?,
                used_percent: percent(&limit["usedPercent"])?,
                resets_at: limit["resetsAt"].as_i64().map(Moment::Unix),
            })
        })
        .collect()
}

/// Falha de um turno, só pelo campo `codexErrorInfo`.
fn turn_failure(error: &Value) -> ProviderError {
    let info = &error["codexErrorInfo"];
    match info.as_str() {
        Some(
            "usageLimitExceeded"
            | "rateLimitExceeded"
            | "sessionBudgetExceeded"
            | "apiKeySpendLimitExceeded"
            | "projectSpendLimitExceeded"
            | "organizationSpendLimitExceeded",
        ) => ProviderError::Quota,
        Some("unauthorized") => ProviderError::Auth,
        Some("serverOverloaded" | "internalServerError" | "flexUnavailable") => {
            ProviderError::Unavailable
        }
        Some("contextWindowExceeded") => ProviderError::TooLarge,
        Some(_) => ProviderError::UNKNOWN,
        None => info
            .as_object()
            .and_then(|variants| variants.values().next())
            .and_then(|detail| u16::try_from(detail["httpStatusCode"].as_u64()?).ok())
            .map_or(ProviderError::UNKNOWN, status::from_http),
    }
}

/// Acompanha as mensagens do modelo dentro de um turno.
#[derive(Default)]
struct Progress {
    turn_id: Option<String>,
    /// Comentários sobre o andamento, que não fazem parte da resposta.
    commentary: HashSet<String>,
    streamed: HashSet<String>,
    answer: String,
}

impl Progress {
    /// Texto novo da resposta contido numa notificação.
    fn text(&mut self, method: &str, params: &Value) -> Option<String> {
        let item = &params["item"];
        let id = item["id"].as_str().or(params["itemId"].as_str())?;
        let text = match method {
            "item/started" if item["phase"] == "commentary" => {
                self.commentary.insert(id.to_owned());
                return None;
            }
            "item/agentMessage/delta" => {
                self.streamed.insert(id.to_owned());
                params["delta"].as_str()?
            }
            // Nem todo provedor por trás do Codex transmite em pedaços.
            "item/completed" if item["type"] == "agentMessage" && !self.streamed.contains(id) => {
                item["text"].as_str()?
            }
            _ => return None,
        };
        if self.commentary.contains(id) || text.is_empty() {
            return None;
        }
        self.answer.push_str(text);
        Some(text.to_owned())
    }
}

impl Codex {
    pub(crate) fn new(settings: CliSettings) -> Self {
        Self {
            settings,
            catalog: OnceCell::new(),
        }
    }

    async fn catalog(&self) -> Result<&Catalog, ProviderError> {
        let load = || async {
            let args = ["debug", "models", "--bundled"].map(Into::into);
            let workspace = Workspace::create()?;
            let process = CliProcess::spawn(&self.settings, "codex", workspace, &args, &[])?;
            Catalog::sanitize(&process.output(MAX_CATALOG).await?)
        };
        self.catalog.get_or_try_init(load).await
    }

    async fn open_thread(
        &self,
        session: &mut CodexSession,
        system: &str,
    ) -> Result<Thread, ProviderError> {
        let params = thread_params(
            self.settings.model.as_deref(),
            system,
            &session.process.workspace().work_dir(),
            &session.user_config,
        )?;
        let reply = session.call("thread/start", params).await?;
        Ok(Thread {
            id: confirm_thread(&reply, self.catalog().await?)?,
            system: system.to_owned(),
            dialogue: Dialogue::default(),
        })
    }

    async fn follow(
        &self,
        session: &mut CodexSession,
        thread: &Thread,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
        progress: &mut Progress,
    ) -> Result<StopReason, Interrupted> {
        let images = turn
            .screenshots
            .iter()
            .map(|shot| json!({"type": "image", "url": shot.data_url()}));
        let text = prompt_text(turn, thread.dialogue.is_empty())?;
        let input: Value = images
            .chain([json!({"type": "text", "text": text})])
            .collect();
        let mut params = json!({"threadId": thread.id, "input": input, "environments": []});
        if let Some(effort) = self.settings.effort {
            params["effort"] = effort.as_str().into();
        }
        let id = pace.wait(session.request("turn/start", params)).await??;
        loop {
            let message = pace.wait(session.process.receive()).await??;
            check_message(&message)?;
            if message["id"] == id {
                let turn_id = response(&message)?["turn"]["id"].as_str().map(String::from);
                progress.turn_id = turn_id;
                continue;
            }
            let params = &message["params"];
            let Some(method) = message["method"].as_str() else {
                continue;
            };
            if params["threadId"] != thread.id.as_str() {
                continue;
            }
            if let Some(text) = progress.text(method, params) {
                sink.text(text).await?;
            }
            if method.starts_with("item/") {
                pace.progress();
            }
            match method {
                "error" => {
                    let failure = turn_failure(&params["error"]);
                    // A CLI insiste, mas uma conta recusada não vai mudar.
                    if failure == ProviderError::Auth {
                        return Err(failure.into());
                    }
                }
                "turn/completed" => {
                    return match params["turn"]["status"].as_str() {
                        // O protocolo não informa se a resposta foi cortada por tamanho.
                        Some("completed") => Ok(StopReason::Complete),
                        Some("interrupted") => Ok(StopReason::Other),
                        _ => Err(turn_failure(&params["turn"]["error"]).into()),
                    };
                }
                _ => {}
            }
        }
    }

    /// Interrompe o turno e espera a confirmação, para o processo seguir aquecido.
    async fn interrupt(
        &self,
        session: &mut CodexSession,
        thread: &Thread,
        turn_id: Option<&str>,
    ) -> Result<StopReason, ProviderError> {
        let turn_id = turn_id.ok_or(ProviderError::Disconnected)?;
        let params = json!({"threadId": thread.id, "turnId": turn_id});
        let stopped = async {
            session.request("turn/interrupt", params).await?;
            loop {
                let message = session.process.receive().await?;
                let ended = message["method"] == "turn/completed";
                if ended && message["params"]["threadId"] == thread.id.as_str() {
                    return Ok(StopReason::Cancelled);
                }
            }
        };
        timeout(self.settings.limits.grace, stopped)
            .await
            .unwrap_or(Err(ProviderError::Disconnected))
    }
}

#[async_trait]
impl Driver for Codex {
    type Session = CodexSession;

    fn kind(&self) -> ProviderKind {
        ProviderKind::Codex
    }

    async fn connect(&self, system: &str) -> Result<CodexSession, ProviderError> {
        let catalog = self.catalog().await?;
        if let Some(model) = &self.settings.model
            && !catalog.contains(model)
        {
            // Fora do catálogo a CLI usaria ajustes próprios, com ferramentas.
            return Err(ProviderError::InvalidConfig(
                "modelo desconhecido por esta versão do Codex",
            ));
        }
        let workspace = Workspace::create()?;
        let args = arguments(&workspace.write("catalog.json", catalog.json())?);
        let process = CliProcess::spawn(&self.settings, "codex", workspace, &args, &[])?;
        let mut session = CodexSession {
            process,
            last_id: 0,
            user_config: Value::Null,
            plan: None,
            thread: None,
        };
        let client = json!({
            "clientInfo": {"name": NAME, "version": env!("CARGO_PKG_VERSION")},
            "capabilities": {"experimentalApi": true},
        });
        session.call("initialize", client).await?;
        session
            .process
            .send(&json!({"method": "initialized"}))
            .await?;
        let account = session.call("account/read", json!({})).await?;
        if account["account"].is_null() && account["requiresOpenaiAuth"] != false {
            return Err(ProviderError::Auth);
        }
        session.plan = account["account"]["planType"].as_str().map(String::from);
        let mut reply = session
            .call("config/read", json!({"includeLayers": false}))
            .await?;
        let config = reply["config"]
            .as_object_mut()
            .ok_or(ProviderError::Isolation(IsolationBreach::Unconfirmed))?;
        session.user_config = json!({"mcp_servers": config.remove("mcp_servers")});
        session.thread = Some(self.open_thread(&mut session, system).await?);
        Ok(session)
    }

    fn fits(&self, session: &CodexSession, _system: &str, _turn: Option<&Turn>) -> bool {
        session.process.is_alive()
    }

    /// O aperto de mão já mostrou que há uma conta; se ela é aceita, só um turno diz.
    async fn probe(&self, _session: &mut CodexSession) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn offer(&self, session: &mut CodexSession) -> Result<Offer, ProviderError> {
        let list = session.call("model/list", json!({})).await?;
        // Uma conta por chave de API não tem limites a informar.
        let limits = session.call("account/rateLimits/read", json!({})).await;
        let all = list["data"].as_array().into_iter().flatten();
        let default = all.clone().find(|model| model["isDefault"] == true);
        Ok(Offer {
            plan: session.plan.clone(),
            default_model: default
                .and_then(|model| model["displayName"].as_str())
                .map(String::from),
            models: models(&list, self.catalog().await?),
            usage: limits.map(|limits| usage(&limits)).unwrap_or_default(),
        })
    }

    async fn run(
        &self,
        session: &mut CodexSession,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, ProviderError> {
        // Fora do lugar durante o turno: uma conversa interrompida não é reaproveitada.
        let known = session.thread.take().filter(|thread| {
            let fresh = thread.dialogue.is_empty() || thread.dialogue.continues_into(turn);
            fresh && *thread.system == *turn.system
        });
        let mut thread = match known {
            Some(thread) => thread,
            None => match pace.wait(self.open_thread(session, &turn.system)).await {
                Ok(opened) => opened?,
                // No meio de uma resposta do protocolo: mais seguro abrir outro processo.
                Err(Interrupted::Cancelled) => return Err(ProviderError::Disconnected),
                Err(interrupted) => return interrupted.into_outcome(),
            },
        };
        let mut progress = Progress::default();
        let played = self
            .follow(session, &thread, turn, sink, pace, &mut progress)
            .await;
        match played {
            Ok(reason) => {
                thread.dialogue.record(turn, progress.answer);
                session.thread = Some(thread);
                Ok(reason)
            }
            Err(Interrupted::Cancelled) => {
                let turn_id = progress.turn_id.as_deref();
                self.interrupt(session, &thread, turn_id).await
            }
            Err(Interrupted::Failed(error)) => Err(error),
        }
    }
}

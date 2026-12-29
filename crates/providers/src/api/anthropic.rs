//! Messages API da Anthropic. Formato em <https://platform.claude.com/docs/en/build-with-claude/streaming>.

use std::sync::Arc;

use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::{Value, json};
use url::Url;
use vereda_domain::{ProviderKind, SecretStore, SecretString};

use super::{
    Delta, Dialect, EventReader, TOOL_CALL, adapter, base_url, endpoint, error_in_body,
    required_model, secret_header,
};
use crate::adapter::ProviderAdapter;
use crate::error::ProviderError;
use crate::limits::Limits;
use crate::registry::ProviderSpec;
use crate::turn::{Message, MessageRole, Screenshot, StopReason, Turn};

const OFFICIAL: &str = "https://api.anthropic.com";
const VERSION: &str = "2023-06-01";

#[derive(Debug)]
struct Anthropic {
    model: String,
    turn_url: Url,
    probe_url: Url,
}

pub(crate) fn build(
    spec: &ProviderSpec,
    secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    let model = required_model(spec)?;
    let base = base_url(spec, OFFICIAL)?;
    let dialect = Anthropic {
        model: model.to_owned(),
        turn_url: endpoint(&base, &["v1", "messages"])?,
        probe_url: endpoint(&base, &["v1", "models", model])?,
    };
    Ok(adapter(dialect, spec, secrets))
}

/// Blocos de conteúdo de uma mensagem do usuário, com as capturas antes do texto.
pub(crate) fn user_content(text: &str, screenshots: &[Screenshot]) -> Value {
    let images = screenshots.iter().map(|shot| {
        json!({"type": "image", "source": {
            "type": "base64",
            "media_type": shot.format().mime(),
            "data": shot.base64(),
        }})
    });
    images
        .chain([json!({"type": "text", "text": text})])
        .collect()
}

fn past_message(message: &Message) -> Value {
    let role = match message.role {
        MessageRole::User => "user",
        MessageRole::Assistant => "assistant",
    };
    json!({"role": role, "content": message.text})
}

impl Dialect for Anthropic {
    type Reader = AnthropicReader;

    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    fn turn_url(&self) -> &Url {
        &self.turn_url
    }

    fn probe_url(&self) -> &Url {
        &self.probe_url
    }

    fn headers(&self, key: Option<&SecretString>) -> Result<HeaderMap, ProviderError> {
        let key = key.ok_or(ProviderError::Auth)?;
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", secret_header(key.expose())?);
        headers.insert("anthropic-version", HeaderValue::from_static(VERSION));
        Ok(headers)
    }

    fn body(&self, turn: &Turn, limits: &Limits) -> Result<Value, ProviderError> {
        let (history, last) = turn.split()?;
        let mut messages: Vec<Value> = history.iter().map(past_message).collect();
        messages.push(json!({
            "role": "user",
            "content": user_content(&last.text, &turn.screenshots),
        }));
        let mut body = json!({
            "model": self.model,
            "max_tokens": limits.max_output_tokens,
            "stream": true,
            "messages": messages,
        });
        if !turn.system.is_empty() {
            // Igual em todos os turnos: guardado no cache do provedor, a resposta vem antes.
            body["system"] = json!([{
                "type": "text",
                "text": &*turn.system,
                "cache_control": {"type": "ephemeral"},
            }]);
        }
        Ok(body)
    }
}

pub(crate) fn stop_reason(reason: &str) -> StopReason {
    match reason {
        "end_turn" | "stop_sequence" => StopReason::Complete,
        "max_tokens" | "model_context_window_exceeded" | "server_timeout" => StopReason::Truncated,
        "refusal" => StopReason::Refused,
        _ => StopReason::Other,
    }
}

/// Eventos da Messages API. A Claude Code CLI os repassa no mesmo formato.
#[derive(Debug, Default)]
pub(crate) struct AnthropicReader {
    reason: Option<StopReason>,
    ended: bool,
}

impl AnthropicReader {
    /// Motivo já informado, mesmo sem a marca de fim do fluxo.
    pub(crate) fn reason(&self) -> Option<StopReason> {
        self.reason
    }
}

impl EventReader for AnthropicReader {
    fn read(&mut self, event: &Value) -> Result<Delta, ProviderError> {
        let mut delta = Delta {
            progress: true,
            ..Delta::default()
        };
        match event["type"].as_str() {
            Some("content_block_start") => {
                let block = &event["content_block"];
                match block["type"].as_str() {
                    Some("tool_use" | "server_tool_use" | "mcp_tool_use") => return Err(TOOL_CALL),
                    Some("text") => delta.text = block["text"].as_str().unwrap_or("").into(),
                    _ => {}
                }
            }
            Some("content_block_delta") => {
                if event["delta"]["type"] == "text_delta" {
                    delta.text = event["delta"]["text"].as_str().unwrap_or("").into();
                }
            }
            Some("message_delta") => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    self.reason = Some(stop_reason(reason));
                }
            }
            Some("message_stop") => {
                self.ended = true;
                delta.done = true;
            }
            Some("message_start" | "content_block_stop") => {}
            Some("error") => return Err(error_in_body(event).unwrap_or(ProviderError::UNKNOWN)),
            // `ping` e tipos novos, que a documentação manda ignorar.
            _ => delta.progress = false,
        }
        Ok(delta)
    }

    fn stop(&self) -> Option<StopReason> {
        self.ended.then(|| self.reason.unwrap_or(StopReason::Other))
    }
}

//! `streamGenerateContent` do Gemini.
//! Referência: <https://ai.google.dev/gemini-api/docs/generate-content/text-generation>.

use std::sync::Arc;

use reqwest::header::HeaderMap;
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
use crate::turn::{MessageRole, StopReason, Turn};

const OFFICIAL: &str = "https://generativelanguage.googleapis.com";
const VERSION: &str = "v1beta";

#[derive(Debug)]
struct Gemini {
    turn_url: Url,
    probe_url: Url,
}

pub(crate) fn build(
    spec: &ProviderSpec,
    secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    let model = required_model(spec)?;
    let model = model.strip_prefix("models/").unwrap_or(model);
    let base = base_url(spec, OFFICIAL)?;
    let method = format!("{model}:streamGenerateContent");
    let mut turn_url = endpoint(&base, &[VERSION, "models", &method])?;
    turn_url.set_query(Some("alt=sse"));
    let dialect = Gemini {
        turn_url,
        probe_url: endpoint(&base, &[VERSION, "models", model])?,
    };
    Ok(adapter(dialect, spec, secrets))
}

impl Dialect for Gemini {
    type Reader = GeminiReader;

    fn kind(&self) -> ProviderKind {
        ProviderKind::Gemini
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
        headers.insert("x-goog-api-key", secret_header(key.expose())?);
        Ok(headers)
    }

    fn body(&self, turn: &Turn, _limits: &Limits) -> Result<Value, ProviderError> {
        let (history, last) = turn.split()?;
        let mut contents: Vec<Value> = history
            .iter()
            .map(|message| {
                let role = match message.role {
                    MessageRole::User => "user",
                    MessageRole::Assistant => "model",
                };
                json!({"role": role, "parts": [{"text": message.text}]})
            })
            .collect();
        let images = turn.screenshots.iter().map(|shot| {
            json!({"inline_data": {"mime_type": shot.format().mime(), "data": shot.base64()}})
        });
        let parts: Value = images.chain([json!({"text": last.text})]).collect();
        contents.push(json!({"role": "user", "parts": parts}));
        let mut body = json!({"contents": contents});
        if !turn.system.is_empty() {
            body["system_instruction"] = json!({"parts": [{"text": &*turn.system}]});
        }
        Ok(body)
    }
}

/// O fluxo do Gemini não tem marca de fim: acaba quando a resposta HTTP acaba.
#[derive(Debug, Default)]
struct GeminiReader {
    reason: Option<StopReason>,
}

impl EventReader for GeminiReader {
    fn read(&mut self, event: &Value) -> Result<Delta, ProviderError> {
        if event.get("error").is_some() {
            return Err(error_in_body(event).unwrap_or(ProviderError::UNKNOWN));
        }
        if event["promptFeedback"]["blockReason"].is_string() {
            self.reason = Some(StopReason::Refused);
        }
        let candidate = &event["candidates"][0];
        let mut text = String::new();
        for part in candidate["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if part.get("functionCall").is_some() || part.get("executableCode").is_some() {
                return Err(TOOL_CALL);
            }
            // Resumos do raciocínio vêm misturados às partes da resposta.
            if part["thought"] != true {
                text.push_str(part["text"].as_str().unwrap_or(""));
            }
        }
        if let Some(reason) = candidate["finishReason"].as_str() {
            self.reason = Some(match reason {
                "STOP" => StopReason::Complete,
                "MAX_TOKENS" => StopReason::Truncated,
                "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII"
                | "IMAGE_SAFETY" => StopReason::Refused,
                _ => StopReason::Other,
            });
        }
        Ok(Delta {
            text,
            progress: !candidate.is_null(),
            done: false,
        })
    }

    fn stop(&self) -> Option<StopReason> {
        self.reason
    }
}

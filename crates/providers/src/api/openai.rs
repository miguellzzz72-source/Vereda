//! Chat Completions, o formato que os servidores compatíveis com a OpenAI têm em comum.
//! Referência: <https://developers.openai.com/api/reference/resources/chat>.

use std::sync::Arc;

use reqwest::header::{AUTHORIZATION, HeaderMap};
use serde_json::{Value, json};
use url::Url;
use vereda_domain::{ProviderKind, SecretStore, SecretString};

use super::{
    Delta, Dialect, EventReader, TOOL_CALL, adapter, endpoint, error_in_body, required_model,
    secret_header,
};
use crate::adapter::ProviderAdapter;
use crate::error::ProviderError;
use crate::limits::Limits;
use crate::registry::ProviderSpec;
use crate::turn::{MessageRole, StopReason, Turn};

#[derive(Debug)]
struct OpenAi {
    model: String,
    turn_url: Url,
    probe_url: Url,
}

/// O endereço configurado inclui a versão, como em `https://servidor/v1`.
pub(crate) fn build(
    spec: &ProviderSpec,
    secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    let base = spec
        .base_url
        .as_ref()
        .ok_or(ProviderError::InvalidConfig("informe o endereço da API"))?
        .url()
        .as_url();
    let dialect = OpenAi {
        model: required_model(spec)?.to_owned(),
        turn_url: endpoint(base, &["chat", "completions"])?,
        probe_url: endpoint(base, &["models"])?,
    };
    Ok(adapter(dialect, spec, secrets))
}

impl Dialect for OpenAi {
    type Reader = OpenAiReader;

    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenAiCompatible
    }

    fn turn_url(&self) -> &Url {
        &self.turn_url
    }

    fn probe_url(&self) -> &Url {
        &self.probe_url
    }

    /// Nem todo servidor compatível lista modelos; responder já mostra que está no ar.
    fn probe_accepts(&self, status: u16) -> bool {
        matches!(status, 200..=299 | 404 | 405 | 501)
    }

    /// Servidores locais costumam não ter chave.
    fn headers(&self, key: Option<&SecretString>) -> Result<HeaderMap, ProviderError> {
        let mut headers = HeaderMap::new();
        if let Some(key) = key {
            // O texto intermediário também é apagado da memória.
            let value = SecretString::new(format!("Bearer {}", key.expose()));
            headers.insert(AUTHORIZATION, secret_header(value.expose())?);
        }
        Ok(headers)
    }

    /// Sem teto de tokens: o nome do campo varia entre servidores, e o tamanho da resposta
    /// já é limitado do nosso lado.
    fn body(&self, turn: &Turn, _limits: &Limits) -> Result<Value, ProviderError> {
        let (history, last) = turn.split()?;
        let mut messages = Vec::with_capacity(history.len() + 2);
        if !turn.system.is_empty() {
            messages.push(json!({"role": "system", "content": &*turn.system}));
        }
        messages.extend(history.iter().map(|message| {
            let role = match message.role {
                MessageRole::User => "user",
                MessageRole::Assistant => "assistant",
            };
            json!({"role": role, "content": message.text})
        }));
        let content: Value = if turn.screenshots.is_empty() {
            json!(last.text)
        } else {
            let images = turn
                .screenshots
                .iter()
                .map(|shot| json!({"type": "image_url", "image_url": {"url": shot.data_url()}}));
            images
                .chain([json!({"type": "text", "text": last.text})])
                .collect()
        };
        messages.push(json!({"role": "user", "content": content}));
        Ok(json!({"model": self.model, "stream": true, "messages": messages}))
    }
}

#[derive(Debug, Default)]
struct OpenAiReader {
    refused: bool,
    reason: Option<StopReason>,
}

impl EventReader for OpenAiReader {
    fn read(&mut self, event: &Value) -> Result<Delta, ProviderError> {
        if event.get("error").is_some_and(|error| !error.is_null()) {
            return Err(error_in_body(event).unwrap_or(ProviderError::UNKNOWN));
        }
        let choice = &event["choices"][0];
        let has_calls = |field: &str| match &choice["delta"][field] {
            Value::Null => false,
            Value::Array(calls) => !calls.is_empty(),
            _ => true,
        };
        if has_calls("tool_calls") || has_calls("function_call") {
            return Err(TOOL_CALL);
        }
        // A recusa explícita vem num campo próprio, e o motivo final ainda é `stop`.
        self.refused |= choice["delta"]["refusal"].is_string();
        match choice["finish_reason"].as_str() {
            Some("stop") if self.refused => self.reason = Some(StopReason::Refused),
            Some("stop") => self.reason = Some(StopReason::Complete),
            Some("length") => self.reason = Some(StopReason::Truncated),
            Some("content_filter") => self.reason = Some(StopReason::Refused),
            Some("tool_calls" | "function_call") => return Err(TOOL_CALL),
            Some(_) => self.reason = Some(StopReason::Other),
            None => {}
        }
        Ok(Delta {
            text: choice["delta"]["content"].as_str().unwrap_or("").into(),
            progress: !choice.is_null(),
            done: false,
        })
    }

    fn stop(&self) -> Option<StopReason> {
        self.reason
    }
}

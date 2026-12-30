//! O que é comum às CLIs que falam ACP: JSON-RPC, uma mensagem por linha.

use serde_json::{Value, json};

use super::NAME;
use crate::error::{IsolationBreach, ProviderError};
use crate::offer::{ModelChoice, Offer, efforts};
use crate::turn::{StopReason, Turn};

/// O protocolo reserva este código para conta ausente.
const AUTH_REQUIRED: i64 = -32_000;

pub(super) fn request(id: u64, method: &str, params: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

pub(super) fn breach(kind: IsolationBreach) -> ProviderError {
    ProviderError::Isolation(kind)
}

/// Apresentação do Vereda: não empresta arquivos nem terminal.
pub(super) fn hello() -> Value {
    json!({
        "protocolVersion": 1,
        "clientCapabilities": {
            "fs": {"readTextFile": false, "writeTextFile": false},
            "terminal": false,
        },
        "clientInfo": {"name": NAME, "version": env!("CARGO_PKG_VERSION")},
    })
}

/// O texto e as capturas de um turno, para `session/prompt`.
pub(super) fn prompt(session: &str, text: &str, turn: &Turn) -> Value {
    let mut blocks = vec![json!({"type": "text", "text": text})];
    blocks.extend(turn.screenshots.iter().map(
        |shot| json!({"type": "image", "mimeType": shot.format().mime(), "data": shot.base64()}),
    ));
    json!({"sessionId": session, "prompt": blocks})
}

/// O resultado de um pedido nosso. `None` se a mensagem é outra coisa.
pub(super) fn answer_to(message: &Value, id: u64) -> Option<Result<&Value, ProviderError>> {
    if message["id"] != id || message.get("method").is_some() {
        return None;
    }
    Some(match message.get("error") {
        Some(error) if error["code"] == AUTH_REQUIRED => Err(ProviderError::Auth),
        Some(_) => Err(ProviderError::UNKNOWN),
        None => Ok(&message["result"]),
    })
}

/// Um pedaço de um turno.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Piece {
    Text(String),
    Progress,
    Nothing,
}

/// Lê uma mensagem que chega durante o turno. Qualquer sinal de que a CLI quer agir a
/// derruba: ela não tem ferramentas, então não deveria acontecer.
pub(super) fn read(message: &Value) -> Result<Piece, ProviderError> {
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
        _ => Piece::Nothing,
    })
}

pub(super) fn stop_reason(result: &Value) -> StopReason {
    match result["stopReason"].as_str() {
        Some("end_turn") => StopReason::Complete,
        Some("max_tokens") => StopReason::Truncated,
        Some("refusal") => StopReason::Refused,
        Some("cancelled") => StopReason::Cancelled,
        _ => StopReason::Other,
    }
}

/// Os modelos que a CLI informa ao abrir a sessão.
pub(super) fn offer(opened: &Value) -> Offer {
    let models = &opened["models"];
    let all = || models["availableModels"].as_array().into_iter().flatten();
    let current = all().find(|model| model["modelId"] == models["currentModelId"]);
    Offer {
        default_model: current
            .and_then(|model| model["name"].as_str())
            .map(String::from),
        models: all()
            .filter_map(|model| {
                let levels = &model["_meta"]["reasoningEfforts"];
                let levels = efforts(levels, |level| level["value"].as_str());
                ModelChoice::new(model["modelId"].as_str()?, &model["name"], levels)
            })
            .collect(),
        ..Offer::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(body: &Value) -> Value {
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
            let message = update(&json!({"sessionUpdate": kind, "content": text}));
            assert_eq!(read(&message), Ok(expected));
        }
    }

    #[test]
    fn qualquer_tentativa_de_agir_derruba_a_sessao() {
        let ask = |method: &str| json!({"jsonrpc": "2.0", "id": 9, "method": method});
        for (message, kind) in [
            (
                update(&json!({"sessionUpdate": "tool_call"})),
                IsolationBreach::Tools,
            ),
            (
                ask("session/request_permission"),
                IsolationBreach::PermissionRequest,
            ),
            (ask("fs/read_text_file"), IsolationBreach::PermissionRequest),
            (ask("terminal/create"), IsolationBreach::PermissionRequest),
        ] {
            assert_eq!(read(&message), Err(breach(kind)), "{message}");
        }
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

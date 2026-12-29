//! Como o Codex fica sem ferramentas, e como isso é conferido.
//!
//! Desligar recursos não basta: os modelos atuais trazem no catálogo da CLI as ferramentas
//! `exec` e `apply_patch` e a colaboração entre agentes. Por isso o Vereda pede o catálogo
//! embutido na própria CLI, tira dele tudo o que liga ferramentas e manda usar essa cópia.

use std::ffi::OsString;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::error::{IsolationBreach, ProviderError};

/// Recursos que dão ferramentas, contexto do usuário ou execução de programas. Um nome que
/// a CLI não conheça faz com que ela não suba, em vez de subir com algo ligado.
const DISABLED_FEATURES: [&str; 22] = [
    "shell_tool",
    "unified_exec",
    "shell_snapshot",
    "code_mode_host",
    "view_image",
    "image_generation",
    "browser_use",
    "computer_use",
    "in_app_browser",
    "multi_agent",
    "goals",
    "sleep_tool",
    "tool_suggest",
    "model_catalog_in_context",
    "model_catalog_lookup",
    "workspace_dependencies",
    "apps",
    "plugins",
    "remote_plugin",
    "hooks",
    "memories",
    "skill_mcp_dependency_install",
];

/// O que o modelo pode produzir sem agir.
const HARMLESS_ITEMS: [&str; 4] = [
    "userMessage",
    "agentMessage",
    "reasoning",
    "contextCompaction",
];

fn breach(kind: IsolationBreach) -> ProviderError {
    ProviderError::Isolation(kind)
}

/// Catálogo de modelos sem nada que ligue ferramentas.
#[derive(Debug)]
pub(crate) struct Catalog {
    json: String,
    models: Vec<String>,
}

impl Catalog {
    pub(crate) fn sanitize(output: &[u8]) -> Result<Self, ProviderError> {
        let unconfirmed = || breach(IsolationBreach::Unconfirmed);
        let mut catalog: Value = serde_json::from_slice(output).map_err(|_| unconfirmed())?;
        let mut models = Vec::new();
        for model in catalog["models"].as_array_mut().ok_or_else(unconfirmed)? {
            let model = model.as_object_mut().ok_or_else(unconfirmed)?;
            for (field, value) in [
                ("tool_mode", Value::Null),
                ("apply_patch_tool_type", Value::Null),
                ("multi_agent_version", Value::Null),
                ("experimental_supported_tools", json!([])),
                ("supports_search_tool", json!(false)),
                ("node_repl_disabled", json!(true)),
                ("shell_type", json!("disabled")),
            ] {
                model.insert(field.into(), value);
            }
            let slug = model.get("slug").and_then(Value::as_str);
            models.push(slug.ok_or_else(unconfirmed)?.to_owned());
        }
        Ok(Self {
            json: catalog.to_string(),
            models,
        })
    }

    pub(crate) fn json(&self) -> &str {
        &self.json
    }

    pub(crate) fn contains(&self, model: &str) -> bool {
        self.models.iter().any(|known| known == model)
    }
}

pub(crate) fn arguments(catalog: &Path) -> Vec<OsString> {
    let mut args = vec!["app-server".into()];
    for feature in DISABLED_FEATURES {
        args.extend(["--disable".into(), feature.into()]);
    }
    // Uma string JSON também é uma string TOML válida, inclusive com `\` e aspas.
    let path = Value::from(catalog.to_string_lossy());
    args.extend(["-c".into(), format!("model_catalog_json={path}").into()]);
    args
}

/// Pedido de uma conversa sem ambiente, sem MCP e sem instruções além das do Vereda.
/// `user_config` é a configuração efetiva do usuário; dela só se usam os nomes dos
/// servidores MCP, para desligar um por um.
pub(crate) fn thread_params(
    model: Option<&str>,
    system: &str,
    work_dir: &Path,
    user_config: &Value,
) -> Result<Value, ProviderError> {
    let servers: Map<String, Value> = match &user_config["mcp_servers"] {
        Value::Null => Map::new(),
        Value::Object(servers) => servers
            .keys()
            .map(|name| (name.clone(), json!({"enabled": false})))
            .collect(),
        _ => return Err(breach(IsolationBreach::Unconfirmed)),
    };
    Ok(json!({
        "model": model,
        "cwd": work_dir,
        "ephemeral": true,
        // Sem ambiente não há onde rodar comandos nem arquivos para ler.
        "environments": [],
        "sandbox": "read-only",
        "approvalPolicy": "never",
        "baseInstructions": system,
        "developerInstructions": "",
        "config": {
            "mcp_servers": servers,
            "notify": [],
            "web_search": "disabled",
            "project_doc_max_bytes": 0,
            "include_permissions_instructions": false,
            "include_environment_context": false,
            "include_collaboration_mode_instructions": false,
            "include_apps_instructions": false,
            "skills": {"include_instructions": false, "bundled": {"enabled": false}},
            "tools": {
                "experimental_request_user_input": {"enabled": false},
                "update_plan": {"enabled": false},
            },
        },
    }))
}

/// Confere a resposta de `thread/start` e devolve o identificador da conversa.
pub(crate) fn confirm_thread(reply: &Value, catalog: &Catalog) -> Result<String, ProviderError> {
    let is_empty = |value: &Value| value.as_array().map(Vec::is_empty);
    match is_empty(&reply["thread"]["environments"]) {
        Some(true) => {}
        Some(false) => return Err(breach(IsolationBreach::Tools)),
        None => return Err(breach(IsolationBreach::Unconfirmed)),
    }
    // Um `AGENTS.md` global é carregado mesmo com tudo desligado; a CLI não tem opção para
    // ignorá-lo, então resta recusar.
    match is_empty(&reply["instructionSources"]) {
        Some(true) => {}
        Some(false) => return Err(breach(IsolationBreach::UserContext)),
        None => return Err(breach(IsolationBreach::Unconfirmed)),
    }
    let read_only = reply["sandbox"]["type"] == "readOnly";
    let known_model = reply["model"].as_str().is_some_and(|m| catalog.contains(m));
    match reply["thread"]["id"].as_str() {
        Some(id) if read_only && known_model => Ok(id.to_owned()),
        _ => Err(breach(IsolationBreach::Unconfirmed)),
    }
}

/// Recusa qualquer mensagem que mostre a CLI agindo ou pedindo para agir.
pub(crate) fn check_message(message: &Value) -> Result<(), ProviderError> {
    let Some(method) = message["method"].as_str() else {
        return Ok(());
    };
    if message.get("id").is_some() {
        return Err(breach(IsolationBreach::PermissionRequest));
    }
    match method {
        "mcpServer/startupStatus/updated" => Err(breach(IsolationBreach::McpServers)),
        "hook/started" => Err(breach(IsolationBreach::UserContext)),
        "item/started" | "item/completed" => {
            let kind = message["params"]["item"]["type"].as_str();
            if kind.is_some_and(|kind| HARMLESS_ITEMS.contains(&kind)) {
                Ok(())
            } else {
                Err(breach(IsolationBreach::Tools))
            }
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogo_perde_as_ferramentas_e_mantem_o_resto() {
        let original = json!({"models": [{
            "slug": "m", "tool_mode": "code_mode_only", "apply_patch_tool_type": "freeform",
            "multi_agent_version": "v2", "experimental_supported_tools": ["clock"],
            "supports_search_tool": true, "shell_type": "unified_exec", "context_window": 7,
        }]});
        let catalog = Catalog::sanitize(original.to_string().as_bytes()).unwrap();
        let model = serde_json::from_str::<Value>(catalog.json()).unwrap()["models"][0].clone();
        assert_eq!(
            model,
            json!({
                "slug": "m", "tool_mode": null, "apply_patch_tool_type": null,
                "multi_agent_version": null, "experimental_supported_tools": [],
                "supports_search_tool": false, "node_repl_disabled": true,
                "shell_type": "disabled", "context_window": 7,
            })
        );
        assert!(catalog.contains("m") && !catalog.contains("n"));
    }

    #[test]
    fn catalogo_ilegivel_nao_e_aceito() {
        for output in ["", "{}", r#"{"models":[1]}"#, r#"{"models":[{}]}"#] {
            assert!(Catalog::sanitize(output.as_bytes()).is_err(), "{output}");
        }
    }

    #[test]
    fn caminho_do_catalogo_vira_string_toml() {
        let args = arguments(Path::new(r"C:\Nova pasta (3)\a'b.json"));
        assert_eq!(
            args.last().unwrap(),
            r#"model_catalog_json="C:\\Nova pasta (3)\\a'b.json""#
        );
    }
}

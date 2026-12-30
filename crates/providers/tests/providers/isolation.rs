//! Regras de isolamento conferidas na linha de comando e no ambiente de cada CLI.

use serde_json::{Value, json};
use vereda_domain::ProviderKind;
use vereda_providers::{ProviderError, ProviderSpec};

use crate::http::{Reply, Server};
use crate::support::{FakeCli, build, model};
use crate::{claude, codex, grok};

/// Trechos que nenhum argumento pode conter.
const FORBIDDEN: [&str; 9] = [
    "dangerous",
    "bypass",
    "skip-permissions",
    "full-auto",
    "full-access",
    "yolo",
    "no-sandbox",
    "--auto",
    "approve",
];

/// Abre cada CLI de mentira e devolve o que ela viu.
async fn launch(kind: ProviderKind) -> Value {
    let (script, model_id) = match kind {
        ProviderKind::ClaudeCode => (claude::handshake(), "m"),
        ProviderKind::Codex => (codex::handshake(), "gpt-a"),
        ProviderKind::Grok => (grok::handshake(), "grok-a"),
        _ => {
            let server = Server::start(|_| Reply::json(200, &json!({"version":"x"}))).await;
            (vec![json!({"emit":{"url":server.url}})], "p/m")
        }
    };
    let cli = FakeCli::new(&script);
    cli.write("catalog.json", r#"{"models":[{"slug":"gpt-a"}]}"#);
    let spec = ProviderSpec {
        model: model(model_id),
        ..cli.spec(kind)
    };
    let adapter = build(&spec).unwrap();
    adapter.readiness().await.unwrap();
    let mut seen = cli.launches().remove(0);
    let cwd = seen["cwd"].as_str().unwrap().to_owned();
    seen["cwd_exists_while_running"] = json!(std::path::Path::new(&cwd).exists());
    adapter.shutdown().await;
    seen["cwd_exists_after"] = json!(std::path::Path::new(&cwd).exists());
    seen
}

const CLIS: [ProviderKind; 4] = [
    ProviderKind::ClaudeCode,
    ProviderKind::Codex,
    ProviderKind::OpenCode,
    ProviderKind::Grok,
];

fn args(seen: &Value) -> Vec<String> {
    serde_json::from_value(seen["args"].clone()).unwrap()
}

#[tokio::test]
async fn nenhuma_cli_recebe_opcao_que_dispensa_protecoes() {
    for kind in CLIS {
        for arg in args(&launch(kind).await) {
            let found = FORBIDDEN.iter().find(|f| arg.to_lowercase().contains(*f));
            assert_eq!(found, None, "{kind:?}: {arg}");
        }
    }
}

#[tokio::test]
async fn pasta_de_trabalho_e_privada_vazia_e_removida() {
    for kind in CLIS {
        let seen = launch(kind).await;
        assert_eq!(seen["files_in_cwd"], 0, "{kind:?}");
        assert_eq!(seen["cwd_exists_while_running"], true);
        assert_eq!(seen["cwd_exists_after"], false, "{kind:?}");
        let here = std::env::current_dir().unwrap();
        assert_ne!(seen["cwd"], json!(here));
    }
}

#[tokio::test]
async fn ambiente_so_tem_o_necessario() {
    for kind in CLIS {
        let seen = launch(kind).await;
        let env = seen["env"].as_object().unwrap();
        for name in env.keys() {
            let upper = name.to_uppercase();
            // O próprio cargo define estas para os testes; nenhuma pode vazar.
            assert!(!upper.starts_with("CARGO"), "{kind:?}: {name}");
            assert!(
                !upper.contains("API_KEY") && !upper.contains("TOKEN"),
                "{kind:?}: {name}"
            );
            assert!(
                !upper.starts_with("CLAUDE") || kind == ProviderKind::ClaudeCode,
                "{kind:?}: {name}"
            );
        }
        let path = env
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("path"))
            .map(|(_, value)| value.as_str().unwrap().to_owned())
            .unwrap();
        assert!(!path.contains("npm"), "{kind:?}: {path}");
    }
}

#[tokio::test]
async fn claude_roda_sem_ferramentas_e_sem_ajustes() {
    let args = args(&launch(ProviderKind::ClaudeCode).await);
    let value = |flag: &str| {
        let at = args.iter().position(|arg| arg == flag);
        at.map(|at| args[at + 1].as_str())
    };
    assert_eq!(value("--tools"), Some(""));
    assert_eq!(value("--setting-sources"), Some(""));
    assert_eq!(value("--permission-mode"), Some("dontAsk"));
    assert_eq!(value("--permission-prompts"), Some("none"));
    for flag in [
        "--print",
        "--safe-mode",
        "--restricted",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--no-chrome",
    ] {
        assert!(args.iter().any(|arg| arg == flag), "falta {flag}");
    }
    assert!(
        !args
            .iter()
            .any(|arg| arg == "SISTEMA" || arg == "--mcp-config")
    );
}

#[tokio::test]
async fn codex_roda_com_catalogo_sem_ferramentas() {
    let args = args(&launch(ProviderKind::Codex).await);
    assert_eq!(args[0], "app-server");
    for feature in [
        "shell_tool",
        "unified_exec",
        "hooks",
        "plugins",
        "apps",
        "memories",
    ] {
        let pair = ["--disable".to_owned(), feature.to_owned()];
        assert!(args.windows(2).any(|w| w == pair), "falta {feature}");
    }
    assert!(
        args.iter()
            .any(|arg| arg.starts_with("model_catalog_json=\""))
    );
}

#[tokio::test]
async fn opencode_roda_com_configuracao_propria() {
    let seen = launch(ProviderKind::OpenCode).await;
    assert_eq!(
        args(&seen),
        ["serve", "--stdio", "--hostname", "127.0.0.1", "--port", "0"]
    );
    let env = &seen["env"];
    let config = env["XDG_CONFIG_HOME"].as_str().unwrap();
    let cwd = seen["cwd"].as_str().unwrap();
    let private = std::path::Path::new(cwd).parent().unwrap();
    assert!(std::path::Path::new(config).starts_with(private));
    assert_eq!(env["OPENCODE_DISABLE_PROJECT_CONFIG"], "1");
    assert_eq!(env["OPENCODE_DISABLE_CLAUDE_CODE"], "1");
}

#[tokio::test]
async fn grok_roda_numa_casa_propria_e_sem_os_ajustes_de_outros_programas() {
    let seen = launch(ProviderKind::Grok).await;
    let args = args(&seen);
    assert_eq!(args[..2], ["agent", "--no-leader"]);
    assert_eq!(args.last().unwrap(), "stdio");
    assert!(!args.iter().any(|arg| arg.contains("SISTEMA")));
    let env = &seen["env"];
    let cwd = seen["cwd"].as_str().unwrap();
    let private = std::path::Path::new(cwd).parent().unwrap();
    for name in ["GROK_HOME", "USERPROFILE", "HOME"] {
        let folder = std::path::Path::new(env[name].as_str().unwrap());
        assert!(folder.starts_with(private), "{name}");
    }
    let account = env["GROK_AUTH_PATH"].as_str().unwrap();
    assert!(!std::path::Path::new(account).starts_with(private));
    for name in [
        "GROK_MEMORY",
        "GROK_SUBAGENTS",
        "GROK_TELEMETRY_ENABLED",
        "GROK_CLAUDE_HOOKS_ENABLED",
        "GROK_CURSOR_MCPS_ENABLED",
        "GROK_CODEX_SKILLS_ENABLED",
    ] {
        assert_eq!(env[name], "0", "{name}");
    }
}

#[test]
fn script_no_lugar_do_programa_e_recusado() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["claude.cmd", "claude.ps1", "nao-existe.exe"] {
        let path = dir.path().join(name);
        if name != "nao-existe.exe" {
            std::fs::write(&path, "echo oi").unwrap();
        }
        let spec = ProviderSpec {
            executable: Some(path),
            ..ProviderSpec::new(ProviderKind::ClaudeCode)
        };
        assert_eq!(
            build(&spec).err(),
            Some(ProviderError::NotInstalled(ProviderKind::ClaudeCode)),
            "{name}"
        );
    }
}

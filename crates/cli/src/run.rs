//! Os comandos: montar as peças a partir da configuração e das opções.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::Args;
use vereda_config::{Config, ConfigStore};
use vereda_domain::{ModelId, ProviderKind};
use vereda_orchestrator::gate::ExecutionGate;
use vereda_orchestrator::{ExtractiveCompactor, Outcome, Session, SessionParts, SessionSettings};
use vereda_policy::{RuleSet, consent_channel};
use vereda_providers::{ProviderAdapter, ProviderRegistry, ProviderSpec, ScriptedAdapter, Support};

use crate::desktop;
use crate::terminal::{Printer, TerminalConsent};

#[derive(Debug, Args)]
pub struct RunArgs {
    /// O que fazer, em linguagem comum.
    request: String,
    /// claude_code, codex, open_code, kiro, anthropic, open_ai_compatible ou gemini.
    #[arg(long)]
    provider: Option<String>,
    #[arg(long)]
    model: Option<String>,
    /// Restringe tudo a um programa: só ele é lido, capturado e controlado.
    #[arg(long)]
    only_app: Option<String>,
    #[arg(long)]
    max_steps: Option<u16>,
    /// Permite enviar capturas de tela ao provedor.
    #[arg(long)]
    screenshots: bool,
    /// Segundos para você trocar de janela antes de começar.
    #[arg(long, default_value_t = 0)]
    delay: u64,
    /// Lê as respostas de um arquivo (lista JSON de textos) no lugar do modelo.
    /// Todo o resto é real: tela, gate, mouse e teclado.
    #[arg(long)]
    replay: Option<PathBuf>,
}

fn config_path() -> Result<PathBuf, String> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or("não achei a pasta de configuração")?;
    Ok(base.join("Vereda").join("config.json"))
}

pub fn saved_config() -> Result<Config, String> {
    let loaded = ConfigStore::new(config_path()?).load();
    Ok(loaded.map_err(|e| e.to_string())?.config)
}

fn load_config(args: &RunArgs) -> Result<Config, String> {
    let mut config = saved_config()?;
    if let Some(name) = &args.provider {
        let kind: ProviderKind = serde_json::from_value(name.as_str().into())
            .map_err(|_| format!("provedor desconhecido: {name}"))?;
        config.provider.kind = Some(kind);
    }
    if let Some(model) = &args.model {
        config.provider.model = Some(ModelId::new(model.clone()).map_err(|e| e.to_string())?);
    }
    config.limits.max_steps = args.max_steps.or(config.limits.max_steps);
    config.privacy.send_screenshots |= args.screenshots;
    config.validate().map_err(|v| v.to_string())?;
    Ok(config)
}

fn replay(file: &PathBuf) -> Result<Arc<dyn ProviderAdapter>, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let script = ScriptedAdapter::from_json(ProviderKind::ClaudeCode, &text);
    Ok(Arc::new(
        script.map_err(|e| format!("{}: {e}", file.display()))?,
    ))
}

fn adapter(config: &Config) -> Result<Arc<dyn ProviderAdapter>, String> {
    let kind = config
        .provider
        .kind
        .ok_or("escolha um provedor com --provider")?;
    let mut spec = ProviderSpec::new(kind);
    spec.model = config.provider.model.clone();
    spec.base_url = config.provider.base_url.clone();
    spec.api_key = config.provider.api_key_ref.clone();
    ProviderRegistry::standard(desktop::secrets()?)
        .build(&spec)
        .map_err(|e| e.to_string())
}

pub async fn run(args: RunArgs) -> Result<bool, String> {
    let config = load_config(&args)?;
    let provider = match &args.replay {
        Some(file) => replay(file)?,
        None => adapter(&config)?,
    };
    let platform = desktop::open(config.privacy.exclusions(), args.only_app.as_deref())?;
    let (authority, verifier) = consent_channel();
    let rules = RuleSet::builtin().map_err(|e| e.to_string())?;
    let printer = Printer::start();
    let mut session = Session::new(
        SessionParts {
            platform: Arc::clone(&platform),
            provider: Arc::clone(&provider),
            gate: ExecutionGate::new(rules, verifier),
            consent: Arc::new(TerminalConsent::new(authority)),
            status: printer.publisher(),
            compactor: Arc::new(ExtractiveCompactor),
        },
        SessionSettings::from(&config),
    );
    session.warm_up();
    tokio::time::sleep(Duration::from_secs(args.delay)).await;
    if let Some(app) = &args.only_app {
        desktop::focus_app(platform.as_ref(), app)?;
    }
    let report = session.run(&args.request).await;
    drop(session);
    provider.shutdown().await;
    printer.finish();
    println!("resultado: {:?}", report.outcome);
    for task in &report.tasks {
        println!("tarefa {}: {} ações", task.task, task.steps);
    }
    Ok(matches!(report.outcome, Outcome::Completed { .. }))
}

pub fn uia_dump(only_app: Option<&str>) -> Result<bool, String> {
    let platform = desktop::open(Config::default().privacy.exclusions(), only_app)?;
    if let Some(app) = only_app {
        desktop::focus_app(platform.as_ref(), app)?;
    }
    let window = platform
        .foreground_window()
        .map_err(|e| e.to_string())?
        .ok_or("não há janela na frente")?;
    let tree = platform
        .ui_tree(window.identity.id)
        .map_err(|e| e.to_string())?;
    print!("{}", tree.render_compact());
    Ok(true)
}

/// Nomes de variáveis de ambiente com chaves de API. Só se diz se existem.
const KEYS: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "GEMINI_API_KEY",
    "XAI_API_KEY",
];

pub fn discover() -> bool {
    let found = vereda_providers::discover();
    for one in &found {
        let place = match &one.executable {
            Some(path) => path.display().to_string(),
            None => "não instalada".to_owned(),
        };
        let use_it = match one.support {
            Support::Yes => String::new(),
            Support::No(why) => format!("  (não uso: {why})"),
        };
        println!("{:<12} {place}{use_it}", one.name);
    }
    for key in KEYS.iter().filter(|key| std::env::var_os(key).is_some()) {
        println!("{key} está definida, mas não é usada sozinha");
    }
    found
        .iter()
        .any(|one| one.executable.is_some() && one.support == Support::Yes)
}

pub async fn providers() -> Result<bool, String> {
    let registry = ProviderRegistry::standard(desktop::secrets()?);
    let mut any = false;
    for kind in [
        ProviderKind::ClaudeCode,
        ProviderKind::Codex,
        ProviderKind::OpenCode,
        ProviderKind::Kiro,
    ] {
        let state = match registry.build(&ProviderSpec::new(kind)) {
            Ok(adapter) => {
                let readiness = adapter.readiness().await;
                adapter.shutdown().await;
                readiness.map_err(|e| e.to_string())
            }
            Err(error) => Err(error.to_string()),
        };
        any |= state.is_ok();
        match state {
            Ok(()) => println!("{kind:?}: pronto"),
            Err(error) => println!("{kind:?}: {error}"),
        }
    }
    Ok(any)
}

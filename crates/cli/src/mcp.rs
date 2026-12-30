//! O Vereda como servidor MCP, para outro agente usar o computador através dele.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use clap::Args;
use vereda_config::{Config, Timings};
use vereda_domain::TraceRecord;
use vereda_mcp::{Server, http, link, stdio};
use vereda_orchestrator::gate::ExecutionGate;
use vereda_orchestrator::{
    ConsentPrompt, ConsentView, ExtractiveCompactor, Failure, Outcome, Session, SessionParts,
    SessionSettings, StatusPublisher,
};
use vereda_policy::{Authorization, ConsentAuthority, ConsentRequest, RuleSet, consent_channel};
use vereda_providers::ProviderError;

use crate::desktop;

/// O outro agente pode levar o tempo que quiser entre um passo e outro.
const PATIENCE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Uma senha mais curta daria para adivinhar.
const SHORTEST_TOKEN: usize = 32;
/// Uma pergunta mais alta que a tela esconderia os próprios botões.
const LONGEST_DETAILS: usize = 1_200;
const TOKEN: &str = "VEREDA_MCP_TOKEN";

#[derive(Debug, Args)]
pub struct McpArgs {
    /// Atende por HTTP em 127.0.0.1 nesta porta, em vez da entrada e saída padrão.
    /// A senha vem de VEREDA_MCP_TOKEN ou é sorteada e mostrada.
    #[arg(long)]
    http: Option<u16>,
    /// Restringe tudo a um programa: só ele é lido, capturado e controlado.
    #[arg(long)]
    only_app: Option<String>,
    /// Permite devolver capturas de tela ao outro agente.
    #[arg(long)]
    screenshots: bool,
}

/// Pergunta em uma janela do próprio sistema. O outro agente não vê nem responde.
struct WindowConsent {
    authority: ConsentAuthority,
}

/// O começo dos detalhes. O que não coube é dito, para ninguém autorizar sem saber.
fn shortened(details: &str) -> String {
    let hidden = details.chars().count().saturating_sub(LONGEST_DETAILS);
    if hidden == 0 {
        return details.to_owned();
    }
    let start: String = details.chars().take(LONGEST_DETAILS).collect();
    format!("{start}…\nATENÇÃO: mais {hidden} caracteres não couberam aqui.")
}

fn question(view: &ConsentView) -> String {
    let mut lines = vec![
        "Outro programa pediu ao Vereda para:".to_owned(),
        String::new(),
        view.action.clone(),
    ];
    if let Some(app) = &view.app {
        lines.push(format!("em {app}"));
    }
    if let Some(title) = &view.window_title {
        lines.push(format!("na janela \"{title}\""));
    }
    lines.push(String::new());
    lines.push(shortened(&view.details));
    lines.extend(
        view.reasons
            .iter()
            .map(|reason| format!("Motivo da pergunta: {reason}")),
    );
    lines.push(String::new());
    lines.push("Autorizar?".to_owned());
    lines.join("\n")
}

#[async_trait]
impl ConsentPrompt for WindowConsent {
    async fn ask(&self, view: ConsentView, request: ConsentRequest) -> Option<Authorization> {
        let text = question(&view);
        let answer = tokio::task::spawn_blocking(move || desktop::confirm(&text)).await;
        // Sem resposta, ou sem janela em que perguntar, é não.
        if answer.unwrap_or(false) {
            self.authority.approve(request).ok()
        } else {
            None
        }
    }
}

/// O outro agente recebe tudo na resposta; aqui só ficam os avisos de defeito.
struct Quiet;

impl StatusPublisher for Quiet {
    fn publish(&self, record: &TraceRecord) {
        if let vereda_domain::RunEvent::Degraded { component, detail } = &record.event {
            eprintln!("aviso: {component}: {detail}");
        }
    }
}

fn settings(config: &Config) -> SessionSettings {
    let mut settings = SessionSettings::from(config);
    // Limites que existem para conter um modelo solto. Aqui quem decide parar é o outro lado.
    settings.limits.max_steps = None;
    settings.limits.stall_turns = u8::MAX;
    settings.timings = Timings {
        model_timeout: PATIENCE,
        slow_model_notice: PATIENCE,
        ..settings.timings
    };
    settings
}

fn random_token() -> Result<String, String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn token() -> Result<String, String> {
    match std::env::var(TOKEN) {
        Ok(token) if token.len() >= SHORTEST_TOKEN => Ok(token),
        Ok(_) => Err(format!(
            "{TOKEN} precisa de pelo menos {SHORTEST_TOKEN} caracteres"
        )),
        Err(_) => {
            let token = random_token()?;
            eprintln!("senha desta sessão: {token}");
            Ok(token)
        }
    }
}

pub async fn serve(args: McpArgs) -> Result<bool, String> {
    let mut config = crate::run::saved_config()?;
    config.privacy.send_screenshots |= args.screenshots;
    let platform = desktop::open(config.privacy.exclusions(), args.only_app.as_deref())?;
    let (authority, verifier) = consent_channel();
    let rules = RuleSet::builtin().map_err(|e| e.to_string())?;
    let (desk, remote) = link();
    let mut session = Session::new(
        SessionParts {
            platform,
            provider: Arc::new(remote),
            gate: ExecutionGate::new(rules, verifier),
            consent: Arc::new(WindowConsent { authority }),
            status: Arc::new(Quiet),
            compactor: Arc::new(ExtractiveCompactor),
        },
        settings(&config),
    );
    let working = async {
        loop {
            let report = session
                .run("Passos pedidos por outro programa, por MCP.")
                .await;
            match report.outcome {
                // O outro lado foi embora.
                Outcome::Failed(Failure::Provider(ProviderError::Closed)) => return,
                Outcome::Failed(failure) => {
                    eprintln!("aviso: {failure}");
                    // Sem isto, um defeito que se repete ocuparia o processador inteiro.
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                _ => {}
            }
        }
    };
    let server = Server::new(desk);
    let serving = async {
        match args.http {
            None => stdio::serve(server).await,
            Some(port) => {
                let token = token()?;
                let listener = http::Listener::bind(port)
                    .await
                    .map_err(|e| e.to_string())?;
                eprintln!("atendendo em {}", listener.url());
                listener.serve(server, token).await
            }
        }
        .map_err(|e| e.to_string())
    };
    tokio::select! {
        served = serving => served.map(|()| true),
        () = working => Ok(true),
        _ = tokio::signal::ctrl_c() => Ok(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pergunta_diz_o_que_onde_e_por_que() {
        let text = question(&ConsentView {
            tool: vereda_domain::ToolName::Click,
            action: "clicar em \"Enviar\"".into(),
            details: "{\"on\":\"e3\"}".into(),
            app: Some("chat.exe".into()),
            window_title: Some("Conversa".into()),
            reasons: vec!["pode enviar algo".into()],
        });
        for part in [
            "Enviar",
            "chat.exe",
            "Conversa",
            "e3",
            "pode enviar algo",
            "Autorizar?",
        ] {
            assert!(text.contains(part), "{part}");
        }
    }

    #[test]
    fn detalhes_enormes_sao_cortados_e_isso_e_dito() {
        assert_eq!(shortened("curto"), "curto");
        let cut = shortened(&"é".repeat(LONGEST_DETAILS + 7));
        assert!(cut.contains("mais 7 caracteres"));
        assert!(cut.chars().count() < LONGEST_DETAILS + 80);
    }

    #[test]
    fn a_senha_e_longa_e_nao_se_repete() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }
}

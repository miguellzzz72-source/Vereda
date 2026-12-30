//! Quem faz o trabalho: o contrato e o Claude Code.
//!
//! Aqui o Claude Code trabalha de verdade, com ferramentas, ao contrário do que acontece em
//! `vereda-providers`. Por isso ele só enxerga a cópia, não carrega nada da pessoa além da
//! conta, e cada passo que pediria permissão vem ao porteiro.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use process_wrap::tokio::ChildWrapper;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout, Command};

use crate::process;

/// Uma prova longa roda sem dizer nada; mais que isto é travamento.
const SILENCE: Duration = Duration::from_secs(20 * 60);
const LONGEST: Duration = Duration::from_secs(3 * 60 * 60);
const TOOLS: &str = "Read,Edit,Write,Glob,Grep,Bash";
const READING: &str = "Read,Glob,Grep";
const RULES: &str = "\
Você trabalha numa cópia do projeto, conduzido por um programa que confere tudo. Faça só a \
etapa pedida, siga as convenções que encontrar no projeto (leia CLAUDE.md, AGENTS.md ou \
CONTRIBUTING.md se existirem) e deixe o código pronto, sem marcas de coisa por fazer. Não \
enfraqueça, pule nem apague testes para eles passarem. Ponha testes novos em \
arquivos novos quando der. Crie e mude arquivos com as ferramentas de escrita, nunca pelo \
terminal, e não use pastas fora do projeto, nem temporárias. Não use git para gravar nem enviar: \
quem guarda é o programa. Se uma permissão for negada, siga por outro caminho. Se houver \
dúvida, escolha o mais simples de desfazer e diga o que escolheu. No fim, conte em poucas \
linhas o que mudou, o que conferiu e o que não conseguiu.";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkerError {
    #[error("o agente não está instalado")]
    NotInstalled,
    #[error("a conta do agente não está conectada")]
    Auth,
    #[error("o limite da conta do agente acabou")]
    Quota,
    #[error("o agente parou de responder")]
    Stalled,
    #[error("o agente fechou no meio do trabalho")]
    Lost,
    #[error("o agente abriu com ferramentas que não foram pedidas")]
    Unexpected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Yes,
    /// O motivo vai ao agente.
    No(String),
}

/// Quem responde aos pedidos do agente e ouve o que ele está fazendo.
#[async_trait]
pub trait Gate: Send + Sync {
    async fn answer(&self, tool: &str, input: &Value) -> Answer;
    fn doing(&self, what: String);
}

/// Um agente que trabalha na cópia.
#[async_trait]
pub trait Worker: Send + Sync {
    /// Cumpre a ordem e devolve o relato dele, que não prova nada. Ordens seguidas continuam
    /// a mesma conversa.
    async fn work(&mut self, order: &str, gate: &dyn Gate) -> Result<String, WorkerError>;

    /// Esquece a conversa.
    async fn forget(&mut self);
}

struct Open {
    child: Box<dyn ChildWrapper>,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

/// O Claude Code, com a conta da pessoa.
pub struct ClaudeWorker {
    executable: PathBuf,
    model: Option<String>,
    folder: PathBuf,
    tools: &'static str,
    rules: &'static str,
    /// Só os testes usam, para apontá-lo para um servidor local.
    env: Vec<(String, String)>,
    open: Option<Open>,
}

impl std::fmt::Debug for ClaudeWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClaudeWorker({})", self.folder.display())
    }
}

fn arguments(model: Option<&str>, tools: &str, rules: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "--print",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        // Arquivos só dentro da cópia, e nenhum ajuste, gancho ou servidor da pessoa.
        "--restricted",
        "--safe-mode",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--no-chrome",
        "--no-session-persistence",
        "--tools",
        tools,
        // Cada passo com efeito pergunta, e quem responde somos nós.
        "--permission-mode",
        "manual",
        "--permission-prompts",
        "host",
        "--permission-prompt-tool",
        "stdio",
        "--append-system-prompt",
        rules,
    ]
    .iter()
    .map(OsString::from)
    .collect();
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    args
}

/// O que ele está fazendo, para a pessoa acompanhar.
fn describe(tool: &str, input: &Value) -> String {
    let short = |text: &str| text.chars().take(160).collect::<String>();
    let of = |name: &str| input[name].as_str().map(short).unwrap_or_default();
    match tool {
        "Bash" => format!("Rodando {}", of("command")),
        "Edit" | "Write" | "MultiEdit" => format!("Editando {}", of("file_path")),
        "Read" => format!("Lendo {}", of("file_path")),
        _ => "Procurando no projeto".to_owned(),
    }
}

fn failure(result: &Value) -> WorkerError {
    match result["api_error_status"].as_u64() {
        Some(401 | 403) => WorkerError::Auth,
        Some(429) => WorkerError::Quota,
        _ => WorkerError::Lost,
    }
}

impl ClaudeWorker {
    pub fn new(executable: PathBuf, model: Option<String>, folder: &Path) -> Self {
        Self {
            executable,
            model,
            folder: folder.to_owned(),
            tools: TOOLS,
            rules: RULES,
            env: Vec::new(),
            open: None,
        }
    }

    /// Um que só lê: as ferramentas de escrever e de rodar nem são oferecidas a ele.
    #[must_use]
    pub(crate) fn reading(self, rules: &'static str) -> Self {
        Self {
            tools: READING,
            rules,
            ..self
        }
    }

    #[must_use]
    pub fn with_env(mut self, env: Vec<(String, String)>) -> Self {
        self.env = env;
        self
    }

    fn start(&self) -> Result<Open, WorkerError> {
        let mut command = Command::new(&self.executable);
        command
            .args(arguments(self.model.as_deref(), self.tools, self.rules))
            .current_dir(&self.folder)
            .env_clear()
            .envs(process::environment(true))
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("DISABLE_AUTOUPDATER", "1")
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped());
        let mut child = process::start(command).map_err(|_| WorkerError::NotInstalled)?;
        let stdin = child.stdin().take().ok_or(WorkerError::Lost)?;
        let stdout = child.stdout().take().ok_or(WorkerError::Lost)?;
        if let Some(mut stderr) = child.stderr().take() {
            // Lido para ele não travar.
            tokio::spawn(async move {
                let mut buffer = [0; 4096];
                while stderr.read(&mut buffer).await.is_ok_and(|read| read > 0) {}
            });
        }
        let lines = BufReader::new(stdout).lines();
        Ok(Open {
            child,
            stdin,
            lines,
        })
    }
}

impl Open {
    async fn say(&mut self, message: &Value) -> Result<(), WorkerError> {
        let line = format!("{message}\n");
        let sent = async {
            self.stdin.write_all(line.as_bytes()).await?;
            self.stdin.flush().await
        };
        sent.await.map_err(|_| WorkerError::Lost)
    }

    async fn hear(&mut self) -> Result<Value, WorkerError> {
        loop {
            let line = tokio::time::timeout(SILENCE, self.lines.next_line()).await;
            let line = line.map_err(|_| WorkerError::Stalled)?;
            let line = line.ok().flatten().ok_or(WorkerError::Lost)?;
            // Linhas que não são JSON são avisos soltos.
            if let Ok(event) = serde_json::from_str(&line) {
                return Ok(event);
            }
        }
    }

    async fn serve(
        &mut self,
        order: &str,
        gate: &dyn Gate,
        allowed: &str,
    ) -> Result<String, WorkerError> {
        let message = json!({"type": "user", "message": {"role": "user", "content": order}});
        self.say(&message).await?;
        loop {
            let event = self.hear().await?;
            match event["type"].as_str() {
                Some("system") if event["subtype"] == "init" => {
                    let alien = event["mcp_servers"]
                        .as_array()
                        .is_none_or(|all| !all.is_empty());
                    let tools = event["tools"].as_array().ok_or(WorkerError::Unexpected)?;
                    let known = |tool: &Value| {
                        tool.as_str()
                            .is_some_and(|name| allowed.split(',').any(|t| t == name))
                    };
                    if alien || !tools.iter().all(known) {
                        return Err(WorkerError::Unexpected);
                    }
                }
                Some("assistant") => {
                    let content = event["message"]["content"].as_array();
                    for part in content
                        .into_iter()
                        .flatten()
                        .filter(|p| p["type"] == "tool_use")
                    {
                        let tool = part["name"].as_str().unwrap_or_default();
                        gate.doing(describe(tool, &part["input"]));
                    }
                }
                Some("control_request") => {
                    let request = &event["request"];
                    let reply = if request["subtype"] == "can_use_tool" {
                        let tool = request["tool_name"].as_str().unwrap_or_default();
                        match gate.answer(tool, &request["input"]).await {
                            Answer::Yes => {
                                json!({"behavior": "allow", "updatedInput": request["input"]})
                            }
                            Answer::No(why) => json!({"behavior": "deny", "message": why}),
                        }
                    } else {
                        json!({})
                    };
                    self.say(&json!({"type": "control_response", "response": {
                        "subtype": "success",
                        "request_id": event["request_id"],
                        "response": reply,
                    }}))
                    .await?;
                }
                Some("result") if event["is_error"] == false => {
                    return Ok(event["result"].as_str().unwrap_or_default().to_owned());
                }
                Some("result") => return Err(failure(&event)),
                _ => {}
            }
        }
    }
}

#[async_trait]
impl Worker for ClaudeWorker {
    async fn work(&mut self, order: &str, gate: &dyn Gate) -> Result<String, WorkerError> {
        // Fora do campo enquanto trabalha: se o trabalho for largado no meio, ele morre.
        let mut open = match self.open.take() {
            Some(open) => open,
            None => self.start()?,
        };
        let done = tokio::time::timeout(LONGEST, open.serve(order, gate, self.tools)).await;
        let told = done.map_err(|_| WorkerError::Stalled)??;
        self.open = Some(open);
        Ok(told)
    }

    async fn forget(&mut self) {
        self.open = None;
    }
}

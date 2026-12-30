//! Programas filhos: ambiente sem segredos, saída limitada e nada deixado rodando.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// O fim da saída é onde os erros aparecem.
const KEPT: usize = 12 * 1024;

/// Partes de nomes de variáveis que costumam guardar segredos ou ligar um agente a outro.
const SECRET_WORDS: [&str; 9] = [
    "KEY",
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "CREDENTIAL",
    "ANTHROPIC",
    "CLAUDE",
    "VEREDA",
];
/// Onde a CLI guarda a conta, se a pessoa mudou o lugar.
const ACCOUNT_HOME: &str = "CLAUDE_CONFIG_DIR";

fn is_secret(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_uppercase();
    SECRET_WORDS.iter().any(|word| name.contains(word))
}

/// O ambiente da pessoa sem o que parece segredo: o projeto precisa das ferramentas dela.
pub(crate) fn environment(keeps_account: bool) -> Vec<(OsString, OsString)> {
    std::env::vars_os()
        .filter(|(name, _)| !is_secret(name) || (keeps_account && name == ACCOUNT_HOME))
        .collect()
}

/// Inicia o programa num grupo que morre junto com quem o segura.
pub(crate) fn start(mut command: Command) -> std::io::Result<Box<dyn ChildWrapper>> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut wrap = CommandWrap::from(command);
    wrap.wrap(KillOnDrop);
    #[cfg(windows)]
    wrap.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW))
        .wrap(process_wrap::tokio::JobObject);
    #[cfg(unix)]
    wrap.wrap(process_wrap::tokio::ProcessGroup::leader());
    wrap.spawn()
}

/// O que um programa que termina deixou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ended {
    /// `None` se passou do tempo.
    pub(crate) code: Option<i32>,
    /// O fim das duas saídas.
    pub(crate) tail: String,
}

async fn tail_of(mut from: impl AsyncRead + Unpin) -> Vec<u8> {
    let (mut kept, mut buffer) = (Vec::new(), [0; 8192]);
    while let Ok(read) = from.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        kept.extend_from_slice(&buffer[..read]);
        if kept.len() > KEPT * 2 {
            kept.drain(..kept.len() - KEPT);
        }
    }
    kept.drain(..kept.len().saturating_sub(KEPT));
    kept
}

/// Roda até o fim ou até o tempo acabar, e então mata tudo o que ele abriu.
pub(crate) async fn run(mut command: Command, limit: Duration) -> std::io::Result<Ended> {
    command.stdin(Stdio::null());
    let mut child = start(command)?;
    let out = child
        .stdout()
        .take()
        .map(|from| tokio::spawn(tail_of(from)));
    let err = child
        .stderr()
        .take()
        .map(|from| tokio::spawn(tail_of(from)));
    let code = match tokio::time::timeout(limit, child.wait()).await {
        Ok(status) => Some(status?.code().unwrap_or(-1)),
        Err(_) => None,
    };
    // Um servidor deixado aberto seguraria a saída para sempre.
    let _ = child.start_kill();
    let mut tail = String::new();
    for task in [out, err].into_iter().flatten() {
        if let Ok(Ok(bytes)) = tokio::time::timeout(Duration::from_secs(5), task).await {
            tail.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    Ok(Ended { code, tail })
}

/// Uma linha para o terminal do sistema, como a pessoa digitaria.
pub(crate) fn shell(line: &str, folder: &Path) -> Command {
    let mut command = terminal(line);
    command
        .current_dir(folder)
        .env_clear()
        .envs(environment(false))
        // Sem isto, algumas ferramentas abrem um modo que nunca termina.
        .env("CI", "1");
    command
}

#[cfg(windows)]
fn terminal(line: &str) -> Command {
    let mut command = Command::new("cmd.exe");
    command
        .args(["/D", "/S", "/C"])
        .raw_arg(format!("\"{line}\""));
    command
}

#[cfg(unix)]
fn terminal(line: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", line]);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segredos_nao_passam_adiante() {
        for name in [
            "GITHUB_TOKEN",
            "openai_api_key",
            "DB_PASSWORD",
            "CLAUDECODE",
        ] {
            assert!(is_secret(OsStr::new(name)), "{name}");
        }
        for name in ["PATH", "JAVA_HOME", "NODE_ENV"] {
            assert!(!is_secret(OsStr::new(name)), "{name}");
        }
    }

    #[tokio::test]
    async fn o_codigo_e_o_fim_da_saida_voltam() {
        let folder = std::env::temp_dir();
        let line = "echo primeiro && echo segundo && exit 3";
        let ended = run(shell(line, &folder), Duration::from_secs(20)).await;
        let ended = ended.unwrap();
        assert_eq!(ended.code, Some(3));
        assert!(ended.tail.contains("segundo"));
    }

    #[tokio::test]
    async fn quem_passa_do_tempo_morre() {
        let line = if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        };
        let started = std::time::Instant::now();
        let ended = run(
            shell(line, &std::env::temp_dir()),
            Duration::from_millis(400),
        )
        .await;
        assert_eq!(ended.unwrap().code, None);
        assert!(started.elapsed() < Duration::from_secs(12));
    }
}

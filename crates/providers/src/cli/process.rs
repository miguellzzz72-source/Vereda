//! Processo de uma CLI: linhas JSON limitadas e limpeza garantida.

use std::ffi::OsString;
use std::process::Stdio;
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::CliSettings;
use super::workspace::Workspace;
use crate::error::ProviderError;

const QUEUED_LINES: usize = 64;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Uma CLI rodando. O descarte mata o processo e tudo o que ele abriu: no Windows por um
/// Job Object, que vale até se o Vereda for morto; no Unix pelo grupo de processos.
#[derive(Debug)]
pub(crate) struct CliProcess {
    // A ordem importa: o processo morre antes de a pasta dele ser apagada.
    child: Box<dyn ChildWrapper>,
    stdin: Option<ChildStdin>,
    lines: mpsc::Receiver<Result<Vec<u8>, ProviderError>>,
    workspace: Workspace,
    grace: Duration,
}

impl CliProcess {
    pub(crate) fn spawn(
        settings: &CliSettings,
        program: &str,
        workspace: Workspace,
        args: &[OsString],
        env: &[(&str, OsString)],
    ) -> Result<Self, ProviderError> {
        let mut command = Command::new(&settings.executable);
        command
            .args(args)
            .current_dir(workspace.work_dir())
            .env_clear()
            .envs(workspace.environment(program))
            .envs(env.iter().map(|(name, value)| (name, value)))
            .envs(settings.extra_env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut wrap = CommandWrap::from(command);
        wrap.wrap(KillOnDrop);
        #[cfg(windows)]
        wrap.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW))
            .wrap(process_wrap::tokio::JobObject);
        #[cfg(unix)]
        wrap.wrap(process_wrap::tokio::ProcessGroup::leader());
        let mut child = wrap.spawn().map_err(|_| ProviderError::UNKNOWN)?;

        let stdin = child.stdin().take();
        let stdout = child.stdout().take().ok_or(ProviderError::UNKNOWN)?;
        if let Some(mut stderr) = child.stderr().take() {
            // Lido para a CLI não travar e jogado fora: pode conter dados do usuário.
            tokio::spawn(async move {
                let mut buffer = [0; 4096];
                while stderr.read(&mut buffer).await.is_ok_and(|read| read > 0) {}
            });
        }
        let (sender, lines) = mpsc::channel(QUEUED_LINES);
        tokio::spawn(read_lines(stdout, settings.limits.max_line_bytes, sender));
        Ok(Self {
            child,
            stdin,
            lines,
            workspace,
            grace: settings.limits.grace,
        })
    }

    pub(crate) fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.stdin.is_some() && !self.lines.is_closed()
    }

    pub(crate) async fn send(&mut self, message: &Value) -> Result<(), ProviderError> {
        let stdin = self.stdin.as_mut().ok_or(ProviderError::Disconnected)?;
        let line = format!("{message}\n");
        let sent = async {
            stdin.write_all(line.as_bytes()).await?;
            stdin.flush().await
        };
        sent.await.map_err(|_| ProviderError::Disconnected)
    }

    /// Próxima mensagem. Linhas que não são JSON são avisos soltos e ficam de fora.
    /// Pode ser descartado no meio sem perder nada.
    pub(crate) async fn receive(&mut self) -> Result<Value, ProviderError> {
        loop {
            let line = self
                .lines
                .recv()
                .await
                .ok_or(ProviderError::Disconnected)??;
            if let Ok(message) = serde_json::from_slice(&line) {
                return Ok(message);
            }
        }
    }

    /// Toda a saída de um programa que imprime e termina.
    pub(crate) async fn output(mut self, max: usize) -> Result<Vec<u8>, ProviderError> {
        self.stdin = None;
        let mut output = Vec::new();
        while let Some(line) = self.lines.recv().await {
            let line = line?;
            if output.len() + line.len() >= max {
                return Err(ProviderError::TooLarge);
            }
            output.extend_from_slice(&line);
            output.push(b'\n');
        }
        match self.child.wait().await {
            Ok(status) if status.success() => Ok(output),
            _ => Err(ProviderError::UNKNOWN),
        }
    }

    /// Mata já, sem esperar. A limpeza continua sendo de `close` ou do descarte.
    pub(crate) fn kill(&mut self) {
        self.stdin = None;
        let _ = self.child.start_kill();
    }

    /// Fecha a entrada, que é o pedido de saída das três CLIs, e mata quem não sair a tempo.
    pub(crate) async fn close(mut self) {
        self.stdin = None;
        self.lines.close();
        if timeout(self.grace, self.child.wait()).await.is_err() {
            // Já pode ter saído; o que interessa é a espera seguinte.
            let _ = self.child.start_kill();
            let _ = timeout(self.grace, self.child.wait()).await;
        }
    }
}

impl Drop for CliProcess {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            // Mata o grupo inteiro; sem isto, no Unix só o pai morreria.
            let _ = self.child.start_kill();
        }
    }
}

/// Repassa cada linha até o fim da saída, um erro ou o descarte de quem lê.
async fn read_lines(
    stdout: ChildStdout,
    max: usize,
    sender: mpsc::Sender<Result<Vec<u8>, ProviderError>>,
) {
    let mut stdout = BufReader::new(stdout);
    loop {
        let line = tokio::select! {
            biased;
            () = sender.closed() => return,
            line = read_line(&mut stdout, max) => line,
        };
        let (item, last) = match line {
            Ok(Some(line)) => (Ok(line), false),
            Ok(None) => return,
            Err(error) => (Err(error), true),
        };
        if sender.send(item).await.is_err() || last {
            return;
        }
    }
}

/// Uma linha sem a quebra, ou `None` no fim. Se a CLI morrer no meio de uma mensagem, o
/// pedaço não é JSON válido e quem lê o ignora.
async fn read_line(
    reader: &mut (impl AsyncBufRead + Unpin),
    max: usize,
) -> Result<Option<Vec<u8>>, ProviderError> {
    let mut line = Vec::new();
    loop {
        let available = reader
            .fill_buf()
            .await
            .map_err(|_| ProviderError::Disconnected)?;
        if available.is_empty() {
            return Ok((!line.is_empty()).then_some(line));
        }
        let end = available.iter().position(|byte| *byte == b'\n');
        let taken = end.unwrap_or(available.len());
        if line.len() + taken > max {
            return Err(ProviderError::TooLarge);
        }
        line.extend_from_slice(&available[..taken]);
        reader.consume(taken + usize::from(end.is_some()));
        if end.is_some() {
            return Ok(Some(line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn linhas_partidas_se_juntam() {
        let text: &[u8] = b"{\"a\":1}\n\n12345\nresto";
        for capacity in 1..8 {
            let mut reader = BufReader::with_capacity(capacity, text);
            let mut lines = Vec::new();
            while let Some(line) = read_line(&mut reader, 10).await.unwrap() {
                lines.push(line);
            }
            assert_eq!(lines, [&b"{\"a\":1}"[..], b"", b"12345", b"resto"]);
        }
    }

    #[tokio::test]
    async fn linha_longa_e_recusada_sem_ser_guardada() {
        let mut reader = BufReader::with_capacity(4, &b"0123456789\n"[..]);
        assert_eq!(
            read_line(&mut reader, 9).await,
            Err(ProviderError::TooLarge)
        );
    }
}

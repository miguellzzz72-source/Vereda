//! A cópia do projeto em que o agente trabalha, com um ponto de retorno por etapa.
//!
//! É um clone à parte, não uma árvore ligada ao repositório da pessoa: nada do que o agente
//! faça ali alcança os ramos dela. E o clone perde o endereço remoto, então não há para onde
//! publicar.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;

use crate::process::{self, Ended};

const GIT_LIMIT: Duration = Duration::from_secs(300);
/// O que a revisão lê. Uma mudança maior que isto é mostrada até aqui, e o corte é avisado.
const DIFF_LIMIT: usize = 120 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error("o git não está instalado")]
    NoGit,
    #[error("a pasta não é de um projeto com git, ou ele ainda não tem nenhum commit")]
    NotARepository,
    #[error("o git recusou {step}: {why}")]
    Git { step: &'static str, why: String },
    #[error("não consegui preparar a pasta do trabalho: {0}")]
    Folder(#[from] std::io::Error),
}

/// A cópia, aberta.
#[derive(Debug, Clone)]
pub struct Copy {
    root: PathBuf,
    /// Onde fica a pasta escolhida dentro do repositório.
    inside: PathBuf,
}

fn git(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        // Nada do que está configurado na pasta pode rodar um programa por nossa mão.
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(["-c", "commit.gpgSign=false", "-c", "core.autocrlf=false"])
        .args([
            "-c",
            "user.name=Vereda",
            "-c",
            "user.email=vereda@localhost",
        ])
        .args(["-c", "core.quotePath=false", "-c", "core.longPaths=true"])
        .args(args)
        .current_dir(folder)
        .env_clear()
        .envs(process::environment(false))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EXTERNAL_DIFF", "");
    command.env_remove("GIT_EXTERNAL_DIFF");
    command
}

async fn capture(command: Command, step: &'static str) -> Result<String, CopyError> {
    // O leitor comum guarda só o fim; aqui interessa tudo, até um teto.
    let mut command = command;
    command.kill_on_drop(true);
    hide(&mut command);
    let output = tokio::time::timeout(GIT_LIMIT, command.output()).await;
    let output = output.map_err(|_| CopyError::Git {
        step,
        why: "demorou demais".into(),
    })?;
    let output = output.map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => CopyError::NoGit,
        _ => CopyError::Folder(error),
    })?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(CopyError::Git { step, why });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(windows)]
fn hide(command: &mut Command) {
    command.creation_flags(0x0800_0000);
}

#[cfg(unix)]
fn hide(_: &mut Command) {}

impl Copy {
    /// Clona o projeto como está no último commit. Devolve também se havia mudanças fora de
    /// commit, que ficam de fora da cópia.
    pub async fn create(project: &Path, root: &Path) -> Result<(Self, bool), CopyError> {
        let top = capture(
            git(project, &["rev-parse", "--show-toplevel"]),
            "achar o projeto",
        )
        .await;
        let top = match top {
            Err(CopyError::Git { .. }) => return Err(CopyError::NotARepository),
            other => PathBuf::from(other?.trim()),
        };
        let prefix = capture(
            git(project, &["rev-parse", "--show-prefix"]),
            "achar a pasta",
        )
        .await?;
        if capture(git(project, &["rev-parse", "HEAD"]), "ler o commit")
            .await
            .is_err()
        {
            return Err(CopyError::NotARepository);
        }
        let pending = capture(git(project, &["status", "--porcelain"]), "ver o estado").await?;
        let parent = root.parent().unwrap_or(root);
        std::fs::create_dir_all(parent)?;
        let (from, to) = (top.to_string_lossy(), root.to_string_lossy());
        let clone = [
            "clone",
            "--quiet",
            "--no-hardlinks",
            "--no-tags",
            &from,
            &to,
        ];
        capture(git(parent, &clone), "copiar o projeto").await?;
        let copy = Self {
            root: root.to_owned(),
            inside: PathBuf::from(prefix.trim()),
        };
        copy.git(&["remote", "remove", "origin"], "soltar a cópia")
            .await?;
        copy.git(&["switch", "--quiet", "-C", "vereda"], "abrir o ramo")
            .await?;
        Ok((copy, !pending.trim().is_empty()))
    }

    /// Uma cópia que já existe, ao retomar.
    pub fn open(root: &Path, inside: &Path) -> Result<Self, CopyError> {
        if !root.join(".git").exists() {
            return Err(CopyError::NotARepository);
        }
        Ok(Self {
            root: root.to_owned(),
            inside: inside.to_owned(),
        })
    }

    /// Onde o agente trabalha.
    pub fn folder(&self) -> PathBuf {
        self.root.join(&self.inside)
    }

    pub fn inside(&self) -> &Path {
        &self.inside
    }

    /// Compara sem tocar na área de preparação que o agente vê.
    async fn compare(&self, args: &[&str]) -> Result<String, CopyError> {
        let own = self.root.join(".git").join("vereda-index");
        let with_own = |args: &[&str]| {
            let mut command = git(&self.root, args);
            command.env("GIT_INDEX_FILE", &own);
            command
        };
        capture(with_own(&["read-tree", "HEAD"]), "comparar").await?;
        capture(with_own(&["add", "--all"]), "comparar").await?;
        capture(with_own(args), "comparar").await
    }

    async fn git(&self, args: &[&str], step: &'static str) -> Result<String, CopyError> {
        capture(git(&self.root, args), step).await
    }

    /// O ponto em que a cópia está.
    pub async fn point(&self) -> Result<String, CopyError> {
        let point = self.git(&["rev-parse", "HEAD"], "ler o ponto").await?;
        Ok(point.trim().to_owned())
    }

    /// Guarda tudo o que mudou. Sem mudanças, o ponto é o mesmo.
    pub async fn save(&self, title: &str) -> Result<String, CopyError> {
        self.git(&["add", "--all"], "juntar as mudanças").await?;
        let changed = self.git(&["status", "--porcelain"], "ver o estado").await?;
        if !changed.trim().is_empty() {
            let commit = ["commit", "--quiet", "--no-verify", "-m", title];
            self.git(&commit, "guardar o ponto").await?;
        }
        self.point().await
    }

    /// Volta ao ponto e joga fora o que veio depois. Dependências baixadas ficam.
    pub async fn return_to(&self, point: &str) -> Result<(), CopyError> {
        self.git(&["reset", "--quiet", "--hard", point], "voltar")
            .await?;
        self.git(&["clean", "--quiet", "-fd"], "limpar").await?;
        Ok(())
    }

    /// O que mudou desde o ponto, incluindo arquivos novos.
    pub async fn diff(&self, since: &str) -> Result<String, CopyError> {
        let args = ["diff", "--cached", "--no-ext-diff", "--no-textconv", since];
        let mut diff = self.compare(&args).await?;
        if diff.len() > DIFF_LIMIT {
            let end = (0..=DIFF_LIMIT).rev().find(|at| diff.is_char_boundary(*at));
            diff.truncate(end.unwrap_or(0));
            diff.push_str("\n[cortado aqui: a mudança é maior que isto]\n");
        }
        Ok(diff)
    }

    /// Arquivos que já existiam no ponto e foram mudados ou apagados desde então.
    pub async fn touched(&self, since: &str) -> Result<Vec<String>, CopyError> {
        let args = [
            "diff",
            "--cached",
            "--no-renames",
            "--diff-filter=MD",
            "--name-only",
            since,
        ];
        let names = self.compare(&args).await?;
        Ok(names.lines().map(String::from).collect())
    }

    /// Os arquivos do projeto, sem os ignorados.
    pub async fn files(&self) -> Result<Vec<String>, CopyError> {
        let args = ["ls-files", "--cached", "--others", "--exclude-standard"];
        let names = capture(git(&self.folder(), &args), "listar os arquivos").await?;
        Ok(names.lines().map(String::from).collect())
    }

    /// Leva o resultado ao projeto da pessoa como um ramo novo. Os arquivos dela não mudam.
    pub async fn bring(&self, project: &Path, branch: &str) -> Result<(), CopyError> {
        let from = self.root.to_string_lossy();
        let refs = format!("vereda:refs/heads/{branch}");
        let fetch = ["fetch", "--quiet", "--no-tags", &from, &refs];
        capture(git(project, &fetch), "trazer o resultado").await?;
        Ok(())
    }
}

/// Roda uma linha na cópia.
pub(crate) async fn run_in(copy: &Copy, line: &str, limit: Duration) -> std::io::Result<Ended> {
    process::run(process::shell(line, &copy.folder()), limit).await
}

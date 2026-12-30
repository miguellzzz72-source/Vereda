//! Liga outros programas ao Vereda, para que eles usem o computador através dele.
//!
//! Quem grava é sempre que possível o próprio programa, pelo comando que ele oferece para
//! isso; o Vereda só confere no arquivo dele se deu certo. Nada é mudado sem um clique, e
//! só se mexe na entrada chamada `vereda`.

mod file;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vereda_domain::ProviderKind;

use file::Format;

/// O nome da entrada nos outros programas.
const ENTRY: &str = "vereda";
/// O que o app recebe para atender outro programa em vez de abrir as janelas.
const ARGUMENT: &str = "mcp";
/// Uma CLI pesada, num disco lento, na primeira vez.
const LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
    ClaudeCode,
    /// O app de conversa, que não tem comando para isso.
    ClaudeDesktop,
    Codex,
    OpenCode,
    Grok,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    NotInstalled,
    Off,
    On,
    /// Ligado a outra cópia do Vereda, que pode nem existir mais.
    Elsewhere,
}

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("o programa não está instalado")]
    NotInstalled,
    #[error("não consegui ler {}: {why}", path.display())]
    Unreadable { path: PathBuf, why: String },
    #[error("não consegui gravar {}: {why}", path.display())]
    Unwritable { path: PathBuf, why: String },
    #[error("ele não abriu: {0}")]
    NotStarted(std::io::Error),
    #[error("ele não respondeu a tempo")]
    Timeout,
    #[error("ele recusou: {0}")]
    Refused(String),
    #[error("ele disse que sim, mas a mudança não apareceu em {}", .0.display())]
    NoEffect(PathBuf),
    #[error("apague à mão o trecho \"vereda\" de {}: há comentários seus nele", .0.display())]
    ByHand(PathBuf),
}

impl Program {
    pub const ALL: [Self; 5] = [
        Self::ClaudeCode,
        Self::ClaudeDesktop,
        Self::Codex,
        Self::OpenCode,
        Self::Grok,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::ClaudeDesktop => "Claude, o app de conversa",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Grok => "Grok",
        }
    }

    const fn kind(self) -> Option<ProviderKind> {
        Some(match self {
            Self::ClaudeCode => ProviderKind::ClaudeCode,
            Self::Codex => ProviderKind::Codex,
            Self::OpenCode => ProviderKind::OpenCode,
            Self::Grok => ProviderKind::Grok,
            Self::ClaudeDesktop => return None,
        })
    }

    /// Onde, dentro do arquivo de ajustes dele, ficam os servidores.
    const fn shelf(self) -> &'static [&'static str] {
        match self {
            Self::ClaudeCode | Self::ClaudeDesktop => &["mcpServers"],
            Self::Codex | Self::Grok => &["mcp_servers"],
            Self::OpenCode => &["mcp", "servers"],
        }
    }

    const fn format(self) -> Format {
        match self {
            Self::Codex | Self::Grok => Format::Toml,
            _ => Format::Json,
        }
    }

    /// Os comandos que ligam. Quando já há uma entrada, a do Claude Code sai primeiro: ele
    /// não troca uma existente.
    fn add(self, app: &Path, replaces: bool) -> Vec<Vec<OsString>> {
        let words = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        let with_app = |before: &[&str], after: &[&str]| {
            let mut line = words(before);
            line.push(app.into());
            line.extend(words(after));
            line
        };
        match self {
            Self::ClaudeCode => {
                let before = replaces.then(|| self.remove()).flatten();
                let add = ["mcp", "add", "--scope", "user", ENTRY, "--"];
                before
                    .into_iter()
                    .chain([with_app(&add, &[ARGUMENT])])
                    .collect()
            }
            Self::Codex => vec![with_app(&["mcp", "add", ENTRY, "--"], &[ARGUMENT])],
            Self::OpenCode => {
                let add = ["mcp", "add", "--global", ENTRY, "--"];
                vec![with_app(&add, &[ARGUMENT])]
            }
            Self::Grok => {
                let add = ["mcp", "add", "--scope", "user", ENTRY];
                vec![with_app(&add, &["--", ARGUMENT])]
            }
            Self::ClaudeDesktop => Vec::new(),
        }
    }

    /// `None` se ele não tem comando para desligar.
    fn remove(self) -> Option<Vec<OsString>> {
        let line: &[&str] = match self {
            Self::ClaudeCode => &["mcp", "remove", "--scope", "user", ENTRY],
            Self::Codex | Self::Grok => &["mcp", "remove", ENTRY],
            Self::OpenCode | Self::ClaudeDesktop => return None,
        };
        Some(line.iter().map(OsString::from).collect())
    }
}

/// Quem liga e desliga.
#[derive(Debug, Clone)]
pub struct Connector {
    /// O executável do app.
    app: PathBuf,
    home: PathBuf,
    /// Onde os apps de janela guardam os ajustes.
    settings: PathBuf,
    /// Só os testes usam, para que nenhum programa encontre os ajustes de verdade.
    env: Vec<(OsString, OsString)>,
}

impl Connector {
    /// `None` se não há pasta da pessoa, onde tudo isso fica.
    pub fn new(app: PathBuf) -> Option<Self> {
        let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let home = folder("USERPROFILE").or_else(|| folder("HOME"))?;
        let settings = folder("APPDATA").unwrap_or_else(|| home.join(".config"));
        Some(Self {
            app,
            home,
            settings,
            env: Vec::new(),
        })
    }

    /// Tudo de que um programa sem comando próprio precisa, no formato mais comum.
    pub fn recipe(&self) -> String {
        let entry = json!({ "mcpServers": { ENTRY: self.entry() } });
        format!("{entry:#}")
    }

    fn entry(&self) -> Value {
        json!({ "command": self.app.to_string_lossy(), "args": [ARGUMENT] })
    }

    fn variable(&self, name: &str) -> Option<PathBuf> {
        let own = self.env.iter().find(|(key, _)| key == name);
        match own {
            Some((_, value)) => Some(value.into()),
            None if self.env.is_empty() => std::env::var_os(name).map(PathBuf::from),
            None => None,
        }
    }

    /// Os arquivos de ajustes do programa, do que vale mais para o que vale menos.
    fn files(&self, program: Program) -> Vec<PathBuf> {
        let base = |variable, usual: &str| {
            self.variable(variable)
                .unwrap_or_else(|| self.home.join(usual))
        };
        match program {
            Program::ClaudeCode => vec![base("CLAUDE_CONFIG_DIR", "").join(".claude.json")],
            Program::ClaudeDesktop => {
                vec![self.settings.join("Claude/claude_desktop_config.json")]
            }
            Program::Codex => vec![base("CODEX_HOME", ".codex").join("config.toml")],
            Program::Grok => vec![base("GROK_HOME", ".grok").join("config.toml")],
            Program::OpenCode => {
                let folder = base("OPENCODE_CONFIG_DIR", ".config/opencode");
                ["opencode.jsonc", "opencode.json"]
                    .map(|name| folder.join(name))
                    .into()
            }
        }
    }

    /// O arquivo com a entrada do Vereda e o que ela diz.
    fn found(&self, program: Program) -> Result<Option<(PathBuf, Value)>, ConnectError> {
        for path in self.files(program) {
            let Some(document) = file::read(&path, program.format())? else {
                continue;
            };
            let shelf = program
                .shelf()
                .iter()
                .try_fold(&document, |at, key| at.get(key));
            if let Some(entry) = shelf.and_then(|shelf| shelf.get(ENTRY)) {
                return Ok(Some((path, entry.clone())));
            }
        }
        Ok(None)
    }

    fn executable(program: Program) -> Option<PathBuf> {
        let kind = program.kind()?;
        let mut all = vereda_providers::discover().into_iter();
        all.find(|one| one.kind == kind)?.executable
    }

    fn is_installed(&self, program: Program) -> bool {
        match program {
            Program::ClaudeDesktop => self.settings.join("Claude").is_dir(),
            _ => Self::executable(program).is_some(),
        }
    }

    /// Olha só os arquivos: não abre programa nenhum.
    pub fn state(&self, program: Program) -> Result<State, ConnectError> {
        if !self.is_installed(program) {
            return Ok(State::NotInstalled);
        }
        Ok(match self.found(program)? {
            None => State::Off,
            Some((_, entry)) if self.is_ours(&entry) => State::On,
            Some(_) => State::Elsewhere,
        })
    }

    fn is_ours(&self, entry: &Value) -> bool {
        // O OpenCode põe o programa e os argumentos na mesma lista.
        let line: Vec<&str> = match &entry["command"] {
            Value::Array(line) => line.iter().filter_map(Value::as_str).collect(),
            command => {
                let args = entry["args"].as_array().into_iter().flatten();
                command
                    .as_str()
                    .into_iter()
                    .chain(args.filter_map(Value::as_str))
                    .collect()
            }
        };
        let is_on = entry["enabled"] != false && entry["disabled"] != true;
        is_on && line == [&*self.app.to_string_lossy(), ARGUMENT]
    }

    pub async fn connect(&self, program: Program) -> Result<(), ConnectError> {
        let replaces = match self.state(program)? {
            State::NotInstalled => return Err(ConnectError::NotInstalled),
            State::On => return Ok(()),
            State::Off => false,
            State::Elsewhere => true,
        };
        if program == Program::ClaudeDesktop {
            let path = &self.files(program)[0];
            file::put(path, program.shelf(), ENTRY, Some(self.entry()))?;
        } else {
            let executable = Self::executable(program).ok_or(ConnectError::NotInstalled)?;
            for line in program.add(&self.app, replaces) {
                self.run(&executable, &line).await?;
            }
        }
        match self.state(program)? {
            State::On => Ok(()),
            _ => Err(ConnectError::NoEffect(self.files(program)[0].clone())),
        }
    }

    pub async fn disconnect(&self, program: Program) -> Result<(), ConnectError> {
        let Some((path, _)) = self.found(program)? else {
            return Ok(());
        };
        match program.remove() {
            Some(line) => {
                let executable = Self::executable(program).ok_or(ConnectError::NotInstalled)?;
                self.run(&executable, &line).await?;
            }
            None => file::put(&path, program.shelf(), ENTRY, None)?,
        }
        match self.found(program)? {
            None => Ok(()),
            Some((path, _)) => Err(ConnectError::NoEffect(path)),
        }
    }

    async fn run(&self, executable: &Path, line: &[OsString]) -> Result<(), ConnectError> {
        let mut command = tokio::process::Command::new(executable);
        command
            .args(line)
            .current_dir(&self.home)
            .envs(self.env.iter().cloned())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        without_console(&mut command);
        let output = tokio::time::timeout(LIMIT, command.output()).await;
        let output = output
            .map_err(|_| ConnectError::Timeout)?
            .map_err(ConnectError::NotStarted)?;
        if output.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&output.stderr);
        let last = text.lines().rfind(|line| !line.trim().is_empty());
        let why: String = last
            .unwrap_or("sem explicação")
            .trim()
            .chars()
            .take(200)
            .collect();
        Err(ConnectError::Refused(why))
    }
}

/// Sem isto, uma janela preta pisca na tela a cada comando.
#[cfg(windows)]
fn without_console(command: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn without_console(_: &mut tokio::process::Command) {}

#[cfg(test)]
mod tests;

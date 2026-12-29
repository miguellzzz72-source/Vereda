use serde::Deserialize;
use vereda_domain::{RiskTier, ToolName};
use vereda_platform::LaunchTarget;

use crate::args::require;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LaunchApp {
    name: String,
}

impl ToolHandler for LaunchApp {
    const TOOL: ToolName = ToolName::LaunchApp;

    /// Só o nome de um app instalado: caminho e argumento ficam de fora.
    fn validate(&self) -> Result<(), &'static str> {
        let name = &self.name;
        let plain = !name.trim().is_empty() && !name.chars().any(char::is_control);
        require(plain && name.len() <= 260, "nome de app inválido")?;
        let mut words = name.split_whitespace();
        // `App: Subtítulo` pode; `C:x` e `shell:x`, não.
        let command = name.contains(['/', '\\', '"', '%', '|', '<', '>'])
            || words.any(|word| {
                let option = word.len() > 1 && word.starts_with('-');
                option || word.trim_end_matches(':').contains(':')
            });
        require(!command, "use só o nome do app, sem caminho nem argumentos")
    }

    fn escalation(&self) -> Option<RiskTier> {
        let first = self.name.split_whitespace().next().unwrap_or_default();
        let shell = |name: &str| SHELLS.contains(&name) || name.contains("powershell");
        (shell(&compact(&self.name)) || shell(&compact(first))).then_some(RiskTier::Consequential)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        let target = LaunchTarget::App(self.name.clone());
        context.effect(|p| p.launch(&target))?;
        Ok(Outcome::unverified("o app abre em outra janela"))
    }
}

/// Só letras e números, sem extensão nem versão: `python3.12.exe` vira `python`.
fn compact(name: &str) -> String {
    let lower = name.trim_end_matches(['.', ' ']).to_lowercase();
    let stem = [".exe", ".com", ".app", ".lnk"]
        .iter()
        .find_map(|extension| lower.strip_suffix(extension))
        .unwrap_or(&lower);
    let letters: String = stem.chars().filter(|c| c.is_alphanumeric()).collect();
    letters.trim_end_matches(char::is_numeric).to_owned()
}

/// Programas em que um texto vira comando, com os nomes que o Windows mostra em
/// português, inglês, espanhol, francês e alemão.
const SHELLS: &[&str] = &[
    "alacritty",
    "bash",
    "cmd",
    "commandprompt",
    "conhost",
    "cscript",
    "debian",
    "editordelregistro",
    "editordoregistro",
    "eingabeaufforderung",
    "executar",
    "gitbash",
    "gnometerminal",
    "invitedecommandes",
    "iterm",
    "kitty",
    "konsole",
    "mintty",
    "msbuild",
    "mshta",
    "msiexec",
    "node",
    "nodejs",
    "openconsole",
    "osascript",
    "perl",
    "promptdecomando",
    "pwsh",
    "python",
    "pythonw",
    "regedit",
    "registrierungseditor",
    "registryeditor",
    "regsvr",
    "ruby",
    "run",
    "rundll",
    "sh",
    "símbolodelsistema",
    "terminal",
    "ubuntu",
    "wezterm",
    "windowsterminal",
    "wscript",
    "wsl",
    "wt",
    "xterm",
    "zsh",
    "éditeurduregistre",
];

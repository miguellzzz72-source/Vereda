use serde::Deserialize;
use std::path::PathBuf;
use vereda_domain::{RiskTier, ToolName};
use vereda_platform::LaunchTarget;

use crate::args::absolute;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenPath {
    path: PathBuf,
}

impl ToolHandler for OpenPath {
    const TOOL: ToolName = ToolName::OpenPath;

    fn validate(&self) -> Result<(), &'static str> {
        absolute(&self.path)
    }

    fn escalation(&self) -> Option<RiskTier> {
        let path = self.path.to_string_lossy().to_lowercase();
        let file = path.rsplit(['/', '\\']).next().unwrap_or_default();
        // O Windows aceita `a.exe::$DATA` e ignora ponto e espaço no fim.
        let file = file.split(':').next().unwrap_or_default();
        let file = file.trim_end_matches(['.', ' ']);
        let extension = file.rsplit_once('.').map(|(_, extension)| extension.trim());
        extension
            .is_some_and(|e| EXECUTABLE.contains(&e))
            .then_some(RiskTier::Consequential)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        let target = LaunchTarget::Path(self.path.clone());
        context.effect(|p| p.launch(&target))?;
        Ok(Outcome::unverified("o arquivo abre em outra janela"))
    }
}

/// Abrir um destes é executar código, instalar algo ou abrir macros.
const EXECUTABLE: &[&str] = &[
    "app",
    "appimage",
    "appinstaller",
    "applescript",
    "application",
    "appref-ms",
    "appx",
    "appxbundle",
    "bash",
    "bat",
    "chm",
    "cmd",
    "com",
    "command",
    "cpl",
    "deb",
    "desktop",
    "diagcab",
    "dmg",
    "docm",
    "dotm",
    "exe",
    "flatpakref",
    "gadget",
    "hta",
    "img",
    "inf",
    "iso",
    "jar",
    "jnlp",
    "js",
    "jse",
    "library-ms",
    "lnk",
    "mobileconfig",
    "msc",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "mst",
    "one",
    "onepkg",
    "pif",
    "pkg",
    "potm",
    "ppam",
    "pptm",
    "ps1",
    "ps1xml",
    "psd1",
    "psm1",
    "py",
    "pyw",
    "pyz",
    "rdp",
    "reg",
    "rpm",
    "run",
    "scf",
    "scpt",
    "scr",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "sh",
    "terminal",
    "tool",
    "url",
    "vbe",
    "vbs",
    "vhd",
    "vhdx",
    "workflow",
    "wsf",
    "wsh",
    "xlam",
    "xll",
    "xlsm",
    "xltm",
    "zsh",
];

//! `tools` executa e `policy` julga os mesmos argumentos: os dois precisam
//! entender cada ferramenta do mesmo jeito.

#![allow(clippy::unwrap_used)]

use std::collections::HashSet;

use vereda_domain::{RawStep, ToolName};
use vereda_policy::{ActionArgs, ActionContext, CallDetails, classify};
use vereda_tools::ToolCall;

/// Exemplos com todos os campos opcionais de cada ferramenta.
fn samples() -> Vec<(ToolName, String)> {
    use ToolName as T;
    let root = if cfg!(windows) { "C:/dados" } else { "/dados" };
    let fixed: &[(ToolName, &str)] = &[
        (T::Click, r#"{"on":"e1","button":"right","count":2}"#),
        (T::Click, r#"{"at":{"x":1,"y":2}}"#),
        (T::TypeText, r#"{"into":"e1","text":"oi","submit":true}"#),
        (T::SetToggle, r#"{"on":"e1","checked":true}"#),
        (T::SelectOption, r#"{"on":"e1"}"#),
        (T::PressKeys, r#"{"keys":"ctrl+a","repeat":1}"#),
        (T::HoldKey, r#"{"key":"w","ms":100}"#),
        (T::HoldKey, r#"{"key":"shift","ms":100}"#),
        (T::Scroll, r#"{"on":"e1","dx":1,"dy":-1}"#),
        (T::Scroll, r#"{"dy":2}"#),
        (
            T::Drag,
            r#"{"from":{"on":"e1"},"to":{"at":{"x":1,"y":2}},"button":"left"}"#,
        ),
        (T::Draw, r#"{"strokes":[[{"x":1,"y":1},{"x":2,"y":2}]]}"#),
        (T::ReadClipboard, r#"{"max_chars":10}"#),
        (T::WriteClipboard, r#"{"text":"a","paste":true}"#),
        (T::LaunchApp, r#"{"name":"Calculadora"}"#),
        (T::OpenUrl, r#"{"url":"https://example.com"}"#),
        (T::ListWindows, "{}"),
        (T::ListTabs, "{}"),
        (T::FocusTab, r#"{"tab":1}"#),
        (T::ControlWindow, r#"{"action":"close","window":1}"#),
        (T::ControlWindow, r#"{"action":"focus"}"#),
        (T::CaptureScreen, r#"{"scope":"screen"}"#),
        (T::CaptureRegion, r#"{"x":1,"y":1,"width":2,"height":2}"#),
        (T::Wait, r#"{"ms":10}"#),
        (T::Wait, r#"{"appears":"a","ms":10}"#),
        (T::Wait, r#"{"gone":"a"}"#),
        (T::Inspect, r#"{"on":"e1"}"#),
        (T::Chess, r#"{"do":"play","move":"e7e8q"}"#),
        (
            T::Chess,
            r#"{"do":"analyze","fen":"8/4P3/k7/8/8/8/6K1/8 w - - 0 1","bottom":"white"}"#,
        ),
        (T::Finish, r#"{"summary":"ok"}"#),
    ];
    let mut all: Vec<(ToolName, String)> = fixed
        .iter()
        .map(|(tool, args)| (*tool, (*args).to_owned()))
        .collect();
    all.extend([
        (
            T::CopyFiles,
            format!(r#"{{"paths":["{root}/a.txt"],"paste":true}}"#),
        ),
        (T::OpenPath, format!(r#"{{"path":"{root}/a.txt"}}"#)),
        (
            T::ListFiles,
            format!(r#"{{"folder":"{root}","query":"a","limit":5}}"#),
        ),
    ]);
    all
}

#[test]
fn what_tools_accept_the_policy_can_read() {
    let mut covered = HashSet::new();
    for (tool, args) in samples() {
        covered.insert(tool);
        let canonical = ActionArgs::parse(&args).unwrap();
        let step = RawStep {
            tool,
            args: canonical.canonical().to_owned(),
        };
        let parsed = ToolCall::parse(&step);
        assert!(parsed.is_ok(), "tools recusou {tool:?}: {parsed:?}");
        let read = CallDetails::read(tool, &canonical);
        assert!(read.is_ok(), "policy não leu {tool:?} {args}");
    }
    assert_eq!(covered.len(), ToolName::ALL.len(), "falta exemplo");
}

/// O gate não consulta `ToolCall::escalation`: se a política não subisse o risco
/// sozinha, bastaria quem chama esquecer de repassar a dica.
#[test]
fn a_politica_pergunta_sempre_que_a_ferramenta_pediria() {
    let root = if cfg!(windows) { "C:/dados" } else { "/dados" };
    let mut steps = samples();
    let apps = "cmd|PowerShell 7|Prompt de Comando|Símbolo del sistema|Python 3.12|regsvr32|\
        rundll32.exe|Node.js|Git Bash|Windows Terminal|Editor do Registro|wsl|sh|iTerm2|\
        Éditeur du Registre|Registrierungs-Editor|MSBuild|GNOME Terminal|Run";
    for name in apps.split('|') {
        steps.push((ToolName::LaunchApp, format!(r#"{{"name":"{name}"}}"#)));
    }
    let extensions = "app|appimage|appinstaller|applescript|application|appref-ms|appx|\
        appxbundle|bash|bat|chm|cmd|com|command|cpl|deb|desktop|diagcab|dmg|docm|dotm|exe|\
        flatpakref|gadget|hta|img|inf|iso|jar|jnlp|js|jse|library-ms|lnk|mobileconfig|msc|msi|\
        msix|msixbundle|msp|mst|one|onepkg|pif|pkg|potm|ppam|pptm|ps1|ps1xml|psd1|psm1|py|pyw|\
        pyz|rdp|reg|rpm|run|scf|scpt|scr|search-ms|searchconnector-ms|settingcontent-ms|sh|\
        terminal|tool|url|vbe|vbs|vhd|vhdx|workflow|wsf|wsh|xlam|xll|xlsm|xltm|zsh";
    for extension in extensions.split('|') {
        let args = format!(r#"{{"path":"{root}/a.{extension}"}}"#);
        steps.push((ToolName::OpenPath, args));
    }
    for text in ["a\\nb", "a\\u2028b"] {
        steps.push((ToolName::TypeText, format!(r#"{{"text":"{text}"}}"#)));
        let paste = format!(r#"{{"text":"{text}","paste":true}}"#);
        steps.push((ToolName::WriteClipboard, paste));
    }
    let mut raised = 0;
    for (tool, args) in steps {
        let canonical = ActionArgs::parse(&args).unwrap();
        let details = CallDetails::read(tool, &canonical).unwrap();
        let step = RawStep {
            tool,
            args: canonical.canonical().to_owned(),
        };
        let wanted = ToolCall::parse(&step).unwrap().escalation();
        raised += usize::from(wanted.is_some());
        let tier = classify(&ActionContext {
            details: Some(&details),
            ..ActionContext::new(tool)
        });
        assert!(
            wanted.is_none_or(|wanted| tier >= wanted),
            "{tool:?} {args}"
        );
    }
    assert!(raised > 90, "só {raised} exemplos subiram o risco");
}

//! Risco que vem dos argumentos: endereços, caminhos e área de transferência.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use vereda_domain::{RiskTier, Role, ToolName};
use vereda_policy::{
    ActionArgs, ActionContext, CallDetails, ClipboardState, RiskReason, RuleSet, classify,
};

use RiskTier::{Consequential, ReadOnly, Reversible};

#[test]
fn endereco_que_leva_dados_ou_e_da_rede_local_exige_autorizacao() {
    let reason = |url: &str| {
        let details = details(ToolName::OpenUrl, &format!(r#"{{"url":"{url}"}}"#));
        let assessment = RuleSet::builtin().unwrap().assess(&ActionContext {
            details: Some(&details),
            ..ActionContext::new(ToolName::OpenUrl)
        });
        assessment.reasons
    };
    for url in "https://example.com|https://pt.wikipedia.org/wiki/Gato|\
        https://www.google.com/search?q=gatos"
        .split('|')
    {
        assert_eq!(reason(url), [], "{url}");
    }
    let long = format!("https://example.com/{}", "a".repeat(200));
    for url in [
        "https://example.com/?d=segredo",
        "https://example.com/#segredo",
        "https://www.google.com/url?q=https://example.com",
        "http://www.google.com/search?q=gatos",
        &long,
    ] {
        assert_eq!(reason(url), [RiskReason::DataInUrl], "{url}");
    }
    for url in "http://localhost/|http://LOCALHOST./|http://127.0.0.1:8080/|http://0x7f.1/|\
        http://2130706433/|http://[::1]/|http://192.168.0.1/reboot|http://roteador/|\
        http://nas.local/|http://app.localhost/|https://example.com:8443/"
        .split('|')
    {
        assert_eq!(reason(url), [RiskReason::LocalAddress], "{url}");
    }
}

#[test]
fn pastas_de_credenciais_e_de_perfis_exigem_autorizacao() {
    for path in [
        r"C:\\Users\\ana\\.ssh",
        r"C:\\Users\\ana\\.SSH.\\config",
        r"C:\\Users\\ana\\AppData\\Local\\Google\\Chrome\\User Data",
        r"C:\\Users\\ana\\APPDAT~1",
        r"C:\\docs\\..\\.aws\\credentials",
        "/home/ana/.mozilla/firefox",
        "/home/ana/projeto/.env.local",
        "/home/ana/cofre.kdbx",
        r"\\\\servidor\\pasta",
    ] {
        let list = with_args(ToolName::ListFiles, &format!(r#"{{"folder":"{path}"}}"#));
        assert_eq!(list, Consequential, "{path}");
        let copy = with_args(ToolName::CopyFiles, &format!(r#"{{"paths":["{path}"]}}"#));
        assert_eq!(copy, Consequential, "{path}");
    }
    let list = with_args(ToolName::ListFiles, r#"{"folder":"/home/ana/fotos"}"#);
    assert_eq!(list, ReadOnly);
}

#[test]
fn colar_arquivos_exige_autorizacao() {
    let copy = |args| with_args(ToolName::CopyFiles, args);
    assert_eq!(copy(r#"{"paths":["/home/ana/a.png"]}"#), Reversible);
    let pasted = copy(r#"{"paths":["/home/ana/a.png"],"paste":true}"#);
    assert_eq!(pasted, Consequential);
}

#[test]
fn colar_o_que_o_agente_copiou_vale_como_digitar() {
    let field = node(1, Role::TextField, "Mensagem");
    let chat = window("chat.exe");
    let tier = |tool, details: &CallDetails, clipboard| {
        classify(&ActionContext {
            focused: Some(&field),
            window: Some(&chat),
            details: Some(details),
            clipboard,
            ..ActionContext::new(tool)
        })
    };
    let write = |args| {
        let details = details(ToolName::WriteClipboard, args);
        tier(ToolName::WriteClipboard, &details, ClipboardState::Unknown)
    };
    assert_eq!(write(r#"{"text":"oi\n"}"#), Reversible);
    assert_eq!(write(r#"{"text":"oi","paste":true}"#), Reversible);
    assert_eq!(write(r#"{"text":"oi\n","paste":true}"#), Consequential);

    let paste = details(ToolName::PressKeys, r#"{"keys":"ctrl+v"}"#);
    let paste = |clipboard| tier(ToolName::PressKeys, &paste, clipboard);
    assert_eq!(paste(ClipboardState::Plain), Reversible);
    assert_eq!(paste(ClipboardState::ControlKeys), Consequential);
    assert_eq!(paste(ClipboardState::Files), Consequential);

    // Pelo menu também.
    let menu = node(2, Role::MenuItem, "Colar");
    let click = |clipboard| {
        classify(&ActionContext {
            target: Some(&menu),
            clipboard,
            ..ActionContext::new(ToolName::Click)
        })
    };
    assert_eq!(click(ClipboardState::Plain), Reversible);
    assert_eq!(click(ClipboardState::Files), Consequential);
}

#[test]
fn argumento_desconhecido_torna_a_acao_ilegivel() {
    for (tool, args) in [
        (ToolName::Click, r#"{"on":"e1","forcar":true}"#),
        (ToolName::Click, r#"{"on":"e1","at":{"x":1,"y":1}}"#),
        (ToolName::Click, "{}"),
        (ToolName::TypeText, r#"{"text":"oi","enviar":true}"#),
        (ToolName::ControlWindow, r#"{"action":"destroy"}"#),
        (ToolName::Draw, r#"{"strokes":[]}"#),
    ] {
        let args = ActionArgs::parse(args).unwrap();
        assert!(CallDetails::read(tool, &args).is_err(), "{args:?}");
    }
}

#[test]
fn abrir_um_programa_ou_caminho_de_rede_exige_autorizacao() {
    let open = |args| with_args(ToolName::OpenPath, args);
    assert_eq!(open(r#"{"path":"C:\\docs\\nota.pdf"}"#), Reversible);
    for args in [
        r#"{"path":"C:\\baixados\\nota.pdf.EXE"}"#,
        r#"{"path":"C:\\baixados\\nota.bat. "}"#,
        r#"{"path":"C:\\baixados\\nota.ps1::$DATA"}"#,
        r#"{"path":"\\\\servidor\\pasta"}"#,
        r#"{"path":"C:\\Users\\ana\\.ssh\\id_rsa"}"#,
    ] {
        assert_eq!(open(args), Consequential, "{args}");
    }
    let launch = |args| with_args(ToolName::LaunchApp, args);
    assert_eq!(launch(r#"{"name":"notepad"}"#), Reversible);
    assert_eq!(launch(r#"{"name":"C:\\baixados\\x.exe"}"#), Consequential);
    for tool in [ToolName::OpenPath, ToolName::LaunchApp, ToolName::OpenUrl] {
        assert_eq!(classify(&ActionContext::new(tool)), Consequential);
    }
}

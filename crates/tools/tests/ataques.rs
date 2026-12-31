//! Falhas e ataques: janela trocada, erro tardio, texto da tela mal-intencionado.

#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::*;
use vereda_domain::{
    Capability, Delivery, ElementId, Evidence, Exclusions, Rect, RiskTier, Role, ToolName,
    WindowId, WindowIdentity, WindowInfo,
};
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_platform::{
    Accessibility, Clipboard, InputAction, PlatformError, Shielded, WindowManager, WindowOp,
};
use vereda_tools::{ObservedAction, ToolContext, ToolError, ToolHost};

const OTHER: WindowId = WindowId(2);

/// O editor na frente e outro app ao lado, sem sobrepor.
fn two_windows() -> FakeDesktop {
    let info = WindowInfo {
        identity: WindowIdentity {
            id: OTHER,
            process_id: 8,
            process_name: "outro.exe".into(),
        },
        title: "Outro".into(),
        bounds: Rect::new(500, 0, 400, 400),
        minimized: false,
    };
    desktop().with_window(
        info,
        vec![node(3, Role::Button, "Apagar", &[Capability::Press])],
    )
}

fn failed_with(done: &ObservedAction, wanted: &ToolError) {
    assert_eq!(done.error.as_ref(), Some(wanted));
}

fn escalation(tool: ToolName, args: &str) -> Option<RiskTier> {
    call(tool, args).unwrap().escalation()
}

fn value_of(raw: &FakeDesktop, number: u32) -> Option<String> {
    let tree = raw.ui_tree(APP).unwrap();
    let id = ElementId::new(number).unwrap();
    tree.nodes.into_iter().find(|n| n.id == id).unwrap().value
}

#[test]
fn caminho_de_rede_e_recusado_nos_argumentos() {
    for (tool, args) in [
        (ToolName::ListFiles, r#"{"folder":"\\\\atacante\\s"}"#),
        (ToolName::ListFiles, r#"{"folder":"//atacante/s"}"#),
        (ToolName::CopyFiles, r#"{"paths":["\\\\atacante\\s\\x"]}"#),
        (ToolName::OpenPath, r#"{"path":"\\\\?\\C:\\x"}"#),
        (ToolName::OpenPath, r#"{"path":"\\\\.\\pipe\\x"}"#),
    ] {
        assert!(call(tool, args).is_err(), "aceitou {args}");
    }
}

#[test]
fn janela_que_andou_ou_foi_coberta_nao_recebe_clique() {
    let click = r#"{"at":{"x":300,"y":20}}"#;
    let raw = two_windows();
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    let window = platform.windows().unwrap()[0].clone();
    let host = Host::default();
    let context = ToolContext::new(&platform, &host, window, None).unwrap();
    raw.move_window(APP, Rect::new(0, 0, 100, 100));
    let done = call(ToolName::Click, click).unwrap().execute(&context);
    failed_with(&done, &ToolError::WindowChanged);
    assert_eq!(done.delivery, Delivery::NotSent);

    raw.move_window(APP, Rect::new(0, 0, 400, 400));
    raw.move_window(OTHER, Rect::new(200, 0, 400, 400));
    raw.pin_on_top(OTHER);
    let done = call(ToolName::Click, click).unwrap().execute(&context);
    failed_with(&done, &ToolError::Covered);
    assert!(raw.calls().is_empty());
}

#[test]
fn elemento_vira_coordenada_so_se_a_tela_nao_mudou() {
    let raw = desktop();
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    let window = platform.windows().unwrap()[0].clone();
    let snapshot = platform.ui_tree(APP).unwrap();
    let host = Host::default();
    let context = ToolContext::new(&platform, &host, window, Some(snapshot)).unwrap();
    raw.edit_nodes(APP, |nodes| nodes.swap(2, 3));
    for (tool, args) in [
        (ToolName::Click, r#"{"on":"e4"}"#),
        (ToolName::Click, r#"{"on":"e3","button":"right"}"#),
        (ToolName::Scroll, r#"{"on":"e4","dy":1}"#),
        (ToolName::Drag, r#"{"from":{"on":"e4"},"to":{"on":"e3"}}"#),
        (ToolName::TypeText, r#"{"into":"e1","text":"x"}"#),
    ] {
        let done = call(tool, args).unwrap().execute(&context);
        failed_with(&done, &PlatformError::StaleElement.into());
        assert_eq!(done.delivery, Delivery::NotSent);
    }
    assert!(raw.calls().is_empty());
}

#[test]
fn atalho_modificado_enter_e_escape_nao_se_repetem() {
    for keys in ["alt+f4", "ctrl+w", "shift+down", "enter", "escape"] {
        let args = format!(r#"{{"keys":"{keys}","repeat":2}}"#);
        assert!(call(ToolName::PressKeys, &args).is_err(), "repetiu {keys}");
        let args = format!(r#"{{"keys":"{keys}"}}"#);
        assert!(call(ToolName::PressKeys, &args).is_ok());
    }
    assert!(call(ToolName::PressKeys, r#"{"keys":"down","repeat":5}"#).is_ok());
}

#[test]
fn repeticao_para_quando_outra_janela_toma_a_frente() {
    let raw = two_windows();
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Input(_)) {
            desktop.bring_to_front(OTHER);
        }
        Ok(())
    });
    let done = run(&raw, ToolName::PressKeys, r#"{"keys":"down","repeat":5}"#);
    failed_with(&done, &ToolError::WindowChanged);
    assert_eq!(done.delivery, Delivery::Uncertain);
    assert_eq!(inputs(&raw).len(), 1);
}

#[test]
fn texto_longo_vai_em_pedacos_e_para_quando_o_foco_muda() {
    let typed = |raw: &FakeDesktop| {
        let texts = inputs(raw).into_iter().filter_map(|a| match a {
            InputAction::TypeText(text) => Some(text.as_str().to_owned()),
            _ => None,
        });
        texts.collect::<Vec<_>>()
    };
    let long = "ã".repeat(300);
    let args = format!(r#"{{"into":"e1","text":"{long}"}}"#);
    let raw = desktop();
    run(&raw, ToolName::TypeText, &args);
    assert!(typed(&raw).len() > 3);
    assert_eq!(value_of(&raw, 1), Some(long));

    let raw = desktop();
    run(
        &raw,
        ToolName::TypeText,
        r#"{"into":"e1","text":"um\ndois"}"#,
    );
    assert_eq!(typed(&raw), ["um\n", "dois"]);

    let raw = desktop();
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Input(InputAction::TypeText(_))) {
            desktop.edit_nodes(APP, |nodes| {
                nodes[0].state.focused = false;
                nodes[2].state.focused = true;
            });
        }
        Ok(())
    });
    let done = run(&raw, ToolName::TypeText, &args);
    failed_with(&done, &ToolError::FocusMissed);
    assert_eq!(done.delivery, Delivery::Uncertain);
    assert_eq!(typed(&raw).len(), 1);
}

#[test]
fn tecla_ou_botao_e_solto_mesmo_se_apertar_falha_tarde() {
    let late = || PlatformError::Backend("tarde".into());
    for (tool, args) in [
        (ToolName::HoldKey, r#"{"key":"ctrl","ms":20}"#),
        (
            ToolName::Draw,
            r#"{"strokes":[[{"x":300,"y":5},{"x":310,"y":50}]]}"#,
        ),
    ] {
        let raw = desktop();
        raw.after_each(move |_, call| match call {
            FakeCall::Input(InputAction::KeyDown(_) | InputAction::ButtonDown { .. }) => {
                Err(late())
            }
            _ => Ok(()),
        });
        let done = run(&raw, tool, args);
        failed_with(&done, &late().into());
        assert_eq!(done.delivery, Delivery::Uncertain);
        assert_eq!(raw.held_count(), 0, "{tool:?} ficou preso");
    }
}

#[test]
fn se_soltar_falha_tudo_e_solto() {
    let raw = desktop();
    raw.after_each(|_, call| match call {
        FakeCall::Input(InputAction::KeyUp(_)) => Err(PlatformError::Backend("x".into())),
        _ => Ok(()),
    });
    run(&raw, ToolName::HoldKey, r#"{"key":"w","ms":20}"#);
    assert_eq!(raw.calls().last(), Some(&FakeCall::ReleaseAll));
}

#[test]
fn segurar_tecla_para_quando_a_janela_perde_a_frente() {
    let raw = two_windows();
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Input(InputAction::KeyDown(_))) {
            desktop.bring_to_front(OTHER);
        }
        Ok(())
    });
    let host = Host::default();
    let done = run_with(&raw, &host, ToolName::HoldKey, r#"{"key":"w","ms":5000}"#);
    failed_with(&done, &ToolError::WindowChanged);
    assert!(host.pauses.get() <= 1);
    assert_eq!(raw.held_count(), 0);
}

#[test]
fn traco_interrompido_solta_onde_parou() {
    let raw = two_windows();
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Input(InputAction::MovePointer { .. })) {
            desktop.bring_to_front(OTHER);
        }
        Ok(())
    });
    let args = r#"{"strokes":[[{"x":300,"y":5},{"x":301,"y":6},{"x":390,"y":390}]]}"#;
    let done = run(&raw, ToolName::Draw, args);
    failed_with(&done, &ToolError::WindowChanged);
    let Some(InputAction::ButtonUp { at, .. }) = inputs(&raw).pop() else {
        panic!("não soltou");
    };
    assert_eq!((at.x, at.y), (301, 6));
}

#[test]
fn desenhar_sobre_campo_de_senha_e_recusado() {
    let raw = desktop();
    raw.edit_nodes(APP, |nodes| nodes[0].state.protected = true);
    let args = r#"{"strokes":[[{"x":300,"y":5},{"x":50,"y":50}]]}"#;
    let done = run(&raw, ToolName::Draw, args);
    failed_with(&done, &PlatformError::ProtectedField.into());
    assert!(raw.calls().is_empty());
}

#[test]
fn erro_depois_do_envio_nunca_vira_nao_enviado() {
    let raw = desktop();
    raw.after_each(|_, _| Err(PlatformError::ElementNotFound));
    let done = run(&raw, ToolName::Click, r#"{"on":"e3"}"#);
    assert_eq!(done.delivery, Delivery::Uncertain);
    assert!(!done.delivery.may_auto_retry(RiskTier::Consequential));

    let raw = desktop();
    let done = run(&raw, ToolName::FocusTab, r#"{"tab":77}"#);
    assert_eq!(done.delivery, Delivery::Uncertain);
    let done = run(
        &raw,
        ToolName::ControlWindow,
        r#"{"action":"focus","window":77}"#,
    );
    assert_eq!(done.delivery, Delivery::NotSent);
}

#[test]
fn caracteres_de_controle_sao_recusados_ao_digitar() {
    for text in [r"ana\tsegredo", r"\u001b", r"a\rb", r"a\u0008"] {
        let args = format!(r#"{{"text":"{text}"}}"#);
        assert!(call(ToolName::TypeText, &args).is_err(), "aceitou {text}");
    }
    let separator = r#"{"text":"a\u2028b"}"#;
    assert_eq!(
        escalation(ToolName::TypeText, separator),
        Some(RiskTier::Consequential)
    );
}

#[test]
fn abrir_interpretador_ou_executavel_sobe_o_risco() {
    for name in [
        "Windows PowerShell",
        "Windows PowerShell (x86)",
        "Prompt de Comando",
        "Command Prompt",
        "Terminal do Windows",
        "Editor do Registro",
        "mshta",
        "wscript.exe",
        "cscript",
        "python3",
        "iTerm2",
        "cmd.",
        "Console",
        "org.gnome.Terminal",
        "org.gnome.Console.desktop",
        "xfce4-terminal",
    ] {
        let args = format!(r#"{{"name":"{name}"}}"#);
        assert_eq!(
            escalation(ToolName::LaunchApp, &args),
            Some(RiskTier::Consequential),
            "{name}"
        );
    }
    for name in ["Calculadora", "Paint & Draw", "Visual Studio Code"] {
        let args = format!(r#"{{"name":"{name}"}}"#);
        assert_eq!(escalation(ToolName::LaunchApp, &args), None, "{name}");
    }
    let root = if cfg!(windows) { "C:/x" } else { "/x" };
    for file in [
        "a.exe.",
        "a.exe ",
        "a.exe. .",
        "a.exe::$DATA",
        "a.msc",
        "a.iso",
    ] {
        let args = format!(r#"{{"path":"{root}/{file}"}}"#);
        assert_eq!(
            escalation(ToolName::OpenPath, &args),
            Some(RiskTier::Consequential),
            "{file}"
        );
    }
}

#[test]
fn nome_de_app_nao_aceita_caminho_nem_argumento() {
    for name in [
        r"C:\\t\\evil.exe",
        "../evil",
        "powershell -enc AAAA",
        "cmd /c dir",
        "shell:AppsFolder",
        "a | b",
    ] {
        let args = format!(r#"{{"name":"{name}"}}"#);
        assert!(call(ToolName::LaunchApp, &args).is_err(), "aceitou {name}");
    }
}

#[test]
fn copiar_e_colar_arquivos_sobe_o_risco() {
    let root = if cfg!(windows) { "C:/x" } else { "/x" };
    let args = |paste| format!(r#"{{"paths":["{root}/a.pdf"],"paste":{paste}}}"#);
    assert_eq!(
        escalation(ToolName::CopyFiles, &args(true)),
        Some(RiskTier::Consequential)
    );
    assert_eq!(escalation(ToolName::CopyFiles, &args(false)), None);
}

#[test]
fn digitar_num_botao_nao_clica_nele() {
    let raw = desktop();
    let done = run(&raw, ToolName::TypeText, r#"{"into":"e3","text":"x"}"#);
    failed_with(&done, &ToolError::NotEditable);
    assert!(raw.calls().is_empty());
}

#[test]
fn so_digita_se_o_foco_chegou_ao_campo() {
    let raw = desktop();
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Input(InputAction::Click { .. })) {
            desktop.edit_nodes(APP, |nodes| {
                nodes[0].state.focused = false;
                nodes[1].state.focused = true;
            });
        }
        Ok(())
    });
    let done = run(&raw, ToolName::TypeText, r#"{"into":"e1","text":"x"}"#);
    failed_with(&done, &ToolError::FocusMissed);
    assert_eq!(inputs(&raw).len(), 1);
}

#[test]
fn debug_e_erros_nao_mostram_texto_do_usuario() {
    let raw = desktop();
    raw.write_text("privado").unwrap();
    let done = run(&raw, ToolName::ReadClipboard, "{}");
    assert_eq!(done.output.as_deref(), Some("privado"));
    let finish = call(ToolName::Finish, r#"{"summary":"privado"}"#).unwrap();
    let error = call(ToolName::Wait, r#"{"privado":1}"#).unwrap_err();
    let empty = call(ToolName::ListTabs, r#"{"privado":1}"#).unwrap_err();
    let shown = format!("{done:?} {finish:?} {error:?} {error} {empty}");
    assert!(!shown.contains("privado"), "{shown}");
    assert!(error.to_string().contains("appears"), "{error}");
}

#[test]
fn texto_que_ja_estava_no_campo_nao_prova_digitacao() {
    let filled = || {
        let raw = desktop();
        raw.edit_nodes(APP, |nodes| nodes[0].value = Some("1500".into()));
        raw
    };
    let args = r#"{"into":"e1","text":"5"}"#;
    let raw = filled();
    let done = run(&raw, ToolName::TypeText, args);
    assert!(matches!(
        done.evidence,
        Evidence::ValueObserved {
            matches_expected: true,
            ..
        }
    ));
    let raw = filled();
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Input(InputAction::TypeText(_))) {
            desktop.edit_nodes(APP, |nodes| nodes[0].value = Some("1500".into()));
        }
        Ok(())
    });
    let done = run(&raw, ToolName::TypeText, args);
    assert!(
        matches!(done.evidence, Evidence::Unavailable { .. }),
        "{:?}",
        done.evidence
    );
}

#[test]
fn depois_de_enviar_o_campo_vazio_nao_e_falha() {
    let raw = desktop();
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Input(InputAction::Press(_))) {
            desktop.edit_nodes(APP, |nodes| nodes[0].value = None);
        }
        Ok(())
    });
    let done = run(
        &raw,
        ToolName::TypeText,
        r#"{"into":"e1","text":"oi","submit":true}"#,
    );
    assert!(done.error.is_none());
    assert!(matches!(done.evidence, Evidence::Unavailable { .. }));
}

#[test]
fn esperar_so_diz_que_apareceu_o_que_nao_estava_la() {
    let raw = desktop();
    let done = run(&raw, ToolName::Wait, r#"{"appears":"Salvar"}"#);
    assert_eq!(done.evidence, Evidence::NoChange);
    assert!(done.error.is_none() && done.output.is_some());
}

/// A cada pausa, o elemento que faltava aparece na tela.
struct Appearing(FakeDesktop);

impl ToolHost for Appearing {
    fn pause(&self, _: Duration) {
        self.0
            .edit_nodes(APP, |nodes| nodes.push(node(8, Role::Text, "Enviado", &[])));
    }

    fn cancelled(&self) -> bool {
        false
    }

    fn may_send_screenshots(&self) -> bool {
        true
    }

    fn may_send_ui_tree(&self) -> bool {
        true
    }
}

#[test]
fn esperar_ve_o_elemento_que_aparece_depois() {
    let raw = desktop();
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    let window = platform.windows().unwrap()[0].clone();
    let host = Appearing(raw);
    let context = ToolContext::new(&platform, &host, window, None).unwrap();
    let done = call(ToolName::Wait, r#"{"appears":"Enviado"}"#)
        .unwrap()
        .execute(&context);
    let element = ElementId::new(8).unwrap();
    assert_eq!(done.evidence, Evidence::ElementAppeared { element });
}

#[test]
fn esperar_por_elemento_respeita_a_privacidade() {
    let raw = desktop();
    let host = Host {
        send_tree: false,
        ..Host::default()
    };
    for args in [r#"{"appears":"Salvar"}"#, r#"{"gone":"Salvar"}"#] {
        let done = run_with(&raw, &host, ToolName::Wait, args);
        failed_with(&done, &ToolError::SharingDisabled);
    }
    let done = run_with(&raw, &host, ToolName::Wait, r#"{"ms":50}"#);
    assert!(done.error.is_none());
}

#[test]
fn abrir_algo_nao_se_confirma_por_mudanca_na_janela_antiga() {
    for (tool, args) in [
        (ToolName::LaunchApp, r#"{"name":"Calculadora"}"#),
        (ToolName::OpenUrl, r#"{"url":"https://exemplo.com"}"#),
        (ToolName::WriteClipboard, r#"{"text":"x"}"#),
    ] {
        let raw = desktop();
        // Um relógio muda enquanto a ação acontece.
        raw.after_each(|desktop, _| {
            desktop.edit_nodes(APP, |nodes| nodes[3].name = "12:01".into());
            Ok(())
        });
        let done = run(&raw, tool, args);
        assert!(done.error.is_none());
        assert!(!done.evidence.confirms_change(), "{tool:?}");
    }
}

/// Executa com a ação presa à segunda janela, como o orchestrator faz quando o
/// alvo autorizado é ela.
fn run_on_other(raw: &FakeDesktop, tool: ToolName, args: &str) -> vereda_tools::ObservedAction {
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    let window = platform.windows().unwrap()[1].clone();
    let host = Host::default();
    let context = ToolContext::new(&platform, &host, window, None).unwrap();
    call(tool, args).unwrap().execute(&context)
}

#[test]
fn focar_outra_janela_se_confirma_pela_frente() {
    let raw = two_windows();
    let args = r#"{"action":"focus","window":2}"#;
    let done = run_on_other(&raw, ToolName::ControlWindow, args);
    assert_eq!(done.evidence, Evidence::WindowFocused { window: OTHER });
}

#[test]
fn retrato_de_outra_janela_e_recusado() {
    let raw = two_windows();
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    let window = platform.windows().unwrap()[0].clone();
    let foreign = platform.ui_tree(OTHER).unwrap();
    let host = Host::default();
    let context = ToolContext::new(&platform, &host, window, Some(foreign));
    assert_eq!(context.err(), Some(ToolError::WindowChanged));
}

#[test]
fn lista_no_lugar_de_objeto_e_recusada_em_qualquer_nivel() {
    for (tool, args) in [
        (ToolName::Click, r#"{"at":[1,2]}"#),
        (ToolName::Drag, r#"{"from":["e1",null],"to":["e2",null]}"#),
        (ToolName::Draw, r#"{"strokes":[[[1,2],[3,4]]]}"#),
    ] {
        assert!(call(tool, args).is_err(), "aceitou {args}");
    }
}

#[test]
fn fechar_uma_janela_minimizada_ou_ausente_nao_quebra() {
    let raw = two_windows();
    let other = raw.windows().unwrap()[1].identity.clone();
    raw.control_window(&other, WindowOp::Minimize).unwrap();
    let args = r#"{"action":"close","window":2}"#;
    let done = run_on_other(&raw, ToolName::ControlWindow, args);
    assert_eq!(done.delivery, Delivery::Delivered);
    assert!(!done.evidence.confirms_change());
}

/// Trocar o texto não pode depender de o teclado já estar no campo, nem apagar um documento.
#[test]
fn substituir_troca_so_um_campo_curto() {
    let args = r#"{"text":"x","replace":true}"#;
    assert!(call(ToolName::TypeText, args).is_err(), "sem dizer o campo");
    let args = r#"{"into":"e1","text":"novo","replace":true}"#;

    let raw = desktop();
    raw.edit_nodes(APP, |nodes| nodes[0].value = Some("rascunho".into()));
    // O campo falso ignora o atalho, como os campos antigos do Windows: o texto se junta
    // ao que havia, e isso não pode passar por troca feita.
    let done = run(&raw, ToolName::TypeText, args);
    assert!(!done.evidence.confirms_change(), "{:?}", done.evidence);
    let send = r#"{"into":"e1","text":"novo","replace":true,"submit":true}"#;
    let kept = desktop();
    kept.edit_nodes(APP, |nodes| nodes[0].value = Some("rascunho".into()));
    let refused = run(&kept, ToolName::TypeText, send);
    assert!(matches!(refused.error, Some(ToolError::OldTextKept)));
    // O último envio é o texto: o Enter não saiu.
    assert!(matches!(
        inputs(&kept).last(),
        Some(InputAction::TypeText(_))
    ));

    let sent = inputs(&raw);
    let all: vereda_domain::Hotkey = "ctrl+a".parse().unwrap();
    let [.., InputAction::Press(keys), InputAction::TypeText(text)] = &sent[..] else {
        panic!("esperava selecionar tudo e digitar: {sent:?}");
    };
    assert_eq!((*keys, text.as_str()), (all, "novo"));

    let raw = desktop();
    raw.edit_nodes(APP, |nodes| nodes[0].value = Some("rascunho".into()));
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Input(InputAction::Press(_))) {
            desktop.edit_nodes(APP, |nodes| nodes[0].value = None);
        }
        Ok(())
    });
    let done = run(&raw, ToolName::TypeText, args);
    assert!(done.evidence.confirms_change(), "{:?}", done.evidence);

    let raw = desktop();
    raw.edit_nodes(APP, |nodes| nodes[0].value = Some("a".repeat(4_001)));
    failed_with(
        &run(&raw, ToolName::TypeText, args),
        &ToolError::TooMuchText,
    );
    assert!(
        !inputs(&raw)
            .iter()
            .any(|a| matches!(a, InputAction::Press(_)))
    );
}

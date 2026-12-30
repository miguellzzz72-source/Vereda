//! Cada ferramenta, do texto que o modelo manda até o efeito no desktop falso.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::PathBuf;

use common::*;
use vereda_domain::{
    Capability, Delivery, ElementAction, Evidence, Exclusions, Rect, RiskTier, Role, ToolName,
    WindowId, WindowIdentity, WindowInfo,
};
use vereda_platform::fake::FakeCall;
use vereda_platform::{BrowserTab, FileEntry, InputAction, MouseButton, Shielded, WindowManager};
use vereda_tools::{ToolContext, ToolError};

#[test]
fn every_tool_in_the_catalogue_has_a_typed_decoder() {
    for tool in ToolName::ALL {
        let error = call(*tool, "{\"campo_que_nao_existe\": 1}").unwrap_err();
        assert!(
            matches!(error, ToolError::InvalidArgs { .. }),
            "{tool:?}: {error:?}"
        );
    }
}

#[test]
fn bad_arguments_are_rejected_before_anything_happens() {
    let cases = [
        (ToolName::Click, "{}"),
        (ToolName::Click, r#"{"on":"e1","at":{"x":1,"y":1}}"#),
        (ToolName::Click, r#"{"on":"x1"}"#),
        (ToolName::Click, r#"{"on":"e1","count":9}"#),
        (ToolName::Click, r#"{"on":"e1","on":"e2"}"#),
        (ToolName::HoldKey, r#"{"key":"w","ms":60000}"#),
        (ToolName::PressKeys, r#"{"keys":"ctrl"}"#),
        (ToolName::OpenUrl, r#"{"url":"file:///etc/passwd"}"#),
        (ToolName::OpenPath, r#"{"path":"relativo/x"}"#),
        (ToolName::Draw, r#"{"strokes":[]}"#),
        (ToolName::Wait, "{}"),
        (ToolName::TypeText, r#"{"text":""}"#),
        (ToolName::ListTabs, "[]"),
    ];
    for (tool, args) in cases {
        assert!(call(tool, args).is_err(), "aceitou {tool:?} {args}");
    }
    let shown = call(ToolName::Click, r#"{"on":"segredo-do-usuario"}"#)
        .unwrap_err()
        .to_string();
    assert!(!shown.contains("segredo"), "{shown}");
}

#[test]
fn clicking_an_element_uses_accessibility_when_it_can() {
    let raw = desktop();
    let done = run(&raw, ToolName::Click, r#"{"on":"e3"}"#);
    assert_eq!(done.delivery, Delivery::Delivered);
    assert!(matches!(raw.calls()[..], [FakeCall::Invoke(..)]));
    let raw = desktop();
    run(&raw, ToolName::Click, r#"{"on":"e4"}"#);
    assert!(matches!(inputs(&raw)[..], [InputAction::Click { .. }]));
}

/// Marcar uma caixa ou trocar de aba não precisa tomar o ponteiro da pessoa.
#[test]
fn a_box_or_a_tab_is_clicked_without_the_pointer() {
    let raw = desktop();
    raw.edit_nodes(APP, |nodes| {
        nodes[1].capabilities = vec![Capability::Toggle];
        nodes[2].role = Role::Tab;
        nodes[2].capabilities = vec![Capability::Select];
    });
    run(&raw, ToolName::Click, r#"{"on":"e2"}"#);
    run(&raw, ToolName::Click, r#"{"on":"e3"}"#);
    let calls = raw.calls();
    let [FakeCall::Invoke(_, first), FakeCall::Invoke(_, second)] = &calls[..] else {
        panic!("usou o ponteiro: {calls:?}");
    };
    assert_eq!(*first, ElementAction::SetToggle(true));
    assert_eq!(*second, ElementAction::Select);

    // Num item de lista, escolher pode não ser o mesmo que clicar.
    let raw = desktop();
    raw.edit_nodes(APP, |nodes| {
        nodes[2].role = Role::ListItem;
        nodes[2].capabilities = vec![Capability::Select];
    });
    run(&raw, ToolName::Click, r#"{"on":"e3"}"#);
    assert!(matches!(inputs(&raw)[..], [InputAction::Click { .. }]));
}

/// O campo vazio recebe o foco sem clique; com texto, o clique decide onde escrever.
#[test]
fn an_empty_field_is_entered_without_the_pointer() {
    let clicks = |value: &str| {
        let raw = desktop();
        raw.edit_nodes(APP, |nodes| nodes[0].value = Some(value.into()));
        let args = r#"{"into":"e1","text":"oi"}"#;
        let done = run(&raw, ToolName::TypeText, args);
        assert!(done.evidence.confirms_change(), "{:?}", done.evidence);
        let sent = inputs(&raw);
        let click = |a: &&InputAction| matches!(a, InputAction::Click { .. });
        sent.iter().filter(click).count()
    };
    assert_eq!(clicks(""), 0);
    assert_eq!(clicks("já tinha isto"), 1);
}

/// Alguns programas dizem que deram o foco e não deram.
#[test]
fn a_field_that_ignores_the_focus_request_is_clicked() {
    let raw = desktop();
    raw.edit_nodes(APP, |nodes| nodes[0].value = Some(String::new()));
    raw.after_each(|desktop, call| {
        if matches!(call, FakeCall::Invoke(_, ElementAction::Focus)) {
            desktop.edit_nodes(APP, |nodes| nodes[0].state.focused = false);
        }
        Ok(())
    });
    run(&raw, ToolName::TypeText, r#"{"into":"e1","text":"oi"}"#);
    let sent = inputs(&raw);
    assert!(matches!(
        sent[..],
        [InputAction::Click { .. }, InputAction::TypeText(_)]
    ));
}

#[test]
fn points_outside_the_target_window_are_refused() {
    let raw = desktop();
    let done = run(&raw, ToolName::Click, r#"{"at":{"x":900,"y":10}}"#);
    assert_eq!(done.delivery, Delivery::NotSent);
    assert!(matches!(done.error, Some(ToolError::OutsideWindow)));
    assert!(raw.calls().is_empty());
}

#[test]
fn keyboard_tools_need_the_target_window_in_front() {
    let raw = desktop();
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    let mut window = platform.windows().unwrap()[0].clone();
    window.identity.process_id += 1;
    let host = Host::default();
    let context = ToolContext::new(&platform, &host, window, None).unwrap();
    let done = call(ToolName::TypeText, r#"{"text":"oi"}"#)
        .unwrap()
        .execute(&context);
    assert!(matches!(done.error, Some(ToolError::WindowChanged)));
    assert!(raw.calls().is_empty());
}

#[test]
fn typing_into_a_field_is_verified_by_reading_it_back() {
    let raw = desktop();
    let done = run(
        &raw,
        ToolName::TypeText,
        r#"{"into":"e1","text":"Relatório"}"#,
    );
    assert!(matches!(
        done.evidence,
        Evidence::ValueObserved {
            matches_expected: true,
            ..
        }
    ));
}

#[test]
fn toggling_reports_whether_the_box_ended_as_asked() {
    let raw = desktop();
    let done = run(&raw, ToolName::SetToggle, r#"{"on":"e2","checked":true}"#);
    assert!(matches!(
        done.evidence,
        Evidence::ValueObserved {
            matches_expected: true,
            ..
        }
    ));
}

#[test]
fn a_held_key_is_released_even_when_cancelled() {
    let raw = desktop();
    let host = Host {
        cancel_after: Some(1),
        ..Host::default()
    };
    let done = run_with(&raw, &host, ToolName::HoldKey, r#"{"key":"w","ms":5000}"#);
    assert!(matches!(done.error, Some(ToolError::Cancelled)));
    assert_eq!(done.delivery, Delivery::Uncertain);
    assert!(matches!(
        inputs(&raw)[..],
        [InputAction::KeyDown(_), InputAction::KeyUp(_)]
    ));
    assert_eq!(raw.held_count(), 0);
}

#[test]
fn drawing_releases_the_button_after_every_stroke() {
    let raw = desktop();
    let done = run(
        &raw,
        ToolName::Draw,
        r#"{"strokes":[[{"x":5,"y":5},{"x":50,"y":50}],[{"x":60,"y":60},{"x":70,"y":70}]]}"#,
    );
    assert_eq!(done.delivery, Delivery::Delivered);
    assert_eq!(raw.held_count(), 0);
    let ups = inputs(&raw)
        .iter()
        .filter(|a| {
            matches!(
                a,
                InputAction::ButtonUp {
                    button: MouseButton::Left,
                    ..
                }
            )
        })
        .count();
    assert_eq!(ups, 2);
}

#[test]
fn waiting_stops_when_the_element_shows_up_or_time_runs_out() {
    let raw = desktop();
    let host = Host::default();
    let found = run_with(
        &raw,
        &host,
        ToolName::Wait,
        r#"{"appears":"Enviado|Salvar","ms":1000}"#,
    );
    assert_eq!(found.evidence, Evidence::NoChange);
    assert_eq!(host.pauses.get(), 0);
    let missing = run_with(
        &raw,
        &host,
        ToolName::Wait,
        r#"{"appears":"Enviado","ms":200}"#,
    );
    assert!(matches!(missing.error, Some(ToolError::TimedOut)));
    assert_eq!(host.pauses.get(), 4);
    let gone = run(&raw, ToolName::Wait, r#"{"gone":"Carregando","ms":1000}"#);
    assert!(gone.error.is_none());
}

#[test]
fn what_leaves_the_machine_follows_the_privacy_settings() {
    let raw = desktop();
    let host = Host {
        screenshots: false,
        send_tree: false,
        ..Host::default()
    };
    for (tool, args) in [
        (ToolName::CaptureScreen, "{}"),
        (
            ToolName::CaptureRegion,
            r#"{"x":0,"y":0,"width":10,"height":10}"#,
        ),
        (ToolName::Inspect, "{}"),
    ] {
        let done = run_with(&raw, &host, tool, args);
        assert!(
            matches!(done.error, Some(ToolError::SharingDisabled)),
            "{tool:?}"
        );
    }
    assert!(raw.calls().is_empty());
    let shot = run(&raw, ToolName::CaptureScreen, "{}");
    assert!(shot.image.is_some());
    let tree = run(&raw, ToolName::Inspect, "{}");
    assert!(tree.output.unwrap().contains("Salvar"));
}

#[test]
fn listing_tools_return_what_the_platform_knows() {
    let raw = desktop()
        .with_tab(BrowserTab {
            id: 4,
            window: APP,
            title: "Notícias".into(),
            url: None,
            active: true,
        })
        .with_files(
            std::env::temp_dir(),
            vec![FileEntry {
                path: PathBuf::from("relatorio.pdf"),
                is_dir: false,
                size: 10,
            }],
        );
    let tabs = run(&raw, ToolName::ListTabs, "{}");
    assert!(tabs.output.unwrap().contains("Notícias"));
    let folder = serde_json::to_string(&std::env::temp_dir()).unwrap();
    let files = run(
        &raw,
        ToolName::ListFiles,
        &format!("{{\"folder\":{folder}}}"),
    );
    assert!(files.output.unwrap().contains("relatorio.pdf"));
    let windows = run(&raw, ToolName::ListWindows, "{}");
    assert!(windows.output.unwrap().contains("editor.exe"));
}

#[test]
fn actions_that_send_or_execute_are_escalated() {
    let tier = |tool, args: &str| call(tool, args).unwrap().escalation();
    let root = if cfg!(windows) { "C:/x" } else { "/x" };
    for (tool, args) in [
        (
            ToolName::TypeText,
            r#"{"text":"oi","submit":true}"#.to_string(),
        ),
        (ToolName::TypeText, r#"{"text":"oi\n"}"#.to_string()),
        (
            ToolName::OpenPath,
            format!(r#"{{"path":"{root}/instalar.EXE"}}"#),
        ),
        (
            ToolName::OpenPath,
            format!(r#"{{"path":"{root}/limpar.ps1"}}"#),
        ),
        (ToolName::LaunchApp, r#"{"name":"PowerShell"}"#.to_string()),
    ] {
        assert_eq!(tier(tool, &args), Some(RiskTier::Consequential), "{args}");
    }
    assert_eq!(tier(ToolName::TypeText, r#"{"text":"oi"}"#), None);
    assert_eq!(tier(ToolName::LaunchApp, r#"{"name":"Calculadora"}"#), None);
}

#[test]
fn a_protected_refusal_is_not_sent() {
    let raw = desktop();
    let platform = Shielded::new(raw.clone(), Exclusions::default());
    let window = platform.windows().unwrap()[0].clone();
    let host = Host::default();
    let context = ToolContext::new(&platform, &host, window, None).unwrap();
    let done = call(ToolName::LaunchApp, r#"{"name":"1Password"}"#)
        .unwrap()
        .execute(&context);
    assert_eq!(done.delivery, Delivery::NotSent);
    assert!(matches!(done.error, Some(ToolError::Platform(_))));
}

#[test]
fn window_control_only_touches_the_window_the_action_was_authorized_for() {
    let other = WindowInfo {
        identity: WindowIdentity {
            id: WindowId(2),
            process_id: 8,
            process_name: "outro.exe".into(),
        },
        title: "Outro".into(),
        bounds: Rect::new(500, 0, 100, 100),
        minimized: false,
    };
    let raw = desktop().with_window(other, Vec::new());
    let done = run(
        &raw,
        ToolName::ControlWindow,
        r#"{"action":"minimize","window":2}"#,
    );
    assert!(
        matches!(done.error, Some(ToolError::WindowChanged)),
        "{done:?}"
    );
    assert_eq!(done.delivery, Delivery::NotSent);
    assert!(raw.calls().is_empty());
    let done = run(
        &raw,
        ToolName::ControlWindow,
        r#"{"action":"minimize","window":1}"#,
    );
    assert_eq!(done.delivery, Delivery::Delivered);
}

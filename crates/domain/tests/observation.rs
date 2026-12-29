//! Árvore de interface, identidade de janela, exclusões e eventos.

#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use vereda_domain::{
    ActionKey, Capability, Delivery, ElementId, ElementState, Evidence, Exclusions, PlanRevision,
    Rect, RiskTier, Role, RunEvent, RunId, SnapshotGeneration, ToolName, TraceRecord, UiNode,
    UiSnapshot, WindowId, WindowIdentity, WindowInfo,
};

fn identity(process: &str) -> WindowIdentity {
    WindowIdentity {
        id: WindowId(7),
        process_id: 100,
        process_name: process.into(),
    }
}

fn snapshot(name: &str, value: Option<&str>, protected: bool) -> UiSnapshot {
    UiSnapshot {
        generation: SnapshotGeneration(1),
        window: WindowInfo {
            identity: identity("editor.exe"),
            title: "Editor".into(),
            bounds: Rect::new(0, 0, 800, 600),
            minimized: false,
        },
        nodes: vec![UiNode {
            id: ElementId::new(3).unwrap(),
            role: Role::TextField,
            name: name.into(),
            value: value.map(Into::into),
            bounds: Rect::new(10, 20, 80, 24),
            state: ElementState {
                enabled: true,
                focused: true,
                protected,
                offscreen: false,
                checked: None,
            },
            capabilities: vec![Capability::SetValue],
        }],
    }
}

#[test]
fn compact_tree_shows_id_role_name_position_and_state() {
    let text = snapshot("Assunto", Some("Olá"), false).render_compact();
    assert_eq!(
        text,
        "window \"Editor\" [editor.exe]\ne3 text_field \"Assunto\" @10,20 80x24 value=\"Olá\" {focused}\n"
    );
}

proptest! {
    #[test]
    fn hostile_element_text_cannot_forge_lines(name in any::<String>(), value in any::<String>()) {
        let text = snapshot(&name, Some(&value), false).render_compact();
        prop_assert_eq!(text.lines().count(), 2);
        let forged = text.contains(['\r', '\u{2028}', '\u{2029}', '\u{0}']);
        prop_assert!(!forged);
    }

    #[test]
    fn protected_values_are_never_rendered(secret in "SEGREDO-[a-z]{8}") {
        let text = snapshot("Senha", Some(&secret), true).render_compact();
        prop_assert!(!text.contains(&secret));
        prop_assert!(text.contains("protected"));
    }
}

#[test]
fn window_identity_fails_closed_on_any_difference() {
    let bound = identity("editor.exe");
    assert!(bound.is_same_window(&bound.clone()));
    let mut reused_handle = bound.clone();
    reused_handle.process_id = 101;
    assert!(!bound.is_same_window(&reused_handle));
    assert!(!bound.is_same_window(&identity("outro.exe")));
    let unknown = WindowIdentity {
        process_name: String::new(),
        ..bound.clone()
    };
    assert!(!unknown.is_same_window(&unknown.clone()));
}

#[test]
fn password_managers_are_excluded_by_default() {
    let exclusions = Exclusions::default();
    for process in [
        "1Password.exe",
        "KeePassXC",
        "Bitwarden.app",
        "Keychain Access",
    ] {
        assert!(exclusions.matches(process), "não excluiu {process}");
    }
    for process in ["notepad.exe", "keepsake.exe", ""] {
        assert!(!exclusions.matches(process), "excluiu {process:?}");
    }
}

#[test]
fn exclusions_accept_extra_apps() {
    let exclusions = Exclusions::empty().with_app("Meu Banco.exe");
    assert!(exclusions.matches("meubanco"));
    assert!(!exclusions.matches("1Password.exe"));
}

#[test]
fn only_harmless_actions_are_retried_after_uncertain_delivery() {
    assert!(Delivery::NotSent.may_auto_retry(RiskTier::Consequential));
    assert!(Delivery::Uncertain.may_auto_retry(RiskTier::ReadOnly));
    assert!(!Delivery::Uncertain.may_auto_retry(RiskTier::Reversible));
    assert!(!Delivery::Uncertain.may_auto_retry(RiskTier::Consequential));
    assert!(!Delivery::Delivered.may_auto_retry(RiskTier::ReadOnly));
}

#[test]
fn trace_records_survive_export_and_reload() {
    let key = ActionKey {
        run: RunId(u128::MAX),
        revision: PlanRevision(2),
        seq: 5,
    };
    let events = [
        RunEvent::ActionProposed {
            key,
            tool: ToolName::Click,
            tier: RiskTier::Reversible,
        },
        RunEvent::ActionFinished {
            key,
            delivery: Delivery::Delivered,
            evidence: Evidence::ElementDisappeared {
                element: ElementId::new(9).unwrap(),
            },
        },
    ];
    for event in events {
        let record = TraceRecord {
            run: key.run,
            sequence: 1,
            at_ms: 42,
            event,
        };
        let json = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<TraceRecord>(&json).unwrap(), record);
    }
}

#[test]
fn only_observed_changes_count_as_evidence() {
    assert!(
        Evidence::PixelsChanged {
            tiles: 3,
            total: 48
        }
        .confirms_change()
    );
    assert!(
        !Evidence::PixelsChanged {
            tiles: 0,
            total: 48
        }
        .confirms_change()
    );
    assert!(!Evidence::NoChange.confirms_change());
}

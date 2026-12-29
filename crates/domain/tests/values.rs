//! Tipos de valor validados: atalhos, segredos, URLs, modelos e ferramentas.

#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use vereda_domain::{
    Hotkey, Key, ModelId, Modifiers, RiskTier, SecretId, SecretString, ToolName, WebUrl,
};

#[test]
fn hotkey_is_canonical_whatever_the_order_or_case() {
    let parsed: Hotkey = "K + Shift + CTRL".parse().unwrap();
    assert_eq!(parsed.to_string(), "ctrl+shift+k");
    assert_eq!(parsed.key(), Key::Char('k'));
}

#[test]
fn hotkey_meta_has_platform_spellings() {
    let meta: Hotkey = "meta+k".parse().unwrap();
    for spelling in ["cmd+k", "win+k", "super+k"] {
        assert_eq!(spelling.parse::<Hotkey>().unwrap(), meta);
    }
}

#[test]
fn hotkey_rejects_malformed_input() {
    for bad in [
        "",
        "ctrl",
        "ctrl+ctrl+k",
        "ctrl+k+j",
        "ctrl+",
        "ctrl+foo",
        "f25",
        "f0",
        "ctrl++k",
    ] {
        assert!(bad.parse::<Hotkey>().is_err(), "aceitou {bad:?}");
    }
}

#[test]
fn hotkey_serializes_as_text_and_validates_on_the_way_in() {
    let esc: Hotkey = serde_json::from_str("\"esc\"").unwrap();
    assert_eq!(serde_json::to_string(&esc).unwrap(), "\"escape\"");
    assert!(serde_json::from_str::<Hotkey>("\"ctrl\"").is_err());
}

fn any_key() -> impl Strategy<Value = Key> {
    prop_oneof![
        "[a-z0-9]".prop_map(|s| Key::Char(s.chars().next().unwrap())),
        (1u8..=24).prop_map(Key::Function),
        Just(Key::Enter),
        Just(Key::Escape),
        Just(Key::Tab),
        Just(Key::Space),
        Just(Key::PageDown),
        Just(Key::Left),
    ]
}

proptest! {
    #[test]
    fn hotkey_round_trips(key in any_key(), ctrl: bool, alt: bool, shift: bool, meta: bool) {
        let hotkey = Hotkey::new(Modifiers { ctrl, alt, shift, meta }, key).unwrap();
        prop_assert_eq!(hotkey.to_string().parse::<Hotkey>().unwrap(), hotkey);
    }

    #[test]
    fn hotkey_parser_never_panics(text in ".{0,40}") {
        let _ = text.parse::<Hotkey>();
    }
}

#[test]
fn secret_never_shows_up_in_debug_output() {
    #[derive(Debug)]
    struct Holder {
        _key: SecretString,
    }
    let holder = Holder {
        _key: SecretString::new("sk-muito-secreto"),
    };
    assert!(!format!("{holder:?} {holder:#?}").contains("muito-secreto"));
    assert_eq!(SecretString::new("abc").expose(), "abc");
}

#[test]
fn secret_id_is_a_namespaced_reference_not_a_key() {
    assert!(SecretId::new("provider.openai.api_key").is_ok());
    for bad in [
        "",
        "sem_ponto",
        "sk-abc.def",
        "Com.Maiuscula",
        ".x",
        "x.",
        "a b.c",
    ] {
        assert!(SecretId::new(bad).is_err(), "aceitou {bad:?}");
    }
    let error = SecretId::new("sk-muito-secreto").unwrap_err().to_string();
    assert!(!error.contains("muito-secreto"));
}

#[test]
fn web_url_only_allows_http_without_credentials() {
    assert!(WebUrl::parse("https://example.com/a?q=1").is_ok());
    assert!(WebUrl::parse("http://localhost:8080").is_ok());
    for bad in [
        "file:///C:/Windows",
        "javascript:alert(1)",
        "https://user:senha@example.com",
        "example.com",
        "",
    ] {
        assert!(WebUrl::parse(bad).is_err(), "aceitou {bad:?}");
    }
}

#[test]
fn model_id_rejects_blank_spaced_or_huge_names() {
    assert!(ModelId::new("vendor/model-1.5:free").is_ok());
    for bad in [String::new(), "a b".into(), "a\nb".into(), "x".repeat(201)] {
        assert!(ModelId::new(bad).is_err());
    }
}

#[test]
fn tool_names_round_trip_and_are_unique() {
    let mut seen = std::collections::HashSet::new();
    for tool in ToolName::ALL {
        assert!(seen.insert(tool.as_str()), "nome repetido {tool:?}");
        assert_eq!(tool.as_str().parse::<ToolName>().unwrap(), *tool);
        let json = serde_json::to_string(tool).unwrap();
        assert_eq!(json, format!("\"{}\"", tool.as_str()));
    }
    assert!("format_disk".parse::<ToolName>().is_err());
}

#[test]
fn risk_tiers_are_ordered_from_safest() {
    assert!(RiskTier::ReadOnly < RiskTier::Reversible);
    assert!(RiskTier::Reversible < RiskTier::Consequential);
}

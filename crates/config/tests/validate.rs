//! Faixas, combinações e privacidade.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use vereda_config::{ApiBaseUrl, Config, LanguageTag, LatencyProfile};
use vereda_domain::{ProviderKind, SecretId};

fn fields(config: &Config) -> Vec<&'static str> {
    config
        .validate()
        .map_or_else(|v| v.0.iter().map(|x| x.field).collect(), |()| Vec::new())
}

#[test]
fn defaults_are_valid_private_and_pick_no_provider() {
    let config = Config::default();
    assert_eq!(fields(&config), Vec::<&str>::new());
    assert_eq!(config.provider.kind, None);
    assert!(!config.privacy.send_screenshots);
    assert!(config.privacy.exclusions().matches("1Password.exe"));
    assert_eq!(config.hotkeys.stop.to_string(), "escape");
}

#[test]
fn every_problem_is_reported_at_once() {
    let mut config = Config::default();
    config.languages.clear();
    config.hotkeys.talk = "k".parse().unwrap();
    config.limits.max_steps = Some(0);
    config.limits.stall_turns = 11;
    config.speech.model_dir = Some("modelos".into());
    config.privacy.excluded_apps = vec!["  ".into()];
    assert_eq!(
        fields(&config),
        [
            "languages",
            "hotkeys.talk",
            "limits.max_steps",
            "limits.stall_turns",
            "speech.model_dir",
            "privacy.excluded_apps",
        ]
    );
}

#[test]
fn talk_and_stop_cannot_share_a_shortcut() {
    let mut config = Config::default();
    config.hotkeys.stop = config.hotkeys.talk;
    assert_eq!(fields(&config), ["hotkeys.stop"]);
}

#[test]
fn api_settings_only_make_sense_for_api_providers() {
    let mut config = Config::default();
    config.provider.base_url = Some(ApiBaseUrl::parse("https://api.example.com/v1").unwrap());
    config.provider.api_key_ref = Some(SecretId::new("provider.api_key").unwrap());
    for kind in [None, Some(ProviderKind::Codex)] {
        config.provider.kind = kind;
        assert_eq!(
            fields(&config),
            ["provider.base_url", "provider.api_key_ref"]
        );
    }
    config.provider.kind = Some(ProviderKind::OpenAiCompatible);
    assert_eq!(fields(&config), Vec::<&str>::new());
}

#[test]
fn api_endpoints_must_be_https_unless_they_are_this_machine() {
    for good in [
        "https://api.example.com/v1",
        "http://localhost:11434/v1",
        "http://127.0.0.1:8000",
        "http://[::1]:8000",
    ] {
        assert!(ApiBaseUrl::parse(good).is_ok(), "recusou {good}");
    }
    for bad in [
        "http://api.example.com",
        "http://localhost.evil.com",
        "https://user:pass@example.com",
        "https://example.com/?key=abc",
        "https://example.com/#x",
        "ftp://example.com",
    ] {
        assert!(ApiBaseUrl::parse(bad).is_err(), "aceitou {bad}");
    }
}

#[test]
fn language_tags_are_language_dash_region() {
    assert!(LanguageTag::new("pt-BR").is_ok());
    assert!(LanguageTag::new("en-US").is_ok());
    for bad in ["pt", "PT-br", "pt_BR", "português", ""] {
        assert!(LanguageTag::new(bad).is_err(), "aceitou {bad:?}");
    }
}

#[test]
fn latency_profiles_get_slower_and_more_careful() {
    let [instant, balanced, careful] = [
        LatencyProfile::Instant,
        LatencyProfile::Balanced,
        LatencyProfile::Careful,
    ]
    .map(LatencyProfile::timings);
    assert_eq!(instant.cursor_glide, Duration::ZERO);
    assert!(instant.settle_quiet < balanced.settle_quiet);
    assert!(balanced.settle_quiet < careful.settle_quiet);
    assert_eq!(balanced.slow_model_notice, Duration::from_secs(6));
    for timings in [instant, balanced, careful] {
        assert!(timings.settle_quiet < timings.settle_timeout);
        assert!(timings.slow_model_notice < timings.model_timeout);
    }
}

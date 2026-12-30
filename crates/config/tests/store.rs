//! Carregar e salvar sem nunca destruir o que o usuário tinha.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use serde_json::{Map, Value};
use tempfile::TempDir;
use vereda_config::{
    Config, ConfigError, ConfigStore, Face, Migration, Mode, Motion, Origin, SCHEMA_VERSION, Theme,
};

fn workspace() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    (dir, path)
}

fn files_in(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn missing_file_gives_defaults_without_creating_anything() {
    let (dir, path) = workspace();
    let loaded = ConfigStore::new(path).load().unwrap();
    assert_eq!(loaded.origin, Origin::Defaults);
    assert_eq!(loaded.config, Config::default());
    assert!(files_in(&dir).is_empty());
}

#[test]
fn saved_config_loads_back_identically() {
    let (dir, path) = workspace();
    let store = ConfigStore::new(path.clone());
    let mut config = Config::default();
    config.interface.theme = Theme::Dark;
    store.save(&config).unwrap();
    store.save(&config).unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.origin, Origin::File);
    assert_eq!(loaded.config, config);
    assert_eq!(files_in(&dir), ["config.json"]);
}

#[test]
fn unreadable_files_are_reported_and_left_untouched() {
    let future = format!("{{\"schema_version\": {}}}", SCHEMA_VERSION + 1);
    let cases = [
        "{ isto não é json".to_string(),
        "[]".to_string(),
        "{\"interface\": {}}".to_string(),
        "{\"schema_version\": 1, \"campo_novo\": true}".to_string(),
        "{\"schema_version\": 1, \"latency\": \"instant\", \"latency\": \"careful\"}".to_string(),
        future,
    ];
    for original in cases {
        let (dir, path) = workspace();
        fs::write(&path, &original).unwrap();
        let store = ConfigStore::new(path.clone());
        assert!(store.load().is_err(), "carregou {original}");
        assert!(
            store.save(&Config::default()).is_err(),
            "sobrescreveu {original}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert_eq!(files_in(&dir), ["config.json"]);
    }
}

#[test]
fn future_and_unversioned_files_have_their_own_errors() {
    let (_dir, path) = workspace();
    fs::write(&path, "{\"schema_version\": 99}").unwrap();
    let error = ConfigStore::new(path.clone()).load().unwrap_err();
    assert!(matches!(
        error,
        ConfigError::FutureVersion { found: 99, .. }
    ));
    fs::write(&path, "{}").unwrap();
    let error = ConfigStore::new(path).load().unwrap_err();
    assert!(matches!(error, ConfigError::MissingVersion { .. }));
}

#[test]
fn reset_keeps_a_copy_of_whatever_was_there() {
    let (_dir, path) = workspace();
    fs::write(&path, "{ quebrado").unwrap();
    let store = ConfigStore::new(path);
    let backup = store.reset(&Config::default()).unwrap().unwrap();
    assert_eq!(fs::read_to_string(backup).unwrap(), "{ quebrado");
    assert_eq!(store.load().unwrap().config, Config::default());
}

fn rename_dark_mode(doc: &mut Map<String, Value>) -> Result<(), &'static str> {
    let dark = doc.remove("dark_mode").and_then(|v| v.as_bool());
    let theme = if dark == Some(true) { "dark" } else { "system" };
    doc.insert("interface".into(), serde_json::json!({ "theme": theme }));
    Ok(())
}

fn refuse(_: &mut Map<String, Value>) -> Result<(), &'static str> {
    Err("não dá")
}

fn break_limits(doc: &mut Map<String, Value>) -> Result<(), &'static str> {
    doc.insert("limits".into(), serde_json::json!({ "stall_turns": 0 }));
    Ok(())
}

const OLD: &str = "{\"schema_version\": 0, \"dark_mode\": true}";
const UPGRADE: &[Migration] = &[Migration {
    from: 0,
    apply: rename_dark_mode,
}];

#[test]
fn migration_backs_up_first_and_runs_only_once() {
    let (dir, path) = workspace();
    fs::write(&path, OLD).unwrap();
    let store = ConfigStore::with_migrations(path.clone(), UPGRADE);

    let loaded = store.load().unwrap();
    let Origin::Migrated { from: 0, backup } = loaded.origin else {
        panic!("esperava migração, veio {:?}", loaded.origin);
    };
    assert_eq!(fs::read_to_string(backup).unwrap(), OLD);
    assert_eq!(loaded.config.interface.theme, Theme::Dark);

    let again = store.load().unwrap();
    assert_eq!(again.origin, Origin::File);
    assert_eq!(again.config, loaded.config);
    assert_eq!(files_in(&dir), ["config.json", "config.json.v0.bak"]);
}

#[test]
fn migration_never_overwrites_an_older_backup() {
    let (dir, path) = workspace();
    let store = ConfigStore::with_migrations(path.clone(), UPGRADE);
    for _ in 0..2 {
        fs::write(&path, OLD).unwrap();
        store.load().unwrap();
    }
    assert_eq!(
        files_in(&dir),
        ["config.json", "config.json.v0.1.bak", "config.json.v0.bak"]
    );
}

#[test]
fn failed_or_invalid_migration_leaves_the_original() {
    const CHAINS: &[&[Migration]] = &[
        &[Migration {
            from: 0,
            apply: refuse,
        }],
        &[Migration {
            from: 0,
            apply: break_limits,
        }],
        &[],
    ];
    for chain in CHAINS {
        let (_dir, path) = workspace();
        let original = "{\"schema_version\": 0}";
        fs::write(&path, original).unwrap();
        assert!(
            ConfigStore::with_migrations(path.clone(), chain)
                .load()
                .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
}

#[test]
fn a_pasted_api_key_is_rejected_and_never_echoed() {
    let cases = [
        r#"{"schema_version":1,"provider":{"kind":"anthropic","api_key_ref":"sk-supersecreto"}}"#,
        r#"{"schema_version":1,"provider":{"kind":"anthropic","api_key":"sk-supersecreto"}}"#,
        r#"{"schema_version":1,"interface":{"theme":"sk-supersecreto"}}"#,
        r#"{"schema_version":1,"limits":{"stall_turns":"sk-supersecreto"}}"#,
        r#"{"schema_version":"sk-supersecreto"}"#,
    ];
    for text in cases {
        let (_dir, path) = workspace();
        fs::write(&path, text).unwrap();
        let error = ConfigStore::new(path).load().unwrap_err();
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains("supersecreto"), "vazou em: {shown}");
    }
}

#[test]
fn invalid_values_are_not_written() {
    let (dir, path) = workspace();
    let mut config = Config::default();
    config.limits.stall_turns = 0;
    let error = ConfigStore::new(path).save(&config).unwrap_err();
    assert!(matches!(error, ConfigError::Invalid(_)));
    assert!(files_in(&dir).is_empty());
}

/// A janela recebe a aparência por estes nomes, e a configuração a grava pelo outro caminho.
#[test]
fn os_nomes_da_aparencia_sao_os_mesmos_nos_dois_lados() {
    for face in Face::ALL {
        assert_eq!(serde_json::to_value(face).unwrap(), face.id());
    }
    for mode in Mode::ALL {
        assert_eq!(serde_json::to_value(mode).unwrap(), mode.id());
    }
    for motion in Motion::ALL {
        assert_eq!(serde_json::to_value(motion).unwrap(), motion.id());
    }
    assert_eq!(Config::default().interface.face, Face::Vereda);
}

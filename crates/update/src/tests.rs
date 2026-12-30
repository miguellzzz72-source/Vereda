use std::collections::HashMap;

use super::*;

const INSTALLER: &str = "Vereda_0.2.0_x64-setup.exe";
const BASE: &str = "https://github.com/dono/projeto/releases/download/v0.2.0/";

struct Web(HashMap<String, Vec<u8>>);

impl Web {
    /// Uma publicação correta, que cada teste estraga de um jeito.
    fn new() -> Self {
        let sum = "a".repeat(64);
        let mut web = Self(HashMap::new());
        web.publish(&serde_json::json!({
            "tag_name": "v0.2.0",
            "body": "Novidades",
            "assets": [
                asset(INSTALLER, &format!("sha256:{sum}")),
                asset("SHA256SUMS", "sha256:0"),
            ],
        }));
        web.sums(&format!("{sum} *{INSTALLER}\n"));
        web
    }

    fn publish(&mut self, release: &serde_json::Value) {
        let url = "https://api.github.com/repos/dono/projeto/releases/latest";
        self.0.insert(url.into(), release.to_string().into_bytes());
    }

    fn sums(&mut self, text: &str) {
        self.0.insert(format!("{BASE}SHA256SUMS"), text.into());
    }

    fn change(&mut self, change: impl FnOnce(&mut serde_json::Value)) {
        let url = "https://api.github.com/repos/dono/projeto/releases/latest";
        let mut release = serde_json::from_slice(&self.0[url]).unwrap();
        change(&mut release);
        self.publish(&release);
    }

    fn check(&self) -> Result<Option<Update>, UpdateError> {
        let current = "0.1.9".parse().unwrap();
        let updater = Updater::new("dono/projeto", current, "-setup.exe", Path::new("x"));
        updater.check_with(|url| Ok(self.0.get(url).cloned()))
    }

    fn refusal(&self) -> &'static str {
        match self.check() {
            Err(UpdateError::Refused { why, .. }) => why,
            other => panic!("deveria recusar: {other:?}"),
        }
    }
}

fn asset(name: &str, digest: &str) -> serde_json::Value {
    let url = format!("{BASE}{name}");
    serde_json::json!({ "name": name, "size": 9, "browser_download_url": url, "digest": digest })
}

#[test]
fn oferece_a_versao_mais_nova_com_o_instalador_deste_sistema() {
    let update = Web::new().check().unwrap().unwrap();
    assert_eq!(update.version.to_string(), "0.2.0");
    assert_eq!(update.notes, "Novidades");
}

#[test]
fn nao_volta_atras_nem_oferece_versao_de_teste() {
    for (field, value) in [
        ("tag_name", serde_json::json!("v0.1.9")),
        ("tag_name", serde_json::json!("v0.1.0")),
        ("tag_name", serde_json::json!("v0.2.0-beta")),
        ("tag_name", serde_json::json!("0.2.0")),
        ("prerelease", serde_json::json!(true)),
        ("draft", serde_json::json!(true)),
    ] {
        let mut web = Web::new();
        web.change(|release| release[field] = value.clone());
        assert_eq!(web.check().unwrap(), None, "{field}={value}");
    }
    assert_eq!(Web(HashMap::new()).check().unwrap(), None, "nada publicado");
}

#[test]
fn recusa_um_instalador_de_outro_lugar() {
    for url in [
        "https://exemplo.com/Vereda_0.2.0_x64-setup.exe",
        "https://github.com/outro/projeto/releases/download/v0.2.0/Vereda_0.2.0_x64-setup.exe",
        "http://github.com/dono/projeto/releases/download/v0.2.0/Vereda_0.2.0_x64-setup.exe",
        "https://github.com/dono/projeto/releases/download/v0.2.0/../v9/Vereda_0.2.0_x64-setup.exe",
    ] {
        let mut web = Web::new();
        web.change(|release| release["assets"][0]["browser_download_url"] = url.into());
        assert_eq!(
            web.refusal(),
            "não tem instalador para este sistema",
            "{url}"
        );
    }
}

#[test]
fn recusa_quando_as_somas_faltam_ou_nao_batem() {
    let mut web = Web::new();
    web.change(|release| release["assets"][0]["digest"] = "sha256:bbb".into());
    assert_eq!(
        web.refusal(),
        "o GitHub calculou outra soma para o instalador"
    );

    let sum = "a".repeat(64);
    let twice = format!("{sum}  {INSTALLER}\n{sum}  {INSTALLER}\n");
    for sums in ["", "abc  Vereda_0.2.0_x64-setup.exe", "\u{0}", &twice] {
        let mut web = Web::new();
        web.sums(sums);
        assert_eq!(web.refusal(), "o instalador não está nas somas", "{sums:?}");
    }

    let mut web = Web::new();
    web.change(|release| {
        release["assets"].as_array_mut().unwrap().pop();
    });
    assert_eq!(web.refusal(), "não traz as somas de verificação");
}

#[test]
fn recusa_dois_instaladores_e_uma_resposta_sem_sentido() {
    let mut web = Web::new();
    web.change(|release| {
        let again = release["assets"][0].clone();
        release["assets"].as_array_mut().unwrap().push(again);
    });
    assert_eq!(web.refusal(), "não tem instalador para este sistema");
    web.publish(&serde_json::json!([]));
    assert!(matches!(web.check(), Err(UpdateError::Answer(_))));
}

#[test]
fn compara_versoes_por_numero_e_nao_por_letra() {
    let version = |text: &str| text.parse::<Version>();
    assert!(version("0.10.0").unwrap() > version("0.9.9").unwrap());
    for bad in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "1.2.x",
        "1..3",
        "+1.2.3",
        "1.2.99999999999",
    ] {
        assert!(version(bad).is_err(), "aceitou {bad:?}");
    }
}

#[test]
fn a_limpeza_so_apaga_instaladores() {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str| std::fs::write(folder.path().join(name), "x").unwrap();
    write("vereda-0.2.0-setup.exe");
    write("outra-coisa.txt");
    let current = "0.2.0".parse().unwrap();
    Updater::new("d/p", current, "-setup.exe", folder.path()).clean();
    let left: Vec<_> = std::fs::read_dir(folder.path())
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].file_name(), "outra-coisa.txt");
}

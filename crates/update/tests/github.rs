//! A versão publicada de verdade, achada, baixada e conferida como o app faz.
//!
//! `cargo test -p vereda-update --test github -- --ignored`

#![allow(clippy::unwrap_used)]

use std::sync::atomic::AtomicBool;

use vereda_update::{Updater, Version};

const REPOSITORY: &str = "miguellzzz72-source/Vereda";

fn updater(current: &str, folder: &std::path::Path) -> Updater {
    let current: Version = current.parse().unwrap();
    Updater::new(REPOSITORY, current, "-setup.exe", folder)
}

#[test]
#[ignore = "usa a internet e baixa uns 10 MB"]
fn uma_versao_antiga_acha_e_baixa_a_publicada() {
    let folder = tempfile::tempdir().unwrap();
    let old = updater("0.0.1", folder.path());
    let update = old.check().unwrap().unwrap();
    // `download` só dá certo se o tamanho e o SHA-256 baterem.
    old.download(&update, &AtomicBool::new(false), |_| {})
        .unwrap();
    println!("achou e baixou a {}", update.version);

    // Quem já está nela não recebe oferta nenhuma.
    let same = updater(&update.version.to_string(), folder.path());
    assert_eq!(same.check().unwrap(), None);
}

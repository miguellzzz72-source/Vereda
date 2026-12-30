//! Baixa a biblioteca de voz que o projeto precisa para compilar, conferindo o SHA-256.
//!
//! Rode uma vez, na pasta do projeto: `cargo run -p vereda-download --bin preparar-voz`.
//! O modelo de voz é outra coisa: quem o baixa é o próprio app, em Ajustes.

use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use vereda_download::{Bundle, DownloadError};

#[cfg(windows)]
const MANIFEST: &str = include_str!("../../sherpa-onnx-windows.json");
#[cfg(target_os = "linux")]
const MANIFEST: &str = include_str!("../../sherpa-onnx-linux.json");

fn prepare() -> Result<(), DownloadError> {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let bundle = Bundle::new(MANIFEST, &project.join("third-party"))?;
    let never = AtomicBool::new(false);
    // Uma pasta com o pacote já baixado dispensa a internet.
    match std::env::args_os().nth(1) {
        Some(packages) => bundle.install_from(Path::new(&packages), &never)?,
        None => bundle.install(&never, |_| {})?,
    }
    println!("Pronto: {}", bundle.folder().display());
    Ok(())
}

fn main() -> ExitCode {
    match prepare() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

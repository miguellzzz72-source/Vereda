//! Põe as DLLs de voz ao lado dos executáveis de teste.
//!
//! O Windows procura primeiro na pasta do programa e depois na do sistema, onde há uma
//! `onnxruntime.dll` antiga. O pacote da biblioteca cuida só da pasta principal.

use std::error::Error;
use std::path::Path;
use std::{env, fs};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-env-changed=SHERPA_ONNX_LIB_DIR");
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }
    let library = env::var("SHERPA_ONNX_LIB_DIR")?;
    println!("cargo:rerun-if-changed={library}");
    let out = env::var("OUT_DIR")?;
    let profile = Path::new(&out)
        .ancestors()
        .nth(3)
        .ok_or("pasta de saída inesperada")?;
    for name in ["onnxruntime.dll", "sherpa-onnx-c-api.dll"] {
        fs::copy(
            Path::new(&library).join(name),
            profile.join("deps").join(name),
        )
        .map_err(|e| {
            format!("{name}: {e}. Rode `cargo run -p vereda-download --bin preparar-voz`")
        })?;
    }
    Ok(())
}

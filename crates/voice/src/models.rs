//! Onde ficam os modelos da voz. Quem baixa e confere é `vereda-download`.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use vereda_download::{Bundle, DownloadError, Progress};

const MANIFEST: &str = include_str!("../models.json");
pub(crate) const DETECTOR: &str = "silero_vad.int8.onnx";

#[derive(Debug, Clone)]
pub struct ModelStore(Bundle);

impl ModelStore {
    /// `base` é a pasta de modelos; cada modelo tem a sua dentro dela.
    pub fn new(base: &Path) -> Result<Self, DownloadError> {
        Bundle::new(MANIFEST, base).map(Self)
    }

    /// A pasta de dados do app nesta máquina, fora do perfil que se sincroniza.
    pub fn default_folder() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let base = local.or_else(|| {
            let home = PathBuf::from(std::env::var_os("HOME")?);
            Some(home.join(".local").join("share"))
        })?;
        Some(base.join("Vereda").join("modelos"))
    }

    pub fn folder(&self) -> &Path {
        self.0.folder()
    }

    pub fn download_size(&self) -> u64 {
        self.0.download_size()
    }

    pub fn is_installed(&self) -> bool {
        self.0.is_installed()
    }

    pub(crate) fn verified(&self, name: &str) -> Result<PathBuf, DownloadError> {
        self.0.verified(name)
    }

    /// Bloqueia por minutos: chame de uma thread própria.
    pub fn install(
        &self,
        cancel: &AtomicBool,
        progress: impl FnMut(Progress),
    ) -> Result<(), DownloadError> {
        self.0.install(cancel, progress)
    }

    /// Instala a partir de pacotes que já estão no disco.
    pub fn install_from(&self, packages: &Path, cancel: &AtomicBool) -> Result<(), DownloadError> {
        self.0.install_from(packages, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lista_de_modelos_e_valida_e_traz_o_detector() {
        let store = ModelStore::new(Path::new("x")).unwrap();
        assert!(store.download_size() > 400_000_000);
        assert!(MANIFEST.contains(DETECTOR));
        assert!(!store.is_installed());
    }
}

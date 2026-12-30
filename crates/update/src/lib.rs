//! Procura uma versão nova no GitHub Releases, baixa e confere.
//!
//! Nada sobre a pessoa ou o computador vai no pedido. O instalador só é aceito se vier
//! da própria versão publicada, for mais novo que o app e tiver o tamanho e o SHA-256
//! que ela anuncia, no arquivo `SHA256SUMS` e na conta que o próprio GitHub faz.

mod release;
mod system;
mod version;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use vereda_download::{Download, DownloadError, Progress, get};

use release::Release;
pub use system::installer_suffix;
pub use version::Version;

/// Maior que qualquer resposta legítima, pequeno para a memória.
const ANSWER_LIMIT: u64 = 2 << 20;
const SUMS: &str = "SHA256SUMS";

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error(transparent)]
    Download(#[from] DownloadError),
    #[error("a resposta do GitHub veio em um formato inesperado")]
    Answer(#[from] serde_json::Error),
    #[error("a versão {version} não pode ser usada: {why}")]
    Refused { version: String, why: &'static str },
    #[error("o instalador não abriu: {0}")]
    Installer(std::io::Error),
}

/// Uma versão nova, com o instalador deste sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    pub notes: String,
    package: Download,
}

/// Quem procura atualizações de um repositório.
#[derive(Debug, Clone)]
pub struct Updater {
    /// `dono/projeto` no GitHub.
    repository: String,
    current: Version,
    /// Como termina o nome do instalador deste sistema.
    suffix: String,
    folder: PathBuf,
}

impl Updater {
    pub fn new(repository: &str, current: Version, suffix: &str, folder: &Path) -> Self {
        Self {
            repository: repository.to_owned(),
            current,
            suffix: suffix.to_owned(),
            folder: folder.to_owned(),
        }
    }

    /// `None` quando não há versão mais nova. Bloqueia durante a consulta.
    pub fn check(&self) -> Result<Option<Update>, UpdateError> {
        self.check_with(|url| get(url, ANSWER_LIMIT))
    }

    fn check_with(
        &self,
        get: impl Fn(&str) -> Result<Option<Vec<u8>>, DownloadError>,
    ) -> Result<Option<Update>, UpdateError> {
        let latest = format!(
            "https://api.github.com/repos/{}/releases/latest",
            self.repository
        );
        // Um projeto sem versão publicada responde "não existe".
        let Some(answer) = get(&latest)? else {
            return Ok(None);
        };
        let release: Release = serde_json::from_slice(&answer)?;
        let Some(version) = release.newer_than(self.current) else {
            return Ok(None);
        };
        let refused = |why| UpdateError::Refused {
            version: version.to_string(),
            why,
        };
        // Só vale o que está dentro da própria versão, neste repositório.
        let base = format!(
            "https://github.com/{}/releases/download/{}/",
            self.repository, release.tag_name
        );
        let sums = release.asset(|name| name == SUMS, &base);
        let sums = sums.ok_or_else(|| refused("não traz as somas de verificação"))?;
        let installer = release.asset(|name| name.ends_with(&self.suffix), &base);
        let installer = installer.ok_or_else(|| refused("não tem instalador para este sistema"))?;
        let listed = get(&sums.browser_download_url)?;
        let listed = listed.ok_or_else(|| refused("não traz as somas de verificação"))?;
        let sha256 = release::sum_of(&listed, &installer.name);
        let sha256 = sha256.ok_or_else(|| refused("o instalador não está nas somas"))?;
        if !installer.agrees_with(&sha256) {
            return Err(refused("o GitHub calculou outra soma para o instalador"));
        }
        Ok(Some(Update {
            version,
            notes: release.body.clone().unwrap_or_default(),
            package: Download::new(&installer.browser_download_url, installer.size, &sha256),
        }))
    }

    /// Baixa e confere o instalador. Continua um download interrompido.
    pub fn download(
        &self,
        update: &Update,
        cancel: &AtomicBool,
        progress: impl FnMut(Progress),
    ) -> Result<(), UpdateError> {
        let path = self.path(update);
        Ok(update.package.fetch(&path, cancel, progress)?)
    }

    /// Abre o instalador já baixado, conferindo-o de novo: entre baixar e instalar podem
    /// passar dias. Se der certo, encerre o app para ele poder ser trocado.
    pub fn install(&self, update: &Update) -> Result<(), UpdateError> {
        let path = self.path(update);
        update.package.verify(&path)?;
        system::open(&path).map_err(UpdateError::Installer)
    }

    /// Apaga instaladores que já serviram.
    pub fn clean(&self) {
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return;
        };
        for path in entries.flatten().map(|e| e.path()) {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.ends_with(&self.suffix) {
                // Se o instalador ainda estiver aberto, fica para a próxima vez.
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn path(&self, update: &Update) -> PathBuf {
        // O nome não vem da internet.
        let name = format!("vereda-{}{}", update.version, self.suffix);
        self.folder.join(name)
    }
}

#[cfg(test)]
mod tests;

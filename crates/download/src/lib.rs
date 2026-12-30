//! Baixa arquivos de tamanho e SHA-256 conhecidos, confere e guarda.
//!
//! O manifesto vem dentro do programa. O que não bater com ele não é usado, venha da
//! internet ou do disco.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bzip2::read::BzDecoder;
use reqwest::StatusCode;
use reqwest::blocking::Client;
use reqwest::header::RANGE;
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("Os arquivos ainda não foram baixados.")]
    NotInstalled,
    #[error("O arquivo {0} está diferente do original. Baixe de novo.")]
    Corrupted(String),
    #[error("O download não terminou: {0}")]
    Interrupted(String),
    #[error("Download cancelado.")]
    Cancelled,
    #[error("Não consegui usar o arquivo {path}: {source}")]
    Disk { path: PathBuf, source: io::Error },
    #[error("Lista de arquivos inválida: {0}")]
    Manifest(#[from] serde_json::Error),
}

impl DownloadError {
    fn disk(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |source| Self::Disk { path, source }
    }
}

/// Sem um byte novo por este tempo, a conexão caiu.
const STALLED: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    downloads: Vec<Download>,
    files: Vec<Expected>,
}

/// Um arquivo na internet, com o tamanho e o SHA-256 que ele precisa ter.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Download {
    url: String,
    bytes: u64,
    sha256: String,
    /// É um pacote com vários arquivos, e não o próprio arquivo.
    packed: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    name: String,
    /// Onde está dentro do pacote, sem a pasta de cima. Sem valor, é o próprio nome.
    path: Option<String>,
    bytes: u64,
    sha256: String,
}

impl Download {
    pub fn new(url: &str, bytes: u64, sha256: &str) -> Self {
        Self {
            url: url.to_owned(),
            bytes,
            sha256: sha256.to_ascii_lowercase(),
            packed: false,
        }
    }

    /// Baixa para `to` e confere. O pedaço que já está lá é aproveitado.
    pub fn fetch(
        &self,
        to: &Path,
        cancel: &AtomicBool,
        mut progress: impl FnMut(Progress),
    ) -> Result<(), DownloadError> {
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder).map_err(DownloadError::disk(folder))?;
        }
        let total = self.bytes;
        fetch(self, to, cancel, |done| {
            progress(Progress::Downloading { done, total });
        })
    }

    /// Confere um arquivo que já está no disco.
    pub fn verify(&self, path: &Path) -> Result<(), DownloadError> {
        check(path, self.bytes, &self.sha256)
    }

    fn file_name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or(&self.url)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Downloading {
        done: u64,
        total: u64,
    },
    /// Conferindo e abrindo o que foi baixado.
    Preparing,
}

/// Um conjunto de arquivos e a pasta em que ele fica nesta máquina.
#[derive(Debug, Clone)]
pub struct Bundle {
    folder: PathBuf,
    manifest: Manifest,
}

impl Bundle {
    /// O conjunto ganha uma pasta com o nome dele dentro de `base`.
    pub fn new(manifest: &str, base: &Path) -> Result<Self, DownloadError> {
        let manifest: Manifest = serde_json::from_str(manifest)?;
        Ok(Self {
            folder: base.join(&manifest.name),
            manifest,
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Quanto será baixado, em bytes.
    pub fn download_size(&self) -> u64 {
        self.manifest.downloads.iter().map(|d| d.bytes).sum()
    }

    /// Uma olhada rápida, pelo tamanho. O conteúdo é conferido ao carregar.
    pub fn is_installed(&self) -> bool {
        self.manifest.files.iter().all(|file| {
            fs::metadata(self.folder.join(&file.name)).is_ok_and(|m| m.len() == file.bytes)
        })
    }

    /// O caminho de um arquivo, depois de conferir o conteúdo.
    pub fn verified(&self, name: &str) -> Result<PathBuf, DownloadError> {
        let file = self.manifest.files.iter().find(|f| f.name == name);
        let file = file.ok_or(DownloadError::NotInstalled)?;
        let path = self.folder.join(name);
        check(&path, file.bytes, &file.sha256)?;
        Ok(path)
    }

    /// Baixa o que falta e instala. Retoma um download interrompido.
    ///
    /// Bloqueia por minutos: chame de uma thread própria.
    pub fn install(
        &self,
        cancel: &AtomicBool,
        mut progress: impl FnMut(Progress),
    ) -> Result<(), DownloadError> {
        let staging = self.folder.join("baixando");
        fs::create_dir_all(&staging).map_err(DownloadError::disk(&staging))?;
        let total = self.download_size();
        let mut before = 0;
        for download in &self.manifest.downloads {
            let to = staging.join(download.file_name());
            fetch(download, &to, cancel, |done| {
                progress(Progress::Downloading {
                    done: before + done,
                    total,
                });
            })?;
            before += download.bytes;
        }
        progress(Progress::Preparing);
        self.install_from(&staging, cancel)?;
        // Só os pacotes que este programa baixou; a sobra é só espaço ocupado.
        for download in &self.manifest.downloads {
            let _ = fs::remove_file(staging.join(download.file_name()));
        }
        let _ = fs::remove_dir(&staging);
        Ok(())
    }

    /// Instala a partir de pacotes que já estão no disco.
    pub fn install_from(&self, packages: &Path, cancel: &AtomicBool) -> Result<(), DownloadError> {
        fs::create_dir_all(&self.folder).map_err(DownloadError::disk(&self.folder))?;
        for download in &self.manifest.downloads {
            let path = packages.join(download.file_name());
            let file = File::open(&path).map_err(DownloadError::disk(&path))?;
            if download.packed {
                self.unpack(BzDecoder::new(BufReader::new(file)), cancel)?;
            } else {
                self.place(download.file_name(), file, cancel)?;
            }
        }
        if self.is_installed() {
            Ok(())
        } else {
            Err(DownloadError::NotInstalled)
        }
    }

    /// Tira do pacote só os arquivos esperados. O nome gravado vem do programa, nunca
    /// do pacote.
    fn unpack(&self, packed: impl Read, cancel: &AtomicBool) -> Result<(), DownloadError> {
        let broken = |e: io::Error| DownloadError::Interrupted(format!("pacote ilegível ({e})"));
        let mut archive = tar::Archive::new(packed);
        for entry in archive.entries().map_err(broken)? {
            let entry = entry.map_err(broken)?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let path = entry.path().map_err(broken)?.into_owned();
            // Todo pacote tem uma pasta de cima com o nome da versão.
            let inside: PathBuf = path.components().skip(1).collect();
            let mut files = self.manifest.files.iter();
            let wanted = files.find(|f| inside == Path::new(f.path.as_ref().unwrap_or(&f.name)));
            if let Some(file) = wanted {
                self.place(&file.name, entry, cancel)?;
            }
        }
        Ok(())
    }

    /// Grava ao lado, confere e só então troca de nome.
    fn place(&self, name: &str, from: impl Read, cancel: &AtomicBool) -> Result<(), DownloadError> {
        let file = self.manifest.files.iter().find(|f| f.name == name);
        let file = file.ok_or_else(|| DownloadError::Corrupted(name.to_owned()))?;
        let partial = self.folder.join(format!("{name}.parcial"));
        let path = self.folder.join(name);
        let mut out = File::create(&partial).map_err(DownloadError::disk(&partial))?;
        // Um byte a mais já basta para saber que não é o arquivo certo.
        let copied = copy(from, &mut out, file.bytes + 1, |_| stop_if(cancel));
        let copied = copied.and_then(|c| out.sync_all().map(|()| c));
        drop(out);
        let result = match copied {
            Ok((bytes, digest)) if bytes == file.bytes && digest == file.sha256 => {
                fs::rename(&partial, &path).map_err(DownloadError::disk(&path))
            }
            Ok(_) => Err(DownloadError::Corrupted(name.to_owned())),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                Err(DownloadError::Cancelled)
            }
            Err(error) => Err(DownloadError::disk(&partial)(error)),
        };
        if result.is_err() {
            let _ = fs::remove_file(&partial);
        }
        result
    }
}

fn check(path: &Path, bytes: u64, sha256: &str) -> Result<(), DownloadError> {
    let reader = File::open(path).map_err(|_| DownloadError::NotInstalled)?;
    let read = copy(reader, &mut io::sink(), bytes + 1, |_| Ok(()));
    let (found, digest) = read.map_err(DownloadError::disk(path))?;
    if found == bytes && digest == sha256 {
        return Ok(());
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Err(DownloadError::Corrupted(name.into_owned()))
}

fn client(url: &str) -> Result<Client, DownloadError> {
    Client::builder()
        // Um redirecionamento não pode sair do https.
        .https_only(url.starts_with("https:"))
        .user_agent("vereda")
        .connect_timeout(Duration::from_secs(20))
        .timeout(STALLED)
        .build()
        .map_err(failed)
}

fn failed(error: reqwest::Error) -> DownloadError {
    DownloadError::Interrupted(error.without_url().to_string())
}

/// Uma resposta pequena, até `limit` bytes. `None` se o endereço não existe.
pub fn get(url: &str, limit: u64) -> Result<Option<Vec<u8>>, DownloadError> {
    let response = client(url)?.get(url).send().map_err(failed)?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response.error_for_status().map_err(failed)?;
    let mut body = Vec::new();
    let read = response.take(limit + 1).read_to_end(&mut body);
    read.map_err(|_| DownloadError::Interrupted("a conexão caiu".into()))?;
    if body.len() as u64 > limit {
        return Err(DownloadError::Interrupted("resposta grande demais".into()));
    }
    Ok(Some(body))
}

fn stop_if(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::SeqCst) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn hex(hasher: Sha256) -> String {
    hasher.finalize().iter().fold(String::new(), |mut out, b| {
        // Escrever numa `String` não falha.
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Copia até `limit` bytes, calculando o SHA-256 do que passou.
fn copy(
    from: impl Read,
    to: &mut impl Write,
    limit: u64,
    mut step: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<(u64, String)> {
    let mut from = from.take(limit);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 18];
    let mut total = 0;
    loop {
        let read = from.read(&mut buffer)?;
        if read == 0 {
            return Ok((total, hex(hasher)));
        }
        hasher.update(&buffer[..read]);
        to.write_all(&buffer[..read])?;
        total += read as u64;
        step(total)?;
    }
}

/// Baixa um arquivo e confere. O pedaço que já está no disco é aproveitado.
fn fetch(
    download: &Download,
    to: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<(), DownloadError> {
    let mut have = fs::metadata(to).map_or(0, |m| m.len());
    if have > download.bytes {
        have = 0;
    }
    if have < download.bytes {
        let mut request = client(&download.url)?.get(&download.url);
        if have > 0 {
            request = request.header(RANGE, format!("bytes={have}-"));
        }
        let response = request.send().and_then(|r| r.error_for_status());
        let response = response.map_err(failed)?;
        if response.status() != StatusCode::PARTIAL_CONTENT {
            have = 0;
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(have > 0)
            .write(true)
            .truncate(have == 0)
            .open(to)
            .map_err(DownloadError::disk(to))?;
        let copied = copy(response, &mut file, download.bytes - have + 1, |done| {
            progress(have + done);
            stop_if(cancel)
        });
        copied.map_err(|error| match error.kind() {
            io::ErrorKind::Interrupted => DownloadError::Cancelled,
            io::ErrorKind::StorageFull => DownloadError::disk(to)(error),
            _ => DownloadError::Interrupted(
                "a conexão caiu. Tente de novo para continuar daqui.".into(),
            ),
        })?;
    }
    let file = File::open(to).map_err(DownloadError::disk(to))?;
    let checked = copy(file, &mut io::sink(), u64::MAX, |_| stop_if(cancel));
    let (bytes, digest) = checked.map_err(|error| match error.kind() {
        io::ErrorKind::Interrupted => DownloadError::Cancelled,
        _ => DownloadError::disk(to)(error),
    })?;
    if bytes < download.bytes {
        return Err(DownloadError::Interrupted(
            "chegou pela metade. Tente de novo para continuar daqui.".into(),
        ));
    }
    if bytes != download.bytes || digest != download.sha256 {
        // Recomeçar do zero: retomar em cima de um arquivo errado nunca daria certo.
        let _ = fs::remove_file(to);
        return Err(DownloadError::Corrupted(download.file_name().to_owned()));
    }
    Ok(())
}

#[cfg(test)]
mod tests;

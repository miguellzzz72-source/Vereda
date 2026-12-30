//! Pastas e arquivos que ficam nesta máquina.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use vereda_platform::{FileEntry, PlatformError, is_network_path};

use crate::display::backend;
use crate::mounts;

/// Itens lidos de uma pasta, no máximo: uma pasta gigante não trava o agente.
const MAX_SCANNED: usize = 50_000;

fn failure(error: &std::io::Error) -> PlatformError {
    match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => PlatformError::PathNotFound,
        ErrorKind::PermissionDenied => backend("sem permissão para ler"),
        _ => backend("falha ao ler o disco"),
    }
}

/// O caminho sem atalhos, se está num disco desta máquina.
pub(crate) fn local(path: &Path) -> Result<PathBuf, PlatformError> {
    if is_network_path(path) {
        return Err(PlatformError::NetworkPath);
    }
    if !path.is_absolute() {
        return Err(PlatformError::UnsupportedAction);
    }
    let real = path.canonicalize().map_err(|e| failure(&e))?;
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    // Dispositivos e o que o sistema inventa não são arquivos de ninguém.
    let odd = ["/dev", "/proc", "/sys"]
        .iter()
        .any(|top| real.starts_with(top));
    if odd || mounts::is_remote(&mounts, &real) {
        return Err(PlatformError::NetworkPath);
    }
    Ok(real)
}

/// Em ordem de nome, sem diferenciar maiúsculas.
pub(crate) fn list(
    folder: &Path,
    query: Option<&str>,
    limit: usize,
) -> Result<Vec<FileEntry>, PlatformError> {
    let entries = std::fs::read_dir(local(folder)?).map_err(|e| failure(&e))?;
    let query = query.map(str::to_lowercase);
    let mut found: Vec<(String, FileEntry)> = Vec::new();
    for entry in entries.take(MAX_SCANNED) {
        let entry = entry.map_err(|e| failure(&e))?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if query.as_ref().is_some_and(|query| !name.contains(query)) {
            continue;
        }
        // Não segue atalhos.
        let Ok(info) = entry.metadata() else { continue };
        let file = FileEntry {
            path: folder.join(entry.file_name()),
            is_dir: info.is_dir(),
            size: if info.is_dir() { 0 } else { info.len() },
        };
        found.push((name, file));
    }
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    found.truncate(limit);
    Ok(found.into_iter().map(|(_, file)| file).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lista_em_ordem_e_recusa_o_que_nao_e_arquivo() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("Relatório.TXT"), "12345").unwrap();
        std::fs::create_dir(folder.path().join("a pasta")).unwrap();
        let files = list(folder.path(), None, 10).unwrap();
        let names: Vec<_> = files.iter().filter_map(|f| f.path.file_name()).collect();
        assert_eq!(names, ["a pasta", "Relatório.TXT"]);
        assert_eq!((files[1].is_dir, files[1].size), (false, 5));
        assert_eq!(
            local(Path::new("/proc/self")),
            Err(PlatformError::NetworkPath)
        );
        assert_eq!(local(Path::new("a")), Err(PlatformError::UnsupportedAction));
    }
}

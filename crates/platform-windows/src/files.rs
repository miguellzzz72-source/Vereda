//! Conteúdo de pastas locais.

use std::os::windows::fs::MetadataExt;
use std::path::Path;

use vereda_platform::{FileEntry, PlatformError};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;

use crate::paths;

/// Itens lidos de uma pasta, no máximo: uma pasta gigante não trava o agente.
const MAX_SCANNED: usize = 50_000;

/// Em ordem de nome, sem diferenciar maiúsculas.
pub(crate) fn list(
    folder: &Path,
    query: Option<&str>,
    limit: usize,
) -> Result<Vec<FileEntry>, PlatformError> {
    let real = paths::local(folder)?;
    let entries = std::fs::read_dir(&real).map_err(|e| paths::failure(&e))?;
    let query = query.map(str::to_lowercase);
    let mut found: Vec<(String, FileEntry)> = Vec::new();
    for entry in entries.take(MAX_SCANNED) {
        let entry = entry.map_err(|e| paths::failure(&e))?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if query.as_ref().is_some_and(|query| !name.contains(query)) {
            continue;
        }
        // Vem da própria listagem: não abre o arquivo nem segue atalhos.
        let Ok(info) = entry.metadata() else { continue };
        let is_dir = info.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        let file = FileEntry {
            // O caminho como foi pedido: é o que o usuário reconhece.
            path: folder.join(entry.file_name()),
            is_dir,
            size: if is_dir { 0 } else { info.file_size() },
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

    fn folder() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("Relatório.TXT"), "12345").unwrap();
        std::fs::write(folder.path().join("b.txt"), "").unwrap();
        std::fs::create_dir(folder.path().join("a pasta")).unwrap();
        folder
    }

    fn names(files: &[FileEntry]) -> Vec<String> {
        let name = |f: &FileEntry| f.path.file_name().unwrap().to_string_lossy().into_owned();
        files.iter().map(name).collect()
    }

    #[test]
    fn lista_em_ordem_com_tipo_e_tamanho() {
        let folder = folder();
        let files = list(folder.path(), None, 10).unwrap();
        assert_eq!(names(&files), ["a pasta", "b.txt", "Relatório.TXT"]);
        assert!(files[0].is_dir);
        assert_eq!((files[2].is_dir, files[2].size), (false, 5));
    }

    #[test]
    fn filtra_sem_diferenciar_maiusculas_e_respeita_o_limite() {
        let folder = folder();
        let files = list(folder.path(), Some("RELATÓRIO"), 10).unwrap();
        assert_eq!(names(&files), ["Relatório.TXT"]);
        assert_eq!(list(folder.path(), None, 1).unwrap().len(), 1);
    }

    #[test]
    fn rede_arquivo_e_pasta_inexistente_dao_erro() {
        let folder = folder();
        let share = list(Path::new(r"\\servidor\pasta"), None, 1);
        assert_eq!(share, Err(PlatformError::NetworkPath));
        let missing = list(&folder.path().join("x"), None, 1);
        assert_eq!(missing, Err(PlatformError::PathNotFound));
        let file = list(&folder.path().join("b.txt"), None, 1);
        assert_eq!(file, Err(PlatformError::PathNotFound));
    }
}

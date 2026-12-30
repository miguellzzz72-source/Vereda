//! Coisas da área de trabalho além de janelas e elementos.

use std::fmt;
use std::path::{Path, PathBuf};

use vereda_domain::{TypedText, WindowId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowOp {
    Minimize,
    Maximize,
    Restore,
    Close,
}

#[derive(Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BrowserTab {
    pub id: u64,
    pub window: WindowId,
    pub title: String,
    pub url: Option<String>,
    pub active: bool,
}

impl fmt::Debug for FileEntry {
    /// O nome do arquivo pode ser privado.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileEntry")
            .field("is_dir", &self.is_dir)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for BrowserTab {
    /// Título e endereço podem ser privados.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrowserTab")
            .field("id", &self.id)
            .field("window", &self.window)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

/// Como se escreve uma pasta neste sistema, para servir de exemplo.
pub const FOLDER_EXAMPLE: &str = if cfg!(windows) {
    r"C:\Users\Ana\Documents\"
} else {
    "/home/ana/Documentos/"
};

/// `true` para compartilhamentos (`\\servidor\pasta`) e caminhos de dispositivo
/// (`\\?\`, `\\.\`, `\??\`). Só abrir um compartilhamento já pode entregar a senha do
/// Windows a quem o controla.
pub fn is_network_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let mut start = text.trim_start().chars();
    let separator = |c: Option<char>| matches!(c, Some('/' | '\\'));
    separator(start.next()) && matches!(start.next(), Some('/' | '\\' | '?'))
}

/// O que há na área de transferência.
///
/// Todo backend deve devolver `Concealed` quando o sistema marca o conteúdo como
/// sigiloso (é o que gerenciadores de senha fazem ao copiar).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardContent {
    Empty,
    Text(TypedText),
    Concealed,
}

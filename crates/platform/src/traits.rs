//! Um trait por capacidade, para cada parte do app pedir só o que usa.
//!
//! # Contrato dos erros
//!
//! Quem chama decide se pode repetir uma ação pelo erro que recebe. Por isso:
//!
//! - os erros em que [`PlatformError::is_before_dispatch`] é `true` só podem ser
//!   devolvidos se **nada** foi pedido ao sistema;
//! - depois de pedir qualquer coisa, a falha é [`PlatformError::Backend`], mesmo
//!   que o motivo pareça outro. Exemplo: o botão "Enviar" fecha o diálogo e a
//!   chamada volta dizendo que o elemento não existe.
//!
//! Ações compostas (clique, arrasto, atalho) soltam o que apertaram antes de
//! devolver um erro.

use std::path::{Path, PathBuf};

use vereda_domain::{
    ElementAction, ElementHandle, Modifier, Point, UiNode, UiSnapshot, WindowId, WindowIdentity,
    WindowInfo,
};

use crate::desktop::{BrowserTab, ClipboardContent, FileEntry, WindowOp};
use crate::error::PlatformError;
use crate::input::{CaptureTarget, Frame, InputAction, LaunchTarget, PermissionReport};

pub trait WindowManager {
    fn windows(&self) -> Result<Vec<WindowInfo>, PlatformError>;
    fn foreground_window(&self) -> Result<Option<WindowInfo>, PlatformError>;
    /// A janela que receberia o ponteiro neste ponto, ou `None` se não der para saber.
    ///
    /// Conta a ordem de empilhamento e pula camadas que deixam o clique passar.
    /// Menus e listas suspensas, que não tomam a frente, contam como a janela dona.
    fn window_at(&self, point: Point) -> Result<Option<WindowIdentity>, PlatformError>;
    fn focus_window(&self, target: &WindowIdentity) -> Result<(), PlatformError>;
    fn control_window(&self, target: &WindowIdentity, op: WindowOp) -> Result<(), PlatformError>;
}

pub trait Accessibility {
    fn ui_tree(&self, window: WindowId) -> Result<UiSnapshot, PlatformError>;
    fn focused_element(&self) -> Result<Option<UiNode>, PlatformError>;
    fn invoke(&self, target: &ElementHandle, action: &ElementAction) -> Result<(), PlatformError>;
}

pub trait InputSynth {
    /// Texto com quebra de linha pode mudar o foco: quem chama envia uma linha
    /// por vez.
    fn send(&self, action: &InputAction) -> Result<(), PlatformError>;
    /// Parada de emergência: solta todas as teclas e botões que o agente segura.
    fn release_all(&self) -> Result<(), PlatformError>;
    /// Modificador de atalhos como copiar e colar: Ctrl, ou Command no macOS.
    fn primary_modifier(&self) -> Modifier {
        Modifier::Ctrl
    }
}

pub trait Screen {
    fn capture(&self, target: CaptureTarget) -> Result<Frame, PlatformError>;
}

pub trait Clipboard {
    fn read_clipboard(&self) -> Result<ClipboardContent, PlatformError>;
    fn write_text(&self, text: &str) -> Result<(), PlatformError>;
    fn write_files(&self, paths: &[PathBuf]) -> Result<(), PlatformError>;
}

pub trait Launcher {
    /// O backend resolve atalhos e nomes de menu e devolve
    /// [`PlatformError::Excluded`] se o programa final for excluído.
    fn launch(&self, target: &LaunchTarget) -> Result<(), PlatformError>;
}

pub trait Files {
    /// Uma letra de unidade ou atalho que leve à rede também deve ser recusado com
    /// [`PlatformError::NetworkPath`]: só o backend sabe para onde ela aponta.
    ///
    /// Itens da pasta cujo nome contém `query`, sem diferenciar maiúsculas.
    fn list_files(
        &self,
        folder: &Path,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<FileEntry>, PlatformError>;
}

pub trait Tabs {
    fn list_tabs(&self) -> Result<Vec<BrowserTab>, PlatformError>;
    fn focus_tab(&self, id: u64) -> Result<(), PlatformError>;
}

pub trait Permissions {
    fn permissions(&self) -> PermissionReport;
}

/// Tudo o que um backend de desktop oferece.
pub trait DesktopPlatform:
    WindowManager
    + Accessibility
    + InputSynth
    + Screen
    + Clipboard
    + Launcher
    + Permissions
    + Files
    + Tabs
    + Send
    + Sync
{
}

impl<T> DesktopPlatform for T where
    T: WindowManager
        + Accessibility
        + InputSynth
        + Screen
        + Clipboard
        + Launcher
        + Permissions
        + Files
        + Tabs
        + Send
        + Sync
{
}

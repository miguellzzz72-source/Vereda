use crate::input::Permission;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformError {
    #[error("janela não encontrada")]
    WindowNotFound,
    #[error("elemento não encontrado")]
    ElementNotFound,
    #[error("a tela mudou desde que o elemento foi lido")]
    StaleElement,
    #[error("o elemento não aceita esta ação")]
    UnsupportedAction,
    #[error("{process} está na lista de apps excluídos")]
    Excluded { process: String },
    #[error("não foi possível identificar o processo da janela")]
    UnknownProcess,
    #[error("o agente não interage com campos de senha")]
    ProtectedField,
    #[error("permissão ausente: {0:?}")]
    PermissionDenied(Permission),
    #[error("falha do sistema: {0}")]
    Backend(String),
}

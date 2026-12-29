use crate::input::Permission;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformError {
    #[error("indisponível no modo restrito a um app")]
    Confined,
    #[error("janela não encontrada")]
    WindowNotFound,
    #[error("aba não encontrada")]
    TabNotFound,
    #[error("pasta ou arquivo não encontrado")]
    PathNotFound,
    #[error("a janela tem {tabs} abas: feche uma aba específica")]
    AmbiguousClose { tabs: usize },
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
    #[error("o agente não interage com as próprias janelas")]
    OwnWindow,
    #[error("nenhuma janela está na frente")]
    NoForeground,
    #[error("não se sabe qual janela receberia o ponteiro")]
    UnknownTarget,
    #[error("não se sabe qual campo receberia o texto")]
    UnknownFocus,
    #[error("o texto tem caracteres de controle")]
    ControlCharacter,
    #[error("caminhos de rede e de dispositivo não são aceitos")]
    NetworkPath,
    #[error("permissão ausente: {0:?}")]
    PermissionDenied(Permission),
    /// O texto aparece em logs e vai ao modelo: nunca inclua conteúdo do usuário.
    #[error("falha do sistema: {0}")]
    Backend(String),
}

impl PlatformError {
    /// `true` só quando o erro garante que nada chegou ao sistema.
    ///
    /// Sem `_ =>` de propósito: cada variante nova precisa ser decidida aqui.
    pub fn is_before_dispatch(&self) -> bool {
        match self {
            Self::AmbiguousClose { .. }
            | Self::Confined
            | Self::StaleElement
            | Self::UnsupportedAction
            | Self::Excluded { .. }
            | Self::UnknownProcess
            | Self::ProtectedField
            | Self::OwnWindow
            | Self::NoForeground
            | Self::UnknownTarget
            | Self::UnknownFocus
            | Self::ControlCharacter
            | Self::NetworkPath
            | Self::PermissionDenied(_) => true,
            // O alvo pode ter sumido justamente porque a ação funcionou.
            Self::WindowNotFound
            | Self::TabNotFound
            | Self::PathNotFound
            | Self::ElementNotFound
            | Self::Backend(_) => false,
        }
    }
}

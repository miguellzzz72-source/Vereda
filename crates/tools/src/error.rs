use vereda_chess::SeeError;
use vereda_domain::ToolName;
use vereda_platform::PlatformError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolError {
    #[error("argumentos inválidos para {}: {detail}", tool.as_str())]
    InvalidArgs { tool: ToolName, detail: String },
    #[error("ferramenta sem implementação")]
    Unsupported,
    #[error("o ponto está fora da janela-alvo")]
    OutsideWindow,
    #[error("a janela-alvo mudou ou perdeu o foco")]
    WindowChanged,
    #[error("outra janela cobre o ponto")]
    Covered,
    #[error("o elemento não é um campo de texto")]
    NotEditable,
    #[error("o campo não recebeu ou perdeu o foco")]
    FocusMissed,
    #[error("não há retrato da tela para resolver o elemento")]
    NoSnapshot,
    #[error("elemento não encontrado no retrato da tela")]
    ElementNotFound,
    #[error("o elemento está desabilitado")]
    Disabled,
    #[error("o compartilhamento deste conteúdo está desligado nas configurações")]
    SharingDisabled,
    #[error("cancelado")]
    Cancelled,
    #[error("o tempo de espera acabou")]
    TimedOut,
    #[error(transparent)]
    Chess(#[from] SeeError),
    #[error(
        "xadrez aqui só contra robôs e em páginas de análise ou de problemas: contra outra \
         pessoa seria trapaça"
    )]
    NotFairPlay,
    #[error("não vi o lance aparecer no tabuleiro")]
    MoveNotSeen,
    #[error(transparent)]
    Platform(#[from] PlatformError),
}

impl ToolError {
    /// `true` só quando o erro garante que nada chegou ao sistema.
    pub(crate) fn is_before_dispatch(&self) -> bool {
        match self {
            Self::Platform(error) => error.is_before_dispatch(),
            Self::InvalidArgs { .. }
            | Self::Unsupported
            | Self::OutsideWindow
            | Self::WindowChanged
            | Self::Covered
            | Self::NotEditable
            | Self::FocusMissed
            | Self::NoSnapshot
            | Self::ElementNotFound
            | Self::Disabled
            | Self::SharingDisabled
            | Self::Cancelled
            | Self::TimedOut
            | Self::Chess(_)
            | Self::NotFairPlay
            | Self::MoveNotSeen => true,
        }
    }
}

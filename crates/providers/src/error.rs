//! Falhas de provedor, sempre decididas por dados estruturados.

use vereda_domain::{ProviderErrorKind, ProviderKind};

/// Etapa em que o tempo acabou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutPhase {
    /// Abrir a sessão ou a conexão.
    Connect,
    /// Nenhum progresso do modelo dentro do limite.
    Stall,
    /// O turno inteiro passou do limite.
    Turn,
    /// O próprio provedor informou que o tempo dele acabou.
    Provider,
}

/// Sinal de que o outro lado não está agindo como mero gerador de texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationBreach {
    /// Há ferramentas ligadas ou uma foi chamada.
    Tools,
    /// Há servidores MCP ligados.
    McpServers,
    /// Instruções, habilidades ou ganchos do usuário foram carregados.
    UserContext,
    /// A CLI pediu permissão para agir.
    PermissionRequest,
    /// A CLI não confirmou o isolamento, então ele não é presumido.
    Unconfirmed,
}

/// Mensagens de provedores nunca entram aqui: podem conter dados do usuário ou a chave.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("o provedor não respondeu a tempo ({0:?})")]
    Timeout(TimeoutPhase),
    #[error("a conta ou a chave do provedor não foi aceita")]
    Auth,
    #[error("o limite de uso do provedor foi atingido")]
    Quota,
    #[error("o limite dos modelos gratuitos acabou")]
    FreeLimit,
    #[error("a conexão com o provedor caiu")]
    Disconnected,
    #[error("o provedor está sobrecarregado ou fora do ar")]
    Unavailable,
    /// O provedor não disse o que houve de forma estruturada.
    #[error("o provedor falhou sem dizer o motivo (HTTP {status:?})")]
    Unknown { status: Option<u16> },
    #[error("provedor ainda não suportado: {0:?}")]
    NotSupported(ProviderKind),
    #[error("programa do provedor não encontrado: {0:?}")]
    NotInstalled(ProviderKind),
    #[error("o provedor não está isolado ({0:?}); a sessão foi encerrada")]
    Isolation(IsolationBreach),
    #[error("a resposta ou o pedido passou do tamanho permitido")]
    TooLarge,
    #[error("configuração do provedor inválida: {0}")]
    InvalidConfig(&'static str),
    #[error("cofre de segredos indisponível")]
    SecretStore,
    #[error("já existe um turno em andamento")]
    Busy,
    #[error("o provedor já foi encerrado")]
    Closed,
}

impl ProviderError {
    pub(crate) const UNKNOWN: Self = Self::Unknown { status: None };

    /// Classe estável, para eventos e interface.
    pub fn kind(&self) -> ProviderErrorKind {
        match self {
            Self::Timeout(_) => ProviderErrorKind::Timeout,
            Self::Auth => ProviderErrorKind::Auth,
            Self::Quota => ProviderErrorKind::Quota,
            Self::FreeLimit => ProviderErrorKind::FreeLimit,
            Self::Disconnected | Self::Closed => ProviderErrorKind::Disconnected,
            _ => ProviderErrorKind::Unknown,
        }
    }

    /// Só falhas passageiras ou de disponibilidade justificam trocar de provedor. Erros de
    /// conta, de configuração e de isolamento precisam aparecer para o usuário.
    pub fn allows_fallback(&self) -> bool {
        matches!(
            self,
            Self::Timeout(_)
                | Self::Quota
                | Self::FreeLimit
                | Self::Disconnected
                | Self::Unavailable
                | Self::NotInstalled(_)
        )
    }
}

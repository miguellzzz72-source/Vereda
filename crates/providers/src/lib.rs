//! Provedores de modelo.
//!
//! O modelo só devolve texto. Nenhum adaptador daqui executa ferramentas nem deixa que o
//! outro lado as execute: as CLIs de programação rodam sem ferramenta alguma, em pasta
//! privada e vazia, e as APIs são chamadas sem declarar ferramentas. Se ainda assim surgir
//! sinal de ferramenta, a sessão é derrubada com [`ProviderError::Isolation`].
//!
//! Uso: [`ProviderRegistry`] monta um [`ProviderAdapter`] a partir de um [`ProviderSpec`];
//! [`ProviderAdapter::warm_up`] aquece a sessão em segundo plano;
//! [`ProviderAdapter::send_turn`] devolve um [`TurnStream`], que termina com exatamente um
//! [`TurnEvent::Finished`] ou um erro. Os testes de quem usa a crate trocam o provedor por
//! um [`ScriptedAdapter`].

mod active;
mod adapter;
mod api;
mod cli;
mod discover;
mod error;
mod fake;
mod fallback;
mod limits;
mod offer;
mod readiness;
mod registry;
mod sse;
mod status;
mod stream;
mod survey;
mod turn;
mod warm;

pub use adapter::ProviderAdapter;
pub use discover::{Discovery, Support, discover};
pub use error::{IsolationBreach, ProviderError, TimeoutPhase};
pub use fake::{ScriptStep, ScriptedAdapter, ScriptedTurn};
pub use fallback::FallbackAdapter;
pub use limits::Limits;
pub use offer::{ModelChoice, Moment, Offer, Usage};
pub use readiness::ReadinessCache;
pub use registry::{AdapterBuilder, ProviderRegistry, ProviderSpec};
pub use stream::{TurnSink, TurnStream, turn_channel};
pub use survey::{Account, SUBSCRIPTIONS, survey};
pub use turn::{
    ImageFormat, Message, MessageRole, Screenshot, ScreenshotError, StopReason, Turn, TurnEvent,
};

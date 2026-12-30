//! Estado da execução e gate único de ações.
//!
//! A raiz de composição monta uma [`Session`] com a plataforma, o provedor, o gate e
//! quem conversa com a pessoa, e chama [`Session::run`] a cada pedido. O
//! [`RunHandle`] dirige a execução de outras threads: cancelar, corrigir,
//! interromper.
//!
//! O laço de um turno: observar, perguntar ao modelo, ler a resposta em fluxo,
//! passar cada passo pelo [`gate`], executar e conferir. O que envia, apaga ou
//! executa algo espera a resposta inteira e a autorização da pessoa.

mod agenda;
mod aim;
mod bus;
mod compact;
mod consent;
mod conversation;
mod dispatch;
pub mod gate;
mod manner;
mod observe;
mod outcome;
mod plan;
mod progress;
mod prompt;
mod reasons;
mod screenshot;
mod session;
mod state;
mod steps;
mod turn;

pub use bus::{Held, RunHandle, StatusPublisher, SteerError};
pub use compact::{CompactError, Compactor, ExtractiveCompactor, ModelCompactor};
pub use consent::{ConsentPrompt, ConsentView};
pub use manner::Manner;
pub use outcome::{Failure, Outcome, RunReport, TaskReport};
pub use prompt::{ArgDoc, TOOLS, ToolDoc};
pub use session::{Session, SessionParts, SessionSettings};
pub use state::{IllegalTransition, RunState};

//! O Vereda como servidor MCP.
//!
//! Quem pede é outro agente, mas nada muda na segurança: cada chamada vira um passo de uma
//! sessão comum, e passa pela mesma política, pela mesma autorização e pela mesma
//! conferência da tela. O outro agente não pode aprovar o que pediu: a pergunta aparece
//! para a pessoa, em uma janela do próprio Vereda.
//!
//! [`Remote`] é o provedor que a sessão usa; [`Server`] fala o protocolo; [`stdio`] e
//! [`http`] são os dois jeitos de chegar até ele.

mod protocol;
mod remote;

pub mod http;
pub mod stdio;

pub use protocol::Server;
pub use remote::{Desk, DeskError, Remote, Shown, link};

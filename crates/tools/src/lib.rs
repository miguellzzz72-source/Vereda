//! Ferramentas do agente: argumentos tipados, um arquivo por ferramenta.
//!
//! Este crate executa; quem decide se pode executar é o gate do orchestrator.

mod args;
mod context;
mod error;
mod handler;
mod observed;
mod tools;
mod typing;

pub use context::{ToolContext, ToolHost};
pub use error::ToolError;
pub use handler::{ToolCall, ToolHandler};
pub use observed::{ObservedAction, Outcome};

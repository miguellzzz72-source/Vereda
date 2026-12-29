//! Parser incremental da resposta do modelo.
//!
//! O modelo responde em pedaços e cada passo completo é entregue assim que o objeto dele
//! fecha. São aceitos dois formatos, decididos pela primeira chave do documento:
//!
//! * **Linhas**: um passo por linha, `{"tool":"click","args":{...}}`. Um passo não pode
//!   conter quebra de linha crua nem dividir a linha com outro; linhas vazias são ignoradas.
//! * **Envelope**: um único `{"say":"...","steps":[...],"done":"..."}`, em qualquer ordem de
//!   chaves e com espaços livres. `steps` é obrigatório (pode ser vazio); `say` e `done` não.
//!
//! Decisões que valem para os dois:
//!
//! * `args` ausente equivale a `{}`; `args` presente precisa ser um objeto (`null` é erro).
//! * [`StreamEvent::Done`] só sai quando o envelope fecha, mesmo que a chave venha antes de
//!   `steps`: depois dele nunca há outro passo.
//! * Cerca de código Markdown e BOM são recusados. A cerca tem erro próprio
//!   ([`StreamErrorKind::CodeFence`]) para que se possa pedir ao modelo a correção exata.
//! * Todo erro é definitivo: o parser não entrega mais nada depois dele. Os passos já
//!   entregues fecharam antes do erro e podem já ter sido executados.
//!
//! No formato de linhas não há marca de fim: se a resposta for cortada entre duas linhas,
//! [`StreamParser::finish`] não tem como saber. Quem chama deve conferir também o motivo de
//! parada informado pelo provedor.

mod assembler;
mod error;
mod event;
mod lexer;
mod limits;
mod parser;
mod structure;

pub use error::{Field, StreamError, StreamErrorKind};
pub use event::StreamEvent;
pub use limits::Limits;
pub use parser::StreamParser;

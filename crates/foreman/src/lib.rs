//! O orquestrador: conduz outro agente até o resultado ficar provado.
//!
//! [`Foreman`] entende o pedido, decide o que significa "pronto" e como provar, e repete um
//! ciclo por etapa: mandar, provar, revisar, corrigir. O agente trabalha numa [`Copy`] do
//! projeto; o que ele pede passa pelo porteiro ([`weigh`]); e tudo vai para o disco, então um
//! trabalho interrompido continua do último ponto bom.

mod brain;
mod copy;
mod cycle;
mod gatekeeper;
mod job;
mod permit;
mod process;
mod survey;
mod worker;

pub use brain::{Brain, BrainError};
pub use copy::{Copy, CopyError};
pub use cycle::{Event, Foreman, ForemanError, Limits, Person, Question, open};
pub use job::{Check, Criterion, Decision, Found, Job, Progress, Proof, Shelf, Stage, Status};
pub use permit::{Autonomy, Verdict, weigh};
pub use worker::{Answer, ClaudeWorker, Gate, Worker, WorkerError};

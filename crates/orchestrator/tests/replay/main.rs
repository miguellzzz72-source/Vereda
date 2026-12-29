//! Execuções gravadas: modelo com roteiro, área de trabalho falsa e relógio parado.
//!
//! Nada aqui depende de rede, de tela ou do tempo real, então a mesma gravação dá
//! sempre os mesmos eventos.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod changes;
mod context;
mod failures;
mod flow;
mod recorded;
mod steering;
mod support;

//! Testes de contrato dos provedores. Nada aqui fala com um modelo: as CLIs são um
//! processo de mentira e as APIs, um servidor na própria máquina.

#![allow(clippy::unwrap_used)]

mod api;
mod claude;
mod codex;
mod contract;
mod grok;
mod http;
mod isolation;
mod offer;
mod opencode;
mod support;

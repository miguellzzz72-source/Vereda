//! O que o parser entrega.

use std::fmt;

use vereda_domain::RawStep;

/// Uma parte completa da resposta.
#[derive(Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// O que o modelo quer dizer ao usuário.
    Say(String),
    /// Um passo cujo objeto já fechou.
    Step(RawStep),
    /// Mensagem de conclusão. É sempre o último evento.
    Done(String),
}

impl fmt::Debug for StreamEvent {
    /// O texto do modelo não aparece, só o tamanho.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StreamEvent::Say(text) => write!(f, "Say(<{} bytes>)", text.len()),
            StreamEvent::Step(step) => write!(f, "Step({step:?})"),
            StreamEvent::Done(text) => write!(f, "Done(<{} bytes>)", text.len()),
        }
    }
}

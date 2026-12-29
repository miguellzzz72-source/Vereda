//! Canal entre quem lê o provedor e quem consome o turno.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use tokio::sync::mpsc;
use tokio_util::sync::{CancellationToken, DropGuard, WaitForCancellationFutureOwned};

use crate::error::ProviderError;
use crate::turn::{StopReason, TurnEvent};

const CHANNEL_EVENTS: usize = 64;

type Item = Result<TurnEvent, ProviderError>;

/// Lado de quem produz os eventos de um turno.
#[derive(Debug)]
pub struct TurnSink {
    events: mpsc::Sender<Item>,
    cancel: CancellationToken,
    remaining: usize,
}

impl TurnSink {
    /// Sinaliza o cancelamento, pedido ou por descarte do [`TurnStream`].
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }

    /// Entrega um pedaço de texto. Se o consumidor estiver atrasado, espera por ele.
    pub async fn text(&mut self, text: String) -> Result<(), ProviderError> {
        if text.is_empty() {
            return Ok(());
        }
        self.remaining = self
            .remaining
            .checked_sub(text.len())
            .ok_or(ProviderError::TooLarge)?;
        self.send(Ok(TurnEvent::TextDelta(text))).await;
        Ok(())
    }

    /// Encerra o turno com o único evento terminal.
    pub async fn finish(self, outcome: Result<StopReason, ProviderError>) {
        self.send(outcome.map(TurnEvent::Finished)).await;
    }

    async fn send(&self, item: Item) {
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => {}
            // Falha só quando o fluxo foi descartado, e aí o turno já está cancelado.
            _ = self.events.send(item) => {}
        }
    }
}

/// Eventos de um turno. Descartá-lo cancela o turno.
///
/// Termina com exatamente um [`TurnEvent::Finished`] ou um erro. Depois de um
/// cancelamento, o texto ainda em trânsito é descartado.
#[derive(Debug)]
pub struct TurnStream {
    events: mpsc::Receiver<Item>,
    cancelled: Pin<Box<WaitForCancellationFutureOwned>>,
    done: bool,
    _cancel_on_drop: DropGuard,
}

impl TurnStream {
    pub async fn next(&mut self) -> Option<Result<TurnEvent, ProviderError>> {
        std::future::poll_fn(|cx| self.poll_item(cx)).await
    }

    fn poll_item(&mut self, cx: &mut Context<'_>) -> Poll<Option<Item>> {
        if self.done {
            return Poll::Ready(None);
        }
        let item = if self.cancelled.as_mut().poll(cx).is_ready() {
            Ok(TurnEvent::Finished(StopReason::Cancelled))
        } else {
            match self.events.poll_recv(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Some(item)) => item,
                Poll::Ready(None) => Err(ProviderError::Disconnected),
            }
        };
        self.done = !matches!(item, Ok(TurnEvent::TextDelta(_)));
        Poll::Ready(Some(item))
    }
}

impl Stream for TurnStream {
    type Item = Result<TurnEvent, ProviderError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.poll_item(cx)
    }
}

/// Cria os dois lados de um turno. `max_bytes` limita o texto total da resposta.
pub fn turn_channel(max_bytes: usize) -> (TurnSink, TurnStream) {
    let (sender, events) = mpsc::channel(CHANNEL_EVENTS);
    let cancel = CancellationToken::new();
    let sink = TurnSink {
        events: sender,
        cancel: cancel.clone(),
        remaining: max_bytes,
    };
    let stream = TurnStream {
        events,
        cancelled: Box::pin(cancel.clone().cancelled_owned()),
        done: false,
        _cancel_on_drop: cancel.drop_guard(),
    };
    (sink, stream)
}

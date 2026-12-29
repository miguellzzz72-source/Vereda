//! Auxiliares comuns.

use vereda_domain::{RawStep, ToolName};
use vereda_stream::{Limits, StreamError, StreamErrorKind, StreamEvent, StreamParser};

/// Eventos entregues e o resultado final (de `push` ou, se tudo passou, de `finish`).
pub type Parsed = (Vec<StreamEvent>, Result<(), StreamError>);

pub fn parse_chunks<'a>(chunks: impl IntoIterator<Item = &'a [u8]>, limits: Limits) -> Parsed {
    let mut parser = StreamParser::new(limits);
    let mut events = Vec::new();
    for chunk in chunks {
        if let Err(error) = parser.push(chunk, &mut events) {
            return (events, Err(error));
        }
    }
    let end = parser.finish();
    (events, end)
}

pub fn parse_with(text: impl AsRef<[u8]>, limits: Limits) -> Parsed {
    parse_chunks([text.as_ref()], limits)
}

pub fn parse(text: impl AsRef<[u8]>) -> Parsed {
    parse_with(text, Limits::default())
}

pub fn step(tool: ToolName, args: &str) -> StreamEvent {
    StreamEvent::Step(RawStep {
        tool,
        args: args.to_owned(),
    })
}

/// Confere que o texto é aceito inteiro e entrega exatamente esses eventos.
#[track_caller]
pub fn assert_accepts(text: impl AsRef<[u8]>, expected: &[StreamEvent]) {
    let (events, end) = parse(text);
    assert_eq!(end, Ok(()));
    // Sem assert_eq porque o Debug esconde o conteúdo.
    assert!(events == expected, "eventos diferentes: {events:?}");
}

/// Confere o erro e que nenhum evento saiu antes dele.
#[track_caller]
pub fn assert_rejects(text: impl AsRef<[u8]>, kind: StreamErrorKind) {
    let text = text.as_ref();
    let (events, end) = parse(text);
    assert_eq!(
        end.map_err(|error| error.kind),
        Err(kind),
        "texto: {}",
        String::from_utf8_lossy(text)
    );
    assert!(events.is_empty(), "entregou antes do erro: {events:?}");
}

/// Embrulha o texto como valor de `args.x` num passo do formato de linhas.
pub fn with_arg(value: &str) -> String {
    format!(r#"{{"tool":"click","args":{{"x":{value}}}}}"#)
}

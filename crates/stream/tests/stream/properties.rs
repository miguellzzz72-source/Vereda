//! Propriedades: divisão em pedaços, ausência de pânico e fidelidade a um parse completo.

use proptest::prelude::*;
use proptest::sample::{Index, select};
use serde_json::{Map, Value};
use vereda_domain::{RawStep, ToolName};
use vereda_stream::{Limits, StreamErrorKind, StreamEvent, StreamParser};

use crate::support::{Parsed, parse, parse_chunks};

/// Passo esperado e o texto que o modelo teria escrito.
type Sample = (RawStep, String);

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        (-1.0e9..1.0e9f64).prop_map(Value::from),
        any::<String>().prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::from),
            object_of(inner).prop_map(Value::Object),
        ]
    })
}

fn object_of(inner: impl Strategy<Value = Value>) -> impl Strategy<Value = Map<String, Value>> {
    prop::collection::vec((any::<String>(), inner), 0..4)
        .prop_map(|pairs| pairs.into_iter().collect())
}

fn json_object() -> impl Strategy<Value = Map<String, Value>> {
    object_of(json_value())
}

/// Texto JSON com tudo em `\uXXXX` ou como o `serde_json` escreveria.
fn quote(text: &str, escaped: bool) -> String {
    if !escaped {
        return Value::from(text).to_string();
    }
    let units: String = text
        .encode_utf16()
        .map(|unit| format!("\\u{unit:04x}"))
        .collect();
    format!("\"{units}\"")
}

/// Escreve o valor com escapes e espaços opcionais (sem quebra de linha).
fn render(value: &Value, escaped: bool, space: &str) -> String {
    let comma = format!("{space},{space}");
    match value {
        Value::String(text) => quote(text, escaped),
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(|v| render(v, escaped, space)).collect();
            format!("[{space}{}{space}]", items.join(&comma))
        }
        Value::Object(map) => {
            let pairs: Vec<_> = map
                .iter()
                .map(|(key, v)| {
                    let value = render(v, escaped, space);
                    format!("{}{space}:{space}{value}", quote(key, escaped))
                })
                .collect();
            format!("{{{space}{}{space}}}", pairs.join(&comma))
        }
        other => other.to_string(),
    }
}

fn sample() -> impl Strategy<Value = Sample> {
    (
        select(ToolName::ALL),
        json_object(),
        any::<bool>(),
        select(vec!["", " ", "\t \r"]),
        any::<bool>(),
    )
        .prop_map(|(tool, args, escaped, space, args_first)| {
            let args = Value::Object(args);
            let tool_pair = format!("\"tool\":{}", quote(tool.as_str(), escaped));
            let args_pair = format!("\"args\":{space}{}", render(&args, escaped, space));
            let text = if args_first {
                format!("{{{args_pair},{space}{tool_pair}}}")
            } else {
                format!("{{{tool_pair}{space},{args_pair}}}")
            };
            let args = args.to_string();
            (RawStep { tool, args }, text)
        })
}

/// Documento válido em um dos dois formatos, com os eventos esperados.
fn document() -> impl Strategy<Value = (Vec<StreamEvent>, String)> {
    let steps = prop::collection::vec(sample(), 0..4);
    let text = prop::option::of(any::<String>());
    (steps, text.clone(), text, any::<bool>()).prop_map(|(steps, say, done, lines)| {
        let mut events = Vec::new();
        let (raw, texts): (Vec<_>, Vec<_>) = steps.into_iter().unzip();
        if lines && !raw.is_empty() {
            events.extend(raw.into_iter().map(StreamEvent::Step));
            return (events, texts.join("\n"));
        }
        let mut parts = Vec::new();
        if let Some(say) = say {
            parts.push(format!("\"say\":{}", quote(&say, false)));
            events.push(StreamEvent::Say(say));
        }
        events.extend(raw.into_iter().map(StreamEvent::Step));
        parts.push(format!("\"steps\": [{}]", texts.join(",\n")));
        if let Some(done) = done {
            parts.push(format!("\"done\":{}", quote(&done, true)));
            events.push(StreamEvent::Done(done));
        }
        (events, format!("{{{}}}", parts.join(",\n")))
    })
}

fn split_at<'a>(bytes: &'a [u8], cuts: &[Index]) -> Vec<&'a [u8]> {
    let mut cuts: Vec<_> = cuts.iter().map(|cut| cut.index(bytes.len() + 1)).collect();
    cuts.push(bytes.len());
    cuts.sort_unstable();
    let mut start = 0;
    cuts.into_iter()
        .map(|end| {
            let chunk = &bytes[start..end];
            start = end;
            chunk
        })
        .collect()
}

/// Passos de um texto completo segundo o `serde_json`, ou `None` se ele não é válido.
fn reference_steps(text: &str) -> Option<Vec<(String, Value)>> {
    let documents: Vec<Value> = serde_json::Deserializer::from_str(text)
        .into_iter()
        .collect::<Result<_, _>>()
        .ok()?;
    let steps = match documents.first()?.get("steps") {
        Some(steps) => steps.as_array()?.clone(),
        None => documents,
    };
    steps
        .iter()
        .map(|step| {
            let tool = step.get("tool")?.as_str()?.to_owned();
            let args = step
                .get("args")
                .cloned()
                .unwrap_or(Value::Object(Map::new()));
            args.is_object().then_some((tool, args))
        })
        .collect()
}

/// A cada passo entregue, o texto recebido até ali (com o envelope fechado à força) precisa
/// conter exatamente os passos entregues, na mesma ordem, segundo um parser independente.
fn check_against_reference(bytes: &[u8]) -> Result<Parsed, TestCaseError> {
    let mut parser = StreamParser::new(Limits::default());
    let mut events = Vec::new();
    let mut steps = Vec::new();
    let mut result = Ok(());
    for (index, byte) in bytes.iter().enumerate() {
        let before = events.len();
        result = parser.push(&[*byte], &mut events);
        if result.is_err() {
            prop_assert_eq!(events.len(), before);
            break;
        }
        if let Some(StreamEvent::Step(step)) = events.get(before) {
            let args: Value = serde_json::from_str(&step.args)
                .map_err(|_| TestCaseError::fail("args ilegível"))?;
            steps.push((step.tool.as_str().to_owned(), args));
            let prefix = std::str::from_utf8(&bytes[..=index])
                .map_err(|_| TestCaseError::fail("passo de UTF-8 inválido"))?;
            let reference =
                reference_steps(prefix).or_else(|| reference_steps(&format!("{prefix}]}}")));
            prop_assert!(reference.as_ref() == Some(&steps), "passo que não existe");
        }
    }
    let end = result.and_then(|()| parser.finish());
    if end.is_ok() {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| TestCaseError::fail("aceitou UTF-8 inválido"))?;
        prop_assert!(reference_steps(text) == Some(steps), "documento diferente");
    }
    Ok((events, end))
}

/// Pedaços que costumam formar documentos quase válidos.
const PIECES: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    ":",
    ",",
    "\"",
    "\\",
    "\n",
    " ",
    "`",
    "0",
    "-1.5e3",
    "true",
    "null",
    "\\u0061",
    "\\ud83d",
    "\\ude00",
    "é",
    "a",
    "\"tool\":",
    "\"click\"",
    "\"args\":",
    "{}",
    "\"a\":",
    "\"\\u0061\":",
    "\"steps\":[",
    "{\"steps\":[",
    "{\"tool\":\"wait\"}",
    "{\"tool\":\"click\",\"args\":{",
    "}}",
    "]}",
    "\"say\":\"x\"",
    "\"done\":\"y\"",
];

fn near_json() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(select(PIECES), 0..14).prop_map(|parts| parts.concat().into_bytes())
}

fn cuts() -> impl Strategy<Value = Vec<Index>> {
    prop::collection::vec(any::<Index>(), 0..12)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn documento_valido_entrega_os_eventos_esperados((expected, text) in document()) {
        let (events, end) = check_against_reference(text.as_bytes())?;
        prop_assert_eq!(end, Ok(()));
        prop_assert!(events == expected);
    }

    #[test]
    fn qualquer_divisao_da_os_mesmos_eventos((_, text) in document(), cuts in cuts()) {
        let whole = parse(&text);
        let split = parse_chunks(split_at(text.as_bytes(), &cuts), Limits::default());
        prop_assert!(whole.1.is_ok());
        prop_assert!(whole == split);
    }

    #[test]
    fn divisao_de_texto_invalido_da_os_mesmos_eventos_e_erro(
        text in near_json(),
        cuts in cuts(),
    ) {
        let split = parse_chunks(split_at(&text, &cuts), Limits::default());
        prop_assert!(parse(&text) == split);
    }

    #[test]
    fn bytes_quaisquer_nao_causam_panico(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
        let _parsed = check_against_reference(&bytes)?;
    }

    #[test]
    fn quase_json_nunca_inventa_passos(bytes in near_json()) {
        let _parsed = check_against_reference(&bytes)?;
    }

    #[test]
    fn documento_estragado_nunca_inventa_passos(
        (_, text) in document(),
        edits in prop::collection::vec((any::<Index>(), 0u8..3, any::<u8>()), 1..4),
    ) {
        let mut bytes = text.into_bytes();
        for (index, action, byte) in edits {
            let at = index.index(bytes.len() + 1);
            if action == 0 || at == bytes.len() {
                bytes.insert(at, byte);
            } else if action == 1 {
                bytes[at] = byte;
            } else {
                bytes.remove(at);
            }
        }
        let _parsed = check_against_reference(&bytes)?;
    }

    #[test]
    fn chave_repetida_e_sempre_recusada(
        key in any::<String>(),
        mut others in json_object(),
        values in (json_value(), json_value()),
        path in prop::collection::vec(any::<bool>(), 0..5),
        escaped in any::<(bool, bool)>(),
        envelope in any::<bool>(),
    ) {
        others.remove(&key);
        let mut pairs = vec![format!("{}:{}", quote(&key, escaped.0), values.0)];
        pairs.extend(others.iter().map(|(k, v)| format!("{}:{v}", quote(k, false))));
        pairs.push(format!("{}:{}", quote(&key, escaped.1), values.1));
        let mut args = format!("{{{}}}", pairs.join(","));
        for in_array in path {
            args = if in_array {
                format!("{{\"w\":[0,{args}]}}")
            } else {
                format!("{{\"w\":{args}}}")
            };
        }
        let step = format!("{{\"tool\":\"click\",\"args\":{args}}}");
        let text = if envelope { format!("{{\"steps\":[{step}]}}") } else { step };
        let (events, end) = parse(&text);
        prop_assert_eq!(end.map_err(|error| error.kind), Err(StreamErrorKind::DuplicateKey));
        prop_assert!(events.is_empty());
    }
}

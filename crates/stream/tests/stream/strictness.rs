//! Tudo que precisa ser recusado, e o que acontece depois da recusa.

use vereda_domain::ToolName;
use vereda_stream::{Field, Limits, StreamErrorKind as Kind, StreamEvent, StreamParser};

use crate::support::{assert_accepts, assert_rejects, parse, step, with_arg};

#[test]
fn chaves_desconhecidas_sao_recusadas() {
    for text in [
        r#"{"tool":"click","note":1}"#,
        r#"{"Tool":"click"}"#,
        r#"{"steps":[],"plan":""}"#,
        r#"{"steps":[{"tool":"click","say":"x"}]}"#,
        r#"{"":1}"#,
    ] {
        assert_rejects(text, Kind::UnknownKey);
    }
}

#[test]
fn ferramentas_desconhecidas_sao_recusadas() {
    for name in ["Click", "click ", "", "rm", "click\\u0000"] {
        assert_rejects(format!(r#"{{"tool":"{name}"}}"#), Kind::UnknownTool);
    }
}

#[test]
fn tipos_errados_sao_recusados() {
    for (text, field) in [
        (r#"{"tool":"click","args":null}"#, Field::Args),
        (r#"{"tool":"click","args":[]}"#, Field::Args),
        (r#"{"tool":"click","args":"{}"}"#, Field::Args),
        (r#"{"tool":"click","args":1}"#, Field::Args),
        (r#"{"tool":null}"#, Field::Tool),
        (r#"{"tool":{}}"#, Field::Tool),
        (r#"{"tool":["click"]}"#, Field::Tool),
        (r#"{"say":null,"steps":[]}"#, Field::Say),
        (r#"{"steps":[],"done":true}"#, Field::Done),
        (r#"{"steps":{}}"#, Field::Steps),
        (r#"{"steps":null}"#, Field::Steps),
        (r#"{"steps":[1]}"#, Field::Step),
        (r#"{"steps":[[]]}"#, Field::Step),
        (r#"{"steps":["click"]}"#, Field::Step),
    ] {
        assert_rejects(text, Kind::WrongType(field));
    }
}

#[test]
fn passo_sem_ferramenta_e_recusado() {
    assert_rejects(r#"{"args":{}}"#, Kind::MissingField(Field::Tool));
    assert_rejects(r#"{"steps":[{}]}"#, Kind::MissingField(Field::Tool));
    assert_rejects("{}", Kind::EmptyObject);
}

#[test]
fn chaves_repetidas_sao_recusadas_em_qualquer_nivel() {
    for text in [
        r#"{"tool":"click","tool":"click"}"#,
        r#"{"tool":"click","\u0074ool":"wait"}"#,
        r#"{"tool":"click","args":{},"args":{}}"#,
        r#"{"steps":[],"steps":[]}"#,
        r#"{"done":"a","done":"b","steps":[]}"#,
        r#"{"tool":"click","args":{"a":1,"\u0061":2}}"#,
        r#"{"tool":"click","args":{"x":[{"y":{"é":1,"z":0,"\u00e9":1}}]}}"#,
        r#"{"tool":"click","args":{"😀":1,"\uD83D\ude00":1}}"#,
    ] {
        assert_rejects(text, Kind::DuplicateKey);
    }
}

#[test]
fn mesma_chave_em_objetos_diferentes_e_valida() {
    let args = r#"{"a":{"a":1},"b":[{"a":1},{"a":1}]}"#;
    assert_accepts(
        format!(r#"{{"tool":"click","args":{args}}}"#),
        &[step(ToolName::Click, args)],
    );
}

#[test]
fn escapes_invalidos_sao_recusados() {
    for escape in [
        r"\x41", r"\'", r"\U0041", r"\u00g0", r"\u+041", r"\u 041", "\\\n",
    ] {
        assert_rejects(with_arg(&format!("\"{escape}\"")), Kind::InvalidEscape);
    }
}

#[test]
fn substitutos_sem_par_sao_recusados() {
    for escape in [
        r"\ud83d",
        r"\ude00",
        r"\ud83dx",
        r"\ud83d\n",
        r"\ud83d\u0041",
        r"\ud83d\ud83d\ude00",
    ] {
        assert_rejects(with_arg(&format!("\"{escape}\"")), Kind::LoneSurrogate);
    }
}

#[test]
fn caracteres_de_controle_crus_sao_recusados() {
    for control in 0u8..0x20 {
        let text = with_arg(&format!("\"a{}\"", char::from(control)));
        assert_rejects(text, Kind::ControlCharacter);
    }
}

#[test]
fn utf8_invalido_e_recusado() {
    for bad in [
        &[0x80][..],
        &[0xC0, 0xAF],
        &[0xC3, b'a'],
        &[0xC3, b'"'],
        &[0xE0, 0x80, 0x80],
        &[0xED, 0xA0, 0x80],
        &[0xF4, 0x90, 0x80, 0x80],
        &[0xF5, 0x80, 0x80, 0x80],
        &[0xFF],
    ] {
        let mut text = br#"{"tool":"click","args":{"x":""#.to_vec();
        text.extend_from_slice(bad);
        text.extend_from_slice(br#""}}"#);
        assert_rejects(text, Kind::InvalidUtf8);
    }
}

#[test]
fn numeros_malformados_sao_recusados() {
    for number in [
        "01", "-01", "-", "1.", "1.e1", "1e", "1e+", "--1", "1.2.3", "1e5.0", "0x10", "1_000",
        "1-2", "1a", "-a",
    ] {
        assert_rejects(with_arg(number), Kind::MalformedNumber);
    }
    for number in ["+1", ".5", "NaN", "Infinity"] {
        assert_rejects(with_arg(number), Kind::UnexpectedByte);
    }
}

#[test]
fn numero_que_nao_cabe_e_recusado() {
    assert_rejects(with_arg("1e999"), Kind::NumberOutOfRange);
    assert_rejects(with_arg("-1e999"), Kind::NumberOutOfRange);
}

#[test]
fn numeros_validos_passam_intactos() {
    for number in [
        "0",
        "-0",
        "0.10",
        "1E5",
        "1e-05",
        "-12.5e+2",
        "12345678901234567890123",
    ] {
        let expected = format!(r#"{{"x":{number}}}"#);
        assert_accepts(with_arg(number), &[step(ToolName::Click, &expected)]);
    }
}

#[test]
fn gramatica_json_e_rigorosa() {
    for value in [
        "[1,]",
        "[,1]",
        "[1 2]",
        "[1,,2]",
        "{\"a\"}",
        "{\"a\" 1}",
        "{\"a\":}",
        "{\"a\":1,}",
        "{1:1}",
        "{,}",
        "[1:2]",
        "[}",
        "{]",
        "",
        "true false",
        "[truefalse]",
        "\"a\"\"b\"",
        "{\"a\":1 \"b\":2}",
    ] {
        assert_rejects(with_arg(value), Kind::UnexpectedToken);
    }
    for value in [
        "tru",
        "nulL",
        "True",
        "'a'",
        "// x",
        "/* x */1",
        "undefined",
        "truex",
    ] {
        assert_rejects(with_arg(value), Kind::UnexpectedByte);
    }
}

#[test]
fn raiz_que_nao_e_objeto_e_recusada() {
    for text in ["[]", "\"a\"", "null", "1 "] {
        assert_rejects(text, Kind::RootNotObject);
    }
    assert_rejects("Claro! {\"steps\":[]}", Kind::UnexpectedByte);
    assert_rejects("\u{feff}{\"steps\":[]}", Kind::UnexpectedByte);
    assert_rejects("\u{a0}{\"steps\":[]}", Kind::UnexpectedByte);
}

#[test]
fn lixo_depois_do_envelope_e_recusado() {
    for tail in [
        "{}",
        "x",
        ",",
        "}",
        "\n{\"tool\":\"click\"}",
        "\0",
        "\u{e9}",
    ] {
        assert_rejects(format!("{{\"steps\":[]}}{tail}"), Kind::TrailingData);
    }
}

#[test]
fn lixo_depois_de_uma_linha_nao_desfaz_o_passo_mas_e_erro() {
    for tail in ["x", ",", "}", "]", "1", "1 ", "\"a"] {
        let (events, end) = parse(format!("{{\"tool\":\"click\"}}{tail}"));
        assert_eq!(events.len(), 1);
        assert!(end.is_err(), "aceitou {tail:?}");
    }
}

#[test]
fn todo_prefixo_de_um_documento_e_truncado() {
    let text = r#"{"say":"é\ud83d\ude00","steps":[{"tool":"click","args":{"a":[1.5,true]}}]}"#;
    let step_end = text.len() - 2;
    for length in 1..text.len() {
        let (events, end) = parse(&text.as_bytes()[..length]);
        assert_eq!(end.map_err(|error| error.kind), Err(Kind::Truncated));
        let steps = events
            .iter()
            .filter(|event| matches!(event, StreamEvent::Step(_)))
            .count();
        assert_eq!(steps, usize::from(length >= step_end), "prefixo {length}");
    }
}

#[test]
fn linha_incompleta_e_truncada() {
    let (events, end) = parse("{\"tool\":\"click\"}\n{\"tool\":\"wait\",\"args\":{}");
    assert_eq!(events.len(), 1);
    assert_eq!(end.map_err(|error| error.kind), Err(Kind::Truncated));
}

#[test]
fn resposta_vazia_e_erro() {
    assert_rejects("", Kind::Empty);
    assert_rejects(" \r\n\t", Kind::Empty);
}

#[test]
fn depois_do_erro_nada_mais_sai() {
    let mut parser = StreamParser::new(Limits::default());
    let mut events = Vec::new();
    let chunk = b"{\"tool\":\"click\"}\n{\"tool\":\"nope\"}\n{\"tool\":\"wait\"}\n";
    let first = parser.push(chunk, &mut events).unwrap_err();
    assert_eq!(first.kind, Kind::UnknownTool);
    assert_eq!(first.offset, 30);
    assert!(events == [step(ToolName::Click, "{}")]);
    for _ in 0..3 {
        let again = parser.push(b"\n{\"tool\":\"wait\"}\n", &mut events);
        assert_eq!(again, Err(first));
    }
    assert_eq!(parser.push(b"", &mut events), Err(first));
    assert_eq!(events.len(), 1);
    assert_eq!(parser.finish(), Err(first));
}

#[test]
fn debug_e_erros_nao_mostram_texto_do_modelo() {
    let mut parser = StreamParser::new(Limits::default());
    let mut events = Vec::new();
    let text = br#"{"say":"segredo","done":"segredo","steps":[{"tool":"type_text","args":{"segredo":"segredo""#;
    parser.push(text, &mut events).unwrap();
    assert!(!format!("{parser:?}").contains("segredo"));
    parser.push(b"}}]}", &mut events).unwrap();
    assert_eq!(events.len(), 3);
    assert!(!format!("{events:?}").contains("segredo"));
    for text in [
        r#"{"segredo":1}"#,
        r#"{"tool":"segredo"}"#,
        r#"{"tool":"wait","args":{"segredo":1,"segredo":2}}"#,
    ] {
        let error = parse(text).1.unwrap_err();
        assert!(!format!("{error:?} {error}").contains("segredo"));
    }
}

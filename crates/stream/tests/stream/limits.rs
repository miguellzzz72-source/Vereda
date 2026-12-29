//! Limites aplicados durante o recebimento.

use vereda_stream::{Limits, StreamErrorKind as Kind, StreamParser};

use crate::support::{parse_with, with_arg};

fn kind(text: &str, limits: Limits) -> Result<(), Kind> {
    parse_with(text, limits).1.map_err(|error| error.kind)
}

#[test]
fn total_de_bytes_e_exato() {
    let text = "{\"steps\":[]}\n";
    let at = |max_total_bytes| Limits {
        max_total_bytes,
        ..Limits::default()
    };
    assert_eq!(kind(text, at(text.len())), Ok(()));
    assert_eq!(kind(text, at(text.len() - 1)), Err(Kind::TooManyBytes));
}

#[test]
fn total_corta_texto_e_espaco_sem_fim() {
    let limits = Limits {
        max_total_bytes: 100,
        ..Limits::default()
    };
    for (start, filler) in [("{\"say\":\"", b'a'), ("", b' '), ("{\"steps\":[", b' ')] {
        let mut parser = StreamParser::new(limits);
        let mut events = Vec::new();
        parser.push(start.as_bytes(), &mut events).unwrap();
        let error = parser.push(&[filler; 1000], &mut events).unwrap_err();
        assert_eq!(error.kind, Kind::TooManyBytes);
        assert_eq!(error.offset, 100);
    }
}

#[test]
fn bytes_por_passo_sao_exatos_nos_dois_formatos() {
    let step = with_arg("\"é\"");
    let two_lines = format!("{step}\n{step}\n");
    let say = "a".repeat(500);
    let envelope = format!("{{\"say\":\"{say}\",\"steps\":[{step},{step}]}}");
    let at = |max_step_bytes| Limits {
        max_step_bytes,
        ..Limits::default()
    };
    for text in [&two_lines, &envelope] {
        assert_eq!(kind(text, at(step.len())), Ok(()));
        assert_eq!(kind(text, at(step.len() - 1)), Err(Kind::StepTooLarge));
    }
}

#[test]
fn passo_grande_e_cortado_antes_de_fechar() {
    let limits = Limits {
        max_step_bytes: 64,
        ..Limits::default()
    };
    for (start, filler) in [
        (r#"{"tool":"click","args":{"x":""#, b'a'),
        (r#"{"tool":"click","args":{"x":"#, b' '),
        (r#"{"tool":"click","args":{"x":"#, b'1'),
        (r#"{""#, b'a'),
    ] {
        let mut parser = StreamParser::new(limits);
        let mut events = Vec::new();
        parser.push(start.as_bytes(), &mut events).unwrap();
        let error = parser.push(&[filler; 1000], &mut events).unwrap_err();
        assert_eq!(error.kind, Kind::StepTooLarge);
        assert_eq!(error.offset, 64);
    }
}

#[test]
fn profundidade_conta_a_partir_do_passo_nos_dois_formatos() {
    let step = with_arg("[{}]");
    let envelope = format!("{{\"steps\":[{step}]}}");
    let at = |max_depth| Limits {
        max_depth,
        ..Limits::default()
    };
    for text in [&step, &envelope] {
        assert_eq!(kind(text, at(4)), Ok(()));
        for depth in 0..4 {
            assert_eq!(kind(text, at(depth)), Err(Kind::TooDeep));
        }
    }
}

#[test]
fn aninhamento_padrao_corta_cedo() {
    let text = with_arg(&"[".repeat(60_000));
    let error = parse_with(&text, Limits::default()).1.unwrap_err();
    assert_eq!(error.kind, Kind::TooDeep);
    assert!(error.offset < 100);
}

#[test]
fn numero_de_passos_e_cortado_ao_abrir_o_excedente() {
    let limits = Limits {
        max_steps: 2,
        ..Limits::default()
    };
    let step = r#"{"tool":"wait"}"#;
    assert_eq!(kind(&format!("{step}\n{step}\n"), limits), Ok(()));
    for text in [
        format!("{step}\n{step}\n{{"),
        format!("{{\"steps\":[{step},{step},{{"),
    ] {
        let (events, end) = parse_with(&text, limits);
        assert_eq!(events.len(), 2);
        assert_eq!(end.map_err(|error| error.kind), Err(Kind::TooManySteps));
    }
    let none = Limits {
        max_steps: 0,
        ..limits
    };
    assert_eq!(kind(step, none), Err(Kind::TooManySteps));
    assert_eq!(kind("{\"steps\":[]}", none), Ok(()));
}

//! Formatos aceitos e momento em que cada evento sai.

use vereda_domain::ToolName;
use vereda_stream::{Field, Limits, StreamErrorKind as Kind, StreamEvent, StreamParser};

use crate::support::{assert_accepts, assert_rejects, parse, step};

#[test]
fn linhas_entregam_um_passo_por_linha() {
    assert_accepts(
        "{\"tool\":\"click\",\"args\":{\"id\":1}}\n\n \r\n{\"args\":{},\"tool\":\"finish\"}\r\n",
        &[
            step(ToolName::Click, r#"{"id":1}"#),
            step(ToolName::Finish, "{}"),
        ],
    );
}

#[test]
fn ultima_linha_dispensa_a_quebra() {
    assert_accepts(
        r#"{"tool":"wait","args":{}}"#,
        &[step(ToolName::Wait, "{}")],
    );
}

#[test]
fn args_ausente_vira_objeto_vazio() {
    let expected = [step(ToolName::ListWindows, "{}")];
    assert_accepts(r#"{"tool":"list_windows"}"#, &expected);
    assert_accepts(r#"{"steps":[{"tool":"list_windows"}]}"#, &expected);
}

#[test]
fn envelope_entrega_fala_passos_e_conclusao() {
    assert_accepts(
        r#"
        { "say" : "olá",
          "steps" : [ {"tool":"click","args":{"id":1}} ,
                      {"tool":"wait",
                       "args":{ }} ],
          "done" : "pronto" }
        "#,
        &[
            StreamEvent::Say("olá".to_owned()),
            step(ToolName::Click, r#"{"id":1}"#),
            step(ToolName::Wait, "{}"),
            StreamEvent::Done("pronto".to_owned()),
        ],
    );
}

#[test]
fn envelope_aceita_lista_vazia_mas_exige_steps() {
    assert_accepts(r#"{"steps":[]}"#, &[]);
    let (events, end) = parse(r#"{"say":"oi","done":"fim"}"#);
    assert!(events == [StreamEvent::Say("oi".to_owned())]);
    assert_eq!(
        end.map_err(|error| error.kind),
        Err(Kind::MissingField(Field::Steps))
    );
}

#[test]
fn done_antes_de_steps_so_sai_no_fechamento() {
    assert_accepts(
        r#"{"done":"fim","steps":[{"tool":"click"}],"say":"oi"}"#,
        &[
            step(ToolName::Click, "{}"),
            StreamEvent::Say("oi".to_owned()),
            StreamEvent::Done("fim".to_owned()),
        ],
    );
}

#[test]
fn done_nao_sai_se_o_envelope_nao_fecha() {
    assert_rejects(r#"{"steps":[],"done":"fim""#, Kind::Truncated);
}

#[test]
fn passo_sai_exatamente_no_byte_que_o_fecha() {
    for (text, after) in [
        (r#"{"tool":"click","args":{"a":"}"}}"#, 0),
        (r#"{"steps":[{"tool":"click","args":{"a":"}"}}]}"#, 2),
    ] {
        let mut parser = StreamParser::new(Limits::default());
        let mut events = Vec::new();
        let close = text.len() - after;
        for (index, byte) in text.bytes().enumerate() {
            parser.push(&[byte], &mut events).unwrap();
            let expected = usize::from(index + 1 >= close);
            assert_eq!(events.len(), expected, "byte {index}");
        }
        parser.finish().unwrap();
    }
}

#[test]
fn args_sai_compacto_e_sem_perder_valor() {
    assert_accepts(
        "{\"steps\":[{\"tool\":\"draw\",\"args\": { \"a\" : [ 1 , -2.50e+3 , [ ] , { } ] ,\n \
         \"b\\u0063\" : \"\\u00e9\\/\\n\\ud83d\\ude00\\u0001\\\"\" , \"d\" : [true,false , null]} }]}",
        &[step(
            ToolName::Draw,
            r#"{"a":[1,-2.50e+3,[],{}],"bc":"é/\n😀\u0001\"","d":[true,false,null]}"#,
        )],
    );
}

#[test]
fn chaves_do_protocolo_dentro_de_args_sao_so_dados() {
    let inner = r#"{"steps":[{"tool":"finish","args":{}}],"tool":"x","done":"{\"steps\":[]}"}"#;
    assert_accepts(
        format!(r#"{{"tool":"type_text","args":{inner}}}"#),
        &[step(ToolName::TypeText, inner)],
    );
}

#[test]
fn chave_e_ferramenta_escapadas_equivalem_as_literais() {
    assert_accepts(
        r#"{"\u0074ool":"cl\u0069ck"}"#,
        &[step(ToolName::Click, "{}")],
    );
}

#[test]
fn caractere_dividido_entre_pedacos_e_remontado() {
    let mut parser = StreamParser::new(Limits::default());
    let mut events = Vec::new();
    for byte in r#"{"say":"é😀\ud83d\ude00","steps":[]}"#.bytes() {
        parser.push(&[], &mut events).unwrap();
        parser.push(&[byte], &mut events).unwrap();
    }
    parser.finish().unwrap();
    assert!(events == [StreamEvent::Say("é😀😀".to_owned())]);
}

#[test]
fn formatos_nao_se_misturam() {
    assert_rejects(r#"{"tool":"click","steps":[]}"#, Kind::UnknownKey);
    assert_rejects(r#"{"steps":[],"tool":"click"}"#, Kind::UnknownKey);
    let (events, end) = parse("{\"tool\":\"click\"}\n{\"steps\":[]}");
    assert_eq!(events.len(), 1);
    assert_eq!(end.map_err(|error| error.kind), Err(Kind::UnknownKey));
}

#[test]
fn linhas_exigem_uma_quebra_entre_passos_e_nenhuma_dentro() {
    let (events, end) = parse(r#"{"tool":"click"} {"tool":"wait"}"#);
    assert_eq!(events.len(), 1);
    assert_eq!(end.map_err(|error| error.kind), Err(Kind::MissingNewline));
    for text in [
        "{\n\"tool\":\"click\"}",
        "{\"tool\":\n\"click\"}",
        "{\"tool\":\"click\",\"args\":{\n}}",
        "{\"tool\":\"click\"\n}",
    ] {
        assert_rejects(text, Kind::NewlineInStep);
    }
}

#[test]
fn cerca_de_codigo_e_recusada_com_erro_proprio() {
    assert_rejects("```json\n{\"steps\":[]}\n```", Kind::CodeFence);
    assert_rejects("{\"steps\":[]}\n```", Kind::CodeFence);
    let (events, end) = parse("{\"tool\":\"click\"}\n```");
    assert_eq!(events.len(), 1);
    assert_eq!(end.map_err(|error| error.kind), Err(Kind::CodeFence));
}

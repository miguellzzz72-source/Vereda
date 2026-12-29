//! O gate decide sobre os argumentos exatos que serão executados.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use vereda_domain::{Point, SnapshotGeneration, ToolName, WindowId};
use vereda_orchestrator::gate::{ActionRequest, Refusal, Rejection};
use vereda_policy::{ActionArgs, TargetMismatch, TargetSpec};

#[test]
fn o_alvo_conferido_precisa_ser_o_que_os_argumentos_citam() {
    let desk = Desk::new();
    let refuse = |request: &ActionRequest| {
        let result = desk.gate.evaluate(request, &live(), None);
        rejected(result)
    };
    // Conferir "Negrito" e clicar em "Enviar".
    let mut swapped = desk.click(0, BOLD);
    swapped.args = desk.click(0, SEND).args;
    assert_eq!(refuse(&swapped), Rejection::TargetNotInArguments);
    // Colar vai para o foco, que precisa ser conferido.
    let mut paste = desk.on_focus(1, ToolName::WriteClipboard, r#"{"text":"a","paste":true}"#);
    paste.target = TargetSpec::Desktop;
    assert_eq!(refuse(&paste), Rejection::TargetNotInArguments);
    let unknown = desk.on_focus(2, ToolName::PressKeys, r#"{"keys":"tab","forca":1}"#);
    assert_eq!(refuse(&unknown), Rejection::UnreadableArguments);
}

#[test]
fn a_autorizacao_de_fechar_vale_para_a_janela_citada() {
    let desk = Desk::new();
    let mut other = window();
    other.identity.id = WindowId(2);
    other.identity.process_name = "editor.exe".into();
    let mut now = live();
    now.windows.push(other.clone());

    let mut close = desk.open_url(0);
    close.tool = ToolName::ControlWindow;
    close.args = ActionArgs::parse(r#"{"action":"close","window":2}"#).unwrap();
    close.target = TargetSpec::Window {
        window: window().identity,
    };
    let result = desk.gate.evaluate(&close, &now, None);
    assert_eq!(rejected(result), Rejection::TargetNotInArguments);

    close.target = TargetSpec::Window {
        window: other.identity.clone(),
    };
    let Err(Refusal::NeedsConsent(needed)) = desk.gate.evaluate(&close, &now, None) else {
        panic!("fechar precisa de autorização");
    };
    assert_eq!(needed.request.target().spec(), &close.target);
    let grant = desk.authority.approve(needed.request).unwrap();
    // A janela 2 passou a ser de outro processo.
    now.windows[1].identity.process_id = 999;
    let result = desk.gate.evaluate(&close, &now, Some(grant));
    let changed = Rejection::Target(TargetMismatch::WindowChanged);
    assert_eq!(rejected(result), changed);
}

fn drag(desk: &Desk, args: &str, from: Point) -> ActionRequest {
    let mut request = desk.click(0, BOLD);
    request.tool = ToolName::Drag;
    request.args = ActionArgs::parse(args).unwrap();
    request.target = TargetSpec::Point {
        window: window().identity,
        generation: SnapshotGeneration(1),
        at: from,
    };
    request
}

#[test]
fn os_dois_lados_de_um_arrasto_contam() {
    let evaluate = |args: &str, from| {
        let desk = Desk::new();
        let request = drag(&desk, args, from);
        desk.gate.evaluate(&request, &live(), None).map(drop)
    };
    // Negrito fica em y=120, Excluir em y=160 e Enviar em y=80.
    let bold = Point { x: 20, y: 125 };
    let on_bold = r#"{"from":{"at":{"x":20,"y":125}},"to":{"at":{"x":60,"y":125}}}"#;
    assert!(evaluate(on_bold, bold).is_ok());
    for end in [
        r#"{"on":"e4"}"#,
        r#"{"at":{"x":20,"y":165}}"#,
        r#"{"at":{"x":500,"y":500}}"#,
    ] {
        let args = format!(r#"{{"from":{{"at":{{"x":20,"y":125}}}},"to":{end}}}"#);
        assert!(asks(evaluate(&args, bold)), "{end}");
    }
    let outside = r#"{"from":{"at":{"x":20,"y":125}},"to":{"at":{"x":2000,"y":5}}}"#;
    let result = evaluate(outside, bold);
    let expected = Rejection::Target(TargetMismatch::OutsideWindow);
    assert_eq!(rejected(result), expected);
}

#[test]
fn todo_ponto_de_um_desenho_conta() {
    let desk = Desk::new();
    let mut request = drag(
        &desk,
        r#"{"strokes":[[{"x":20,"y":125},{"x":60,"y":125}],[{"x":20,"y":85},{"x":21,"y":85}]]}"#,
        Point { x: 20, y: 125 },
    );
    request.tool = ToolName::Draw;
    assert!(asks(desk.gate.evaluate(&request, &live(), None)));
}

#[test]
fn colar_depois_de_copiar_vale_como_digitar() {
    let desk = Desk::new();
    let paste = |seq| {
        desk.gate
            .evaluate(&desk.press(seq, "ctrl+v"), &live(), None)
    };
    assert!(paste(0).is_ok());
    let copy = |seq, text: &str| {
        let args = format!(r#"{{"text":"{text}"}}"#);
        desk.run(&desk.on_focus(seq, ToolName::WriteClipboard, &args));
    };
    copy(1, r"apagar\n");
    assert!(asks(paste(2)));
    // Copiar com o teclado pode não ter copiado nada: o texto antigo segue lá.
    desk.run(&desk.press(3, "ctrl+c"));
    assert!(asks(paste(4)));
    copy(5, "oi");
    assert!(paste(6).is_ok());
    desk.run(&desk.on_focus(7, ToolName::CopyFiles, r#"{"paths":["/home/ana/a.png"]}"#));
    assert!(asks(paste(8)));
}

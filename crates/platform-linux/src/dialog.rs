//! Uma pergunta de sim ou não, para quando não há interface aberta.

use std::process::{Command, Stdio};

/// Pergunta com o programa de diálogos da área de trabalho. Sem nenhum, a resposta é não.
pub fn confirm(title: &str, question: &str) -> bool {
    let zenity = [
        "--question",
        "--no-markup",
        "--default-cancel",
        "--title",
        title,
        "--text",
        question,
    ];
    // O KDialog lê HTML: um texto da tela não pode mudar a aparência da pergunta.
    let plain = question.replace('&', "&amp;").replace('<', "&lt;");
    let plain = plain.replace('\n', "<br>");
    let kdialog = ["--title", title, "--warningyesno", &plain];
    let ask = |program: &str, arguments: &[&str]| {
        let mut command = Command::new(program);
        command.args(arguments).stdin(Stdio::null());
        command.status().ok().map(|status| status.success())
    };
    ask("zenity", &zenity)
        .or_else(|| ask("kdialog", &kdialog))
        .unwrap_or(false)
}

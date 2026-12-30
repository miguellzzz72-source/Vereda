//! Uma pergunta de sim ou não em janela do sistema, para quando não há interface aberta.

use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
};
use windows::core::PCWSTR;

/// O sistema para no primeiro zero: um no meio do texto esconderia o resto da pergunta.
fn wide(text: &str) -> Vec<u16> {
    let text = text.replace('\0', "\u{fffd}");
    text.encode_utf16().chain(Some(0)).collect()
}

/// Pergunta e espera a resposta. Enter e Esc valem não, para que uma tecla apertada sem
/// querer não autorize nada.
pub fn confirm(title: &str, question: &str) -> bool {
    let (title, question) = (wide(title), wide(question));
    let style = MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND;
    // SAFETY: os dois textos terminam em zero e vivem até a chamada voltar; não há janela
    // dona.
    let answer = unsafe {
        MessageBoxW(
            None,
            PCWSTR(question.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
        )
    };
    answer == IDYES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_texto_vai_inteiro_ate_um_unico_zero_no_fim() {
        let text = wide("a\0b");
        assert_eq!(text, [97, 0xfffd, 98, 0]);
    }
}

//! Das teclas do domínio para as do Windows, sem chamar o sistema.

use vereda_domain::{Key, Modifier, Modifiers};
use windows::Win32::UI::Input::KeyboardAndMouse as vk;

/// Uma tecla física: o código virtual e se ela é do bloco "estendido".
///
/// Setas, Home e companhia compartilham o código físico com o teclado numérico; sem
/// a marca, o Num Lock ligado as transformaria em números.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PhysicalKey {
    pub(crate) code: u16,
    pub(crate) extended: bool,
}

/// A tecla e se o leiaute atual exige Shift para produzir o caractere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stroke {
    pub(crate) key: PhysicalKey,
    pub(crate) shift: bool,
}

fn plain(code: vk::VIRTUAL_KEY) -> PhysicalKey {
    PhysicalKey {
        code: code.0,
        extended: false,
    }
}

fn extended(code: vk::VIRTUAL_KEY) -> PhysicalKey {
    PhysicalKey {
        code: code.0,
        extended: true,
    }
}

pub(crate) const ENTER: PhysicalKey = PhysicalKey {
    code: vk::VK_RETURN.0,
    extended: false,
};
pub(crate) const SHIFT: PhysicalKey = PhysicalKey {
    code: vk::VK_LSHIFT.0,
    extended: false,
};

pub(crate) fn modifier(modifier: Modifier) -> PhysicalKey {
    match modifier {
        Modifier::Ctrl => plain(vk::VK_LCONTROL),
        Modifier::Alt => plain(vk::VK_LMENU),
        Modifier::Shift => SHIFT,
        Modifier::Meta => extended(vk::VK_LWIN),
    }
}

pub(crate) fn modifiers(held: Modifiers) -> Vec<PhysicalKey> {
    [
        (held.ctrl, Modifier::Ctrl),
        (held.alt, Modifier::Alt),
        (held.shift, Modifier::Shift),
        (held.meta, Modifier::Meta),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, which)| modifier(which))
    .collect()
}

/// Resposta do leiaute para um caractere: código virtual e estado do Shift, Ctrl e
/// Alt, como `VkKeyScanEx` devolve. `None` se o leiaute não tem o caractere.
pub(crate) type LayoutAnswer = Option<(u8, u8)>;

const NEEDS_SHIFT: u8 = 1;

/// Traduz a tecla. `command` diz se há Ctrl, Alt ou Win no atalho.
///
/// `None` quando o leiaute não consegue produzir a tecla sem AltGr.
pub(crate) fn stroke(
    key: Key,
    command: bool,
    layout: impl FnOnce(char) -> LayoutAnswer,
) -> Option<Stroke> {
    let key = match key {
        Key::Char(c) => return character(c, command, layout),
        Key::Function(number @ 1..=24) => PhysicalKey {
            code: vk::VK_F1.0 + u16::from(number) - 1,
            extended: false,
        },
        Key::Function(_) => return None,
        Key::Enter => ENTER,
        Key::Escape => plain(vk::VK_ESCAPE),
        Key::Tab => plain(vk::VK_TAB),
        Key::Space => plain(vk::VK_SPACE),
        Key::Backspace => plain(vk::VK_BACK),
        Key::Delete => extended(vk::VK_DELETE),
        Key::Insert => extended(vk::VK_INSERT),
        Key::Up => extended(vk::VK_UP),
        Key::Down => extended(vk::VK_DOWN),
        Key::Left => extended(vk::VK_LEFT),
        Key::Right => extended(vk::VK_RIGHT),
        Key::Home => extended(vk::VK_HOME),
        Key::End => extended(vk::VK_END),
        Key::PageUp => extended(vk::VK_PRIOR),
        Key::PageDown => extended(vk::VK_NEXT),
    };
    Some(Stroke { key, shift: false })
}

fn character(c: char, command: bool, layout: impl FnOnce(char) -> LayoutAnswer) -> Option<Stroke> {
    let fixed = |shift| {
        // No Windows, o código de letras e dígitos é o próprio ASCII maiúsculo.
        let code = u16::try_from(u32::from(c.to_ascii_uppercase())).ok()?;
        let key = PhysicalKey {
            code,
            extended: false,
        };
        Some(Stroke { key, shift })
    };
    // Atalhos usam a tecla, e não o caractere: Ctrl+C vale até no leiaute russo e
    // Ctrl+1 vale no francês, onde `1` sozinho exige Shift.
    if c.is_ascii_lowercase() || (command && c.is_ascii_digit()) {
        return fixed(false);
    }
    let (code, state) = layout(c)?;
    if state & !NEEDS_SHIFT != 0 {
        return None;
    }
    let key = PhysicalKey {
        code: u16::from(code),
        extended: false,
    };
    Some(Stroke {
        key,
        shift: state & NEEDS_SHIFT != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_layout(_: char) -> LayoutAnswer {
        None
    }

    fn code(key: Key) -> PhysicalKey {
        stroke(key, false, no_layout).unwrap().key
    }

    #[test]
    fn teclas_de_navegacao_sao_estendidas() {
        for key in [
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Insert,
            Key::Delete,
        ] {
            assert!(code(key).extended, "{key:?}");
        }
        for key in [
            Key::Enter,
            Key::Tab,
            Key::Escape,
            Key::Space,
            Key::Backspace,
        ] {
            assert!(!code(key).extended, "{key:?}");
        }
    }

    #[test]
    fn teclas_de_funcao_vao_de_f1_a_f24() {
        assert_eq!(code(Key::Function(1)).code, 0x70);
        assert_eq!(code(Key::Function(24)).code, 0x87);
        assert_eq!(stroke(Key::Function(0), false, no_layout), None);
        assert_eq!(stroke(Key::Function(25), false, no_layout), None);
    }

    #[test]
    fn letra_nao_depende_do_leiaute() {
        assert_eq!(code(Key::Char('c')).code, u16::from(b'C'));
    }

    #[test]
    fn digito_com_ctrl_usa_a_tecla_e_sozinho_usa_o_leiaute() {
        let french = |c| (c == '1').then_some((b'1', NEEDS_SHIFT));
        let alone = stroke(Key::Char('1'), false, french).unwrap();
        assert!(alone.shift);
        let shortcut = stroke(Key::Char('1'), true, french).unwrap();
        assert!(!shortcut.shift);
        assert_eq!(shortcut.key, alone.key);
    }

    #[test]
    fn pontuacao_segue_o_leiaute() {
        // ABNT2: a barra tem tecla própria.
        let slash = stroke(Key::Char('/'), true, |_| Some((0xC1, 0))).unwrap();
        assert_eq!((slash.key.code, slash.shift), (0xC1, false));
        // Alemão: a barra é Shift+7.
        let slash = stroke(Key::Char('/'), true, |_| Some((b'7', 1))).unwrap();
        assert!(slash.shift);
    }

    #[test]
    fn caractere_que_pede_altgr_ou_nao_existe_e_recusado() {
        assert_eq!(stroke(Key::Char('['), false, |_| Some((b'8', 6))), None);
        assert_eq!(stroke(Key::Char('['), false, no_layout), None);
    }

    #[test]
    fn modificadores_na_ordem_canonica() {
        let all = Modifiers {
            ctrl: true,
            alt: true,
            shift: true,
            meta: true,
        };
        let codes: Vec<u16> = modifiers(all).iter().map(|k| k.code).collect();
        assert_eq!(codes, [0xA2, 0xA4, 0xA0, 0x5B]);
        assert!(modifiers(Modifiers::default()).is_empty());
    }
}

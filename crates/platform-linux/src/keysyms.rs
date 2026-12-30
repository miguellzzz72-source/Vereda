//! Teclas do Vereda e caracteres nos códigos do X11, e onde cada um está no teclado. Só
//! dados.

use vereda_domain::{Key, Modifier};

pub(crate) const RETURN: u32 = 0xff0d;
/// Nenhuma tecla: marca um lugar vazio do mapa.
pub(crate) const NONE: u32 = 0;

pub(crate) fn of_key(key: Key) -> Option<u32> {
    Some(match key {
        Key::Char(c) => of_char(c)?,
        Key::Function(number) => 0xffbe + u32::from(number.checked_sub(1)?),
        Key::Enter => RETURN,
        Key::Escape => 0xff1b,
        Key::Tab => 0xff09,
        Key::Space => 0x20,
        Key::Backspace => 0xff08,
        Key::Delete => 0xffff,
        Key::Insert => 0xff63,
        Key::Left => 0xff51,
        Key::Up => 0xff52,
        Key::Right => 0xff53,
        Key::Down => 0xff54,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::Home => 0xff50,
        Key::End => 0xff57,
    })
}

pub(crate) fn of_modifier(modifier: Modifier) -> u32 {
    match modifier {
        Modifier::Shift => 0xffe1,
        Modifier::Ctrl => 0xffe3,
        Modifier::Alt => 0xffe9,
        Modifier::Meta => 0xffeb,
    }
}

/// `None` para caracteres de controle, que não são texto. O Latin-1 tem os mesmos números
/// do Unicode; o resto leva uma marca.
pub(crate) fn of_char(c: char) -> Option<u32> {
    match u32::from(c) {
        0x0a => Some(RETURN),
        code @ (0x20..=0x7e | 0xa0..=0xff) => Some(code),
        code if !c.is_control() => Some(0x0100_0000 | code),
        _ => None,
    }
}

/// O mapa do teclado como o servidor o entrega: `width` símbolos por tecla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Keymap {
    pub(crate) first: u8,
    pub(crate) width: usize,
    pub(crate) symbols: Vec<u32>,
}

/// Uma tecla e se ela precisa de Shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stroke {
    pub(crate) code: u8,
    pub(crate) shift: bool,
}

impl Keymap {
    fn keys(&self) -> impl Iterator<Item = (u8, &[u32])> {
        let codes = (0..=u8::MAX).map(|offset| self.first.checked_add(offset));
        let rows = self.symbols.chunks(self.width.max(1));
        codes.zip(rows).filter_map(|(code, row)| Some((code?, row)))
    }

    /// A tecla que dá este símbolo sozinha ou com Shift, no primeiro leiaute.
    pub(crate) fn find(&self, symbol: u32) -> Option<Stroke> {
        let at = |level: usize| {
            let mut keys = self.keys();
            keys.find(|(_, row)| level < 2 && row.get(level) == Some(&symbol))
                .map(|(code, _)| Stroke {
                    code,
                    shift: level == 1,
                })
        };
        at(0).or_else(|| at(1))
    }

    /// A tecla de letra maiúscula muitas vezes só traz a minúscula no mapa.
    pub(crate) fn find_char(&self, c: char) -> Option<Stroke> {
        let symbol = of_char(c)?;
        self.find(symbol).or_else(|| {
            let lower = c.to_ascii_lowercase();
            let is_upper = c.is_ascii_uppercase();
            let stroke = is_upper.then(|| self.find(u32::from(lower)))??;
            (!stroke.shift).then_some(Stroke {
                shift: true,
                ..stroke
            })
        })
    }

    /// Uma tecla que não faz nada, para emprestar a um símbolo que o teclado não tem.
    pub(crate) fn spare(&self) -> Option<u8> {
        let mut keys: Vec<_> = self.keys().collect();
        keys.reverse();
        keys.into_iter()
            .find(|(_, row)| row.iter().all(|symbol| *symbol == NONE))
            .map(|(code, _)| code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tecla 8 vazia, 9 `a A`, 10 `1 !`, 11 só `q`, 12 vazia.
    fn map() -> Keymap {
        Keymap {
            first: 8,
            width: 2,
            symbols: vec![0, 0, 0x61, 0x41, 0x31, 0x21, 0x71, 0, 0, 0],
        }
    }

    #[test]
    fn caracteres_viram_simbolos() {
        assert_eq!(of_char('ç'), Some(0xe7));
        assert_eq!(of_char('€'), Some(0x0100_20ac));
        assert_eq!(of_char('😀'), Some(0x0101_f600));
        assert_eq!(of_char('\n'), Some(RETURN));
        assert_eq!(of_char('\t'), None);
        assert_eq!(of_key(Key::Function(1)), Some(0xffbe));
    }

    #[test]
    fn acha_a_tecla_e_o_shift() {
        let find = |c| map().find_char(c).map(|s| (s.code, s.shift));
        assert_eq!(find('a'), Some((9, false)));
        assert_eq!(find('A'), Some((9, true)));
        assert_eq!(find('!'), Some((10, true)));
        assert_eq!(find('Q'), Some((11, true)));
        assert_eq!(find('ç'), None);
    }

    #[test]
    fn empresta_a_ultima_tecla_vazia() {
        assert_eq!(map().spare(), Some(12));
        let full = Keymap {
            symbols: vec![1, 1],
            ..map()
        };
        assert_eq!(full.spare(), None);
    }
}

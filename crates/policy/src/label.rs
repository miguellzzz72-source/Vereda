//! Rótulos da tela reduzidos a palavras comparáveis.
//!
//! Acento, caixa, letras largas, caracteres invisíveis e `&` de atalho não
//! mudam o resultado. Quem escreve o rótulo pode querer enganar: para achar uma
//! palavra perigosa também valem letras separadas (`E n v i a r`), números no
//! lugar de letras (`Env1ar`) e símbolos (`🗑`). A frase sempre começa e termina
//! no limite de uma palavra.

/// O que dá para dizer sobre um rótulo sem consultar regra nenhuma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Readability {
    Readable,
    /// Vazio ou só com símbolos, como um botão que é apenas um ícone.
    Empty,
    /// Tem letras que as regras não cobrem.
    Foreign,
    /// O que se vê não é o que está escrito: alfabetos misturados numa palavra,
    /// letras decorativas ou texto invertido. Um rótulo honesto não precisa disso.
    Disguised,
}

/// Onde a frase precisa aparecer no rótulo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Position {
    #[default]
    Anywhere,
    Start,
    Whole,
}

pub(crate) struct Label {
    /// As leituras possíveis: `Salvar&Enviar` pode ser uma palavra ou duas.
    readings: Vec<Vec<String>>,
    /// Quantas leituras, do início, são o texto como escrito.
    literal: usize,
    pub(crate) readability: Readability,
}

impl Label {
    pub(crate) fn new(text: &str) -> Self {
        let mut readings = Vec::new();
        read(text, &mut readings);
        let literal = readings.len();
        for one in ['i', 'l'] {
            read(&undisguise(text, one), &mut readings);
        }
        let readability = if is_disguised(text) {
            Readability::Disguised
        } else if readings[..literal].iter().all(Vec::is_empty) {
            Readability::Empty
        } else if text.chars().any(is_foreign) {
            Readability::Foreign
        } else {
            Readability::Readable
        };
        Self {
            readings,
            literal,
            readability,
        }
    }

    /// Para achar um perigo: aceita disfarces. `phrase` já vem de [`words`].
    pub(crate) fn matches(&self, phrase: &[String], position: Position) -> bool {
        let phrase = phrase.concat();
        !phrase.is_empty()
            && self.readings.iter().any(|reading| match position {
                Position::Anywhere => {
                    (0..reading.len()).any(|start| spells(&reading[start..], &phrase))
                }
                Position::Start => spells(reading, &phrase),
                Position::Whole => reading.concat() == phrase,
            })
    }

    /// Para dispensar uma pergunta: só o texto como escrito.
    pub(crate) fn is_exactly(&self, phrase: &[String]) -> bool {
        !phrase.is_empty() && self.readings[..self.literal].iter().any(|r| r == phrase)
    }
}

/// As primeiras palavras, emendadas, formam `phrase`.
fn spells(words: &[String], phrase: &str) -> bool {
    let mut rest = phrase;
    for word in words {
        match rest.strip_prefix(word.as_str()) {
            Some("") => return true,
            Some(left) => rest = left,
            None => return false,
        }
    }
    false
}

fn read(text: &str, readings: &mut Vec<Vec<String>>) {
    for source in [text.replace('&', ""), text.replace('&', " ")] {
        for split_camel in [false, true] {
            let reading = words(&source, split_camel);
            if !readings.contains(&reading) {
                readings.push(reading);
            }
        }
    }
}

/// Troca símbolos e números pelas letras ou palavras que eles representam.
/// `one` é a letra que o `1` imita: `i` ou `l`.
fn undisguise(text: &str, one: char) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '0' => out.push('o'),
            '1' | '|' | '!' => out.push(one),
            '3' | '€' => out.push('e'),
            '4' | '@' => out.push('a'),
            '5' | '$' => out.push('s'),
            // As letras que formam bandeiras.
            '\u{1f1e6}'..='\u{1f1ff}' => {
                out.extend(char::from_u32(u32::from(c) - 0x1f1e6 + u32::from('a')));
            }
            '🗑' | '🚮' => out.push_str(" lixeira "),
            '📤' | '📨' => out.push_str(" enviar "),
            '💳' | '💸' => out.push_str(" pagar "),
            c => out.push(c),
        }
    }
    out
}

/// Palavras normalizadas de um texto. Letras e números se separam (`Enviar2`).
pub(crate) fn words(text: &str, split_camel: bool) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut previous: Option<char> = None;
    for c in text.chars().map(narrow).filter(|c| !is_ignorable(*c)) {
        let boundary = !c.is_alphanumeric()
            || previous.is_some_and(|p| {
                p.is_numeric() != c.is_numeric()
                    || (split_camel && p.is_lowercase() && c.is_uppercase())
            });
        if boundary && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            // `İ` minúsculo vira `i` mais um acento combinante.
            let lower = c.to_lowercase().filter(|c| !is_ignorable(*c));
            word.extend(lower.map(without_accent));
            previous = Some(c);
        } else {
            previous = None;
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Letras de largura cheia (`Ｓｅｎｄ`) viram as comuns.
fn narrow(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c),
        _ => c,
    }
}

/// Acentos combinantes, apóstrofos e caracteres que não aparecem na tela.
fn is_ignorable(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36f}'
            | '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\''
            | '\u{2018}'
            | '\u{2019}'
            | '\u{2bc}'
            | '\u{b4}'
            | '`'
    )
}

/// Letra que não se reduz a uma das 26. `Ƨ` e `ṇ` são latinas, mas uma regra
/// escrita com `s` e `n` não as acharia.
fn is_foreign(c: char) -> bool {
    let c = narrow(c);
    let known = matches!(c, 'ª' | 'º' | 'ß' | 'æ' | 'Æ' | 'œ' | 'Œ' | 'µ');
    let mut lower = c.to_lowercase().filter(|c| !is_ignorable(*c));
    c.is_alphabetic() && !known && !lower.all(|c| without_accent(c).is_ascii())
}

fn is_disguised(text: &str) -> bool {
    // Inverte a ordem do que vem depois: `dneS` aparece como `Send`.
    if text.contains(['\u{202d}', '\u{202e}']) || text.chars().any(is_decorative) {
        return true;
    }
    let visible: Vec<char> = text.chars().filter(|c| !is_ignorable(*c)).collect();
    visible.split(|c| !c.is_alphabetic()).any(|word| {
        word.iter().any(|c| narrow(*c).is_ascii()) && word.iter().any(|c| is_lookalike(*c))
    })
}

/// Letras de enfeite, que nenhum idioma usa para escrever.
fn is_decorative(c: char) -> bool {
    c.is_alphabetic()
        && matches!(
            c,
            '\u{1d00}'..='\u{1d7f}'
                | '\u{2460}'..='\u{24ff}'
                | '\u{1d400}'..='\u{1d7ff}'
                | '\u{1f100}'..='\u{1f1ff}'
        )
}

/// Alfabetos com letras iguais às latinas: fonético, grego, cirílico, armênio,
/// cherokee, copta e lisu.
fn is_lookalike(c: char) -> bool {
    matches!(
        c,
        '\u{250}'..='\u{2ff}'
            | '\u{370}'..='\u{58f}'
            | '\u{13a0}'..='\u{13ff}'
            | '\u{1c80}'..='\u{1c8f}'
            | '\u{1f00}'..='\u{1fff}'
            | '\u{2c80}'..='\u{2cff}'
            | '\u{a4d0}'..='\u{a4ff}'
            | '\u{a640}'..='\u{a69f}'
            | '\u{ab70}'..='\u{abbf}'
    )
}

fn without_accent(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ạ' | 'ả' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ẽ' | 'ẹ' | 'ẻ' => 'e',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ị' => 'i',
        'ñ' | 'ń' | 'ň' | 'ņ' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ọ' | 'ỏ' => 'o',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ụ' | 'ủ' => 'u',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ź' | 'ż' | 'ž' => 'z',
        'ď' | 'đ' => 'd',
        'ĺ' | 'ľ' | 'ł' => 'l',
        'ŕ' | 'ř' => 'r',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' => 'h',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ŵ' => 'w',
        c => c,
    }
}

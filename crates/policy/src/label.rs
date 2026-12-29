//! Rótulos da tela reduzidos a palavras comparáveis.
//!
//! Acento, caixa, letras largas, caracteres invisíveis e `&` de atalho não
//! mudam o resultado. A comparação é sempre entre palavras inteiras.

/// O que dá para dizer sobre um rótulo sem consultar regra nenhuma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Readability {
    Readable,
    /// Vazio ou só com símbolos, como um botão que é apenas um ícone.
    Empty,
    /// Tem letras de um alfabeto que as regras não cobrem, ou que imitam o latino.
    Foreign,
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
    pub(crate) readability: Readability,
}

impl Label {
    pub(crate) fn new(text: &str) -> Self {
        let mut readings = Vec::new();
        for source in [text.replace('&', ""), text.replace('&', " ")] {
            for split_camel in [false, true] {
                let reading = words(&source, split_camel);
                if !readings.contains(&reading) {
                    readings.push(reading);
                }
            }
        }
        let readability = if readings.iter().all(Vec::is_empty) {
            Readability::Empty
        } else if text.chars().any(is_foreign) {
            Readability::Foreign
        } else {
            Readability::Readable
        };
        Self {
            readings,
            readability,
        }
    }

    /// `phrase` já vem de [`words`].
    pub(crate) fn matches(&self, phrase: &[String], position: Position) -> bool {
        !phrase.is_empty()
            && self.readings.iter().any(|reading| match position {
                Position::Anywhere => reading.windows(phrase.len()).any(|part| part == phrase),
                Position::Start => reading.starts_with(phrase),
                Position::Whole => reading == phrase,
            })
    }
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

fn is_foreign(c: char) -> bool {
    let c = narrow(c);
    let latin = matches!(c, '\0'..='\u{24f}' | '\u{1e00}'..='\u{1eff}');
    c.is_alphanumeric() && !latin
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
        c => c,
    }
}

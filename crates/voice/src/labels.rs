//! Acerta a grafia do que foi dito pelos nomes que estão na tela.
//!
//! O som não diz se é "Tiago" ou "Thiago", mas a janela diz. Só troca palavras que soam
//! iguais: "Fernando" nunca vira "Fernanda", por mais parecidos que os nomes sejam.

/// Rótulo mais longo que isto é um parágrafo, não um nome.
const LONGEST: usize = 5;
/// Som mais curto que isto casa com coisas demais.
const SHORTEST_KEY: usize = 3;

/// Minúsculas, sem acento e sem pontuação.
pub(crate) fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase().chars().map(plain).collect())
        .collect()
}

fn plain(letter: char) -> char {
    match letter {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

/// Como a palavra soa: grafias diferentes do mesmo som dão a mesma chave.
fn sound(words: &[String]) -> String {
    let text = words.concat();
    let letters: Vec<char> = text.chars().collect();
    let mut key = String::new();
    let mut at = 0;
    while let Some(&letter) = letters.get(at) {
        let next = letters.get(at + 1).copied();
        let soft = matches!(next, Some('e' | 'i' | 'y'));
        let (heard, taken) = match (letter, next) {
            ('p', Some('h')) => ('f', 2),
            // "ch" e "sh" são um som só; "lh" e "nh" mudam a palavra.
            ('c' | 's', Some('h')) => ('x', 2),
            ('l' | 'n', Some('h')) => (letter.to_ascii_uppercase(), 2),
            ('t', Some('h')) => ('t', 2),
            ('q', Some('u')) => ('k', 2),
            ('c', Some('k')) => ('k', 2),
            ('c', _) if soft => ('s', 1),
            ('c' | 'q', _) => ('k', 1),
            ('y', _) => ('i', 1),
            ('z', _) => ('s', 1),
            ('w', _) => ('v', 1),
            ('h', _) => {
                at += 1;
                continue;
            }
            (other, _) => (other, 1),
        };
        // Letra dobrada soa como uma só, menos o "r": "caro" não é "carro".
        if heard == 'r' || !key.ends_with(heard) {
            key.push(heard);
        }
        at += taken;
    }
    key
}

/// Troca, em `said`, os trechos que soam como um rótulo da tela pela grafia dele.
pub fn match_labels(said: &str, labels: &[&str]) -> String {
    let known: Vec<(usize, String, &str)> = labels
        .iter()
        .map(|label| (words(label), label.trim()))
        .filter(|(words, _)| (1..=LONGEST).contains(&words.len()))
        .map(|(words, label)| (words.len(), sound(&words), label))
        .filter(|(_, key, _)| key.len() >= SHORTEST_KEY)
        .collect();
    let mut spoken: Vec<String> = said.split_whitespace().map(str::to_owned).collect();
    let mut at = 0;
    while at < spoken.len() {
        let found = (1..=LONGEST.min(spoken.len() - at))
            .rev()
            .find_map(|count| {
                let heard = &spoken[at..at + count];
                Some((count, spelled(heard, &known)?))
            });
        if let Some((count, right)) = found {
            spoken.splice(at..at + count, [right]);
        }
        at += 1;
    }
    spoken.join(" ")
}

/// A grafia certa do trecho, se um rótulo e só um soar igual a ele.
fn spelled(heard: &[String], known: &[(usize, String, &str)]) -> Option<String> {
    let whole = heard.join(" ");
    let core = whole.trim_matches(|c: char| !c.is_alphanumeric());
    let plain = words(core);
    // Pontuação no meio separa duas coisas.
    if plain.len() != heard.len() {
        return None;
    }
    let key = sound(&plain);
    let mut matching = known.iter().filter(|(_, k, _)| *k == key).map(|k| k.2);
    let label = matching.next()?;
    let same = |other: &str| words(other) == words(label);
    // Já está certo, ou há dois nomes possíveis e só a pessoa sabe qual.
    if plain == words(label) || !matching.all(same) {
        return None;
    }
    Some(whole.replacen(core, label, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usa_a_grafia_que_esta_na_tela() {
        for (said, labels, right) in [
            (
                "Abre a conversa do Tiago.",
                &["Thiago"][..],
                "Abre a conversa do Thiago.",
            ),
            (
                "manda para Rafael Sousa, agora",
                &["Raphael Souza"],
                "manda para Raphael Souza, agora",
            ),
            ("clica em cessão", &["Sessão"], "clica em Sessão"),
            ("abre o What Sapp", &["WhatsApp"], "abre o WhatsApp"),
        ] {
            assert_eq!(match_labels(said, labels), right);
        }
    }

    #[test]
    fn nomes_parecidos_que_soam_diferente_ficam_como_foram_ditos() {
        for (said, labels) in [
            ("manda para Fernando", &["Fernanda"][..]),
            ("manda para Maria", &["Mario", "Mariana"]),
            ("abre o caro", &["Carro"]),
            ("clica em filha", &["Fila"]),
            ("apaga a nota dez", &["Nota doze"]),
        ] {
            assert_eq!(match_labels(said, labels), said);
        }
    }

    #[test]
    fn na_duvida_entre_dois_rotulos_nao_escolhe() {
        let labels = ["Thiago", "Tiago", "Thyago"];
        assert_eq!(
            match_labels("fala com o Tyago", &labels),
            "fala com o Tyago"
        );
        assert_eq!(
            match_labels("fala com o Tiago", &labels),
            "fala com o Tiago"
        );
    }

    #[test]
    fn nao_mexe_em_acentos_nem_em_palavras_curtas() {
        assert_eq!(
            match_labels("vai para casa", &["Pará", "Só", "CASA"]),
            "vai para casa"
        );
        assert_eq!(match_labels("e se for", &["É", "Sé"]), "e se for");
        assert_eq!(match_labels("", &["Nada"]), "");
        assert_eq!(match_labels("oi", &["", "…"]), "oi");
    }
}

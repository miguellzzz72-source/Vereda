//! Onde é honesto ter ajuda.
//!
//! Usar uma máquina contra outra pessoa é trapaça e bane contas. Só passam endereços em
//! que o adversário é um computador ou não há adversário; tudo o que não se reconhece fica
//! de fora.

/// Uma página de xadrez em que ajuda é permitida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Venue {
    /// Partida contra o computador.
    Bots,
    /// Tabuleiro de análise ou de estudo, sem adversário.
    Analysis,
}

const PLACES: &[(&str, &[&str], Venue)] = &[
    ("chess.com", &["play", "computer"], Venue::Bots),
    ("chess.com", &["game", "computer"], Venue::Bots),
    ("chess.com", &["analysis"], Venue::Analysis),
    ("chess.com", &["practice"], Venue::Analysis),
    ("lichess.org", &["analysis"], Venue::Analysis),
    ("lichess.org", &["editor"], Venue::Analysis),
    ("lichess.org", &["practice"], Venue::Analysis),
];

impl Venue {
    /// Lê o endereço como o navegador o mostra, com ou sem `https://` e `www.`.
    pub fn of(address: &str) -> Option<Self> {
        let address = address.trim();
        // Uma parte antes de `@` ou uma barra invertida só servem para enganar.
        if address.contains(['@', '\\', '%']) || address.contains(char::is_whitespace) {
            return None;
        }
        let address = address.strip_prefix("https://").unwrap_or(address);
        let address = address.split(['?', '#']).next()?;
        let (host, path) = address.split_once('/')?;
        let host = host.to_ascii_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host);
        let mut path: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        if path.iter().any(|part| matches!(*part, "." | "..")) {
            return None;
        }
        // O site traduzido põe o idioma antes: `chess.com/pt-BR/play/computer`.
        if path.first().is_some_and(|part| is_language(part)) {
            path.remove(0);
        }
        let known = PLACES.iter();
        let mut known = known.filter(|(site, _, _)| *site == host);
        known.find_map(|(_, start, venue)| path.starts_with(start).then_some(*venue))
    }
}

fn is_language(part: &str) -> bool {
    let (language, region) = part.split_once(['-', '_']).unwrap_or((part, "xx"));
    let is_code = |code: &str| code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic());
    is_code(language) && is_code(region)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_contra_o_computador_ou_em_analise() {
        for (address, venue) in [
            ("chess.com/play/computer", Venue::Bots),
            ("https://www.chess.com/play/computer?bot=x", Venue::Bots),
            ("chess.com/pt-BR/play/computer", Venue::Bots),
            ("www.chess.com/analysis?tab=analysis", Venue::Analysis),
            ("lichess.org/analysis/standard", Venue::Analysis),
        ] {
            assert_eq!(Venue::of(address), Some(venue), "{address}");
        }
        for address in [
            "",
            "chess.com",
            "chess.com/play",
            "chess.com/play/online",
            "chess.com/play/online/new",
            "chess.com/game/live/123",
            "chess.com/game/daily/123",
            "chess.com/puzzles/rated",
            // No lichess, a partida contra o computador tem o mesmo tipo de endereço que
            // a partida contra alguém.
            "lichess.org/AbCdEfGh",
            "lichess.org",
            "chess.com.exemplo.net/play/computer",
            "exemplo.net/chess.com/play/computer",
            "chess.com@exemplo.net/play/computer",
            "http://chess.com/play/computer",
            "chess.com/play/computer/../online",
            "chess.com/play/computerx",
            "jogar chess.com/play/computer",
        ] {
            assert_eq!(Venue::of(address), None, "{address}");
        }
    }
}

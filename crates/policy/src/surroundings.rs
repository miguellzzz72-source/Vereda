//! O que havia em volta do alvo quando a pessoa aprovou.
//!
//! Prender a autorização ao número do retrato faria um relógio, uma animação ou o
//! próprio diálogo de consentimento obrigar a perguntar de novo. Prendê-la só ao
//! botão seria perigoso: "Enviar" continua igual quando o destinatário ou o valor
//! muda. Por isso o conteúdo inteiro da janela é comparado, e só três diferenças
//! são aceitas, porque não mudam o que a pessoa leu:
//!
//! - o número do retrato, os IDs e qual elemento tem o foco;
//! - lugar e tamanho de um elemento sem nome, sem valor e que não aceita ações;
//! - um texto que é só um relógio e que andou o tempo que de fato passou.

use std::time::Duration;

use vereda_domain::{Role, UiNode};

const DAY: u64 = 24 * 60 * 60;

/// Mesmo elemento, com o mesmo conteúdo e no mesmo lugar. O ID e o foco ficam de
/// fora: a leitura seguinte pode numerar de outro jeito e um diálogo toma o foco.
pub(crate) fn is_same_node(before: &UiNode, now: &UiNode) -> bool {
    before.bounds == now.bounds && is_same_content(before, now)
}

fn is_same_content(before: &UiNode, now: &UiNode) -> bool {
    let state = |node: &UiNode| {
        let s = node.state;
        (s.enabled, s.protected, s.offscreen, s.checked)
    };
    before.role == now.role
        && before.name == now.name
        && before.value == now.value
        && before.capabilities == now.capabilities
        && state(before) == state(now)
}

/// Ninguém mudou o que a pessoa viu, `elapsed` depois de o pedido ser aberto.
pub(crate) fn still_hold(before: &[UiNode], now: &[UiNode], elapsed: Duration) -> bool {
    before.len() == now.len()
        && before.iter().zip(now).all(|(before, now)| {
            is_same_node(before, now)
                || (is_decoration(before) && is_same_content(before, now))
                || is_clock(before, now, elapsed)
        })
}

/// Sumir ou aparecer ainda conta: pode ser a miniatura de um anexo.
fn is_decoration(node: &UiNode) -> bool {
    matches!(node.role, Role::Image | Role::Group | Role::Other)
        && node.name.trim().is_empty()
        && node.value.as_deref().unwrap_or_default().is_empty()
        && node.capabilities.is_empty()
}

fn is_clock(before: &UiNode, now: &UiNode, elapsed: Duration) -> bool {
    // A largura varia com os algarismos.
    let same_place = (before.bounds.x, before.bounds.y) == (now.bounds.x, now.bounds.y);
    let mut same = now.clone();
    same.name.clone_from(&before.name);
    let (Some((from, unit)), Some((to, other_unit))) =
        (clock_seconds(&before.name), clock_seconds(&now.name))
    else {
        return false;
    };
    let advanced = (to + DAY - from) % DAY;
    before.role == Role::Text
        && before.capabilities.is_empty()
        && same_place
        && unit == other_unit
        && is_same_content(before, &same)
        && advanced <= elapsed.as_secs().saturating_add(unit)
}

/// Segundos desde a meia-noite e a menor unidade mostrada, de `14:05` ou `2:05:09 PM`.
fn clock_seconds(text: &str) -> Option<(u64, u64)> {
    let text = text.trim().to_ascii_lowercase();
    let (digits, half) = match (text.strip_suffix("am"), text.strip_suffix("pm")) {
        (Some(rest), _) => (rest.trim_end(), Some(0)),
        (_, Some(rest)) => (rest.trim_end(), Some(12)),
        _ => (text.as_str(), None),
    };
    let parts = digits.split(':').map(|part| {
        let plain = (1..=2).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| part.parse::<u64>().ok()).flatten()
    });
    let parts: Vec<u64> = parts.collect::<Option<_>>()?;
    let (hour, minute, second, unit) = match parts[..] {
        [hour, minute] => (hour, minute, 0, 60),
        [hour, minute, second] => (hour, minute, second, 1),
        _ => return None,
    };
    let hour = match half {
        None => hour,
        Some(offset) if (1..=12).contains(&hour) => hour % 12 + offset,
        Some(_) => return None,
    };
    (hour < 24 && minute < 60 && second < 60).then_some((hour * 3_600 + minute * 60 + second, unit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vereda_domain::{ElementId, ElementState, Rect};

    fn text(name: &str) -> UiNode {
        UiNode {
            id: ElementId::new(1).unwrap(),
            role: Role::Text,
            name: name.into(),
            value: None,
            bounds: Rect::new(0, 0, 50, 20),
            state: ElementState::default(),
            capabilities: vec![],
        }
    }

    fn holds(before: &str, now: &str, seconds: u64) -> bool {
        let elapsed = Duration::from_secs(seconds);
        still_hold(&[text(before)], &[text(now)], elapsed)
    }

    #[test]
    fn um_relogio_so_pode_andar_o_tempo_que_passou() {
        assert!(holds("14:05", "14:06", 5));
        assert!(holds("14:05:10", "14:05:15", 5));
        assert!(holds("11:59:58 PM", "12:00:01 AM", 3));
        assert!(holds("23:59", "00:00", 1));
        // O horário de uma reunião trocado enquanto o diálogo estava aberto.
        assert!(!holds("14:00", "15:00", 30));
        assert!(!holds("14:00", "14:30", 30));
        assert!(!holds("14:05", "14:04", 30));
        assert!(!holds("14:05:10", "14:05:40", 5));
    }

    #[test]
    fn o_que_nao_e_relogio_nao_pode_mudar() {
        for (before, now) in [
            ("R$ 10,00", "R$ 11,00"),
            ("10", "11"),
            ("25:00", "25:01"),
            ("Reunião 14:05", "Reunião 14:06"),
            ("14:05", "14:05:10"),
        ] {
            assert!(!holds(before, now, 600), "{before}");
        }
    }
}

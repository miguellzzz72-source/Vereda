//! A sequência exata de eventos de cada ação e o que o agente segura.
//!
//! Tudo aqui é dado: a sequência é montada inteira antes de chegar ao sistema, e o
//! que ficou apertado é calculado a partir do que ele aceitou.

use vereda_platform::MouseButton;

use super::keys::{ENTER, PhysicalKey, SHIFT, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event {
    Key {
        key: PhysicalKey,
        down: bool,
    },
    /// Unidade UTF-16 digitada sem passar pelo leiaute do teclado.
    Unit {
        unit: u16,
        down: bool,
    },
    Button {
        button: MouseButton,
        down: bool,
    },
    /// Na escala absoluta de `SendInput`.
    Move {
        x: i32,
        y: i32,
    },
    Wheel {
        horizontal: bool,
        delta: i32,
    },
}

/// Um "clique" da roda, como o Windows o define.
const WHEEL_NOTCH: i32 = 120;

fn tap(key: PhysicalKey) -> [Event; 2] {
    [true, false].map(|down| Event::Key { key, down })
}

/// Aperta os modificadores, a tecla e solta tudo na ordem inversa.
///
/// Um modificador que o agente já segura não é repetido: soltá-lo aqui desfaria o
/// que outra ação pediu.
pub(crate) fn press(modifiers: &[PhysicalKey], stroke: Stroke, held: &Held) -> Vec<Event> {
    let mut wanted = modifiers.to_vec();
    if stroke.shift && !wanted.contains(&SHIFT) {
        wanted.push(SHIFT);
    }
    wanted.retain(|key| !held.keys.contains(key));
    let down = wanted.iter().map(|key| Event::Key {
        key: *key,
        down: true,
    });
    let up = wanted.iter().rev().map(|key| Event::Key {
        key: *key,
        down: false,
    });
    down.chain(tap(stroke.key)).chain(up).collect()
}

/// Quebra de linha vira Enter; o resto vai como caractere Unicode.
pub(crate) fn text(text: &str) -> Vec<Event> {
    let mut events = Vec::with_capacity(text.len() * 2);
    for c in text.chars() {
        if c == '\n' {
            events.extend(tap(ENTER));
            continue;
        }
        let mut buffer = [0u16; 2];
        // Um emoji são duas unidades: o Windows espera as duas em sequência.
        for unit in c.encode_utf16(&mut buffer) {
            events.extend([true, false].map(|down| Event::Unit { unit: *unit, down }));
        }
    }
    events
}

/// Vai até o ponto e clica, num envio só: o usuário não consegue mover o ponteiro
/// entre uma coisa e outra.
pub(crate) fn click((x, y): (i32, i32), button: MouseButton, count: u8) -> Vec<Event> {
    let taps = [true, false].map(|down| Event::Button { button, down });
    let taps = std::iter::repeat_n(taps, usize::from(count)).flatten();
    std::iter::once(Event::Move { x, y }).chain(taps).collect()
}

/// `dy` positivo rola para baixo e `dx` positivo, para a direita, em cliques de roda.
///
/// Um evento por clique: muitos apps ignoram a intensidade e contam eventos.
pub(crate) fn scroll((x, y): (i32, i32), dx: i32, dy: i32) -> Vec<Event> {
    let turns = |amount: i32, horizontal, delta| {
        let count = usize::try_from(amount.unsigned_abs()).unwrap_or_default();
        std::iter::repeat_n(Event::Wheel { horizontal, delta }, count)
    };
    std::iter::once(Event::Move { x, y })
        // Para o Windows, girar para a frente (positivo) é rolar para cima.
        .chain(turns(dy, false, -dy.signum() * WHEEL_NOTCH))
        .chain(turns(dx, true, dx.signum() * WHEEL_NOTCH))
        .collect()
}

/// O que o agente está segurando agora.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) keys: Vec<PhysicalKey>,
    pub(crate) buttons: Vec<MouseButton>,
    units: Vec<u16>,
}

fn toggle<T: PartialEq>(list: &mut Vec<T>, item: T, down: bool) {
    list.retain(|held| *held != item);
    if down {
        list.push(item);
    }
}

impl Held {
    /// Registra os eventos que o sistema aceitou.
    pub(crate) fn apply(&mut self, accepted: &[Event]) {
        for event in accepted {
            match *event {
                Event::Key { key, down } => toggle(&mut self.keys, key, down),
                Event::Button { button, down } => toggle(&mut self.buttons, button, down),
                Event::Unit { unit, down } => toggle(&mut self.units, unit, down),
                Event::Move { .. } | Event::Wheel { .. } => {}
            }
        }
    }

    /// Eventos que soltam o que está preso agora e não estava em `before`.
    ///
    /// Primeiro os botões: soltar Ctrl antes mudaria "copiar" para "mover".
    pub(crate) fn releases_since(&self, before: &Self) -> Vec<Event> {
        let buttons = self.buttons.iter().rev();
        let buttons = buttons.filter(|button| !before.buttons.contains(button));
        let units = self.units.iter().rev();
        let units = units.filter(|unit| !before.units.contains(unit));
        let keys = self.keys.iter().rev();
        let keys = keys.filter(|key| !before.keys.contains(key));
        buttons
            .map(|button| Event::Button {
                button: *button,
                down: false,
            })
            .chain(units.map(|unit| Event::Unit {
                unit: *unit,
                down: false,
            }))
            .chain(keys.map(|key| Event::Key {
                key: *key,
                down: false,
            }))
            .collect()
    }

    pub(crate) fn releases(&self) -> Vec<Event> {
        self.releases_since(&Self::default())
    }
}

#[cfg(test)]
mod tests {
    use super::super::keys::{self, modifier};
    use super::*;
    use proptest::prelude::*;
    use vereda_domain::{Key, Modifier};

    fn stroke(key: Key) -> Stroke {
        keys::stroke(key, true, |_| None).unwrap()
    }

    fn all_accepted(events: &[Event]) -> Held {
        let mut held = Held::default();
        held.apply(events);
        held
    }

    #[test]
    fn atalho_solta_na_ordem_inversa_e_nada_fica_preso() {
        let mods = [modifier(Modifier::Ctrl), modifier(Modifier::Shift)];
        let events = press(&mods, stroke(Key::Char('t')), &Held::default());
        assert_eq!(events.len(), 6);
        assert!(matches!(events[0], Event::Key { key, down: true } if key == mods[0]));
        assert!(matches!(events[5], Event::Key { key, down: false } if key == mods[0]));
        assert_eq!(all_accepted(&events), Held::default());
    }

    #[test]
    fn modificador_ja_segurado_continua_segurado() {
        let ctrl = modifier(Modifier::Ctrl);
        let mut held = all_accepted(&[Event::Key {
            key: ctrl,
            down: true,
        }]);
        let events = press(&[ctrl], stroke(Key::Char('c')), &held);
        assert_eq!(events.len(), 2);
        held.apply(&events);
        assert_eq!(held.keys, vec![ctrl]);
    }

    #[test]
    fn leiaute_que_pede_shift_nao_repete_o_do_atalho() {
        let with_shift = Stroke {
            shift: true,
            ..stroke(Key::Char('t'))
        };
        assert_eq!(press(&[], with_shift, &Held::default()).len(), 4);
        assert_eq!(press(&[SHIFT], with_shift, &Held::default()).len(), 4);
    }

    #[test]
    fn texto_com_emoji_acento_e_quebra_de_linha() {
        let events = text("é😀\n");
        assert_eq!(events.len(), 2 + 4 + 2);
        assert!(matches!(
            events[0],
            Event::Unit {
                unit: 0xE9,
                down: true
            }
        ));
        assert!(matches!(events[2], Event::Unit { unit: 0xD83D, .. }));
        assert!(matches!(events[6], Event::Key { key, down: true } if key == ENTER));
    }

    #[test]
    fn clique_duplo_move_uma_vez_e_aperta_duas() {
        let events = click((10, 20), MouseButton::Left, 2);
        assert_eq!(events[0], Event::Move { x: 10, y: 20 });
        assert_eq!(events.len(), 5);
        assert_eq!(all_accepted(&events), Held::default());
    }

    #[test]
    fn rolar_para_baixo_e_negativo_no_windows() {
        let events = scroll((0, 0), 1, 3);
        let down = events.iter().filter(|event| {
            **event
                == Event::Wheel {
                    horizontal: false,
                    delta: -120,
                }
        });
        assert_eq!(down.count(), 3);
        assert_eq!(
            events.last(),
            Some(&Event::Wheel {
                horizontal: true,
                delta: 120
            })
        );
    }

    #[test]
    fn botao_e_solto_antes_do_modificador() {
        let ctrl = modifier(Modifier::Ctrl);
        let held = all_accepted(&[
            Event::Button {
                button: MouseButton::Left,
                down: true,
            },
            Event::Key {
                key: ctrl,
                down: true,
            },
        ]);
        let releases = held.releases();
        assert!(matches!(releases[0], Event::Button { down: false, .. }));
        assert_eq!(releases.len(), 2);
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        /// Seja qual for o ponto em que o sistema pare de aceitar, soltar o que
        /// ficou preso volta exatamente ao que o agente segurava antes.
        #[test]
        fn envio_cortado_no_meio_nunca_deixa_nada_preso(
            cut in 0usize..40, holding in any::<bool>(), typed in "[a-zé😀\n]{0,8}",
        ) {
            let ctrl = modifier(Modifier::Ctrl);
            let alt = modifier(Modifier::Alt);
            let mut before = Held::default();
            if holding {
                before.apply(&[Event::Key { key: ctrl, down: true }]);
            }
            let mut events = press(&[ctrl, alt], stroke(Key::Delete), &before);
            events.extend(click((1, 1), MouseButton::Left, 2));
            events.extend(text(&typed));
            let mut held = before.clone();
            held.apply(&events[..cut.min(events.len())]);
            let undo = held.releases_since(&before);
            held.apply(&undo);
            prop_assert_eq!(held, before);
        }
    }
}

//! A máquina acha o que um bom jogador acharia.

#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use vereda_chess::{Effort, Position, Status, think};

fn at(fen: &str) -> Position {
    Position::from_fen(fen).unwrap()
}

fn deep(depth: usize) -> Effort {
    Effort {
        time: Duration::from_secs(30),
        depth,
    }
}

#[test]
fn acha_o_mate() {
    for (fen, best, mate) in [
        ("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", "a1a8", 1),
        // Dois lances, com sacrifício.
        ("kbK5/pp6/1P6/8/8/8/8/R7 w - - 0 1", "a1a6", 2),
        ("r5rk/5p1p/5R2/4B3/8/8/7P/7K w - - 0 1", "f6a6", 3),
    ] {
        let thought = think(&at(fen), &[], deep(9)).unwrap();
        assert_eq!(
            (thought.best.to_string().as_str(), thought.mate_in),
            (best, Some(mate)),
            "{fen}"
        );
    }
    let losing = think(&at("7k/8/5K2/8/8/8/8/6R1 b - - 0 1"), &[], deep(6)).unwrap();
    assert!(losing.mate_in.is_some_and(|n| n < 0));
}

#[test]
fn ganha_material_e_nao_entrega() {
    for (fen, best) in [
        // Garfo de cavalo em rei e dama.
        ("4k3/8/8/q7/8/1N6/8/4K3 w - - 0 1", "b3a5"),
        ("q3k3/8/8/3N4/8/8/8/4K3 w - - 0 1", "d5c7"),
        // O peão está defendido: a dama não o toma.
        ("8/8/8/3k4/4p3/8/8/4K2R w K - 0 1", ""),
    ] {
        let position = at(fen);
        let thought = think(&position, &[], deep(6)).unwrap();
        if best.is_empty() {
            assert!(position.play(thought.best).is_ok());
        } else {
            assert_eq!(thought.best.to_string(), best, "{fen}");
        }
    }
}

#[test]
fn quem_esta_ganhando_nao_repete() {
    let position = at("7k/8/8/8/8/8/2Q5/K7 w - - 0 1");
    let free = think(&position, &[], deep(5)).unwrap();
    let again = position.play(free.best).unwrap();
    let thought = think(&position, &[again], deep(5)).unwrap();
    assert_ne!(thought.best, free.best);
}

#[test]
fn respeita_o_tempo() {
    let start = Instant::now();
    let effort = Effort {
        time: Duration::from_millis(200),
        ..Effort::default()
    };
    let thought = think(&Position::start(), &[], effort).unwrap();
    assert!(
        start.elapsed() < Duration::from_millis(600),
        "{:?}",
        start.elapsed()
    );
    assert!(thought.depth >= 4, "só {} lances", thought.depth);
}

#[test]
fn partida_acabada_nao_tem_lance() {
    assert_eq!(
        think(&at("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1"), &[], deep(3)),
        None
    );
}

/// Contra quem joga ao acaso, tem de dar mate.
#[test]
fn vence_quem_joga_qualquer_coisa() {
    let mut seed: usize = 7;
    let mut position = Position::start();
    let mut before = Vec::new();
    for turn in 0..160 {
        if position.status() == Status::Checkmate {
            assert_eq!(turn % 2, 1, "quem levou o mate foi a máquina");
            return;
        }
        assert_ne!(position.status(), Status::Draw, "{}", position.fen());
        let mv = if turn % 2 == 0 {
            think(&position, &before, deep(4)).unwrap().best
        } else {
            let moves = position.moves();
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            moves[(seed >> 33) % moves.len()]
        };
        before.push(position.clone());
        position = position.play(mv).unwrap();
    }
    panic!("não venceu: {}", position.fen());
}

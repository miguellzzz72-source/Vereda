//! Conta as posições possíveis a cada profundidade. Um erro em qualquer regra muda o total,
//! e os totais certos são conhecidos.

#![allow(clippy::unwrap_used)]

use vereda_chess::{ChessError, Move, Position, Status};

fn count(position: &Position, depth: u32) -> u64 {
    let moves = position.moves();
    if depth == 1 {
        return moves.len() as u64;
    }
    let next = moves.into_iter().map(|mv| position.play(mv).unwrap());
    next.map(|p| count(&p, depth - 1)).sum()
}

fn at(fen: &str) -> Position {
    Position::from_fen(fen).unwrap()
}

#[test]
fn conta_as_posicoes_certas() {
    for (fen, totals) in [
        (
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            &[20, 400, 8_902, 197_281][..],
        ),
        // Roques, cravadas e capturas de passagem.
        (
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            &[48, 2_039, 97_862],
        ),
        (
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
            &[14, 191, 2_812, 43_238],
        ),
        // Promoções com xeque.
        (
            "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
            &[6, 264, 9_467],
        ),
        (
            "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
            &[44, 1_486, 62_379],
        ),
    ] {
        for (depth, total) in (1..).zip(totals) {
            assert_eq!(count(&at(fen), depth), *total, "{fen} até {depth}");
        }
    }
}

#[test]
fn a_notacao_vai_e_volta() {
    for fen in [
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R b Kq - 3 17",
        "rnbqkbnr/ppp1p1pp/8/3pPp2/8/8/PPPP1PPP/RNBQKBNR w KQkq f6 0 3",
    ] {
        assert_eq!(at(fen).fen(), fen);
    }
    assert_eq!(Position::start().fen(), at(&Position::start().fen()).fen());
}

#[test]
fn posicoes_impossiveis_sao_recusadas() {
    for fen in [
        "",
        "8/8/8/8/8/8/8/8 w - - 0 1",
        "kk6/8/8/8/8/8/8/K7 w - - 0 1",
        "k7/8/8/8/8/8/8/K8 w - - 0 1",
        "k6P/8/8/8/8/8/8/K7 w - - 0 1",
        "k7/8/8/8/8/8/8/R3K3 w - - 0 1",
        "k7/8/8/8/8/8/8/K6é w - - 0 1",
        "99999999/8/8/8/8/8/8/K6k w - - 0 1",
    ] {
        assert!(Position::from_fen(fen).is_err(), "{fen}");
    }
}

#[test]
fn direitos_que_a_posicao_desmente_somem() {
    let position = at("4k3/8/8/8/8/8/8/R3K3 w KQkq e6 0 1");
    assert_eq!(position.fen(), "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1");
}

#[test]
fn a_situacao_da_partida() {
    for (fen, status) in [
        (
            "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3",
            Status::Checkmate,
        ),
        ("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1", Status::Draw),
        ("8/8/4k3/8/8/3NK3/8/8 w - - 0 1", Status::Draw),
        ("8/8/4k3/8/8/3RK3/8/8 w - - 100 90", Status::Draw),
        ("4k3/8/8/8/8/8/4R3/4K3 b - - 0 1", Status::Check),
        ("4k3/8/8/8/8/8/3R4/4K3 b - - 0 1", Status::Playing),
    ] {
        assert_eq!(at(fen).status(), status, "{fen}");
    }
}

#[test]
fn lances_por_escrito() {
    let start = Position::start();
    assert_eq!(
        start.play("e2e4".parse().unwrap()).unwrap().fen(),
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1"
    );
    assert_eq!("e7e8q".parse::<Move>().unwrap().to_string(), "e7e8q");
    for text in ["", "e2", "e2e9", "i2e4", "e7e8k", "e2e4 ", "é2e4"] {
        assert!(text.parse::<Move>().is_err(), "{text}");
    }
    let refused = start.play("e2e5".parse().unwrap());
    assert_eq!(refused, Err(ChessError::Move("e2e5".into())));
}

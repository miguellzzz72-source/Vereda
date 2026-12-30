//! Quanto vale uma posição, em centésimos de peão.
//!
//! As tabelas são calculadas por fórmulas simples: centro, avanço e segurança do rei.

use crate::position::{Color, Kind, Position, Square};

/// Quanto cada peça pesa para dizer se a partida já está no fim.
const PHASE_MAX: i32 = 24;

pub(crate) fn value(kind: Kind) -> i32 {
    match kind {
        Kind::Pawn => 100,
        Kind::Knight => 320,
        Kind::Bishop => 335,
        Kind::Rook => 500,
        Kind::Queen => 950,
        Kind::King => 0,
    }
}

fn phase(kind: Kind) -> i32 {
    match kind {
        Kind::Knight | Kind::Bishop => 1,
        Kind::Rook => 2,
        Kind::Queen => 4,
        _ => 0,
    }
}

/// O valor para quem tem a vez.
pub(crate) fn evaluate(position: &Position) -> i32 {
    let mut middle = 0;
    let mut end = 0;
    let mut left = 0;
    // Peões por coluna e cor, com as beiradas para não testar limites.
    let mut pawns = [[0_i32; 10]; 2];
    let mut bishops = [0; 2];
    for square in Square::all() {
        let Some(piece) = position.piece(square) else {
            continue;
        };
        match piece.kind {
            Kind::Pawn => pawns[piece.color.index()][usize::from(square.file()) + 1] += 1,
            Kind::Bishop => bishops[piece.color.index()] += 1,
            _ => {}
        }
    }
    for square in Square::all() {
        let Some(piece) = position.piece(square) else {
            continue;
        };
        let sign = if piece.color == position.turn { 1 } else { -1 };
        left += phase(piece.kind);
        let (mut early, mut late) = place(piece.kind, piece.color, square);
        let file = usize::from(square.file()) + 1;
        let (mine, theirs) = (
            &pawns[piece.color.index()],
            &pawns[piece.color.other().index()],
        );
        match piece.kind {
            Kind::Pawn => {
                if mine[file] > 1 {
                    early -= 8;
                    late -= 18;
                }
                if mine[file - 1] + mine[file + 1] == 0 {
                    early -= 12;
                    late -= 14;
                }
                if is_passed(position, square, piece.color) {
                    let advanced = i32::from(relative_rank(square, piece.color));
                    early += advanced * advanced * 2;
                    late += advanced * advanced * 5;
                }
            }
            Kind::Rook if mine[file] == 0 => {
                early += if theirs[file] == 0 { 26 } else { 13 };
                late += 8;
            }
            // Peões na frente do rei: só importam enquanto há com que atacá-lo.
            Kind::King => early += 9 * shield(position, square, piece.color),
            _ => {}
        }
        middle += sign * (value(piece.kind) + early);
        end += sign * (value(piece.kind) + late);
    }
    let mine = position.turn.index();
    let pair = i32::from(bishops[mine] > 1) - i32::from(bishops[1 - mine] > 1);
    let left = left.min(PHASE_MAX);
    // Ter a vez vale um pouco.
    (middle * left + end * (PHASE_MAX - left)) / PHASE_MAX + 32 * pair + 10
}

fn relative_rank(square: Square, color: Color) -> u8 {
    match color {
        Color::White => square.rank(),
        Color::Black => 7 - square.rank(),
    }
}

/// Bônus pela casa, no meio e no fim da partida.
fn place(kind: Kind, color: Color, square: Square) -> (i32, i32) {
    let (file, rank) = (
        i32::from(square.file()),
        i32::from(relative_rank(square, color)),
    );
    // De 0 na beirada a 3 no centro.
    let (across, along) = (file.min(7 - file), rank.min(7 - rank));
    let center = across + along;
    match kind {
        Kind::Pawn => {
            let core = if (3..=4).contains(&file) { 9 } else { across };
            (core * (rank - 1) - 2, 10 * (rank - 1))
        }
        Kind::Knight => (9 * center - 32, 8 * center - 30),
        Kind::Bishop => (5 * center - 8 + 4 * i32::from(rank > 0), 4 * center - 10),
        Kind::Rook => (3 * across + 20 * i32::from(rank == 6) - 4, 6),
        // Sair cedo com a dama só faz perder tempo.
        Kind::Queen => (center - 3 * i32::from(rank > 2), 7 * center - 18),
        Kind::King => (-14 * across - 18 * rank + 20, 12 * center - 36),
    }
}

/// Nenhum peão adversário pode mais barrar este.
fn is_passed(position: &Position, square: Square, color: Color) -> bool {
    [-1, 0, 1].into_iter().all(|files| {
        let mut at = square.step(files, color.forward());
        while let Some(here) = at {
            let blocker = position.piece(here);
            if blocker.is_some_and(|p| p.kind == Kind::Pawn && p.color != color) {
                return false;
            }
            at = here.step(0, color.forward());
        }
        true
    })
}

fn shield(position: &Position, king: Square, color: Color) -> i32 {
    if relative_rank(king, color) > 1 {
        return 0;
    }
    let guards = [-1, 0, 1]
        .into_iter()
        .flat_map(|files| [(files, 1), (files, 2)].map(|(f, r)| king.step(f, r * color.forward())));
    let guards = guards.flatten().filter_map(|s| position.piece(s));
    let guards = guards.filter(|p| p.color == color && p.kind == Kind::Pawn);
    i32::try_from(guards.count()).unwrap_or(0)
}

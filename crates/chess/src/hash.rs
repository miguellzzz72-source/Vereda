//! Um número que identifica a posição, para reconhecê-la quando reaparece.

use crate::position::{Color, Position};

const KEYS: [u64; 64 * 12 + 16 + 8 + 1] = keys();

const fn keys() -> [u64; 64 * 12 + 16 + 8 + 1] {
    let mut keys = [0; 64 * 12 + 16 + 8 + 1];
    let mut state: u64 = 0x5645_5245_4441;
    let mut at = 0;
    while at < keys.len() {
        // SplitMix64: bem espalhado e igual em toda máquina.
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        keys[at] = mixed ^ (mixed >> 31);
        at += 1;
    }
    keys
}

pub(crate) fn key(position: &Position) -> u64 {
    let mut key = KEYS[64 * 12 + usize::from(position.castling)];
    for (square, piece) in position.board.iter().enumerate() {
        if let Some(piece) = piece {
            let which = piece.kind as usize + 6 * piece.color.index();
            key ^= KEYS[64 * which + square];
        }
    }
    if let Some(square) = position.passant {
        key ^= KEYS[64 * 12 + 16 + usize::from(square.file())];
    }
    if position.turn == Color::Black {
        key ^= KEYS[64 * 12 + 16 + 8];
    }
    key
}

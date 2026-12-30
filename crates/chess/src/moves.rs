//! Os lances que as regras permitem.

use std::fmt;
use std::str::FromStr;

use crate::position::{
    BLACK_LONG, BLACK_SHORT, ChessError, Color, Kind, Piece, Position, Square, WHITE_LONG,
    WHITE_SHORT,
};

const KNIGHT: [(i8, i8); 8] = [
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
];
const STRAIGHT: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const DIAGONAL: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
const PROMOTIONS: [Kind; 4] = [Kind::Queen, Kind::Knight, Kind::Rook, Kind::Bishop];

/// Um lance, escrito como `e2e4` ou `e7e8q`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Move {
    pub from: Square,
    pub to: Square,
    pub promotion: Option<Kind>,
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.from, self.to)?;
        match self.promotion {
            Some(Kind::Queen) => f.write_str("q"),
            Some(Kind::Rook) => f.write_str("r"),
            Some(Kind::Bishop) => f.write_str("b"),
            Some(_) => f.write_str("n"),
            None => Ok(()),
        }
    }
}

impl fmt::Debug for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Move {
    type Err = ChessError;

    fn from_str(text: &str) -> Result<Self, ChessError> {
        let bad = || ChessError::Move(text.to_owned());
        let (from, to) = (text.get(..2), text.get(2..4));
        let promotion = match text.get(4..) {
            Some("") => None,
            Some("q") => Some(Kind::Queen),
            Some("r") => Some(Kind::Rook),
            Some("b") => Some(Kind::Bishop),
            Some("n") => Some(Kind::Knight),
            _ => return Err(bad()),
        };
        Ok(Self {
            from: from.ok_or_else(bad)?.parse()?,
            to: to.ok_or_else(bad)?.parse()?,
            promotion,
        })
    }
}

/// Como a partida está para quem tem a vez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Playing,
    Check,
    Checkmate,
    Draw,
}

impl Position {
    /// Todos os lances legais.
    pub fn moves(&self) -> Vec<Move> {
        let mut all = self.candidates(false);
        all.retain(|mv| self.is_safe(*mv));
        all
    }

    pub fn status(&self) -> Status {
        let check = self.in_check();
        match (self.moves().is_empty(), check) {
            (true, true) => Status::Checkmate,
            (true, false) => Status::Draw,
            _ if self.quiet >= 100 || self.lacks_material() => Status::Draw,
            (false, true) => Status::Check,
            (false, false) => Status::Playing,
        }
    }

    pub fn in_check(&self) -> bool {
        self.is_attacked(self.kings[self.turn.index()], self.turn.other())
    }

    /// Joga um lance legal.
    pub fn play(&self, mv: Move) -> Result<Self, ChessError> {
        if self.moves().contains(&mv) {
            Ok(self.after(mv))
        } else {
            Err(ChessError::Move(mv.to_string()))
        }
    }

    pub(crate) fn is_safe(&self, mv: Move) -> bool {
        let next = self.after(mv);
        !next.is_attacked(next.kings[self.turn.index()], next.turn)
    }

    /// Nem com ajuda alguém daria mate.
    fn lacks_material(&self) -> bool {
        let mut minor = 0;
        for piece in self.board.iter().flatten() {
            match piece.kind {
                Kind::King => {}
                Kind::Knight | Kind::Bishop => minor += 1,
                _ => return false,
            }
        }
        minor <= 1
    }

    /// A posição depois do lance, que precisa ser um dos candidatos.
    pub(crate) fn after(&self, mv: Move) -> Self {
        let mut next = self.clone();
        let (from, to) = (mv.from.index(), mv.to.index());
        let Some(piece) = next.board[from].take() else {
            return next;
        };
        let color = piece.color;
        let captured = next.board[to].is_some();
        next.board[to] = Some(Piece {
            color,
            kind: mv.promotion.unwrap_or(piece.kind),
        });
        next.passant = None;
        match piece.kind {
            Kind::Pawn => {
                if self.passant == Some(mv.to)
                    && mv.from.file() != mv.to.file()
                    && let Some(taken) = mv.to.step(0, -color.forward())
                {
                    next.board[taken.index()] = None;
                }
                if mv.from.rank().abs_diff(mv.to.rank()) == 2 {
                    next.passant = mv.from.step(0, color.forward());
                }
            }
            Kind::King => {
                next.kings[color.index()] = mv.to;
                if mv.from.file().abs_diff(mv.to.file()) == 2 {
                    let (rook, beside) = if mv.to.file() == 6 {
                        (to + 1, to - 1)
                    } else {
                        (to - 2, to + 1)
                    };
                    next.board[beside] = next.board[rook].take();
                }
            }
            _ => {}
        }
        next.castling &= !(lost_rights(from) | lost_rights(to));
        next.quiet = if captured || piece.kind == Kind::Pawn {
            0
        } else {
            self.quiet.saturating_add(1)
        };
        next.count_move();
        next.turn = color.other();
        next
    }

    /// Alguma peça de `by` alcança `square`?
    pub(crate) fn is_attacked(&self, square: Square, by: Color) -> bool {
        let is = |at: Option<Square>, kinds: &[Kind]| {
            let piece = at.and_then(|s| self.piece(s));
            piece.is_some_and(|p| p.color == by && kinds.contains(&p.kind))
        };
        let back = -by.forward();
        if is(square.step(1, back), &[Kind::Pawn]) || is(square.step(-1, back), &[Kind::Pawn]) {
            return true;
        }
        if KNIGHT
            .iter()
            .any(|&(f, r)| is(square.step(f, r), &[Kind::Knight]))
        {
            return true;
        }
        for (directions, slider) in [(STRAIGHT, Kind::Rook), (DIAGONAL, Kind::Bishop)] {
            for (files, ranks) in directions {
                let mut at = square.step(files, ranks);
                if is(at, &[Kind::King]) {
                    return true;
                }
                while let Some(here) = at {
                    if self.piece(here).is_some() {
                        if is(at, &[slider, Kind::Queen]) {
                            return true;
                        }
                        break;
                    }
                    at = here.step(files, ranks);
                }
            }
        }
        false
    }

    /// Lances que ainda podem deixar o próprio rei em xeque. Com `loud`, só capturas e
    /// promoções.
    pub(crate) fn candidates(&self, loud: bool) -> Vec<Move> {
        let mut out = Vec::with_capacity(48);
        for from in Square::all() {
            let Some(piece) = self.piece(from).filter(|p| p.color == self.turn) else {
                continue;
            };
            match piece.kind {
                Kind::Pawn => self.pawn(from, loud, &mut out),
                Kind::Knight => self.leaps(from, &KNIGHT, loud, &mut out),
                Kind::Bishop => self.slides(from, &DIAGONAL, loud, &mut out),
                Kind::Rook => self.slides(from, &STRAIGHT, loud, &mut out),
                Kind::Queen => {
                    self.slides(from, &STRAIGHT, loud, &mut out);
                    self.slides(from, &DIAGONAL, loud, &mut out);
                }
                Kind::King => {
                    self.leaps(from, &STRAIGHT, loud, &mut out);
                    self.leaps(from, &DIAGONAL, loud, &mut out);
                    if !loud {
                        self.castles(from, &mut out);
                    }
                }
            }
        }
        out
    }

    /// Junta o lance se a casa estiver livre ou tiver uma peça do outro. Devolve se dá
    /// para continuar deslizando.
    fn reach(&self, from: Square, to: Square, loud: bool, out: &mut Vec<Move>) -> bool {
        let target = self.piece(to);
        let quiet = target.is_none();
        if (quiet && !loud) || target.is_some_and(|p| p.color != self.turn) {
            out.push(Move {
                from,
                to,
                promotion: None,
            });
        }
        quiet
    }

    fn leaps(&self, from: Square, steps: &[(i8, i8)], loud: bool, out: &mut Vec<Move>) {
        for &(files, ranks) in steps {
            if let Some(to) = from.step(files, ranks) {
                self.reach(from, to, loud, out);
            }
        }
    }

    fn slides(&self, from: Square, steps: &[(i8, i8)], loud: bool, out: &mut Vec<Move>) {
        for &(files, ranks) in steps {
            let mut at = from;
            while let Some(to) = at.step(files, ranks) {
                if !self.reach(from, to, loud, out) {
                    break;
                }
                at = to;
            }
        }
    }

    fn pawn(&self, from: Square, loud: bool, out: &mut Vec<Move>) {
        let forward = self.turn.forward();
        let (home, last) = match self.turn {
            Color::White => (1, 7),
            Color::Black => (6, 0),
        };
        let mut push = |to: Square| {
            if to.rank() == last {
                out.extend(PROMOTIONS.map(|kind| Move {
                    from,
                    to,
                    promotion: Some(kind),
                }));
            } else {
                out.push(Move {
                    from,
                    to,
                    promotion: None,
                });
            }
        };
        for files in [-1, 1] {
            let Some(to) = from.step(files, forward) else {
                continue;
            };
            let takes = self.piece(to).is_some_and(|p| p.color != self.turn);
            if takes || self.passant == Some(to) {
                push(to);
            }
        }
        let free = |to: &Square| self.piece(*to).is_none();
        if let Some(one) = from.step(0, forward).filter(free) {
            if !loud || one.rank() == last {
                push(one);
            }
            if !loud
                && from.rank() == home
                && let Some(two) = one.step(0, forward).filter(free)
            {
                push(two);
            }
        }
    }

    fn castles(&self, from: Square, out: &mut Vec<Move>) {
        let enemy = self.turn.other();
        let (short, long) = match self.turn {
            Color::White => (WHITE_SHORT, WHITE_LONG),
            Color::Black => (BLACK_SHORT, BLACK_LONG),
        };
        if self.castling & (short | long) == 0 || self.is_attacked(from, enemy) {
            return;
        }
        for (right, side, between) in [(short, 1, &[1, 2][..]), (long, -1, &[-1, -2, -3])] {
            let at = |files: i8| from.step(files, 0);
            let free = between
                .iter()
                .all(|&f| at(f).is_some_and(|s| self.piece(s).is_none()));
            // O rei não atravessa uma casa atacada. A chegada é conferida como todo lance.
            let crosses = at(side).is_none_or(|s| self.is_attacked(s, enemy));
            if self.castling & right != 0
                && free
                && !crosses
                && let Some(to) = at(2 * side)
            {
                out.push(Move {
                    from,
                    to,
                    promotion: None,
                });
            }
        }
    }
}

/// Mexer nesta casa, saindo ou capturando, acaba com estes roques.
fn lost_rights(square: usize) -> u8 {
    match square {
        0 => WHITE_LONG,
        4 => WHITE_SHORT | WHITE_LONG,
        7 => WHITE_SHORT,
        56 => BLACK_LONG,
        60 => BLACK_SHORT | BLACK_LONG,
        63 => BLACK_SHORT,
        _ => 0,
    }
}

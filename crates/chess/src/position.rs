//! O tabuleiro e tudo o que uma posição de xadrez precisa lembrar.

use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color {
    White,
    Black,
}

impl Color {
    pub fn other(self) -> Self {
        match self {
            Self::White => Self::Black,
            Self::Black => Self::White,
        }
    }

    pub(crate) fn index(self) -> usize {
        self as usize
    }

    /// Para que lado os peões andam.
    pub(crate) fn forward(self) -> i8 {
        match self {
            Self::White => 1,
            Self::Black => -1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Pawn,
        Self::Knight,
        Self::Bishop,
        Self::Rook,
        Self::Queen,
        Self::King,
    ];

    fn letter(self) -> char {
        match self {
            Self::Pawn => 'p',
            Self::Knight => 'n',
            Self::Bishop => 'b',
            Self::Rook => 'r',
            Self::Queen => 'q',
            Self::King => 'k',
        }
    }

    fn from_letter(letter: char) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.letter() == letter)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Piece {
    pub color: Color,
    pub kind: Kind,
}

/// Uma casa: a1 é 0, h1 é 7 e h8 é 63.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Square(u8);

impl Square {
    pub fn new(file: u8, rank: u8) -> Option<Self> {
        (file < 8 && rank < 8).then_some(Self(rank * 8 + file))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        (0..64).map(Self)
    }

    pub fn file(self) -> u8 {
        self.0 & 7
    }

    pub fn rank(self) -> u8 {
        self.0 >> 3
    }

    pub(crate) fn index(self) -> usize {
        usize::from(self.0)
    }

    pub(crate) fn step(self, files: i8, ranks: i8) -> Option<Self> {
        let file = u8::try_from(self.file() as i8 + files).ok()?;
        let rank = u8::try_from(self.rank() as i8 + ranks).ok()?;
        Self::new(file, rank)
    }
}

impl fmt::Display for Square {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", char::from(b'a' + self.file()), self.rank() + 1)
    }
}

impl fmt::Debug for Square {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Square {
    type Err = ChessError;

    fn from_str(text: &str) -> Result<Self, ChessError> {
        let bad = || ChessError::Square(text.to_owned());
        let [file, rank] = text.as_bytes() else {
            return Err(bad());
        };
        let square = Self::new(file.wrapping_sub(b'a'), rank.wrapping_sub(b'1'));
        square.ok_or_else(bad)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChessError {
    #[error("posição inválida: {0}")]
    Fen(&'static str),
    #[error("casa inválida: {0}")]
    Square(String),
    #[error("lance inválido: {0}")]
    Move(String),
}

pub(crate) const WHITE_SHORT: u8 = 1;
pub(crate) const WHITE_LONG: u8 = 2;
pub(crate) const BLACK_SHORT: u8 = 4;
pub(crate) const BLACK_LONG: u8 = 8;
const RIGHTS: [(char, u8); 4] = [
    ('K', WHITE_SHORT),
    ('Q', WHITE_LONG),
    ('k', BLACK_SHORT),
    ('q', BLACK_LONG),
];

#[derive(Clone, PartialEq, Eq)]
pub struct Position {
    pub(crate) board: [Option<Piece>; 64],
    pub(crate) turn: Color,
    pub(crate) castling: u8,
    /// A casa por onde um peão acabou de passar.
    pub(crate) passant: Option<Square>,
    /// Lances desde a última captura ou avanço de peão.
    pub(crate) quiet: u16,
    number: u16,
    pub(crate) kings: [Square; 2],
}

impl fmt::Debug for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Position({})", self.fen())
    }
}

impl Default for Position {
    fn default() -> Self {
        Self::start()
    }
}

impl Position {
    /// A posição inicial.
    pub fn start() -> Self {
        let mut board = [None; 64];
        let back = [
            Kind::Rook,
            Kind::Knight,
            Kind::Bishop,
            Kind::Queen,
            Kind::King,
            Kind::Bishop,
            Kind::Knight,
            Kind::Rook,
        ];
        for (file, kind) in back.into_iter().enumerate() {
            for (color, first, pawns) in [(Color::White, 0, 8), (Color::Black, 56, 48)] {
                board[first + file] = Some(Piece { color, kind });
                board[pawns + file] = Some(Piece {
                    color,
                    kind: Kind::Pawn,
                });
            }
        }
        Self {
            board,
            turn: Color::White,
            castling: WHITE_SHORT | WHITE_LONG | BLACK_SHORT | BLACK_LONG,
            passant: None,
            quiet: 0,
            number: 1,
            kings: [Square(4), Square(60)],
        }
    }

    pub fn turn(&self) -> Color {
        self.turn
    }

    pub fn piece(&self, square: Square) -> Option<Piece> {
        self.board[square.index()]
    }

    /// Lê a notação FEN. Recusa posições impossíveis de jogar.
    pub fn from_fen(fen: &str) -> Result<Self, ChessError> {
        let bad = ChessError::Fen;
        let mut fields = fen.split_whitespace();
        let rows = fields.next().ok_or(bad("está vazia"))?;
        let mut board = [None; 64];
        let mut ranks = 0;
        for (row, text) in rows.split('/').enumerate() {
            let rank = 7_usize.checked_sub(row).ok_or(bad("tem fileiras demais"))?;
            let mut file = 0;
            for letter in text.chars() {
                if let Some(empty) = letter.to_digit(10) {
                    file += empty as usize;
                    continue;
                }
                let kind = Kind::from_letter(letter.to_ascii_lowercase());
                let kind = kind.ok_or(bad("tem uma peça desconhecida"))?;
                let color = if letter.is_ascii_uppercase() {
                    Color::White
                } else {
                    Color::Black
                };
                if file > 7 {
                    return Err(bad("tem uma fileira longa demais"));
                }
                board[rank * 8 + file] = Some(Piece { color, kind });
                file += 1;
            }
            if file != 8 {
                return Err(bad("tem uma fileira que não soma oito casas"));
            }
            ranks += 1;
        }
        if ranks != 8 {
            return Err(bad("não tem oito fileiras"));
        }
        let turn = match fields.next().unwrap_or("w") {
            "w" => Color::White,
            "b" => Color::Black,
            _ => return Err(bad("não diz de quem é a vez")),
        };
        let rights = fields.next().unwrap_or("-");
        let passant = match fields.next().unwrap_or("-") {
            "-" => None,
            square => Some(square.parse()?),
        };
        let mut number = |default| match fields.next() {
            Some(text) => text.parse().map_err(|_| bad("tem uma contagem inválida")),
            None => Ok(default),
        };
        let mut position = Self {
            kings: [
                only_king(&board, Color::White)?,
                only_king(&board, Color::Black)?,
            ],
            board,
            turn,
            castling: 0,
            passant,
            quiet: number(0)?,
            number: number(1)?,
        };
        for (letter, right) in RIGHTS {
            if rights.contains(letter) {
                position.castling |= right;
            }
        }
        position.settle()?;
        Ok(position)
    }

    /// Tira direitos que a posição desmente e recusa o que não pode existir.
    fn settle(&mut self) -> Result<(), ChessError> {
        let at = |index: usize, color, kind| self.board[index] == Some(Piece { color, kind });
        let mut castling = self.castling;
        for (right, color, king, rook) in [
            (WHITE_SHORT, Color::White, 4, 7),
            (WHITE_LONG, Color::White, 4, 0),
            (BLACK_SHORT, Color::Black, 60, 63),
            (BLACK_LONG, Color::Black, 60, 56),
        ] {
            if !(at(king, color, Kind::King) && at(rook, color, Kind::Rook)) {
                castling &= !right;
            }
        }
        let pawn_on_edge = (0..8)
            .chain(56..64)
            .any(|i: usize| self.board[i].is_some_and(|p| p.kind == Kind::Pawn));
        if pawn_on_edge {
            return Err(ChessError::Fen(
                "tem um peão na primeira ou na última fileira",
            ));
        }
        let mover = self.turn.other();
        if let Some(square) = self.passant {
            let pawn = square.step(0, mover.forward());
            let real = pawn.is_some_and(|p| at(p.index(), mover, Kind::Pawn));
            if !real || self.piece(square).is_some() {
                self.passant = None;
            }
        }
        self.castling = castling;
        if self.is_attacked(self.kings[mover.index()], self.turn) {
            return Err(ChessError::Fen("deixa em xeque quem acabou de jogar"));
        }
        Ok(())
    }

    pub fn fen(&self) -> String {
        let mut out = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                match self.board[rank * 8 + file] {
                    None => empty += 1,
                    Some(piece) => {
                        if empty > 0 {
                            out.push_str(&empty.to_string());
                            empty = 0;
                        }
                        out.push(piece_letter(piece));
                    }
                }
            }
            if empty > 0 {
                out.push_str(&empty.to_string());
            }
            if rank > 0 {
                out.push('/');
            }
        }
        out.push_str(match self.turn {
            Color::White => " w ",
            Color::Black => " b ",
        });
        if self.castling == 0 {
            out.push('-');
        }
        out.extend(
            RIGHTS
                .iter()
                .filter(|(_, right)| self.castling & right != 0)
                .map(|(letter, _)| letter),
        );
        match self.passant {
            Some(square) => out.push_str(&format!(" {square}")),
            None => out.push_str(" -"),
        }
        out.push_str(&format!(" {} {}", self.quiet, self.number));
        out
    }

    pub(crate) fn count_move(&mut self) {
        if self.turn == Color::Black {
            self.number = self.number.saturating_add(1);
        }
    }
}

fn piece_letter(piece: Piece) -> char {
    match piece.color {
        Color::White => piece.kind.letter().to_ascii_uppercase(),
        Color::Black => piece.kind.letter(),
    }
}

fn only_king(board: &[Option<Piece>; 64], color: Color) -> Result<Square, ChessError> {
    let king = Piece {
        color,
        kind: Kind::King,
    };
    let mut found = Square::all().filter(|s| board[s.index()] == Some(king));
    let square = found.next().ok_or(ChessError::Fen("falta um rei"))?;
    match found.next() {
        None => Ok(square),
        Some(_) => Err(ChessError::Fen("tem dois reis da mesma cor")),
    }
}

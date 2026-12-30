//! Acompanha uma partida pelo que aparece na tela.

use crate::board::{Board, place};
use crate::image::Image;
use crate::moves::{Move, Status};
use crate::position::{ChessError, Color, Kind, Position, Square};
use crate::sight::{Doubts, Placement, Sight, Tiles, placement};

/// Uma casa pior que isto tem algo que nenhum lance explica.
const WORST: f32 = 0.6;
/// Quanto a melhor explicação precisa ganhar da segunda, em casas.
const CLEAR: f32 = 0.08;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SeeError {
    #[error("não achei um tabuleiro inteiro na janela; ele precisa estar todo à vista")]
    NoBoard,
    /// Uma animação, um menu por cima ou uma peça na mão.
    #[error("não reconheci todas as peças do tabuleiro")]
    Unclear,
    #[error(
        "ainda não conheço o desenho destas peças; preciso ver a posição inicial ou saber a posição atual em notação FEN"
    )]
    Unknown,
    #[error("a posição informada não é a que está na tela")]
    Mismatch,
    #[error(transparent)]
    Chess(#[from] ChessError),
}

/// O que mudou desde a última olhada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Nothing,
    /// Os lances feitos, em ordem.
    Played(Vec<Move>),
    /// Outra partida ou outra posição.
    New,
}

/// Uma partida na tela.
#[derive(Clone)]
pub struct Game {
    sight: Sight,
    bottom: Color,
    position: Position,
    /// As posições anteriores, para não repetir sem querer.
    before: Vec<Position>,
}

impl std::fmt::Debug for Game {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Game")
            .field("position", &self.position)
            .field("bottom", &self.bottom)
            .finish_non_exhaustive()
    }
}

impl Game {
    /// Começa a acompanhar da posição inicial, com no máximo um lance já feito.
    pub fn start(image: &Image<'_>) -> Result<Self, SeeError> {
        let board = Board::locate(image).ok_or(SeeError::NoBoard)?;
        // Do lado das pretas, as casas mudam de lugar, mas não de conteúdo.
        let upright = Tiles::new(image, &board, Color::White);
        let bottom = upright.brighter_side();
        let tiles = match bottom {
            Color::White => upright,
            Color::Black => Tiles::new(image, &board, Color::Black),
        };
        let start = Position::start();
        let first = start
            .moves()
            .into_iter()
            .filter_map(|mv| start.play(mv).ok());
        let mut candidates = std::iter::once(start.clone()).chain(first);
        let game = candidates.find_map(|position| Self::begin(&tiles, position, bottom));
        game.ok_or(SeeError::Unknown)
    }

    /// Começa de uma posição que alguém informou. A tela precisa concordar com ela.
    pub fn from_position(
        image: &Image<'_>,
        position: Position,
        bottom: Color,
    ) -> Result<Self, SeeError> {
        let board = Board::locate(image).ok_or(SeeError::NoBoard)?;
        let tiles = Tiles::new(image, &board, bottom);
        Self::begin(&tiles, position, bottom).ok_or(SeeError::Mismatch)
    }

    fn begin(tiles: &Tiles, position: Position, bottom: Color) -> Option<Self> {
        Some(Self {
            sight: Sight::learn(tiles, &position)?,
            bottom,
            position,
            before: Vec::new(),
        })
    }

    pub fn position(&self) -> &Position {
        &self.position
    }

    pub fn before(&self) -> &[Position] {
        &self.before
    }

    /// De quem são as peças de baixo: as da pessoa.
    pub fn bottom(&self) -> Color {
        self.bottom
    }

    /// Onde clicar para tocar na casa, em pixels da imagem.
    pub fn point(&self, image: &Image<'_>, square: Square) -> Result<(i32, i32), SeeError> {
        let board = Board::locate(image).ok_or(SeeError::NoBoard)?;
        Ok(board.center(square, self.bottom))
    }

    /// Olha de novo e atualiza a posição.
    pub fn look(&mut self, image: &Image<'_>) -> Result<Change, SeeError> {
        self.look_with(image, None)
    }

    /// Como `look`, sabendo o lance que se acabou de fazer. Numa promoção, diz qual é a
    /// peça nova quando o desenho dela ainda não tinha aparecido.
    pub fn look_after(&mut self, image: &Image<'_>, made: Move) -> Result<Change, SeeError> {
        self.look_with(image, Some(made))
    }

    fn look_with(&mut self, image: &Image<'_>, made: Option<Move>) -> Result<Change, SeeError> {
        let board = Board::locate(image).ok_or(SeeError::NoBoard)?;
        let tiles = Tiles::new(image, &board, self.bottom);
        if let Some(moves) = self.moves_to(&self.sight.doubts(&tiles), made) {
            if moves.is_empty() {
                return Ok(Change::Nothing);
            }
            for mv in &moves {
                let next = self.position.play(*mv)?;
                self.before
                    .push(std::mem::replace(&mut self.position, next));
            }
            self.sight.meet(&tiles, &self.position);
            return Ok(Change::Played(moves));
        }
        // Uma partida nova pode ter trocado o lado ou o desenho das peças.
        if let Ok(new) = Self::start(image) {
            *self = new;
            return Ok(Change::New);
        }
        let seen = self.sight.read(&tiles).ok_or(SeeError::Unclear)?;
        self.position = self.rebuild(image, &board, &seen)?;
        self.before.clear();
        Ok(Change::New)
    }

    /// Os lances, no máximo dois, que melhor explicam o que se vê. Comparar só com o que as
    /// regras permitem tolera setas, bolinhas e realces que o site desenha por cima.
    fn moves_to(&self, doubts: &Doubts, made: Option<Move>) -> Option<Vec<Move>> {
        let mut best = (f32::INFINITY, f32::INFINITY, Vec::new());
        let mut second = f32::INFINITY;
        let mut consider = |position: &Position, moves: &[Move]| {
            let (sum, worst) = doubts.of(&placement(position));
            if sum < best.0 {
                second = best.0;
                best = (sum, worst, moves.to_vec());
            } else {
                second = second.min(sum);
            }
        };
        consider(&self.position, &[]);
        let other_piece = |mv: &Move| {
            made.is_some_and(|made| (made.from, made.to) == (mv.from, mv.to) && made != *mv)
        };
        for first in self.position.moves() {
            if other_piece(&first) {
                continue;
            }
            let position = self.position.after(first);
            consider(&position, &[first]);
            for reply in position.moves() {
                consider(&position.after(reply), &[first, reply]);
            }
        }
        let (least, worst, moves) = best;
        (worst <= WORST && second - least > CLEAR).then_some(moves)
    }

    /// Uma posição que não veio de lances conhecidos. O que a imagem não mostra é deduzido:
    /// a vez, pelo último lance realçado; os roques, por reis e torres em casa.
    fn rebuild(
        &self,
        image: &Image<'_>,
        board: &Board,
        seen: &Placement,
    ) -> Result<Position, SeeError> {
        let marked = Square::all().filter_map(|square| {
            let (row, column) = place(square, self.bottom);
            let piece = seen[square.index()]?;
            board.is_marked(image, row, column).then_some(piece.color)
        });
        let movers: Vec<Color> = marked.collect();
        let turn = match movers.as_slice() {
            [mover] => mover.other(),
            _ => self.bottom,
        };
        let mut position = Position::start();
        position.board = *seen;
        position.turn = turn;
        for color in [Color::White, Color::Black] {
            let king = Square::all().find(|square| {
                let piece = seen[square.index()];
                piece.is_some_and(|p| p.color == color && p.kind == Kind::King)
            });
            position.kings[color.index()] = king.ok_or(SeeError::Unclear)?;
        }
        // Passar pela notação confere a posição toda.
        Ok(Position::from_fen(&position.fen())?)
    }

    pub fn status(&self) -> Status {
        self.position.status()
    }
}

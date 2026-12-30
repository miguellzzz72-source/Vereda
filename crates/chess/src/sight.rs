//! Que peça está em cada casa.
//!
//! Cada site desenha peças e casas a seu modo, e alguns mudam o desenho a cada
//! adversário. Em vez de conhecer desenhos prontos, aprende com um tabuleiro cuja posição
//! já se sabe, como o do começo da partida: as casas vazias ensinam o fundo, e as
//! ocupadas, as peças.

use crate::board::{Board, place};
use crate::image::{Image, Rgb, distance, light, minus};
use crate::position::{Color, Piece, Position, Square};

const GRID: usize = 16;
const CELLS: usize = GRID * GRID;
/// A borda da casa, onde ficam as letras e os números.
const MARGIN: f32 = 0.08;
/// Quanto um ponto difere do fundo para ser da peça, no mínimo e no máximo.
const INK: (i32, i32) = (16, 40);
/// Menos células que isto não é uma peça: é um enfeite ou a ponta da vizinha.
const FEWEST: usize = 24;
/// Diferença a partir da qual o desenho não é de nenhuma peça conhecida.
const TOO_DIFFERENT: f32 = 0.42;
/// Quantas células uma peça comum cobre.
const USUAL_COVER: f32 = 90.0;

/// O brilho do desenho em cada célula, ou nada onde é fundo.
type Drawing = [Option<u8>; CELLS];
pub(crate) type Placement = [Option<Piece>; 64];

/// As cores de uma casa, em relação à cor do fundo dela.
struct Tile {
    /// 0 para casa clara, 1 para escura.
    parity: usize,
    background: Rgb,
    colors: [Rgb; CELLS],
}

/// As 64 casas como aparecem na imagem.
pub(crate) struct Tiles(Vec<Tile>);

impl Tiles {
    pub(crate) fn new(image: &Image<'_>, board: &Board, bottom: Color) -> Self {
        let tile = |square| {
            let (row, column) = place(square, bottom);
            let (left, top, size) = board.cell(row, column);
            let step = size * (1.0 - 2.0 * MARGIN) / GRID as f32;
            let background = board.background(image, row, column);
            let mut colors = [[0; 3]; CELLS];
            for (index, color) in colors.iter_mut().enumerate() {
                let x = left + size * MARGIN + (index % GRID) as f32 * step;
                let y = top + size * MARGIN + (index / GRID) as f32 * step;
                *color = minus(image.mean(x, y, step, 3), background);
            }
            Tile {
                parity: (row + column) % 2,
                background,
                colors,
            }
        };
        Self(Square::all().map(tile).collect())
    }

    /// Quem está embaixo: as peças brancas são as mais claras. Só vale na posição inicial
    /// e com as casas lidas como se as brancas estivessem embaixo.
    pub(crate) fn brighter_side(&self) -> Color {
        let brightness = |ranks: [usize; 2]| -> i32 {
            let tiles = ranks
                .into_iter()
                .flat_map(|rank| &self.0[rank * 8..rank * 8 + 8]);
            let of = |tile: &Tile| {
                let sum: i32 = tile.colors.iter().map(|c| light(*c)).sum();
                sum / CELLS as i32 + light(tile.background)
            };
            tiles.map(of).sum()
        };
        if brightness([0, 1]) >= brightness([6, 7]) {
            Color::White
        } else {
            Color::Black
        }
    }
}

/// O que se aprendeu de um tabuleiro.
#[derive(Clone)]
pub(crate) struct Sight {
    /// Como é uma casa vazia, clara e escura.
    empty: [[Rgb; CELLS]; 2],
    ink: i32,
    pieces: Vec<(Piece, Drawing)>,
}

pub(crate) fn placement(position: &Position) -> Placement {
    position.board
}

impl Sight {
    /// Aprende com uma posição conhecida. `None` se a tela não combina com ela.
    pub(crate) fn learn(tiles: &Tiles, position: &Position) -> Option<Self> {
        let is_empty = |square: usize| position.board[square].is_none();
        let empty = [0, 1].map(|parity| {
            let tiles = tiles.0.iter().enumerate();
            let tiles = tiles.filter(|(square, tile)| tile.parity == parity && is_empty(*square));
            typical(&tiles.map(|(_, tile)| tile).collect::<Vec<_>>())
        });
        let mut sight = Self {
            empty,
            ink: 0,
            pieces: Vec::new(),
        };
        // Quanto a textura das casas vazias varia diz o que ainda é fundo.
        let vacant = tiles
            .0
            .iter()
            .enumerate()
            .filter(|(square, _)| is_empty(*square));
        let mut noise: Vec<i32> = vacant
            .flat_map(|(_, tile)| {
                let pairs = tile.colors.iter().zip(&sight.empty[tile.parity]);
                pairs.map(|(color, usual)| distance(*color, *usual))
            })
            .collect();
        noise.sort_unstable();
        let common = noise.get(noise.len() * 9 / 10).copied().unwrap_or(0);
        sight.ink = (common * 2).clamp(INK.0, INK.1);
        for (tile, piece) in tiles.0.iter().zip(position.board) {
            match (piece, sight.drawing(tile)) {
                (Some(piece), Some(drawing)) => sight.pieces.push((piece, drawing)),
                (None, None) => {}
                _ => return None,
            }
        }
        sight.is_consistent().then_some(sight)
    }

    /// Peças iguais têm de ser parecidas, e diferentes, diferentes. Cada desenho é
    /// comparado só com os outros: consigo mesmo, sempre combinaria.
    fn is_consistent(&self) -> bool {
        self.pieces
            .iter()
            .enumerate()
            .all(|(index, (piece, drawing))| {
                let others = self.pieces.iter().enumerate().filter(|(i, _)| *i != index);
                let others = others.map(|(_, (other, known))| (*other, difference(drawing, known)));
                let twins = self
                    .pieces
                    .iter()
                    .filter(|(other, _)| other == piece)
                    .count();
                let nearest = others.min_by(|a, b| a.1.total_cmp(&b.1));
                twins == 1 || nearest.is_some_and(|(other, _)| other == *piece)
            })
    }

    /// Guarda o desenho das peças da posição que ainda não se conheciam.
    pub(crate) fn meet(&mut self, tiles: &Tiles, position: &Position) {
        for (tile, piece) in tiles.0.iter().zip(position.board) {
            let new = piece.filter(|piece| self.pieces.iter().all(|(known, _)| known != piece));
            if let (Some(piece), Some(drawing)) = (new, self.drawing(tile)) {
                self.pieces.push((piece, drawing));
            }
        }
    }

    /// `None` se alguma casa tem algo que não se reconhece.
    pub(crate) fn read(&self, tiles: &Tiles) -> Option<Placement> {
        let mut found = [None; 64];
        for (tile, square) in tiles.0.iter().zip(&mut found) {
            if let Some(drawing) = self.drawing(tile) {
                let ranked = self.pieces.iter();
                let ranked = ranked.map(|(piece, known)| (*piece, difference(&drawing, known)));
                let (piece, off) = ranked.min_by(|a, b| a.1.total_cmp(&b.1))?;
                if off > TOO_DIFFERENT {
                    return None;
                }
                *square = Some(piece);
            }
        }
        Some(found)
    }

    /// Quanto o que se vê em cada casa difere de cada coisa que poderia estar nela.
    pub(crate) fn doubts(&self, tiles: &Tiles) -> Doubts {
        let doubt = |tile: &Tile| {
            let ink = self.ink(tile);
            let covered = ink.iter().flatten().count();
            let mut pieces: Vec<(Piece, f32)> = Vec::with_capacity(12);
            for (piece, known) in &self.pieces {
                let off = difference(&ink, known);
                match pieces.iter_mut().find(|(other, _)| other == piece) {
                    Some((_, best)) => *best = best.min(off),
                    None => pieces.push((*piece, off)),
                }
            }
            // Só pode ser uma peça nunca vista se não se parece com nenhuma das conhecidas.
            let nearest = pieces.iter().map(|(_, off)| *off).fold(1.0, f32::min);
            let unseen = if covered < FEWEST {
                1.0
            } else {
                (1.0 - nearest / TOO_DIFFERENT).max(0.0)
            };
            Doubt {
                unseen,
                empty: (covered as f32 / USUAL_COVER).min(1.0),
                pieces,
            }
        };
        Doubts(tiles.0.iter().map(doubt).collect())
    }

    /// O que está desenhado sobre a casa, ou `None` se ela está vazia.
    fn drawing(&self, tile: &Tile) -> Option<Drawing> {
        let drawing = self.ink(tile);
        let covered = drawing.iter().flatten().count();
        (covered >= FEWEST).then_some(drawing)
    }

    fn ink(&self, tile: &Tile) -> Drawing {
        let mut drawing = [None; CELLS];
        let usual = &self.empty[tile.parity];
        for ((cell, color), usual) in drawing.iter_mut().zip(&tile.colors).zip(usual) {
            if distance(*color, *usual) > self.ink {
                let brightness = light(*color) + light(tile.background);
                *cell = u8::try_from(brightness.clamp(0, 255)).ok();
            }
        }
        drawing
    }
}

struct Doubt {
    empty: f32,
    /// De ser uma peça cujo desenho ainda não apareceu, como a de uma promoção.
    unseen: f32,
    pieces: Vec<(Piece, f32)>,
}

/// De 0, igual ao que se conhece, a 1, para cada casa.
pub(crate) struct Doubts(Vec<Doubt>);

impl Doubts {
    /// A soma e a pior casa, se o tabuleiro fosse este.
    pub(crate) fn of(&self, placement: &Placement) -> (f32, f32) {
        let doubts = self
            .0
            .iter()
            .zip(placement)
            .map(|(doubt, piece)| match piece {
                None => doubt.empty,
                Some(piece) => {
                    let known = doubt.pieces.iter().find(|(other, _)| other == piece);
                    known.map_or(doubt.unseen, |(_, off)| *off)
                }
            });
        doubts.fold((0.0, 0.0), |(sum, worst), d| (sum + d, f32::max(worst, d)))
    }
}

/// A casa vazia típica: em cada ponto, o valor do meio entre todas. Sem nenhuma, lisa.
fn typical(tiles: &[&Tile]) -> [Rgb; CELLS] {
    let mut usual = [[0; 3]; CELLS];
    if tiles.is_empty() {
        return usual;
    }
    for (index, cell) in usual.iter_mut().enumerate() {
        for (channel, value) in cell.iter_mut().enumerate() {
            let mut values: Vec<i32> = tiles.iter().map(|t| t.colors[index][channel]).collect();
            values.sort_unstable();
            *value = values[values.len() / 2];
        }
    }
    usual
}

/// 0 para desenhos iguais, 1 para os que não têm nada em comum.
fn difference(a: &Drawing, b: &Drawing) -> f32 {
    let (mut off, mut total) = (0.0, 0.0);
    for pair in a.iter().zip(b) {
        match pair {
            (None, None) => {}
            (Some(a), Some(b)) => {
                total += 1.0;
                off += f32::from(a.abs_diff(*b)) / 170.0;
            }
            _ => {
                total += 1.0;
                off += 1.0;
            }
        }
    }
    off / f32::max(total, 1.0)
}

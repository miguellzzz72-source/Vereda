//! Onde está o tabuleiro na imagem.
//!
//! As divisas entre as casas são linhas retas, compridas e igualmente espaçadas, nas duas
//! direções, com qualquer desenho por dentro. Entre as grades possíveis, a certa é a que
//! alterna casas claras e escuras.

use crate::image::{Image, Rgb, average, distance, light};
use crate::position::{Color, Square};

/// Tamanhos de casa que fazem sentido em uma tela.
const SMALLEST: f32 = 20.0;
const LARGEST: f32 = 260.0;
/// Diferença de brilho que conta como divisa.
const EDGE: i32 = 14;
/// Quantas linhas candidatas olhar em cada direção.
const LINES: usize = 90;
/// Quanto uma linha pode se afastar do lugar exato.
const SLACK: f32 = 1.6;
/// Casas que precisam estar do lado certo entre clara e escura. As outras podem estar
/// realçadas.
const ENOUGH: usize = 56;
/// Onde, dentro da casa, ficam os cantos que as peças não cobrem.
const CORNER: f32 = 0.04;
const PATCH: f32 = 0.09;

/// Um tabuleiro achado, em pixels da imagem.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Board {
    left: f32,
    top: f32,
    size: f32,
    /// A cor da casa clara e a da escura.
    colors: [Rgb; 2],
}

/// Oito casas em uma direção.
#[derive(Clone, Copy)]
struct Span {
    start: f32,
    size: f32,
    strength: u32,
}

impl Board {
    pub(crate) fn locate(image: &Image<'_>) -> Option<Self> {
        let across = spans(&edges(image.width, image.height, |x, y| {
            light(image.at(x, y))
        }));
        let down = spans(&edges(image.height, image.width, |y, x| {
            light(image.at(x, y))
        }));
        let mut best: Option<(usize, u32, Self)> = None;
        for x in &across {
            for y in down
                .iter()
                .filter(|y| (x.size - y.size).abs() < 0.02 * x.size + 0.3)
            {
                let size = (x.size + y.size) / 2.0;
                let Some((score, board)) = Self::check(image, x.start, y.start, size) else {
                    continue;
                };
                let strength = x.strength + y.strength;
                if best.is_none_or(|(top, power, _)| (score, strength) > (top, power)) {
                    best = Some((score, strength, board));
                }
            }
        }
        best.map(|(.., board)| board)
    }

    /// Confere se as casas se alternam, e quantas.
    fn check(image: &Image<'_>, left: f32, top: f32, size: f32) -> Option<(usize, Self)> {
        let mut board = Self {
            left,
            top,
            size,
            colors: [[0; 3]; 2],
        };
        let cells: Vec<Rgb> = (0..64)
            .map(|cell| board.background(image, cell / 8, cell % 8))
            .collect();
        for parity in 0..2 {
            let same = (0..64).filter(|cell| (cell / 8 + cell % 8) % 2 == parity);
            // O meio da lista, não a média: casas realçadas não puxam a cor.
            let mut same: Vec<Rgb> = same.map(|cell| cells[cell]).collect();
            same.sort_by_key(|color| light(*color));
            board.colors[parity] = same[same.len() / 2];
        }
        let [bright, dark] = board.colors.map(light);
        // Em todo tabuleiro, a casa do canto de cima, à esquerda, é clara.
        if bright - dark < 20 {
            return None;
        }
        let middle = (bright + dark) / 2;
        let is_right = |cell: &usize| {
            (cell / 8 + cell % 8).is_multiple_of(2) == (light(cells[*cell]) > middle)
        };
        let score = (0..64).filter(is_right).count();
        (score >= ENOUGH).then_some((score, board))
    }

    /// O meio da casa, em pixels da imagem. `bottom` é a cor de quem está embaixo.
    pub(crate) fn center(&self, square: Square, bottom: Color) -> (i32, i32) {
        let (row, column) = place(square, bottom);
        let at = |start: f32, n: usize| (start + (n as f32 + 0.5) * self.size) as i32;
        (at(self.left, column), at(self.top, row))
    }

    /// O canto de cima, à esquerda, e o lado da casa.
    pub(crate) fn cell(&self, row: usize, column: usize) -> (f32, f32, f32) {
        let x = self.left + column as f32 * self.size;
        (x, self.top + row as f32 * self.size, self.size)
    }

    /// A cor do fundo da casa, pelos cantos que concordam entre si: um deles pode ter a
    /// letra ou o número da casa.
    pub(crate) fn background(&self, image: &Image<'_>, row: usize, column: usize) -> Rgb {
        let (x, y, size) = self.cell(row, column);
        let (near, far) = (size * CORNER, size * (1.0 - CORNER - PATCH));
        let corners = [(near, near), (far, near), (near, far), (far, far)]
            .map(|(dx, dy)| image.mean(x + dx, y + dy, size * PATCH, 3));
        let off = |color: &Rgb| corners.iter().map(|c| distance(*c, *color)).sum::<i32>();
        let mut ranked = corners;
        ranked.sort_by_key(off);
        average(ranked.into_iter().take(2))
    }

    /// A casa está com outra cor de fundo: o site realça o último lance assim.
    pub(crate) fn is_marked(&self, image: &Image<'_>, row: usize, column: usize) -> bool {
        let normal = self.colors[(row + column) % 2];
        distance(self.background(image, row, column), normal) > 28
    }
}

/// Fileira e coluna na tela, a partir do canto de cima, à esquerda.
pub(crate) fn place(square: Square, bottom: Color) -> (usize, usize) {
    let (file, rank) = (usize::from(square.file()), usize::from(square.rank()));
    match bottom {
        Color::White => (7 - rank, file),
        Color::Black => (rank, 7 - file),
    }
}

/// Para cada posição ao longo de uma direção, quanto da outra tem uma troca de brilho ali.
fn edges(along: usize, across: usize, at: impl Fn(usize, usize) -> i32) -> Vec<(f32, u32)> {
    // De dois em dois basta: uma divisa atravessa o tabuleiro inteiro.
    let mut counts = vec![0_u32; along];
    for other in (0..across).step_by(2) {
        let mut line = [at(0, other); 3];
        for (position, count) in counts.iter_mut().enumerate().skip(2) {
            line = [line[1], line[2], at(position, other)];
            *count += u32::from((line[2] - line[0]).abs() > EDGE);
        }
    }
    // Só os picos: vizinhos da mesma divisa contam uma vez.
    let peaks = (2..along.saturating_sub(2)).filter(|i| {
        let here = counts[*i];
        f64::from(here) * 2.0 > f64::from(4.0 * SMALLEST)
            && here >= counts[i - 1]
            && here > counts[i + 1]
            && here >= counts[i - 2]
            && here >= counts[i + 2]
    });
    let mut peaks: Vec<(f32, u32)> = peaks
        .map(|i| {
            // A troca entre dois pixels aparece em duas posições seguidas. O lugar exato
            // é a média, pesada pela força.
            let (mut sum, mut total) = (0.0, 0.0);
            for (near, count) in counts.iter().enumerate().skip(i - 1).take(3) {
                sum += near as f32 * *count as f32;
                total += *count as f32;
            }
            (sum / total - 0.5, counts[i])
        })
        .collect();
    peaks.sort_by_key(|(_, strength)| std::cmp::Reverse(*strength));
    peaks.truncate(LINES);
    peaks.sort_by(|a, b| a.0.total_cmp(&b.0));
    peaks
}

/// Todos os jeitos de encaixar as sete divisas internas de um tabuleiro nestas linhas.
fn spans(lines: &[(f32, u32)]) -> Vec<Span> {
    let mut found: Vec<Span> = Vec::new();
    for (index, (first, _)) in lines.iter().enumerate() {
        for (last, _) in &lines[index + 1..] {
            let size = (last - first) / 6.0;
            if !(SMALLEST..=LARGEST).contains(&size) {
                continue;
            }
            let near = |n: usize| {
                let expected = first + n as f32 * size;
                let close = lines
                    .iter()
                    .filter(|(at, _)| (at - expected).abs() <= SLACK);
                close.max_by_key(|(_, strength)| *strength)
            };
            let hits: Vec<_> = (0..7)
                .filter_map(|n| near(n).map(|line| (n, line)))
                .collect();
            // Uma divisa pode sumir atrás de um balão ou de uma seta.
            if hits.len() < 6 {
                continue;
            }
            let (start, size) = fit(hits.iter().map(|(n, (at, _))| (*n as f32 + 1.0, *at)));
            let strength = hits.iter().map(|(_, (_, strength))| strength).sum();
            // Cada linha atravessa as oito casas; menos da metade disso é outra coisa.
            if strength as f32 * 2.0 >= hits.len() as f32 * size * 4.0 {
                found.push(Span {
                    start,
                    size,
                    strength,
                });
            }
        }
    }
    found.sort_by_key(|span| std::cmp::Reverse(span.strength));
    found.truncate(LINES);
    found
}

/// Começo e passo da reta que melhor passa pelos pontos.
fn fit(points: impl Iterator<Item = (f32, f32)> + Clone) -> (f32, f32) {
    let count = points.clone().count() as f32;
    let mean = |pick: fn((f32, f32)) -> f32| points.clone().map(pick).sum::<f32>() / count;
    let (n, at) = (mean(|p| p.0), mean(|p| p.1));
    let spread: f32 = points.clone().map(|p| (p.0 - n).powi(2)).sum();
    let slope = points.map(|p| (p.0 - n) * (p.1 - at)).sum::<f32>() / spread;
    (at - slope * n, slope)
}

//! Desenha páginas de mentira com um tabuleiro. Os desenhos das peças são só destes testes.

use vereda_chess::{Color, Image, Kind, Position, Square};

type Rgb = [u8; 3];

/// Cada peça em 8 por 8: `#` é o corpo e `o`, um detalhe mais escuro ou mais claro.
fn shape(kind: Kind) -> [&'static str; 8] {
    match kind {
        Kind::Pawn => [
            "........", "...##...", "..####..", "...##...", "..####..", "..####..", ".######.",
            "........",
        ],
        Kind::Knight => [
            "..##....", ".#####..", "##o####.", "#####.#.", "..####..", ".#####..", ".######.",
            "........",
        ],
        Kind::Bishop => [
            "...##...", "..##o#..", "..#o##..", "..####..", "...##...", "..####..", "########",
            "........",
        ],
        Kind::Rook => [
            "#.#..#.#", "########", ".######.", "..####..", "..####..", ".######.", "########",
            "........",
        ],
        Kind::Queen => [
            "#..##..#", "#.####.#", "########", "########", ".##oo##.", ".######.", "########",
            "........",
        ],
        Kind::King => [
            "...##...", ".######.", "...##...", "###..###", "########", ".##oo##.", ".######.",
            "........",
        ],
    }
}

/// Como a página de mentira se parece.
#[derive(Clone)]
pub struct Look {
    pub width: u32,
    pub height: u32,
    pub left: f32,
    pub top: f32,
    pub size: f32,
    pub light: Rgb,
    pub dark: Rgb,
    pub marked: Vec<Square>,
    /// Letras e números no canto das casas da borda.
    pub labels: bool,
}

pub const GREEN: Look = Look {
    width: 1366,
    height: 768,
    left: 211.0,
    top: 60.0,
    size: 80.0,
    light: [235, 236, 208],
    dark: [115, 149, 82],
    marked: Vec::new(),
    labels: true,
};

pub const BROWN: Look = Look {
    width: 1100,
    height: 700,
    left: 402.4,
    top: 91.7,
    size: 66.3,
    light: [240, 217, 181],
    dark: [181, 136, 99],
    marked: Vec::new(),
    labels: false,
};

pub struct Page {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Page {
    pub fn image(&self) -> Image<'_> {
        Image::new(self.width, self.height, &self.rgba).unwrap()
    }

    pub fn fill(&mut self, x: f32, y: f32, width: f32, height: f32, color: Rgb) {
        for row in y.round() as i32..(y + height).round() as i32 {
            for column in x.round() as i32..(x + width).round() as i32 {
                if (0..self.width as i32).contains(&column)
                    && (0..self.height as i32).contains(&row)
                {
                    let at = (row * self.width as i32 + column) as usize * 4;
                    self.rgba[at..at + 3].copy_from_slice(&color);
                }
            }
        }
    }
}

/// Onde fica a casa na imagem.
fn corner(look: &Look, square: Square, bottom: Color) -> (f32, f32) {
    let (file, rank) = (f32::from(square.file()), f32::from(square.rank()));
    let (column, row) = match bottom {
        Color::White => (file, 7.0 - rank),
        Color::Black => (7.0 - file, rank),
    };
    (look.left + column * look.size, look.top + row * look.size)
}

pub fn page(look: &Look, position: &Position, bottom: Color) -> Page {
    let mut page = Page {
        width: look.width,
        height: look.height,
        rgba: [48, 46, 43, 255].repeat((look.width * look.height) as usize),
    };
    // Um menu ao lado e uma tira de botões iguais, que não são um tabuleiro.
    page.fill(0.0, 0.0, 140.0, look.height as f32, [38, 36, 33]);
    for button in 0..5 {
        let color = if button % 2 == 0 {
            [90, 90, 90]
        } else {
            [200, 200, 200]
        };
        page.fill(30.0 * button as f32, 20.0, 30.0, 30.0, color);
    }
    for square in Square::all() {
        let (x, y) = corner(look, square, bottom);
        let light = (square.file() + square.rank()) % 2 == 1;
        let mut color = if light { look.light } else { look.dark };
        if look.marked.contains(&square) {
            color = if light {
                [245, 246, 130]
            } else {
                [185, 202, 67]
            };
        }
        page.fill(x, y, look.size, look.size, color);
        if look.labels && x == look.left {
            let ink = if light { look.dark } else { look.light };
            let unit = look.size / 25.0;
            page.fill(x + unit, y + unit, 3.0 * unit, 4.5 * unit, ink);
        }
        let Some(piece) = position.piece(square) else {
            continue;
        };
        let (body, detail) = match piece.color {
            Color::White => ([249, 249, 249], [90, 88, 86]),
            Color::Black => ([87, 83, 82], [220, 218, 216]),
        };
        let dot = look.size * 0.8 / 8.0;
        for (row, line) in shape(piece.kind).iter().enumerate() {
            for (column, mark) in line.chars().enumerate() {
                let x = x + look.size * 0.1 + column as f32 * dot;
                let y = y + look.size * 0.12 + row as f32 * dot;
                match mark {
                    '#' => page.fill(x, y, dot + 0.5, dot + 0.5, body),
                    'o' => page.fill(x, y, dot + 0.5, dot + 0.5, detail),
                    _ => {}
                }
            }
        }
    }
    page
}

/// O meio da casa, onde um clique deveria cair.
pub fn center(look: &Look, square: Square, bottom: Color) -> (i32, i32) {
    let (x, y) = corner(look, square, bottom);
    ((x + look.size / 2.0) as i32, (y + look.size / 2.0) as i32)
}

//! Uma imagem da tela e as contas de cor que a leitura do tabuleiro usa.

pub(crate) type Rgb = [i32; 3];

/// Uma imagem RGBA, linha por linha.
#[derive(Clone, Copy)]
pub struct Image<'a> {
    pub(crate) width: usize,
    pub(crate) height: usize,
    rgba: &'a [u8],
}

impl std::fmt::Debug for Image<'_> {
    /// A tela pode ser privada: só o tamanho aparece.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height)
    }
}

impl<'a> Image<'a> {
    /// `None` se os bytes não cobrem a imagem toda.
    pub fn new(width: u32, height: u32, rgba: &'a [u8]) -> Option<Self> {
        let (width, height) = (width as usize, height as usize);
        let bytes = width.checked_mul(height)?.checked_mul(4)?;
        (width > 0 && height > 0 && rgba.len() >= bytes).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    pub(crate) fn at(&self, x: usize, y: usize) -> Rgb {
        let start = (y.min(self.height - 1) * self.width + x.min(self.width - 1)) * 4;
        [0, 1, 2].map(|channel| i32::from(self.rgba[start + channel]))
    }

    /// A cor média de um pedaço, medida em `n` por `n` pontos.
    pub(crate) fn mean(&self, x: f32, y: f32, side: f32, n: usize) -> Rgb {
        let step = side / n as f32;
        let at = |start: f32, i: usize| (start + (i as f32 + 0.5) * step).max(0.0) as usize;
        let points = (0..n * n).map(|i| self.at(at(x, i % n), at(y, i / n)));
        average(points)
    }
}

pub(crate) fn average(colors: impl IntoIterator<Item = Rgb>) -> Rgb {
    let mut sum = [0; 3];
    let mut count = 0;
    for color in colors {
        for channel in 0..3 {
            sum[channel] += color[channel];
        }
        count += 1;
    }
    sum.map(|total| total / count.max(1))
}

pub(crate) fn distance(a: Rgb, b: Rgb) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).max().unwrap_or(0)
}

pub(crate) fn minus(a: Rgb, b: Rgb) -> Rgb {
    [0, 1, 2].map(|i| a[i] - b[i])
}

pub(crate) fn light(color: Rgb) -> i32 {
    (color[0] * 299 + color[1] * 587 + color[2] * 114) / 1_000
}

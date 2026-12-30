//! O recorte das janelas do próprio Vereda: fora do desenho, a janela não existe.

/// Uma parte do desenho, em pixels a partir do canto da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: i32,
}

/// Uma faixa horizontal: `[x, y, largura, altura]`.
pub(crate) type Strip = [i32; 4];

/// O X11 só recorta em retângulos: os cantos viram faixas de um pixel de altura.
pub(crate) fn strips(part: &Part) -> Vec<Strip> {
    let Part { x, y, .. } = *part;
    let (width, height) = (part.width, part.height);
    if width <= 0 || height <= 0 {
        return Vec::new();
    }
    let radius = part.radius.clamp(0, width.min(height) / 2);
    let mut strips = vec![[x, y + radius, width, height - 2 * radius]];
    for row in 0..radius {
        // Mede no meio do pixel. Arredonda para fora: melhor sobrar que cortar o desenho.
        let up = f64::from(radius - row) - 0.5;
        let across = (f64::from(radius).powi(2) - up.powi(2)).sqrt();
        let inset = radius - across.ceil() as i32;
        let strip = |at| [x + inset, at, width - 2 * inset, 1];
        strips.extend([strip(y + row), strip(y + height - 1 - row)]);
    }
    strips.retain(|[_, _, width, height]| *width > 0 && *height > 0);
    strips
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(strips: &[Strip]) -> i32 {
        strips.iter().map(|strip| strip[2] * strip[3]).sum()
    }

    #[test]
    fn recorta_os_cantos_sem_sair_da_parte() {
        let part = Part {
            x: 10,
            y: 5,
            width: 100,
            height: 40,
            radius: 20,
        };
        let round = strips(&part);
        let inside = |[x, y, width, height]: &Strip| {
            *x >= 10 && *y >= 5 && x + width <= 110 && y + height <= 45
        };
        assert!(round.iter().all(inside));
        // Quatro cantos perdem juntos (4 - pi) * r², uns 343 pixels, menos o que sobra.
        assert!((3650..3760).contains(&area(&round)), "{}", area(&round));
    }

    #[test]
    fn sem_raio_e_um_retangulo_e_sem_tamanho_nao_e_nada() {
        let mut part = Part {
            x: 0,
            y: 0,
            width: 8,
            height: 4,
            radius: 0,
        };
        assert_eq!(strips(&part), [[0, 0, 8, 4]]);
        part.width = 0;
        assert_eq!(strips(&part), Vec::<Strip>::new());
    }
}

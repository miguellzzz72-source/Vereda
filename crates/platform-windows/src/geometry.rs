//! Contas de coordenadas, sem chamar o sistema.

use vereda_domain::{Point, Rect};
use windows::Win32::Foundation::RECT;

/// Tamanho da escala que `SendInput` usa para coordenadas absolutas.
const ABSOLUTE_RANGE: i64 = 65_536;

pub(crate) fn rect(raw: RECT) -> Rect {
    let size =
        |start: i32, end: i32| u32::try_from(i64::from(end) - i64::from(start)).unwrap_or_default();
    Rect::new(
        raw.left,
        raw.top,
        size(raw.left, raw.right),
        size(raw.top, raw.bottom),
    )
}

pub(crate) fn is_empty(area: Rect) -> bool {
    area.width == 0 || area.height == 0
}

/// Converte um pixel da área de trabalho para a escala de `SendInput`.
///
/// Aponta para o **meio** do pixel: assim o arredondamento do sistema nunca o joga
/// para o vizinho. `None` se o ponto está fora da área.
pub(crate) fn to_absolute(point: Point, desktop: Rect) -> Option<(i32, i32)> {
    if !desktop.contains(point) {
        return None;
    }
    let axis = |value: i32, start: i32, size: u32| {
        let offset = i64::from(value) - i64::from(start);
        let scaled = (2 * offset + 1) * ABSOLUTE_RANGE / (2 * i64::from(size));
        i32::try_from(scaled).ok()
    };
    Some((
        axis(point.x, desktop.x, desktop.width)?,
        axis(point.y, desktop.y, desktop.height)?,
    ))
}

/// O que uma captura de tela inteira mostra.
///
/// A imagem não leva sua origem, então quem a lê supõe que o pixel (0, 0) é o ponto
/// (0, 0). Se há monitor à esquerda ou acima do principal, isso só vale para o
/// monitor principal, e só ele é capturado.
pub(crate) fn full_capture(desktop: Rect, primary: Rect) -> Rect {
    if (desktop.x, desktop.y) == (0, 0) {
        desktop
    } else {
        primary
    }
}

/// Pontos intermediários de um arrasto, terminando exatamente em `to`.
pub(crate) fn drag_path(from: Point, to: Point, steps: u32) -> Vec<Point> {
    let steps = i64::from(steps.max(1));
    let along = |start: i32, end: i32, step: i64| {
        let (start, end) = (i64::from(start), i64::from(end));
        i32::try_from(start + (end - start) * step / steps).unwrap_or_default()
    };
    (1..=steps)
        .map(|step| Point {
            x: along(from.x, to.x, step),
            y: along(from.y, to.y, step),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Como o sistema volta da escala absoluta para o pixel.
    fn back(absolute: i32, start: i32, size: u32) -> i32 {
        let pixel = i64::from(absolute) * i64::from(size) / ABSOLUTE_RANGE;
        i32::try_from(pixel).unwrap() + start
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        #[test]
        fn todo_pixel_volta_ao_mesmo_lugar(
            x in -8000i32..0, y in -8000i32..0,
            width in 1u32..16_000, height in 1u32..16_000,
            fx in 0.0f64..1.0, fy in 0.0f64..1.0,
        ) {
            let desktop = Rect::new(x, y, width, height);
            let point = Point {
                x: x + (f64::from(width - 1) * fx) as i32,
                y: y + (f64::from(height - 1) * fy) as i32,
            };
            let (ax, ay) = to_absolute(point, desktop).unwrap();
            prop_assert!((0..=65_535).contains(&ax) && (0..=65_535).contains(&ay));
            prop_assert_eq!(back(ax, x, width), point.x);
            prop_assert_eq!(back(ay, y, height), point.y);
        }
    }

    #[test]
    fn ponto_fora_da_area_de_trabalho_nao_tem_conversao() {
        let desktop = Rect::new(-1920, 0, 3840, 1080);
        assert!(to_absolute(Point { x: -1921, y: 0 }, desktop).is_none());
        assert!(to_absolute(Point { x: 1920, y: 0 }, desktop).is_none());
        assert!(to_absolute(Point { x: -1920, y: 1079 }, desktop).is_some());
    }

    #[test]
    fn retangulo_invertido_fica_vazio() {
        let inverted = RECT {
            left: 10,
            top: 10,
            right: 5,
            bottom: 20,
        };
        assert!(is_empty(rect(inverted)));
        let whole = RECT {
            left: i32::MIN,
            top: 0,
            right: i32::MAX,
            bottom: 1,
        };
        assert_eq!(rect(whole).width, u32::MAX);
    }

    #[test]
    fn tela_inteira_so_quando_o_pixel_bate_com_a_coordenada() {
        let primary = Rect::new(0, 0, 1920, 1080);
        let right = Rect::new(0, 0, 3840, 1080);
        let left = Rect::new(-1920, 0, 3840, 1080);
        assert_eq!(full_capture(right, primary), right);
        assert_eq!(full_capture(left, primary), primary);
    }

    #[test]
    fn arrasto_termina_no_destino_exato() {
        let (from, to) = (Point { x: -5, y: 100 }, Point { x: 300, y: -7 });
        let path = drag_path(from, to, 20);
        assert_eq!(path.len(), 20);
        assert_eq!(path.last(), Some(&to));
        assert!(path.iter().all(|p| (-5..=300).contains(&p.x)));
        assert_eq!(drag_path(from, to, 0), vec![to]);
    }
}

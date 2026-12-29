//! Da captura crua à imagem que o provedor aceita.

use vereda_domain::Point;
use vereda_platform::Frame;
use vereda_providers::Screenshot;

/// Acima disto os modelos reduzem a imagem por conta própria, e a escala que a
/// legenda informa deixaria de valer.
const MAX_SIDE: u32 = 1_568;
const MAX_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ImageError {
    #[error("a captura veio vazia ou incompleta")]
    BadFrame,
    #[error("não foi possível codificar a captura")]
    Encoding,
}

/// Uma imagem e como ler as coordenadas dela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Picture {
    pub(crate) image: Screenshot,
    pub(crate) caption: String,
}

/// Reduz por um fator inteiro, para a conversão de volta ser exata.
///
/// `origin` é o ponto da tela no canto da imagem, quando se sabe.
pub(crate) fn encode(
    frame: &Frame,
    what: &str,
    origin: Option<Point>,
) -> Result<Picture, ImageError> {
    let expected = frame.width as usize * frame.height as usize * 4;
    if expected == 0 || frame.rgba.len() != expected {
        return Err(ImageError::BadFrame);
    }
    let mut factor = frame.width.max(frame.height).div_ceil(MAX_SIDE);
    loop {
        let (width, height, rgb) = shrink(frame, factor);
        let bytes = png(width, height, &rgb)?;
        if bytes.len() <= MAX_BYTES {
            let image = Screenshot::new(bytes).map_err(|_| ImageError::Encoding)?;
            let place = origin.map_or_else(String::new, |at| {
                format!(
                    " O ponto (x, y) da imagem é ({} + {factor}·x, {} + {factor}·y) na tela.",
                    at.x, at.y
                )
            });
            return Ok(Picture {
                image,
                caption: format!("{what}, {width}x{height}.{place}"),
            });
        }
        factor *= 2;
    }
}

/// Média de cada bloco de `factor` por `factor`. A transparência não interessa.
fn shrink(frame: &Frame, factor: u32) -> (u32, u32, Vec<u8>) {
    let (width, height) = (frame.width.div_ceil(factor), frame.height.div_ceil(factor));
    let mut out = Vec::with_capacity(width as usize * height as usize * 3);
    for top in (0..frame.height).step_by(factor as usize) {
        for left in (0..frame.width).step_by(factor as usize) {
            let mut sum = [0u32; 3];
            let mut count = 0;
            for y in top..(top + factor).min(frame.height) {
                for x in left..(left + factor).min(frame.width) {
                    let at = (y as usize * frame.width as usize + x as usize) * 4;
                    for (total, value) in sum.iter_mut().zip(&frame.rgba[at..at + 3]) {
                        *total += u32::from(*value);
                    }
                    count += 1;
                }
            }
            out.extend(sum.map(|total| u8::try_from(total / count).unwrap_or(u8::MAX)));
        }
    }
    (width, height, out)
}

fn png(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, ImageError> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let written = encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(rgb));
    written.map_err(|_| ImageError::Encoding)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32) -> Frame {
        let pixels = width as usize * height as usize;
        Frame {
            width,
            height,
            rgba: [200, 100, 50, 255].repeat(pixels),
        }
    }

    #[test]
    fn a_legenda_diz_a_escala_exata() {
        let corner = Some(Point { x: -10, y: 30 });
        let picture = encode(&frame(3_840, 2_160), "Janela", corner).unwrap();
        assert!(picture.caption.contains("1280x720"), "{}", picture.caption);
        assert!(picture.caption.contains("-10 + 3·x, 30 + 3·y"));
    }

    #[test]
    fn a_reducao_faz_a_media_ate_na_borda() {
        let mut small = frame(3, 1);
        small.rgba[..4].copy_from_slice(&[100, 0, 50, 255]);
        let (width, height, rgb) = shrink(&small, 2);
        assert_eq!((width, height), (2, 1));
        assert_eq!(rgb, [150, 50, 50, 200, 100, 50]);
    }

    #[test]
    fn captura_incompleta_e_erro() {
        let mut broken = frame(2, 2);
        broken.rgba.pop();
        assert_eq!(encode(&broken, "x", None), Err(ImageError::BadFrame));
        assert_eq!(encode(&frame(0, 5), "x", None), Err(ImageError::BadFrame));
    }
}

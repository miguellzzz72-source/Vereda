//! Imagem da tela, de uma janela ou de uma região.

use std::time::Duration;

use vereda_domain::{Rect, WindowId};
use vereda_platform::{CaptureTarget, Frame, Permission, PlatformError};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    SRCCOPY, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, IsHungAppWindow, PW_RENDERFULLCONTENT, SM_CXSCREEN, SM_CXVIRTUALSCREEN,
    SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SYSTEM_METRICS_INDEX,
};

use crate::failure::{backend, during};
use crate::geometry::{self, full_capture};
use crate::{bounded, permissions, window};

const LIMIT: Duration = Duration::from_secs(4);
/// Cabe uma área de vários monitores 8K; acima disso o pedido está errado.
const MAX_PIXELS: u64 = 150_000_000;

fn metric(index: SYSTEM_METRICS_INDEX) -> i32 {
    // SAFETY: só lê uma configuração do sistema.
    unsafe { GetSystemMetrics(index) }
}

fn extent(index: SYSTEM_METRICS_INDEX) -> u32 {
    u32::try_from(metric(index)).unwrap_or_default()
}

/// O retângulo que contém todos os monitores; pode começar em negativo.
pub(crate) fn desktop_area() -> Rect {
    Rect::new(
        metric(SM_XVIRTUALSCREEN),
        metric(SM_YVIRTUALSCREEN),
        extent(SM_CXVIRTUALSCREEN),
        extent(SM_CYVIRTUALSCREEN),
    )
}

pub(crate) fn capture(target: CaptureTarget) -> Result<Frame, PlatformError> {
    if !permissions::desktop_accepts_input() {
        return Err(PlatformError::PermissionDenied(Permission::ScreenCapture));
    }
    match target {
        CaptureTarget::Screen => {
            let primary = Rect::new(0, 0, extent(SM_CXSCREEN), extent(SM_CYSCREEN));
            region(full_capture(desktop_area(), primary))
        }
        CaptureTarget::Region(area) => region(area),
        CaptureTarget::Window(id) => bounded::run(LIMIT, move |_| whole_window(id)),
    }
}

/// O que estiver fora dos monitores sai preto.
fn region(area: Rect) -> Result<Frame, PlatformError> {
    let canvas = Canvas::new(area.width, area.height)?;
    // SAFETY: `None` pede o contexto da tela inteira, devolvido logo abaixo.
    let screen = unsafe { GetDC(None) };
    if screen.is_invalid() {
        return Err(backend("não foi possível ler a tela"));
    }
    // SAFETY: os dois contextos são válidos e `canvas` tem o tamanho pedido.
    let copied = unsafe {
        BitBlt(
            canvas.context,
            0,
            0,
            canvas.width,
            canvas.height,
            Some(screen),
            area.x,
            area.y,
            SRCCOPY | CAPTUREBLT,
        )
    };
    // SAFETY: devolve o contexto obtido acima, que não é mais usado.
    unsafe { ReleaseDC(None, screen) };
    copied.map_err(during("falha ao copiar a tela"))?;
    let mut frame = canvas.into_frame();
    opaque(&mut frame);
    Ok(frame)
}

/// A própria janela se desenha: o que está por cima dela não aparece, nem vaza.
///
/// Menus e listas abertos por ela são outras janelas e entram por cima, como o
/// usuário os vê.
fn whole_window(id: WindowId) -> Result<Frame, PlatformError> {
    let target = window::handle_of(id).ok_or(PlatformError::WindowNotFound)?;
    if window::is_minimized(target) {
        return Err(backend("a janela está minimizada"));
    }
    let area = window::bounds(target);
    let mut frame = painted(target)?;
    for popup in window::popups_of(target)?.into_iter().rev() {
        // Um menu pode fechar no meio da captura: a imagem da janela ainda vale.
        if let Ok(top) = painted(popup) {
            let mix = Mix::of(&top, window::is_layered(popup));
            overlay(&mut frame, area, &top, window::bounds(popup), mix);
        }
    }
    opaque(&mut frame);
    Ok(frame)
}

fn painted(target: HWND) -> Result<Frame, PlatformError> {
    // SAFETY: só consulta se a janela responde.
    if unsafe { IsHungAppWindow(target) }.as_bool() {
        return Err(backend("a janela não está respondendo"));
    }
    let outer = geometry::rect(window::outer_rect(target));
    let visible = window::bounds(target);
    let canvas = Canvas::new(outer.width, outer.height)?;
    // SAFETY: o contexto é nosso e tem o tamanho da janela. A chamada espera a janela
    // responder, por isso roda numa thread com prazo.
    let done = unsafe {
        PrintWindow(
            target,
            canvas.context,
            PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT),
        )
    };
    if !done.as_bool() {
        return Err(backend("a janela não pôde ser capturada"));
    }
    Ok(crop(canvas.into_frame(), outer, visible))
}

/// Tira a borda invisível, para o pixel (0, 0) ser o canto de `bounds`.
fn crop(frame: Frame, outer: Rect, visible: Rect) -> Frame {
    let mut cut = Frame {
        width: visible.width,
        height: visible.height,
        rgba: [0, 0, 0, 255].repeat(visible.width as usize * visible.height as usize),
    };
    overlay(&mut cut, visible, &frame, outer, Mix::Replace);
    cut
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mix {
    Replace,
    /// O alfa já multiplica as cores, como nas janelas em camadas.
    Blend,
}

impl Mix {
    /// Janelas comuns deixam o alfa zerado: ali ele não quer dizer "transparente".
    fn of(frame: &Frame, layered: bool) -> Self {
        let (pixels, _) = frame.rgba.as_chunks::<4>();
        if layered && pixels.iter().any(|pixel| pixel[3] != 0) {
            Self::Blend
        } else {
            Self::Replace
        }
    }
}

fn blend(over: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let rest = 255 - u16::from(over[3]);
    std::array::from_fn(|i| {
        let below = (u16::from(under[i]) * rest + 127) / 255;
        u8::try_from(u16::from(over[i]) + below).unwrap_or(u8::MAX)
    })
}

/// Põe `top` sobre `base`, cada um no seu lugar da tela.
fn overlay(base: &mut Frame, base_area: Rect, top: &Frame, top_area: Rect, mix: Mix) {
    let offset = |top: i32, base: i32| i64::from(top) - i64::from(base);
    let (dx, dy) = (
        offset(top_area.x, base_area.x),
        offset(top_area.y, base_area.y),
    );
    let first = dx.max(0);
    let last = (dx + i64::from(top.width)).min(i64::from(base.width));
    if first >= last {
        return;
    }
    let bytes = |row: i64, column: i64, width: u32| {
        usize::try_from((row * i64::from(width) + column) * 4).unwrap_or_default()
    };
    for row in 0..i64::from(top.height) {
        let y = row + dy;
        if !(0..i64::from(base.height)).contains(&y) {
            continue;
        }
        let from = bytes(row, first - dx, top.width)..bytes(row, last - dx, top.width);
        let to = bytes(y, first, base.width)..bytes(y, last, base.width);
        if let (Some(from), Some(to)) = (top.rgba.get(from), base.rgba.get_mut(to)) {
            if mix == Mix::Replace {
                to.copy_from_slice(from);
                continue;
            }
            let (from, _) = from.as_chunks::<4>();
            let (to, _) = to.as_chunks_mut::<4>();
            for (over, under) in from.iter().zip(to) {
                *under = blend(*over, *under);
            }
        }
    }
}

fn opaque(frame: &mut Frame) {
    for pixel in frame.rgba.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
}

/// O GDI usa BGRA.
fn bgra_to_rgba(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

/// Imagem em memória na qual o Windows sabe desenhar.
struct Canvas {
    context: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    /// Memória do `bitmap`: `width * height * 4` bytes.
    pixels: *const u8,
    width: i32,
    height: i32,
}

impl Canvas {
    fn new(width: u32, height: u32) -> Result<Self, PlatformError> {
        let pixels = u64::from(width) * u64::from(height);
        let (Ok(width), Ok(height), 1..=MAX_PIXELS) =
            (i32::try_from(width), i32::try_from(height), pixels)
        else {
            return Err(backend("tamanho de captura inválido"));
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or_default(),
                biWidth: width,
                // Negativo: a primeira linha é a de cima.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut memory = std::ptr::null_mut();
        // SAFETY: `info` descreve uma imagem de 32 bits; `memory` recebe o endereço dela.
        let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut memory, None, 0) }
            .map_err(during("falha ao criar a imagem"))?;
        // SAFETY: cria um contexto só nosso, compatível com a tela.
        let context = unsafe { CreateCompatibleDC(None) };
        if context.is_invalid() || memory.is_null() {
            // SAFETY: o bitmap acabou de ser criado e não está em uso.
            let _ = unsafe { DeleteObject(bitmap.into()) };
            return Err(backend("falha ao criar a imagem"));
        }
        // SAFETY: contexto e bitmap são válidos; o anterior é devolvido em `drop`.
        let previous = unsafe { SelectObject(context, bitmap.into()) };
        Ok(Self {
            context,
            bitmap,
            previous,
            pixels: memory.cast_const().cast(),
            width,
            height,
        })
    }

    fn into_frame(self) -> Frame {
        let (width, height) = (self.width.unsigned_abs(), self.height.unsigned_abs());
        let length = width as usize * height as usize * 4;
        // SAFETY: `GdiFlush` termina os desenhos pendentes. `pixels` aponta para
        // `length` bytes do bitmap, que `self` mantém vivo durante a cópia.
        let mut rgba = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.pixels, length).to_vec()
        };
        bgra_to_rgba(&mut rgba);
        Frame {
            width,
            height,
            rgba,
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: tudo foi criado em `new` e ninguém mais usa; o bitmap precisa sair
        // do contexto antes de ser apagado.
        unsafe {
            SelectObject(self.context, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.context);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, value: u8) -> Frame {
        Frame {
            width,
            height,
            rgba: vec![value; width as usize * height as usize * 4],
        }
    }

    fn reds(frame: &Frame) -> Vec<u8> {
        frame.rgba.as_chunks::<4>().0.iter().map(|p| p[0]).collect()
    }

    #[test]
    fn cores_ficam_na_ordem_certa() {
        let mut pixels = [1, 2, 3, 0, 4, 5, 6, 9];
        bgra_to_rgba(&mut pixels);
        assert_eq!(pixels, [3, 2, 1, 0, 6, 5, 4, 9]);
    }

    #[test]
    fn sobreposicao_respeita_a_posicao_e_os_limites() {
        let mut base = solid(3, 3, 0);
        let area = Rect::new(10, 10, 3, 3);
        overlay(
            &mut base,
            area,
            &solid(2, 2, 7),
            Rect::new(12, 9, 2, 2),
            Mix::Replace,
        );
        assert_eq!(reds(&base), [0, 0, 7, 0, 0, 0, 0, 0, 0]);
        overlay(
            &mut base,
            area,
            &solid(2, 2, 9),
            Rect::new(-50, 0, 2, 2),
            Mix::Replace,
        );
        assert_eq!(reds(&base), [0, 0, 7, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn camada_transparente_nao_esconde_a_janela() {
        assert_eq!(blend([0, 0, 0, 0], [9, 8, 7, 255]), [9, 8, 7, 255]);
        assert_eq!(blend([1, 2, 3, 255], [9, 8, 7, 255]), [1, 2, 3, 255]);
        assert_eq!(
            blend([100, 0, 0, 128], [0, 200, 0, 255]),
            [100, 100, 0, 255]
        );
        // Cor maior que o alfa não estoura.
        assert_eq!(blend([255, 0, 0, 0], [255, 0, 0, 255])[0], 255);
    }

    #[test]
    fn alfa_zerado_ou_janela_comum_substitui_tudo() {
        assert_eq!(Mix::of(&solid(1, 1, 0), true), Mix::Replace);
        assert_eq!(Mix::of(&solid(1, 1, 9), false), Mix::Replace);
        assert_eq!(Mix::of(&solid(1, 1, 9), true), Mix::Blend);
    }

    #[test]
    fn corte_tira_a_borda_invisivel() {
        let mut outer = solid(4, 3, 1);
        outer.rgba[4] = 200;
        let cut = crop(outer, Rect::new(0, 0, 4, 3), Rect::new(1, 0, 2, 2));
        assert_eq!((cut.width, cut.height), (2, 2));
        assert_eq!(reds(&cut), [200, 1, 1, 1]);
    }

    #[test]
    fn tamanho_vazio_ou_absurdo_e_recusado() {
        assert!(Canvas::new(0, 10).is_err());
        assert!(Canvas::new(u32::MAX, 1).is_err());
        assert!(Canvas::new(30_000, 30_000).is_err());
    }
}

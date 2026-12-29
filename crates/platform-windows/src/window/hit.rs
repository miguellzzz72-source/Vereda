//! Quem receberia o ponteiro num ponto da tela.
//!
//! Na dúvida a resposta é "não se sabe" (`None`), e a ação é recusada: dizer a janela
//! errada faria um clique autorizado para uma cair em outra.

use vereda_domain::{Point, WindowIdentity};
use vereda_platform::PlatformError;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    WS_DISABLED, WS_EX_LAYERED, WS_EX_TRANSPARENT, WindowFromPoint,
};

use super::{
    Style, identity, is_minimized, is_shown, main_window, outer_rect, root_of, style, top_level,
};
use crate::geometry;

/// Leituras da tela antes de desistir, se ela muda no meio.
const ATTEMPTS: u32 = 3;

/// Camada feita para o clique passar, como um HUD.
pub(super) fn lets_clicks_through(style: &Style) -> bool {
    let both = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
    style.extended & both == both
}

fn is_disabled(style: &Style) -> bool {
    style.base & WS_DISABLED.0 != 0
}

fn hit(point: Point) -> Option<HWND> {
    let raw = POINT {
        x: point.x,
        y: point.y,
    };
    // SAFETY: só consulta; devolve nulo se não há janela.
    let hit = unsafe { WindowFromPoint(raw) };
    root_of(hit)
}

/// Uma janela desabilitada, como a que está atrás de um diálogo, some da resposta do
/// sistema, mas na prática engole o clique.
fn swallows_clicks(window: HWND, point: Point) -> bool {
    let style = style(window);
    is_disabled(&style)
        && !lets_clicks_through(&style)
        && geometry::rect(outer_rect(window)).contains(point)
        && is_shown(window)
        && !is_minimized(window)
}

/// O resultado de uma leitura da tela.
#[derive(Debug, PartialEq)]
enum Reading<T> {
    Certain(T),
    /// Algo por cima engole o clique: ninguém o recebe.
    Blocked,
    /// A tela mudou entre uma consulta e outra.
    Moving,
}

/// Junta a resposta do sistema com a pilha, da mais alta para a mais baixa.
///
/// A pilha é lida depois da resposta. Se a janela apontada não está nela, ou não é
/// mais a apontada, a tela mudou no meio e nenhuma das duas leituras vale.
fn combine<T: PartialEq + Copy>(
    before: T,
    stack: &[T],
    after: Option<T>,
    swallows: impl Fn(T) -> bool,
) -> Reading<T> {
    let place = stack.iter().position(|window| *window == before);
    match place {
        Some(place) if after == Some(before) => {
            if stack[..place].iter().any(|window| swallows(*window)) {
                Reading::Blocked
            } else {
                Reading::Certain(before)
            }
        }
        _ => Reading::Moving,
    }
}

pub(crate) fn at(point: Point) -> Result<Option<WindowIdentity>, PlatformError> {
    for _ in 0..ATTEMPTS {
        let Some(before) = hit(point) else {
            return Ok(None);
        };
        let stack = top_level()?;
        // O dono de um menu também é lido antes de conferir que nada mudou.
        let target = main_window(before).and_then(identity);
        let swallows = |window| swallows_clicks(window, point);
        match combine(before, &stack, hit(point), swallows) {
            Reading::Certain(_) => return Ok(target),
            Reading::Blocked => return Ok(None),
            Reading::Moving => {}
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOBODY: fn(u32) -> bool = |_| false;

    #[test]
    fn so_a_camada_marcada_dos_dois_jeitos_deixa_passar() {
        let style = |extended| Style { base: 0, extended };
        assert!(lets_clicks_through(&style(
            WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0
        )));
        assert!(!lets_clicks_through(&style(WS_EX_LAYERED.0)));
        assert!(!lets_clicks_through(&style(WS_EX_TRANSPARENT.0)));
    }

    #[test]
    fn resposta_estavel_vale() {
        let reading = combine(2, &[1, 2, 3], Some(2), NOBODY);
        assert_eq!(reading, Reading::Certain(2));
    }

    #[test]
    fn desabilitada_por_cima_engole_o_clique_e_por_baixo_nao_conta() {
        let above = combine(2, &[1, 2, 3], Some(2), |w| w == 1);
        assert_eq!(above, Reading::Blocked);
        let below = combine(2, &[1, 2, 3], Some(2), |w| w == 3);
        assert_eq!(below, Reading::Certain(2));
    }

    #[test]
    fn tela_que_muda_no_meio_nao_aponta_ninguem() {
        // A janela fechou: não está mais na pilha.
        assert_eq!(combine(9, &[1, 2], Some(9), |_| true), Reading::Moving);
        // Outra janela passou por cima, ou o ponto ficou sem janela.
        assert_eq!(combine(2, &[1, 2], Some(1), NOBODY), Reading::Moving);
        assert_eq!(combine(2, &[1, 2], None, NOBODY), Reading::Moving);
    }
}

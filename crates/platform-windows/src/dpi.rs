//! Coordenadas em pixels físicos, seja qual for o manifesto do processo.

use std::marker::PhantomData;

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};

/// Enquanto existir, a thread atual enxerga pixels físicos em todos os monitores.
///
/// Sem isso, com escala de 125% ou monitores diferentes, o Windows devolveria
/// coordenadas "virtualizadas" e o clique cairia no lugar errado.
pub(crate) struct PhysicalPixels {
    previous: DPI_AWARENESS_CONTEXT,
    /// O contexto é da thread: o guarda não pode mudar de thread.
    _thread: PhantomData<*const ()>,
}

impl PhysicalPixels {
    pub(crate) fn enter() -> Self {
        // SAFETY: a chamada só altera estado da própria thread e recebe uma constante.
        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self {
            previous,
            _thread: PhantomData,
        }
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        if !self.previous.0.is_null() {
            // SAFETY: `previous` veio do próprio sistema, nesta mesma thread.
            unsafe { SetThreadDpiAwarenessContext(self.previous) };
        }
    }
}

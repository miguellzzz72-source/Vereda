//! Perfis de latência: o único lugar onde os tempos são definidos.

use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LatencyProfile {
    /// Cursor sem animação, para interfaces cronometradas.
    Instant,
    #[default]
    Balanced,
    /// Espera mais a tela assentar, para máquinas ou apps lentos.
    Careful,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timings {
    pub cursor_glide: Duration,
    /// Quanto tempo sem mudanças conta como tela assentada.
    pub settle_quiet: Duration,
    pub settle_timeout: Duration,
    pub tree_debounce: Duration,
    /// Depois disso a interface avisa que o modelo está demorando.
    pub slow_model_notice: Duration,
    pub model_timeout: Duration,
}

impl LatencyProfile {
    pub fn timings(self) -> Timings {
        let [glide, quiet, settle, debounce, notice, timeout] = match self {
            Self::Instant => [0, 60, 1_500, 40, 6_000, 30_000],
            Self::Balanced => [180, 150, 3_000, 80, 6_000, 60_000],
            Self::Careful => [300, 350, 8_000, 150, 10_000, 120_000],
        }
        .map(Duration::from_millis);
        Timings {
            cursor_glide: glide,
            settle_quiet: quiet,
            settle_timeout: settle,
            tree_debounce: debounce,
            slow_model_notice: notice,
            model_timeout: timeout,
        }
    }
}

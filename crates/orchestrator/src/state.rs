//! A máquina de estados da execução.

use vereda_domain::RunPhase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a execução não pode ir de {from:?} para {to:?}")]
pub struct IllegalTransition {
    pub from: RunPhase,
    pub to: RunPhase,
}

/// Em que ponto a execução está. Só muda por [`RunState::advance`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunState {
    phase: RunPhase,
}

impl Default for RunState {
    fn default() -> Self {
        Self {
            phase: RunPhase::Idle,
        }
    }
}

impl RunState {
    pub fn phase(self) -> RunPhase {
        self.phase
    }

    /// Diz se a fase mudou. Continuar na mesma é sempre permitido.
    pub fn advance(&mut self, to: RunPhase) -> Result<bool, IllegalTransition> {
        let from = self.phase;
        if from == to {
            return Ok(false);
        }
        if !is_legal(from, to) {
            return Err(IllegalTransition { from, to });
        }
        self.phase = to;
        Ok(true)
    }
}

/// Sem braço curinga: uma fase nova não compila sem uma decisão aqui.
fn is_legal(from: RunPhase, to: RunPhase) -> bool {
    use RunPhase::{Dispatching, Done, Idle, Observing, Planning, Recovering, Verifying};
    match from {
        Idle => matches!(to, Observing | Done),
        // O provedor pode falhar, ou a pessoa corrigir, a qualquer momento.
        Observing => matches!(to, Planning | Recovering | Done),
        // Os passos chegam enquanto o modelo ainda responde.
        Planning => matches!(to, Dispatching | Observing | Recovering | Done),
        Dispatching => matches!(to, Verifying | Planning | Observing | Recovering | Done),
        Verifying => matches!(to, Dispatching | Planning | Observing | Recovering | Done),
        Recovering => matches!(to, Observing | Planning | Done),
        Done => matches!(to, Idle),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_age_depois_de_planejar_e_so_recomeca_do_inicio() {
        let mut state = RunState::default();
        assert!(state.advance(RunPhase::Dispatching).is_err());
        assert!(state.advance(RunPhase::Verifying).is_err());
        assert_eq!(state.phase(), RunPhase::Idle);
        assert_eq!(state.advance(RunPhase::Observing), Ok(true));
        assert_eq!(state.advance(RunPhase::Observing), Ok(false));
        assert_eq!(state.advance(RunPhase::Planning), Ok(true));
        assert_eq!(state.advance(RunPhase::Dispatching), Ok(true));
        assert_eq!(state.advance(RunPhase::Done), Ok(true));
        assert!(state.advance(RunPhase::Observing).is_err());
        assert_eq!(state.advance(RunPhase::Idle), Ok(true));
    }

    #[test]
    fn toda_fase_ativa_pode_terminar() {
        use RunPhase::{Dispatching, Done, Idle, Observing, Planning, Recovering, Verifying};
        for from in [
            Idle,
            Observing,
            Planning,
            Dispatching,
            Verifying,
            Recovering,
        ] {
            assert!(is_legal(from, Done), "{from:?}");
        }
    }
}

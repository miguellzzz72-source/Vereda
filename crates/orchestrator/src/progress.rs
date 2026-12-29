//! Saber quando a execução anda em círculos.
//!
//! Contar turnos não serve: uma tarefa longa e boa seria cortada. O que conta é se
//! apareceu algo novo: um estado da tela ou uma informação que a tarefa ainda não
//! tinha visto. Alternar entre duas telas, ou repetir o que não funciona, para.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use vereda_domain::{Role, UiSnapshot};

/// Turnos que agiram sem efeito visível, por turno parado tolerado. Desenhar numa
/// tela que a acessibilidade não descreve é trabalho real, mas não pode ser eterno.
const UNSEEN_EFFECT_FACTOR: u32 = 4;

/// O que um turno trouxe.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Turned {
    /// Impressão da tela depois do turno, se alguma ação rodou.
    pub(crate) screen: Option<u64>,
    /// Uma leitura trouxe algo que a tarefa ainda não tinha visto.
    pub(crate) learned: bool,
    /// Uma ação nunca feita antes foi entregue.
    pub(crate) tried_new: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Progress {
    screens: HashSet<u64>,
    facts: HashSet<u64>,
    idle: u32,
    unseen: u32,
    unusable: u32,
}

impl Progress {
    /// A tela mudou sozinha: não é mérito do próximo turno.
    pub(crate) fn saw_screen(&mut self, screen: u64) {
        self.screens.insert(screen);
    }

    /// `true` se a tarefa ainda não tinha visto isto.
    pub(crate) fn note(&mut self, fact: u64) -> bool {
        self.facts.insert(fact)
    }

    /// Registra um turno. Devolve `true` se é hora de parar.
    pub(crate) fn is_stalled_after(&mut self, turn: Turned, limit: u8) -> bool {
        self.unusable = 0;
        let limit = u32::from(limit.max(1));
        let new_screen = turn
            .screen
            .is_some_and(|screen| self.screens.insert(screen));
        if new_screen || turn.learned {
            self.idle = 0;
            self.unseen = 0;
        } else if turn.tried_new {
            self.unseen += 1;
        } else {
            self.idle += 1;
        }
        self.idle >= limit || self.unseen >= limit * UNSEEN_EFFECT_FACTOR
    }

    /// Mais uma resposta fora do formato. Devolve `true` se é hora de desistir.
    pub(crate) fn is_hopeless(&mut self, limit: u8) -> bool {
        self.unusable += 1;
        self.unusable >= u32::from(limit.max(1))
    }
}

pub(crate) fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Impressão do conteúdo, sem o número do retrato. Algarismos de um texto solto
/// não contam: um relógio pareceria progresso para sempre.
pub(crate) fn screen_of(snapshot: &UiSnapshot) -> u64 {
    let mut hasher = DefaultHasher::new();
    snapshot.window.identity.id.hash(&mut hasher);
    snapshot.window.title.hash(&mut hasher);
    for node in &snapshot.nodes {
        let name = &node.name;
        if node.role == Role::Text && node.capabilities.is_empty() {
            let fixed = name.replace(|c: char| c.is_ascii_digit(), "0");
            fixed.hash(&mut hasher);
        } else {
            name.hash(&mut hasher);
        }
        node.value.hash(&mut hasher);
        let state = node.state;
        (state.focused, state.enabled, state.checked, state.offscreen).hash(&mut hasher);
        (node.bounds.x, node.bounds.y).hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acted(screen: u64) -> Turned {
        Turned {
            screen: Some(screen),
            ..Turned::default()
        }
    }

    #[test]
    fn alternar_entre_duas_telas_nao_e_progresso() {
        let mut progress = Progress::default();
        progress.saw_screen(1);
        assert!(!progress.is_stalled_after(acted(2), 3));
        assert!(!progress.is_stalled_after(acted(1), 3));
        assert!(!progress.is_stalled_after(acted(2), 3));
        assert!(progress.is_stalled_after(acted(1), 3));
    }

    #[test]
    fn telas_novas_zeram_a_conta() {
        let mut progress = Progress::default();
        for screen in 0..50 {
            assert!(!progress.is_stalled_after(acted(screen), 1));
        }
        assert!(progress.is_stalled_after(Turned::default(), 1));
    }

    #[test]
    fn agir_sem_efeito_visivel_tem_prazo() {
        let mut progress = Progress::default();
        let blind = Turned {
            tried_new: true,
            ..Turned::default()
        };
        let stopped = (1..100).find(|_| progress.is_stalled_after(blind, 2));
        assert_eq!(stopped, Some(8));
    }
}

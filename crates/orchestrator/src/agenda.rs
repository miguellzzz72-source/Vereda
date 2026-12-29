//! As tarefas em aberto: a atual e as que ela interrompeu.

use std::fmt;

use vereda_domain::WindowIdentity;

use crate::progress::Progress;

/// Uma tarefa em aberto.
pub(crate) struct Task {
    pub(crate) id: u32,
    pub(crate) goal: String,
    /// A janela em que se trabalhava por último.
    pub(crate) window: Option<WindowIdentity>,
    /// Ações executadas.
    pub(crate) steps: u32,
    pub(crate) progress: Progress,
}

impl fmt::Debug for Task {
    /// O pedido é do usuário e pode ser privado.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Task")
            .field("id", &self.id)
            .field("steps", &self.steps)
            .finish_non_exhaustive()
    }
}

/// Pilha de tarefas: a do topo está em andamento, as outras esperam por ela.
#[derive(Debug, Default)]
pub(crate) struct Agenda {
    tasks: Vec<Task>,
    last_id: u32,
}

impl Agenda {
    /// Põe uma tarefa na frente das outras e devolve o número dela.
    pub(crate) fn start(&mut self, goal: String) -> u32 {
        self.last_id += 1;
        self.tasks.push(Task {
            id: self.last_id,
            goal,
            window: None,
            steps: 0,
            progress: Progress::default(),
        });
        self.last_id
    }

    pub(crate) fn current(&self) -> Option<&Task> {
        self.tasks.last()
    }

    pub(crate) fn current_mut(&mut self) -> Option<&mut Task> {
        self.tasks.last_mut()
    }

    /// Tira a tarefa atual. A que ela interrompeu, se houver, volta a ser a atual.
    pub(crate) fn finish(&mut self) -> Option<Task> {
        self.tasks.pop()
    }

    /// Há tarefas esperando a atual terminar.
    pub(crate) fn has_paused(&self) -> bool {
        self.tasks.len() > 1
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.tasks.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupcoes_aninhadas_voltam_na_ordem_inversa() {
        let mut agenda = Agenda::default();
        assert_eq!(agenda.start("a".into()), 1);
        assert_eq!(agenda.start("b".into()), 2);
        assert_eq!(agenda.start("c".into()), 3);
        assert_eq!(agenda.finish().map(|t| t.id), Some(3));
        assert_eq!(agenda.current().map(|t| t.id), Some(2));
        // O número não volta a ser usado.
        assert_eq!(agenda.start("d".into()), 4);
        assert_eq!(agenda.finish().map(|t| t.goal), Some("d".into()));
        assert_eq!(agenda.finish().map(|t| t.goal), Some("b".into()));
        assert_eq!(agenda.finish().map(|t| t.goal), Some("a".into()));
        assert!(agenda.is_empty());
    }
}

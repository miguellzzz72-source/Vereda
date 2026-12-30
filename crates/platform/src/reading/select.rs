//! Da árvore crua para a lista curta que vale a pena mostrar. Só dados.

use vereda_domain::{Capability, ElementId, ElementState, Rect, Role, UiNode};

/// Elementos num retrato, no máximo.
pub const MAX_NODES: usize = 400;

/// O que um elemento diz de si, antes de virar `UiNode`.
#[derive(Clone, PartialEq)]
pub struct Raw<K> {
    pub parent: Option<usize>,
    pub role: Role,
    pub name: String,
    pub value: Option<String>,
    pub bounds: Rect,
    pub state: ElementState,
    pub capabilities: Vec<Capability>,
    /// Identidade dada pelo sistema, estável enquanto o elemento existir.
    pub key: K,
}

impl<K> std::fmt::Debug for Raw<K> {
    /// Nome e valor vêm da tela e podem ser privados.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Raw")
            .field("parent", &self.parent)
            .field("role", &self.role)
            .field("bounds", &self.bounds)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl<K> Raw<K> {
    pub fn into_node(self, id: ElementId) -> UiNode {
        UiNode {
            id,
            role: self.role,
            name: self.name,
            value: self.value,
            bounds: self.bounds,
            state: self.state,
            capabilities: self.capabilities,
        }
    }
}

/// `true` se o elemento com foco é mesmo um campo ou controle.
///
/// Apps que desenham a própria tela, ou que ainda não ligaram a acessibilidade,
/// informam só a janela ou um painel. Ali pode haver um campo de senha que ninguém
/// anunciou: o foco conta como desconhecido.
pub fn is_real_focus(role: Role, capabilities: &[Capability]) -> bool {
    match role {
        Role::Window => false,
        Role::Group | Role::Other | Role::Image => !capabilities.is_empty(),
        _ => true,
    }
}

fn is_control<K>(node: &Raw<K>) -> bool {
    let role = matches!(
        node.role,
        Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::TextField
            | Role::ComboBox
            | Role::ListItem
            | Role::MenuItem
            | Role::Tab
            | Role::Link
    );
    role || !node.capabilities.is_empty()
}

/// Nunca saem do retrato: a proteção de senha procura por eles.
fn is_essential<K>(node: &Raw<K>) -> bool {
    node.state.protected || node.state.focused
}

/// Índices dos elementos que ficam, na ordem da árvore.
///
/// A raiz fica de fora: o retrato já descreve a janela.
pub fn select<K>(nodes: &[Raw<K>], limit: usize) -> Vec<usize> {
    let mut kept = vec![false; nodes.len()];
    for (index, node) in nodes.iter().enumerate() {
        let shown = node.bounds.width > 0 && node.bounds.height > 0;
        let says_something = || {
            let name = node.name.trim();
            let value = node.value.as_deref().unwrap_or_default().trim();
            let repeated = nearest_kept(nodes, &kept, index).is_some_and(|p| p.name.trim() == name);
            (!name.is_empty() && !repeated) || !value.is_empty()
        };
        kept[index] = is_essential(node)
            || (node.parent.is_some() && shown && (is_control(node) || says_something()));
    }
    let mut excess = kept.iter().filter(|k| **k).count().saturating_sub(limit);
    // Do fim para o começo: o que está fora da vista, depois textos, depois o resto.
    let rounds: [fn(&Raw<K>) -> bool; 3] = [|n| n.state.offscreen, |n| !is_control(n), |_| true];
    for removable in rounds {
        for (index, node) in nodes.iter().enumerate().rev() {
            if excess == 0 {
                break;
            }
            if kept[index] && !is_essential(node) && removable(node) {
                kept[index] = false;
                excess -= 1;
            }
        }
    }
    (0..nodes.len()).filter(|index| kept[*index]).collect()
}

fn nearest_kept<'a, K>(nodes: &'a [Raw<K>], kept: &[bool], index: usize) -> Option<&'a Raw<K>> {
    let mut parent = nodes[index].parent;
    while let Some(index) = parent {
        let node = nodes.get(index)?;
        if kept[index] {
            return Some(node);
        }
        parent = node.parent;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(parent: Option<usize>, role: Role, name: &str) -> Raw<()> {
        Raw {
            parent,
            role,
            name: name.into(),
            value: None,
            bounds: Rect::new(0, 0, 10, 10),
            state: ElementState {
                enabled: true,
                ..ElementState::default()
            },
            capabilities: Vec::new(),
            key: (),
        }
    }

    fn root() -> Raw<()> {
        raw(None, Role::Window, "Janela")
    }

    #[test]
    fn some_o_que_nao_diz_nada_e_o_texto_repetido_do_botao() {
        let nodes = [
            root(),
            raw(Some(0), Role::Group, ""),
            raw(Some(1), Role::Button, "Salvar"),
            raw(Some(2), Role::Text, "Salvar"),
            raw(Some(1), Role::Text, "Nome:"),
            raw(Some(1), Role::Image, "  "),
            raw(Some(1), Role::TextField, ""),
        ];
        assert_eq!(select(&nodes, 100), [2, 4, 6]);
    }

    #[test]
    fn elemento_sem_area_so_fica_se_for_essencial() {
        let mut hidden = raw(Some(0), Role::Button, "x");
        hidden.bounds = Rect::new(0, 0, 0, 0);
        let mut password = hidden.clone();
        password.state.protected = true;
        assert_eq!(select(&[root(), hidden, password], 100), [2]);
    }

    #[test]
    fn limite_corta_textos_antes_de_controles_e_nunca_senhas() {
        let mut password = raw(Some(0), Role::TextField, "senha");
        password.state.protected = true;
        let nodes = [
            root(),
            raw(Some(0), Role::Text, "a"),
            raw(Some(0), Role::Button, "b"),
            raw(Some(0), Role::Button, "c"),
            raw(Some(0), Role::Text, "d"),
            password,
        ];
        assert_eq!(select(&nodes, 3), [2, 3, 5]);
        assert_eq!(select(&nodes, 2), [2, 5]);
        assert_eq!(select(&nodes, 0), [5]);
    }

    #[test]
    fn limite_corta_primeiro_o_que_esta_fora_da_vista() {
        let mut far = raw(Some(0), Role::Button, "longe");
        far.state.offscreen = true;
        let nodes = [root(), far, raw(Some(0), Role::Text, "perto")];
        assert_eq!(select(&nodes, 1), [2]);
    }

    #[test]
    fn painel_mudo_com_foco_nao_e_um_campo_conhecido() {
        assert!(!is_real_focus(Role::Window, &[Capability::Press]));
        assert!(!is_real_focus(Role::Group, &[]));
        assert!(is_real_focus(Role::Group, &[Capability::SetValue]));
        assert!(is_real_focus(Role::TextField, &[]));
    }
}

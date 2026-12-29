//! Da árvore crua para a lista curta que vale a pena mostrar. Só dados.

use vereda_domain::{Capability, ElementState, Rect, Role};
use windows::Win32::UI::Accessibility as ui;

use crate::geometry;

/// Elementos num retrato, no máximo.
pub(super) const MAX_NODES: usize = 400;

/// O que um elemento diz de si, antes de virar `UiNode`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Raw {
    pub(super) parent: Option<usize>,
    pub(super) kind: i32,
    pub(super) role: Role,
    pub(super) name: String,
    pub(super) value: Option<String>,
    pub(super) bounds: Rect,
    pub(super) state: ElementState,
    pub(super) capabilities: Vec<Capability>,
    /// Identidade dada pela automação, estável enquanto o elemento existir.
    pub(super) runtime: Vec<i32>,
}

/// Padrões que o elemento diz aceitar.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Patterns {
    pub(super) invoke: bool,
    pub(super) toggle: bool,
    pub(super) expand: bool,
    pub(super) select: bool,
    pub(super) text: bool,
    pub(super) value: bool,
    pub(super) read_only: bool,
}

impl Patterns {
    fn writable(self) -> bool {
        self.value && !self.read_only
    }

    pub(super) fn capabilities(self) -> Vec<Capability> {
        [
            (self.invoke || self.expand, Capability::Press),
            (self.toggle, Capability::Toggle),
            (self.writable(), Capability::SetValue),
            (self.select, Capability::Select),
        ]
        .into_iter()
        .filter_map(|(on, capability)| on.then_some(capability))
        .collect()
    }
}

/// Partes da moldura: ruído para o modelo. Fechar a janela tem ação própria, que
/// confere as abas antes.
pub(super) fn is_chrome(kind: i32) -> bool {
    [
        ui::UIA_TitleBarControlTypeId,
        ui::UIA_ScrollBarControlTypeId,
        ui::UIA_ThumbControlTypeId,
        ui::UIA_SeparatorControlTypeId,
    ]
    .iter()
    .any(|known| known.0 == kind)
}

pub(super) fn role(kind: i32, patterns: Patterns) -> Role {
    match ui::UIA_CONTROLTYPE_ID(kind) {
        ui::UIA_WindowControlTypeId => Role::Window,
        ui::UIA_ButtonControlTypeId | ui::UIA_SplitButtonControlTypeId => Role::Button,
        ui::UIA_CheckBoxControlTypeId => Role::CheckBox,
        ui::UIA_RadioButtonControlTypeId => Role::RadioButton,
        ui::UIA_ComboBoxControlTypeId => Role::ComboBox,
        ui::UIA_ListItemControlTypeId
        | ui::UIA_DataItemControlTypeId
        | ui::UIA_TreeItemControlTypeId => Role::ListItem,
        ui::UIA_MenuItemControlTypeId => Role::MenuItem,
        ui::UIA_TabItemControlTypeId => Role::Tab,
        ui::UIA_HyperlinkControlTypeId => Role::Link,
        ui::UIA_ImageControlTypeId => Role::Image,
        ui::UIA_TextControlTypeId => Role::Text,
        // Um campo só de leitura não é um lugar para digitar.
        ui::UIA_EditControlTypeId if patterns.value && patterns.read_only => Role::Text,
        ui::UIA_EditControlTypeId => Role::TextField,
        // Uma página é um documento só de leitura; um editor aceita texto.
        ui::UIA_DocumentControlTypeId if patterns.writable() => Role::TextField,
        ui::UIA_DocumentControlTypeId if patterns.text && !patterns.value => Role::TextField,
        ui::UIA_DocumentControlTypeId
        | ui::UIA_GroupControlTypeId
        | ui::UIA_PaneControlTypeId
        | ui::UIA_ListControlTypeId
        | ui::UIA_TreeControlTypeId
        | ui::UIA_TabControlTypeId
        | ui::UIA_TableControlTypeId
        | ui::UIA_DataGridControlTypeId
        | ui::UIA_MenuControlTypeId
        | ui::UIA_MenuBarControlTypeId
        | ui::UIA_ToolBarControlTypeId
        | ui::UIA_StatusBarControlTypeId => Role::Group,
        _ => Role::Other,
    }
}

/// `true` se o elemento com foco é mesmo um campo ou controle.
///
/// Apps que desenham a própria tela, ou que ainda não ligaram a acessibilidade,
/// informam só a janela ou um painel. Ali pode haver um campo de senha que ninguém
/// anunciou: o foco conta como desconhecido.
pub(super) fn is_real_focus(role: Role, capabilities: &[Capability]) -> bool {
    match role {
        Role::Window => false,
        Role::Group | Role::Other | Role::Image => !capabilities.is_empty(),
        _ => true,
    }
}

fn is_control(node: &Raw) -> bool {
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
fn is_essential(node: &Raw) -> bool {
    node.state.protected || node.state.focused
}

/// Índices dos elementos que ficam, na ordem da árvore.
///
/// A raiz fica de fora: o retrato já descreve a janela.
pub(super) fn select(nodes: &[Raw], limit: usize) -> Vec<usize> {
    let mut kept = vec![false; nodes.len()];
    for (index, node) in nodes.iter().enumerate() {
        let shown = !geometry::is_empty(node.bounds);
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
    let rounds: [fn(&Raw) -> bool; 3] = [|n| n.state.offscreen, |n| !is_control(n), |_| true];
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

fn nearest_kept<'a>(nodes: &'a [Raw], kept: &[bool], index: usize) -> Option<&'a Raw> {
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

    fn raw(parent: Option<usize>, role: Role, name: &str) -> Raw {
        Raw {
            parent,
            kind: 0,
            role,
            name: name.into(),
            value: None,
            bounds: Rect::new(0, 0, 10, 10),
            state: ElementState {
                enabled: true,
                ..ElementState::default()
            },
            capabilities: Vec::new(),
            runtime: Vec::new(),
        }
    }

    fn root() -> Raw {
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
    fn capacidades_vem_dos_padroes() {
        let edit = Patterns {
            value: true,
            ..Patterns::default()
        };
        assert_eq!(edit.capabilities(), [Capability::SetValue]);
        let read_only = Patterns {
            read_only: true,
            ..edit
        };
        assert!(read_only.capabilities().is_empty());
        let menu = Patterns {
            expand: true,
            ..Patterns::default()
        };
        assert_eq!(menu.capabilities(), [Capability::Press]);
    }

    #[test]
    fn pagina_e_grupo_e_editor_e_campo() {
        let document = ui::UIA_DocumentControlTypeId.0;
        let page = Patterns {
            value: true,
            read_only: true,
            text: true,
            ..Patterns::default()
        };
        assert_eq!(role(document, page), Role::Group);
        let editor = Patterns {
            text: true,
            ..Patterns::default()
        };
        assert_eq!(role(document, editor), Role::TextField);
        assert_eq!(role(document, Patterns::default()), Role::Group);
        assert_eq!(role(ui::UIA_EditControlTypeId.0, page), Role::Text);
    }

    #[test]
    fn painel_mudo_com_foco_nao_e_um_campo_conhecido() {
        assert!(!is_real_focus(Role::Window, &[Capability::Press]));
        assert!(!is_real_focus(Role::Group, &[]));
        assert!(is_real_focus(Role::Group, &[Capability::SetValue]));
        assert!(is_real_focus(Role::TextField, &[]));
    }
}

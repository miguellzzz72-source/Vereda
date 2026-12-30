//! Da árvore crua para a lista curta que vale a pena mostrar. Só dados.

use vereda_domain::{Capability, Role};
use windows::Win32::UI::Accessibility as ui;

pub(super) use vereda_platform::reading::{MAX_NODES, is_real_focus, select};

/// A identidade é a que a automação dá.
pub(super) type Raw = vereda_platform::reading::Raw<Vec<i32>>;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}

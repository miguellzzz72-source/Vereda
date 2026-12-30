//! Os números do AT-SPI, a acessibilidade do Linux, na língua do Vereda. Só dados.

use vereda_domain::{Capability, ElementState, Role};

const CHECK_BOX: u32 = 7;
const CHECK_MENU_ITEM: u32 = 8;
const COMBO_BOX: u32 = 11;
const DESKTOP_ICON: u32 = 13;
const DIALOG: u32 = 16;
const FRAME: u32 = 23;
const ICON: u32 = 26;
const IMAGE: u32 = 27;
const LABEL: u32 = 29;
const LIST_ITEM: u32 = 32;
const MENU: u32 = 33;
const MENU_ITEM: u32 = 35;
pub(crate) const PAGE_TAB: u32 = 37;
pub(crate) const PASSWORD_TEXT: u32 = 40;
const PUSH_BUTTON: u32 = 43;
const RADIO_BUTTON: u32 = 44;
const RADIO_MENU_ITEM: u32 = 45;
const SCROLL_BAR: u32 = 48;
const SEPARATOR: u32 = 50;
const SPIN_BUTTON: u32 = 52;
const TABLE_CELL: u32 = 56;
const TERMINAL: u32 = 60;
const TEXT: u32 = 61;
const TOGGLE_BUTTON: u32 = 62;
const WINDOW: u32 = 69;
const PARAGRAPH: u32 = 73;
const AUTOCOMPLETE: u32 = 76;
const EDITBAR: u32 = 77;
const ENTRY: u32 = 79;
const HEADING: u32 = 83;
const LINK: u32 = 88;
const TREE_ITEM: u32 = 91;
const TITLE_BAR: u32 = 104;
const STATIC: u32 = 116;
const PUSH_BUTTON_MENU: u32 = 129;
const SWITCH: u32 = 130;

/// Partes dos painéis que só agrupam: o que está nelas é que importa.
const GROUPS: &[u32] = &[
    20, 25, 28, 30, 31, 34, 36, 38, 39, 41, 46, 49, 53, 54, 55, 63, 65, 66, 68, 71, 72, 75, 82, 84,
    85, 87, 90, 92, 93, 94, 95, 96, 98, 99, 109, 110,
];

const CHECKED: u32 = 4;
const EDITABLE: u32 = 7;
const ENABLED: u32 = 8;
const FOCUSED: u32 = 12;
const PRESSED: u32 = 20;
const SELECTABLE: u32 = 22;
const SELECTED: u32 = 23;
const SENSITIVE: u32 = 24;
pub(crate) const SHOWING: u32 = 25;
const CHECKABLE: u32 = 41;
const READ_ONLY: u32 = 43;

/// O conjunto de estados: um bit por estado, em palavras de 32.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct States(u64);

impl States {
    pub(crate) fn new(words: &[u32]) -> Self {
        let word = |index: usize| u64::from(words.get(index).copied().unwrap_or(0));
        Self(word(0) | (word(1) << 32))
    }

    pub(crate) fn has(self, state: u32) -> bool {
        self.0 & (1 << state) != 0
    }
}

/// O que um elemento diz de si.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Traits {
    pub(crate) role: u32,
    pub(crate) states: States,
    pub(crate) has_action: bool,
    pub(crate) has_text: bool,
    pub(crate) has_editable_text: bool,
}

impl Traits {
    /// Moldura e enfeite: ruído para o modelo.
    pub(crate) fn is_chrome(self) -> bool {
        [SCROLL_BAR, SEPARATOR, TITLE_BAR].contains(&self.role)
    }

    /// Janela de topo de um programa.
    pub(crate) fn is_top_level(self) -> bool {
        [FRAME, DIALOG, WINDOW].contains(&self.role)
    }

    fn is_editable(self) -> bool {
        self.states.has(EDITABLE) && !self.states.has(READ_ONLY)
    }

    fn is_toggle(self) -> bool {
        let known = [
            CHECK_BOX,
            CHECK_MENU_ITEM,
            RADIO_BUTTON,
            RADIO_MENU_ITEM,
            SWITCH,
            TOGGLE_BUTTON,
        ];
        known.contains(&self.role) || self.states.has(CHECKABLE)
    }

    pub(crate) fn role(self) -> Role {
        match self.role {
            FRAME | DIALOG | WINDOW => Role::Window,
            PUSH_BUTTON | TOGGLE_BUTTON | PUSH_BUTTON_MENU => Role::Button,
            CHECK_BOX | CHECK_MENU_ITEM | SWITCH => Role::CheckBox,
            RADIO_BUTTON | RADIO_MENU_ITEM => Role::RadioButton,
            COMBO_BOX => Role::ComboBox,
            LIST_ITEM | TREE_ITEM | TABLE_CELL | DESKTOP_ICON => Role::ListItem,
            MENU | MENU_ITEM => Role::MenuItem,
            PAGE_TAB => Role::Tab,
            LINK => Role::Link,
            IMAGE | ICON => Role::Image,
            // Sem resposta clara, um campo de senha continua sendo um campo.
            PASSWORD_TEXT => Role::TextField,
            LABEL | HEADING | PARAGRAPH | STATIC => Role::Text,
            TEXT | ENTRY | SPIN_BUTTON | AUTOCOMPLETE | EDITBAR | TERMINAL => {
                if self.is_editable() || self.role == TERMINAL {
                    Role::TextField
                } else {
                    Role::Text
                }
            }
            // Páginas que aceitam texto, como a de um editor.
            _ if self.is_editable() && self.has_editable_text => Role::TextField,
            role if GROUPS.contains(&role) => Role::Group,
            _ => Role::Other,
        }
    }

    pub(crate) fn state(self) -> ElementState {
        let has = |state| self.states.has(state);
        let checked = match self.role() {
            Role::Tab => Some(has(SELECTED)),
            _ if self.is_toggle() => Some(has(CHECKED) || has(PRESSED)),
            // Marcar cada item não escolhido de uma lista só faria ruído.
            _ => has(SELECTED).then_some(true),
        };
        ElementState {
            enabled: has(ENABLED) || has(SENSITIVE),
            focused: has(FOCUSED),
            protected: self.role == PASSWORD_TEXT,
            offscreen: !has(SHOWING),
            checked,
        }
    }

    pub(crate) fn capabilities(self) -> Vec<Capability> {
        let writes = self.has_editable_text && self.is_editable();
        [
            (self.has_action && !self.is_toggle(), Capability::Press),
            (self.has_action && self.is_toggle(), Capability::Toggle),
            (writes, Capability::SetValue),
            (self.states.has(SELECTABLE), Capability::Select),
        ]
        .into_iter()
        .filter_map(|(on, capability)| on.then_some(capability))
        .collect()
    }

    /// O texto de um rótulo já vem no nome.
    pub(crate) fn has_value(self) -> bool {
        self.has_text && self.role() == Role::TextField && self.role != PASSWORD_TEXT
    }
}

/// Navegadores que põem as abas na árvore.
const BROWSERS: &[&str] = &[
    "brave",
    "chrome",
    "chromium",
    "chromium-browser",
    "firefox",
    "firefox-bin",
    "firefox-esr",
    "librewolf",
    "msedge",
    "opera",
    "vivaldi-bin",
    "waterfox",
];

pub(crate) fn is_browser(process_name: &str) -> bool {
    BROWSERS.contains(&process_name.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traits(role: u32, states: &[u32]) -> Traits {
        let mut words = [0u32; 2];
        for state in states {
            words[(state / 32) as usize] |= 1 << (state % 32);
        }
        Traits {
            role,
            states: States::new(&words),
            has_action: true,
            has_text: true,
            has_editable_text: true,
        }
    }

    #[test]
    fn estados_das_duas_palavras_sao_lidos() {
        let both = traits(ENTRY, &[EDITABLE, READ_ONLY]);
        assert!(both.states.has(EDITABLE) && both.states.has(READ_ONLY));
        assert!(!both.states.has(FOCUSED));
        assert_eq!(States::new(&[]), States::default());
    }

    #[test]
    fn senha_e_campo_protegido_e_nunca_tem_valor() {
        let password = traits(PASSWORD_TEXT, &[EDITABLE, ENABLED, SHOWING]);
        assert_eq!(password.role(), Role::TextField);
        assert!(password.state().protected);
        assert!(!password.has_value());
    }

    #[test]
    fn campo_so_de_leitura_e_texto() {
        assert_eq!(traits(ENTRY, &[EDITABLE]).role(), Role::TextField);
        assert_eq!(traits(ENTRY, &[EDITABLE, READ_ONLY]).role(), Role::Text);
        let frozen = traits(ENTRY, &[EDITABLE, READ_ONLY]).capabilities();
        assert!(!frozen.contains(&Capability::SetValue));
    }

    #[test]
    fn caixa_alterna_e_botao_aperta() {
        let toggled = traits(CHECK_BOX, &[CHECKED]);
        assert_eq!(toggled.state().checked, Some(true));
        assert!(toggled.capabilities().contains(&Capability::Toggle));
        assert!(!toggled.capabilities().contains(&Capability::Press));
        let button = traits(PUSH_BUTTON, &[]);
        assert_eq!(button.state().checked, None);
        assert!(button.capabilities().contains(&Capability::Press));
    }

    #[test]
    fn navegador_e_reconhecido_pelo_nome_inteiro() {
        assert!(is_browser("Firefox") && is_browser("chrome"));
        assert!(!is_browser("chrome-remote-desktop"));
    }
}

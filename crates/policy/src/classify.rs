//! Quanto uma ação concreta pode custar, visto o que está na tela.
//!
//! A classificação parte do nível básico da ferramenta e só sobe. O que não se
//! consegue ler ou identificar sobe para `Consequential`: na dúvida, pergunta.

use std::fmt;
use std::sync::LazyLock;

use vereda_domain::{Capability, Key, RiskTier, Role, ToolName, UiNode, WindowInfo};

use crate::call::{CallDetails, WindowOperation};
use crate::label::{Label, Readability};
use crate::places::is_network_path;
use crate::rules::RuleSet;
use crate::tier::baseline_tier;

/// O que se sabe da área de transferência pelo que o próprio agente fez.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ClipboardState {
    /// Foi o usuário, ou um app, que copiou.
    #[default]
    Unknown,
    Plain,
    /// O agente copiou um texto com Enter ou Tab: colar vale como digitá-lo.
    ControlKeys,
    /// O agente copiou arquivos: colar os anexa.
    Files,
}

/// Tudo o que se sabe sobre a ação. O que falta deve ficar `None`, nunca ser
/// adivinhado: ausência de informação sobe o risco.
#[derive(Clone, Copy)]
pub struct ActionContext<'a> {
    pub tool: ToolName,
    pub target: Option<&'a UiNode>,
    /// Outros elementos clicáveis que contêm o alvo.
    pub enclosing: &'a [&'a UiNode],
    /// Elemento com o foco do teclado.
    pub focused: Option<&'a UiNode>,
    pub window: Option<&'a WindowInfo>,
    /// O que está em cada ponto por onde um arrasto ou traço passa depois do
    /// alvo; `None` onde não se sabe.
    pub path: &'a [Option<&'a UiNode>],
    /// Lidos dos argumentos exatos que serão executados.
    pub details: Option<&'a CallDetails>,
    pub clipboard: ClipboardState,
    /// Palpite do modelo. Só é aceito para subir o risco.
    pub hint: Option<RiskTier>,
}

impl ActionContext<'_> {
    pub fn new(tool: ToolName) -> Self {
        Self {
            tool,
            target: None,
            enclosing: &[],
            focused: None,
            window: None,
            path: &[],
            details: None,
            clipboard: ClipboardState::Unknown,
            hint: None,
        }
    }
}

impl fmt::Debug for ActionContext<'_> {
    /// Nomes e valores da tela ficam de fora: podem ter texto do usuário.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let role = |node: Option<&UiNode>| node.map(|n| (n.id, n.role));
        f.debug_struct("ActionContext")
            .field("tool", &self.tool)
            .field("target", &role(self.target))
            .field("focused", &role(self.focused))
            .field("details", &self.details)
            .field("clipboard", &self.clipboard)
            .field("hint", &self.hint)
            .finish_non_exhaustive()
    }
}

/// Por que o risco subiu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RiskReason {
    ModelHint,
    Label {
        rule: String,
    },
    Shortcut {
        rule: String,
    },
    /// Clicável sem nome, como um ícone.
    UnlabeledControl,
    /// O nome usa um alfabeto que as regras não cobrem.
    UnreadableLabel,
    /// Não se sabe o que receberá a ação.
    UnknownTarget,
    /// Enter, ou texto com quebra de linha, pode enviar o que foi escrito.
    MaySubmit,
    /// Uma letra fora de um campo de texto pode acionar um atalho.
    StrayTyping,
    ClosesWindow,
    RunsProgram,
    /// O endereço é da própria máquina ou da rede local.
    LocalAddress,
    /// O endereço carrega dados para quem o recebe.
    DataInUrl,
    /// Pasta ou arquivo que costuma guardar credenciais.
    SensitivePath,
    NetworkPath,
    /// Cola arquivos na janela da frente: num chat ou e-mail, os envia.
    AttachesFiles,
    /// A ferramenta não informou a tecla, a operação ou os argumentos.
    MissingDetail,
}

/// Resultado da classificação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assessment {
    pub tier: RiskTier,
    pub reasons: Vec<RiskReason>,
}

impl Assessment {
    fn raise(&mut self, tier: RiskTier, reason: RiskReason) {
        if tier > RiskTier::Reversible || tier > self.tier {
            self.tier = self.tier.max(tier);
            if !self.reasons.contains(&reason) {
                self.reasons.push(reason);
            }
        }
    }

    fn ask(&mut self, reason: RiskReason) {
        self.raise(RiskTier::Consequential, reason);
    }
}

/// Classifica com as regras embutidas. Se elas não carregarem, tudo exige autorização.
pub fn classify(context: &ActionContext<'_>) -> RiskTier {
    static BUILTIN: LazyLock<Option<RuleSet>> = LazyLock::new(|| RuleSet::builtin().ok());
    BUILTIN
        .as_ref()
        .map_or(RiskTier::Consequential, |rules| rules.classify(context))
}

impl RuleSet {
    pub fn classify(&self, context: &ActionContext<'_>) -> RiskTier {
        self.assess(context).tier
    }

    /// Classifica e diz os motivos.
    pub fn assess(&self, context: &ActionContext<'_>) -> Assessment {
        let mut out = Assessment {
            tier: baseline_tier(context.tool),
            reasons: Vec::new(),
        };
        if let Some(hint) = context.hint {
            out.raise(hint, RiskReason::ModelHint);
        }
        let missing = CallDetails::default();
        let details = context.details.unwrap_or(&missing);
        if context.details.is_none() && needs_details(context.tool) {
            out.ask(RiskReason::MissingDetail);
        }
        match context.tool {
            ToolName::Click | ToolName::SetToggle | ToolName::SelectOption => {
                self.press_target(context, &mut out);
            }
            ToolName::Drag | ToolName::Draw => self.drag(context, &mut out),
            ToolName::PressKeys | ToolName::HoldKey => self.keys(context, details, &mut out),
            ToolName::TypeText => {
                let field = context.target.or(context.focused);
                self.typing(field, context.window, details, &mut out);
            }
            ToolName::WriteClipboard => {
                if details.pastes {
                    self.typing(context.focused, context.window, details, &mut out);
                }
            }
            ToolName::CopyFiles => {
                if details.pastes {
                    out.ask(RiskReason::AttachesFiles);
                }
                self.paths(details, &mut out);
            }
            ToolName::ListFiles => self.paths(details, &mut out),
            ToolName::OpenPath => {
                self.paths(details, &mut out);
                if details.names.iter().any(|path| self.is_executable(path)) {
                    out.ask(RiskReason::RunsProgram);
                }
            }
            ToolName::LaunchApp => {
                // Um nome abre um app instalado; um caminho roda qualquer arquivo.
                if details.names.iter().any(|n| n.contains(['/', '\\'])) {
                    out.ask(RiskReason::RunsProgram);
                }
            }
            ToolName::OpenUrl => {
                if let Some(reason) = details.url.as_ref().and_then(|url| self.url_risk(url)) {
                    out.ask(reason);
                }
            }
            ToolName::ControlWindow => match details.window_operation {
                Some(WindowOperation::Close) => out.ask(RiskReason::ClosesWindow),
                None => out.ask(RiskReason::MissingDetail),
                Some(
                    WindowOperation::Focus
                    | WindowOperation::Minimize
                    | WindowOperation::Maximize
                    | WindowOperation::Restore,
                ) => {}
            },
            ToolName::Scroll
            | ToolName::ReadClipboard
            | ToolName::ListWindows
            | ToolName::ListTabs
            | ToolName::FocusTab
            | ToolName::CaptureScreen
            | ToolName::CaptureRegion
            | ToolName::Wait
            | ToolName::Inspect
            | ToolName::Finish => {}
        }
        out
    }

    fn press_target(&self, context: &ActionContext<'_>, out: &mut Assessment) {
        match context.target {
            Some(node) => {
                if !is_editable(node) && is_opaque(node) {
                    out.ask(RiskReason::UnknownTarget);
                }
                self.press(node, out);
            }
            None => out.ask(RiskReason::UnknownTarget),
        }
        let mut pressed = context.target.iter().chain(context.enclosing);
        if pressed.any(|node| self.is_paste_label(&Label::new(&node.name))) {
            self.pasting(context.clipboard, None, None, out);
        }
        self.enclosing(context, out);
    }

    fn enclosing(&self, context: &ActionContext<'_>, out: &mut Assessment) {
        for node in context.enclosing.iter().filter(|node| !is_editable(node)) {
            self.label_rules(node, out);
        }
    }

    /// O elemento vai ser acionado.
    fn press(&self, node: &UiNode, out: &mut Assessment) {
        // Clicar num campo de texto só dá foco.
        if is_editable(node) {
            return;
        }
        let label = self.label_rules(node, out);
        if is_content(node.role) {
            if node.role == Role::ListItem && self.is_executable(&node.name) {
                out.ask(RiskReason::RunsProgram);
            }
        } else if !is_opaque(node) {
            match label.readability {
                Readability::Readable => {}
                Readability::Empty => out.ask(RiskReason::UnlabeledControl),
                Readability::Foreign => out.ask(RiskReason::UnreadableLabel),
            }
        }
    }

    fn label_rules(&self, node: &UiNode, out: &mut Assessment) -> Label {
        let label = Label::new(&node.name);
        for rule in self.labels(&label, is_content(node.role)) {
            out.raise(
                rule.tier,
                RiskReason::Label {
                    rule: rule.id.clone(),
                },
            );
        }
        label
    }

    /// Apertar num lugar e soltar em outro. O fim recebe o efeito tanto quanto o início.
    fn drag(&self, context: &ActionContext<'_>, out: &mut Assessment) {
        if context.path.is_empty() {
            out.ask(RiskReason::MissingDetail);
        }
        for node in std::iter::once(context.target).chain(context.path.iter().copied()) {
            match node {
                Some(node) if is_editable(node) => {}
                Some(node) if !is_opaque(node) => {
                    let label = self.label_rules(node, out);
                    // Apertar e soltar dentro de um botão é um clique.
                    let presses = is_dialog_control(node.role) || node.role == Role::Link;
                    if presses && label.readability != Readability::Readable {
                        out.ask(RiskReason::UnlabeledControl);
                    }
                }
                _ => out.ask(RiskReason::UnknownTarget),
            }
        }
        self.enclosing(context, out);
    }

    fn keys(&self, context: &ActionContext<'_>, details: &CallDetails, out: &mut Assessment) {
        let Some(hotkey) = details.hotkey else {
            return out.ask(RiskReason::MissingDetail);
        };
        let focused = context.focused;
        let editing = focused.is_some_and(is_editable);
        let process = context.window.map(|w| w.identity.process_name.as_str());
        for rule in self.hotkeys(hotkey, process, editing) {
            out.raise(
                rule.tier,
                RiskReason::Shortcut {
                    rule: rule.id.clone(),
                },
            );
        }
        if self.is_paste_key(hotkey) {
            self.pasting(context.clipboard, focused, context.window, out);
        }
        let held = hotkey.modifiers();
        let plain = !held.ctrl && !held.alt && !held.meta;
        match hotkey.key() {
            Key::Enter => match focused {
                Some(node) if plain && enter_presses(node.role) => self.press(node, out),
                field => self.submit(field, context.window, plain, out),
            },
            Key::Space if plain => match focused {
                Some(node) if is_opaque(node) => {}
                Some(node) => self.press(node, out),
                None => out.ask(RiskReason::UnknownTarget),
            },
            // Num diálogo, a letra (com ou sem Alt) aciona o botão que a tem sublinhada.
            Key::Char(_)
                if !held.ctrl
                    && !held.meta
                    && focused.is_none_or(|node| is_dialog_control(node.role)) =>
            {
                out.ask(RiskReason::StrayTyping);
            }
            _ => {}
        }
    }

    fn typing(
        &self,
        field: Option<&UiNode>,
        window: Option<&WindowInfo>,
        details: &CallDetails,
        out: &mut Assessment,
    ) {
        if !field.is_some_and(may_take_text) {
            out.ask(RiskReason::StrayTyping);
        }
        if details.submits || details.types_control_keys {
            self.submit(field, window, true, out);
        }
    }

    /// Colar o que o próprio agente copiou.
    fn pasting(
        &self,
        clipboard: ClipboardState,
        field: Option<&UiNode>,
        window: Option<&WindowInfo>,
        out: &mut Assessment,
    ) {
        match clipboard {
            ClipboardState::Files => out.ask(RiskReason::AttachesFiles),
            ClipboardState::ControlKeys => self.submit(field, window, true, out),
            ClipboardState::Plain | ClipboardState::Unknown => {}
        }
    }

    /// Enter fora de um botão. Só é livre em busca, barra de endereço e editores.
    fn submit(
        &self,
        field: Option<&UiNode>,
        window: Option<&WindowInfo>,
        plain: bool,
        out: &mut Assessment,
    ) {
        let exempt = plain
            && field
                .zip(window)
                .is_some_and(|(field, window)| self.is_exempt(field, window));
        if !exempt {
            out.ask(RiskReason::MaySubmit);
        }
    }

    fn is_exempt(&self, field: &UiNode, window: &WindowInfo) -> bool {
        let process = window.identity.process_name.trim();
        if process.is_empty() || field.state.protected {
            return false;
        }
        let by_name = matches!(field.role, Role::TextField | Role::ComboBox)
            && self.is_exempt_field(&Label::new(&field.name));
        by_name || (field.role == Role::TextField && self.is_exempt_app(process))
    }

    fn paths(&self, details: &CallDetails, out: &mut Assessment) {
        for path in &details.names {
            if self.is_sensitive_path(path) {
                out.ask(RiskReason::SensitivePath);
            }
            if is_network_path(path) {
                out.ask(RiskReason::NetworkPath);
            }
        }
    }
}

/// Ferramentas cujo risco depende dos argumentos.
fn needs_details(tool: ToolName) -> bool {
    matches!(
        tool,
        ToolName::TypeText
            | ToolName::WriteClipboard
            | ToolName::CopyFiles
            | ToolName::ListFiles
            | ToolName::OpenPath
            | ToolName::LaunchApp
            | ToolName::OpenUrl
    )
}

fn is_editable(node: &UiNode) -> bool {
    node.role == Role::TextField && node.capabilities.contains(&Capability::SetValue)
}

/// Itens cujo nome costuma ser conteúdo de terceiros, não um comando.
fn is_content(role: Role) -> bool {
    matches!(
        role,
        Role::ListItem | Role::Text | Role::Tab | Role::ComboBox | Role::TextField
    )
}

/// Recipientes: dizem onde o clique cai, mas não o que ele aciona.
fn is_opaque(node: &UiNode) -> bool {
    matches!(node.role, Role::Window | Role::Group | Role::Other)
        && !node.capabilities.contains(&Capability::Press)
}

fn enter_presses(role: Role) -> bool {
    matches!(
        role,
        Role::Button | Role::Link | Role::MenuItem | Role::ListItem | Role::Tab
    )
}

fn is_dialog_control(role: Role) -> bool {
    matches!(
        role,
        Role::Button | Role::CheckBox | Role::RadioButton | Role::MenuItem
    )
}

fn may_take_text(node: &UiNode) -> bool {
    node.capabilities.contains(&Capability::SetValue)
        || matches!(
            node.role,
            Role::TextField | Role::ComboBox | Role::Group | Role::Text | Role::Other
        )
}

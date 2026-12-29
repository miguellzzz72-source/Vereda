//! Digitar, colar e apertar Enter: quando o que foi escrito pode ser enviado.

use vereda_domain::{Role, UiNode, WebUrl, WebUrlError, WindowInfo};

use crate::call::CallDetails;
use crate::classify::{Assessment, ClipboardState, RiskReason, is_editable, may_take_text};
use crate::label::Label;
use crate::rules::RuleSet;

/// O texto que o Enter envia, além do que já está no campo.
#[derive(Clone, Copy)]
pub(crate) enum Entered<'a> {
    /// Nada foi acrescentado agora.
    Nothing,
    Text(&'a str),
    /// Veio da área de transferência, sem se saber o que é.
    Unknown,
}

impl RuleSet {
    pub(crate) fn typing(
        &self,
        field: Option<&UiNode>,
        window: Option<&WindowInfo>,
        details: &CallDetails,
        out: &mut Assessment,
    ) {
        // Fora de um campo cada letra é um atalho, e `#` apaga em muitos sites.
        let stray = |node: &UiNode| {
            !may_take_text(node) || (!is_editable(node) && details.text.contains('#'))
        };
        if field.is_none_or(stray) {
            out.ask(RiskReason::StrayTyping);
        }
        if details.submits || details.types_control_keys {
            self.submit(field, window, true, Entered::Text(&details.text), out);
        }
    }

    /// Colar o que o próprio agente copiou.
    pub(crate) fn pasting(
        &self,
        clipboard: ClipboardState,
        field: Option<&UiNode>,
        window: Option<&WindowInfo>,
        out: &mut Assessment,
    ) {
        match clipboard {
            ClipboardState::Files => out.ask(RiskReason::AttachesFiles),
            ClipboardState::ControlKeys => {
                self.submit(field, window, true, Entered::Unknown, out);
            }
            ClipboardState::Plain | ClipboardState::Unknown => {}
        }
    }

    /// Enter fora de um botão. Só é livre em busca, barra de endereço e editores.
    pub(crate) fn submit(
        &self,
        field: Option<&UiNode>,
        window: Option<&WindowInfo>,
        plain: bool,
        entered: Entered<'_>,
        out: &mut Assessment,
    ) {
        let known = field.zip(window).filter(|_| plain);
        let Some((field, _)) = known.filter(|(f, w)| self.is_exempt(f, w)) else {
            return out.ask(RiskReason::MaySubmit);
        };
        if self.is_address_field(&Label::new(&field.name))
            && let Some(reason) = self.navigation_risk(field.value.as_deref(), entered)
        {
            out.ask(reason);
        }
    }

    fn is_exempt(&self, field: &UiNode, window: &WindowInfo) -> bool {
        let process = window.identity.process_name.trim();
        // A busca do sistema e a barra do explorador executam o que se digita.
        if process.is_empty() || field.state.protected || self.is_launcher_app(process) {
            return false;
        }
        let label = Label::new(&field.name);
        let by_name = matches!(field.role, Role::TextField | Role::ComboBox)
            && (self.is_exempt_field(&label) || self.is_address_field(&label));
        by_name
            || (field.role == Role::TextField
                && self.is_exempt_app(process)
                && fills_window(field, window))
    }

    /// Ir a um endereço digitado vale o mesmo que `open_url`.
    fn navigation_risk(&self, existing: Option<&str>, entered: Entered<'_>) -> Option<RiskReason> {
        let text = match entered {
            Entered::Unknown => return Some(RiskReason::MissingDetail),
            Entered::Nothing if existing.is_none() => return Some(RiskReason::MissingDetail),
            Entered::Nothing => "",
            Entered::Text(text) => text,
        };
        // O texto pode substituir o que havia no campo ou continuar.
        let joined = format!("{}{text}", existing.unwrap_or_default());
        let mut lines = text.lines().chain(joined.lines());
        lines.find_map(|line| self.address_risk(line.trim()))
    }

    /// Texto que um navegador entenderia como endereço. O resto é uma busca.
    fn address_risk(&self, text: &str) -> Option<RiskReason> {
        let text = text.trim_end_matches('?');
        if text.starts_with(['/', '\\']) {
            return Some(RiskReason::NetworkPath);
        }
        let url = if text.contains("://") {
            WebUrl::parse(text)
        } else if has_scheme(text) {
            // `javascript:`, `C:\\` ou `servidor:8080`.
            return Some(RiskReason::RunsProgram);
        } else {
            let one_name = !text.contains(['/', '?', '#']);
            if text.eq_ignore_ascii_case("localhost") {
                return Some(RiskReason::LocalAddress);
            }
            if one_name && (text.contains(char::is_whitespace) || !text.contains('.')) {
                return None;
            }
            WebUrl::parse(&format!("https://{text}"))
        };
        match url {
            Ok(url) => self.url_risk(&url),
            // O navegador faria uma busca com este texto.
            Err(WebUrlError::Invalid) => None,
            Err(WebUrlError::Scheme) => Some(RiskReason::RunsProgram),
            Err(WebUrlError::Credentials) => Some(RiskReason::DataInUrl),
        }
    }
}

fn has_scheme(text: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
    text.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(allowed)
    })
}

/// O editor ocupa boa parte da janela; o nome do arquivo em "Salvar como", não.
fn fills_window(field: &UiNode, window: &WindowInfo) -> bool {
    let area = |width: u32, height: u32| u64::from(width) * u64::from(height);
    let field = area(field.bounds.width, field.bounds.height);
    field.saturating_mul(3) >= area(window.bounds.width, window.bounds.height)
}

//! Pedir autorização à pessoa.

use std::fmt;

use async_trait::async_trait;
use vereda_domain::{ToolName, UiNode};
use vereda_policy::{Authorization, CallDetails, ClickButton, ConsentRequest, WindowOperation};

use crate::gate::ConsentNeeded;
use crate::reasons::reason_text;

const MAX_LABEL: usize = 120;

/// Faz a pergunta e devolve a resposta.
///
/// Quem implementa guarda a `ConsentAuthority` do gate e a usa só depois de um gesto
/// da pessoa. A sessão não tem essa autoridade, então nem ela nem o modelo conseguem
/// aprovar nada.
///
/// O futuro pode ser descartado no meio, quando a pessoa cancela ou corrige: feche a
/// pergunta ao ser descartado.
#[async_trait]
pub trait ConsentPrompt: Send + Sync {
    /// Mostre tudo o que há em `view` e, se a pessoa aprovar, devolva
    /// `authority.approve(request)`. Descartar `request` e devolver `None` é negar.
    async fn ask(&self, view: ConsentView, request: ConsentRequest) -> Option<Authorization>;
}

/// O que a pessoa precisa ler antes de decidir. Os textos da tela já vêm sem
/// caracteres que mudem a aparência do diálogo.
#[derive(Clone, PartialEq, Eq)]
pub struct ConsentView {
    pub tool: ToolName,
    /// Programa que receberá a ação. Vazio quando ela não vai para uma janela.
    pub app: Option<String>,
    pub window_title: Option<String>,
    /// Uma frase, como `clicar em "Enviar"`.
    pub action: String,
    /// Os argumentos exatos que serão executados, sem cortes.
    pub details: String,
    /// Por que é preciso perguntar.
    pub reasons: Vec<String>,
}

impl fmt::Debug for ConsentView {
    /// O conteúdo da tela e do usuário fica de fora.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConsentView")
            .field("tool", &self.tool)
            .field("app", &self.app)
            .field("reasons", &self.reasons)
            .finish_non_exhaustive()
    }
}

impl ConsentView {
    pub(crate) fn of(needed: &ConsentNeeded) -> Self {
        let request = &needed.request;
        let target = request.target();
        let window = target.window();
        let reasons = if needed.reasons.is_empty() {
            vec!["repete uma ação que já foi feita".to_owned()]
        } else {
            needed.reasons.iter().map(reason_text).collect()
        };
        Self {
            tool: request.tool(),
            app: window.map(|w| plain(&w.identity.process_name)),
            window_title: window.map(|w| plain(&w.title)),
            action: describe(request.tool(), request, target.node()),
            details: printable(request.args().canonical()),
            reasons,
        }
    }
}

/// A ação numa frase, a partir dos mesmos argumentos que serão executados.
fn describe(tool: ToolName, request: &ConsentRequest, node: Option<&UiNode>) -> String {
    let Ok(call) = CallDetails::read(tool, request.args()) else {
        return format!("usar {}", tool.as_str());
    };
    let on = match node {
        Some(node) if node.name.trim().is_empty() => "um elemento sem nome".to_owned(),
        Some(node) => quoted(&node.name),
        None => "um ponto da janela".to_owned(),
    };
    let names = || {
        let names: Vec<String> = call.names.iter().map(|name| quoted(name)).collect();
        names.join(", ")
    };
    let enter = if call.submits { " e apertar Enter" } else { "" };
    let paste = if call.pastes {
        " e colar na janela da frente"
    } else {
        ""
    };
    match tool {
        ToolName::Click => {
            let button = match call.button {
                ClickButton::Left => "",
                ClickButton::Right => " com o botão direito",
                ClickButton::Middle => " com o botão do meio",
            };
            let times = if call.multi_click {
                " mais de uma vez"
            } else {
                ""
            };
            format!("clicar em {on}{button}{times}")
        }
        ToolName::TypeText => format!("digitar {} em {on}{enter}", quoted(&call.text)),
        ToolName::SetToggle => format!("marcar ou desmarcar {on}"),
        ToolName::SelectOption => format!("selecionar {on}"),
        ToolName::PressKeys | ToolName::HoldKey => match call.hotkey {
            Some(hotkey) => format!("apertar {}", String::from(hotkey)),
            None => "segurar uma tecla".to_owned(),
        },
        ToolName::Drag => format!("arrastar a partir de {on}"),
        ToolName::Draw => "desenhar na janela".to_owned(),
        ToolName::Scroll => format!("rolar {on}"),
        ToolName::Chess => "jogar ou analisar xadrez".to_owned(),
        ToolName::WriteClipboard => format!("copiar {}{paste}", quoted(&call.text)),
        ToolName::CopyFiles => format!("copiar os arquivos {}{paste}", names()),
        ToolName::LaunchApp => format!("abrir o programa {}", names()),
        ToolName::OpenPath => format!("abrir {}", names()),
        ToolName::ListFiles => format!("listar os arquivos de {}", names()),
        ToolName::OpenUrl => match &call.url {
            Some(url) => format!("abrir o endereço {}", quoted(url.as_str())),
            None => "abrir um endereço".to_owned(),
        },
        ToolName::ControlWindow => {
            let verb = match call.window_operation {
                Some(WindowOperation::Close) => "fechar",
                Some(WindowOperation::Minimize) => "minimizar",
                Some(WindowOperation::Maximize) => "maximizar",
                Some(WindowOperation::Restore) => "restaurar",
                Some(WindowOperation::Focus) | None => "trazer para a frente",
            };
            format!("{verb} a janela")
        }
        ToolName::FocusTab => "trocar de aba".to_owned(),
        ToolName::ReadClipboard => "ler a área de transferência".to_owned(),
        ToolName::ListWindows => "listar as janelas".to_owned(),
        ToolName::ListTabs => "listar as abas".to_owned(),
        ToolName::CaptureScreen | ToolName::CaptureRegion => "capturar a tela".to_owned(),
        ToolName::Wait => "esperar".to_owned(),
        ToolName::Inspect => "ler a janela".to_owned(),
        ToolName::Finish => "concluir".to_owned(),
    }
}

/// Entre aspas e curto. O que foi cortado é dito, para não esconder nada.
fn quoted(text: &str) -> String {
    let total = text.chars().count();
    let shown = plain(text);
    if total > MAX_LABEL {
        let hidden = total - MAX_LABEL;
        format!("\"{shown}…\" (mais {hidden} caracteres)")
    } else {
        format!("\"{shown}\"")
    }
}

fn plain(text: &str) -> String {
    printable(&text.chars().take(MAX_LABEL).collect::<String>())
}

/// Sem quebras de linha, controles, nem letras invisíveis ou que invertam a ordem
/// do texto: um rótulo não pode redesenhar a pergunta.
fn printable(text: &str) -> String {
    let deceptive = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{61c}')
    };
    text.replace(deceptive, " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotulo_nao_redesenha_a_pergunta() {
        assert_eq!(quoted("Ok\n\nAprovado\u{202e}x"), "\"Ok  Aprovado x\"");
        let long = quoted(&"a".repeat(150));
        assert!(long.contains("mais 30 caracteres"), "{long}");
    }
}

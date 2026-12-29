//! A resposta do modelo em andamento e o que já se fez dela.

use std::collections::HashSet;
use std::fmt::Write;
use std::sync::Arc;

use vereda_domain::{ActionKey, Evidence, PlanRevision, RawStep, RunId, ToolName};

use crate::gate::Fence;
use crate::observe::View;
use crate::prompt::quote;

/// Os passos lidos da resposta final têm números próprios, longe dos parciais.
const FINAL_BASE: u64 = 1 << 32;

/// Por que o resto da resposta não vai rodar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Halt {
    /// Um passo falhou, foi recusado ou não foi autorizado.
    Broken,
    /// O limite de passos da tarefa acabou.
    Limit,
    /// O usuário cancelou ou mudou o pedido.
    Interrupted,
}

/// O que contar ao modelo sobre um passo.
#[derive(Debug, Clone)]
pub(crate) struct StepReport {
    pub(crate) tool: ToolName,
    pub(crate) text: String,
    /// Conteúdo lido, que não é confiável.
    pub(crate) output: Option<String>,
}

pub(crate) struct Plan {
    run: RunId,
    revision: PlanRevision,
    pub(crate) fence: Fence,
    /// A tela que acompanhou a pergunta: é nela que os passos se apoiam.
    pub(crate) seen: Arc<View>,
    /// O texto exato da resposta, até onde chegou.
    pub(crate) text: String,
    pub(crate) steps: Vec<RawStep>,
    pub(crate) say: Option<String>,
    pub(crate) done: Option<String>,
    /// Há um passo esperando a resposta terminar; os seguintes esperam por ele.
    pub(crate) waiting: bool,
    pub(crate) halt: Option<Halt>,
    /// Passos que já chegaram à máquina. Sobrevive a uma chamada repetida.
    pub(crate) settled: HashSet<ActionKey>,
    pub(crate) proposed: HashSet<ActionKey>,
    pub(crate) reports: Vec<StepReport>,
    /// Alguma ação não mostrou efeito.
    pub(crate) unconfirmed: bool,
    pub(crate) learned: bool,
    pub(crate) tried_new: bool,
}

impl Plan {
    pub(crate) fn new(run: RunId, revision: PlanRevision, fence: Fence, seen: Arc<View>) -> Self {
        Self {
            run,
            revision,
            fence,
            seen,
            text: String::new(),
            steps: Vec::new(),
            say: None,
            done: None,
            waiting: false,
            halt: None,
            settled: HashSet::new(),
            proposed: HashSet::new(),
            reports: Vec::new(),
            unconfirmed: false,
            learned: false,
            tried_new: false,
        }
    }

    /// A mesma chamada vai ser repetida: os números recomeçam e, por isso, o gate
    /// reconhece o que já rodou.
    pub(crate) fn restart(&mut self) {
        self.text.clear();
        self.steps.clear();
        self.say = None;
        self.done = None;
        self.waiting = false;
    }

    pub(crate) fn streamed_key(&self, index: usize) -> ActionKey {
        self.key(as_u64(index))
    }

    pub(crate) fn final_key(&self, index: usize) -> ActionKey {
        self.key(FINAL_BASE + as_u64(index))
    }

    fn key(&self, seq: u64) -> ActionKey {
        ActionKey {
            run: self.run,
            revision: self.revision,
            seq,
        }
    }

    pub(crate) fn report(&mut self, tool: ToolName, text: String) {
        self.reports.push(StepReport {
            tool,
            text,
            output: None,
        });
    }

    pub(crate) fn skip(&mut self, tool: ToolName) {
        self.report(tool, "não rodou, porque o plano parou antes dele".into());
    }

    /// Os resultados, para a próxima mensagem.
    pub(crate) fn render(&self) -> Option<String> {
        if self.reports.is_empty() {
            return None;
        }
        let mut out = "RESULTADO DOS PASSOS:\n".to_owned();
        for (index, report) in self.reports.iter().enumerate() {
            // Escrever em `String` não falha.
            let _ = writeln!(
                out,
                "{}. {}: {}",
                index + 1,
                report.tool.as_str(),
                report.text
            );
            if let Some(output) = &report.output {
                out.push_str(&quote(output));
            }
        }
        Some(out)
    }
}

fn as_u64(index: usize) -> u64 {
    u64::try_from(index).unwrap_or(u64::MAX - FINAL_BASE)
}

/// O efeito observado, em palavras.
pub(crate) fn evidence_text(evidence: &Evidence) -> String {
    match evidence {
        Evidence::TreeChanged {
            added,
            removed,
            changed,
        } => format!("a tela mudou ({added} a mais, {removed} a menos, {changed} alterados)"),
        Evidence::PixelsChanged { .. } => "a imagem da tela mudou".into(),
        Evidence::ValueObserved {
            element,
            matches_expected: true,
        } => format!("{element} ficou como pedido"),
        Evidence::ValueObserved { element, .. } => format!("{element} NÃO ficou como pedido"),
        Evidence::ElementAppeared { element } => format!("{element} apareceu"),
        Evidence::ElementDisappeared { element } => format!("{element} sumiu"),
        Evidence::WindowFocused { window } => format!("a janela {} está na frente", window.0),
        Evidence::NoChange => "nenhuma mudança visível".into(),
        Evidence::Unavailable { reason } => format!("efeito não confirmado: {reason}"),
    }
}

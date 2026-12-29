//! O resultado de uma ferramenta: o que foi entregue e o que se observou.

use std::fmt;

use vereda_domain::{Delivery, ElementId, Evidence, ToolName, UiSnapshot};
use vereda_platform::Frame;

use crate::context::ToolContext;
use crate::error::ToolError;

/// O que uma ferramenta devolve quando dá certo.
#[derive(Default)]
pub struct Outcome {
    /// Sem valor, a evidência vem da comparação da árvore antes e depois.
    pub evidence: Option<Evidence>,
    pub output: Option<String>,
    pub image: Option<Frame>,
}

impl fmt::Debug for Outcome {
    /// A saída pode ter texto da tela ou da área de transferência.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Outcome")
            .field("evidence", &self.evidence)
            .field("output_chars", &chars(self.output.as_deref()))
            .field("image", &self.image)
            .finish()
    }
}

fn chars(output: Option<&str>) -> Option<usize> {
    output.map(|text| text.chars().count())
}

impl Outcome {
    /// Ação cujo efeito só a comparação da árvore mostra.
    pub(crate) fn changed() -> Self {
        Self::default()
    }

    /// Leitura: nada muda na tela.
    pub(crate) fn read(output: String) -> Self {
        Self {
            evidence: Some(Evidence::NoChange),
            output: Some(output),
            image: None,
        }
    }

    pub(crate) fn seen(evidence: Evidence) -> Self {
        Self {
            evidence: Some(evidence),
            ..Self::default()
        }
    }

    /// O efeito não aparece na janela-alvo: compará-la não provaria nada.
    pub(crate) fn unverified(reason: &str) -> Self {
        Self::seen(Evidence::Unavailable {
            reason: reason.to_owned(),
        })
    }

    /// Relê o elemento e diz se ele ficou como pedido.
    pub(crate) fn verified(
        context: &ToolContext<'_>,
        element: ElementId,
        holds: impl Fn(&vereda_domain::UiNode) -> bool,
    ) -> Self {
        let evidence = match context.read_tree() {
            Ok(tree) => Evidence::ValueObserved {
                element,
                matches_expected: tree.nodes.iter().any(|n| n.id == element && holds(n)),
            },
            Err(error) => Evidence::Unavailable {
                reason: error.to_string(),
            },
        };
        Self::seen(evidence)
    }
}

pub struct ObservedAction {
    pub tool: ToolName,
    pub delivery: Delivery,
    pub evidence: Evidence,
    pub output: Option<String>,
    pub image: Option<Frame>,
    pub error: Option<ToolError>,
}

impl fmt::Debug for ObservedAction {
    /// A saída pode ter texto da tela ou da área de transferência.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObservedAction")
            .field("tool", &self.tool)
            .field("delivery", &self.delivery)
            .field("evidence", &self.evidence)
            .field("output_chars", &chars(self.output.as_deref()))
            .field("image", &self.image)
            .field("error", &self.error)
            .finish()
    }
}

impl ObservedAction {
    pub(crate) fn from_result(
        tool: ToolName,
        context: &ToolContext<'_>,
        result: Result<Outcome, ToolError>,
    ) -> Self {
        match result {
            Ok(outcome) => Self {
                tool,
                delivery: Delivery::Delivered,
                evidence: outcome.evidence.unwrap_or_else(|| compare(context)),
                output: outcome.output,
                image: outcome.image,
                error: None,
            },
            Err(error) => Self {
                tool,
                delivery: if context.dispatched() {
                    Delivery::Uncertain
                } else {
                    Delivery::NotSent
                },
                evidence: Evidence::Unavailable {
                    reason: error.to_string(),
                },
                output: None,
                image: None,
                error: Some(error),
            },
        }
    }
}

fn compare(context: &ToolContext<'_>) -> Evidence {
    let Some(before) = context.snapshot() else {
        return Evidence::Unavailable {
            reason: "sem retrato anterior".into(),
        };
    };
    match context.read_tree() {
        Ok(after) => difference(before, &after),
        Err(error) => Evidence::Unavailable {
            reason: error.to_string(),
        },
    }
}

fn difference(before: &UiSnapshot, after: &UiSnapshot) -> Evidence {
    let find = |tree: &'_ UiSnapshot, id| tree.nodes.iter().find(|n| n.id == id).cloned();
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let added = after.nodes.iter().filter(|n| find(before, n.id).is_none());
    let removed = before.nodes.iter().filter(|n| find(after, n.id).is_none());
    let changed = before
        .nodes
        .iter()
        .filter(|n| find(after, n.id).is_some_and(|new| new != **n));
    let retitled = usize::from(before.window.title != after.window.title);
    let (added, removed) = (count(added.count()), count(removed.count()));
    let changed = count(changed.count() + retitled);
    if added + removed + changed == 0 {
        Evidence::NoChange
    } else {
        Evidence::TreeChanged {
            added,
            removed,
            changed,
        }
    }
}

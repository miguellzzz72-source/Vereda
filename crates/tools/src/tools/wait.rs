use serde::Deserialize;
use std::time::Duration;
use vereda_domain::{ElementId, Evidence, ToolName};

use crate::args::require;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wait {
    ms: Option<u64>,
    /// Espera um elemento com este nome aparecer.
    appears: Option<String>,
    /// Espera ele sumir.
    gone: Option<String>,
}

impl ToolHandler for Wait {
    const TOOL: ToolName = ToolName::Wait;

    fn validate(&self) -> Result<(), &'static str> {
        let some = self.ms.is_some() || self.appears.is_some() || self.gone.is_some();
        require(some, "informe ms, appears ou gone")?;
        require(
            self.appears.is_none() || self.gone.is_none(),
            "appears ou gone, um só",
        )?;
        let patterns = [&self.appears, &self.gone];
        let meaningful = |p: &String| p.split('|').any(|part| !part.trim().is_empty());
        require(
            patterns.iter().copied().flatten().all(meaningful),
            "nome vazio",
        )?;
        require(
            self.ms.is_none_or(|ms| (1..=30_000).contains(&ms)),
            "ms vai de 1 a 30000",
        )
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        let limit = Duration::from_millis(self.ms.unwrap_or(5_000));
        let looks = self.appears.is_some() || self.gone.is_some();
        // A resposta já diz o que há na tela.
        if looks && !context.host().may_send_ui_tree() {
            return Err(ToolError::SharingDisabled);
        }
        if let Some(pattern) = &self.appears {
            if find(context, pattern)?.is_some() {
                return Ok(Outcome::read("o elemento já estava na tela".into()));
            }
            return poll(context, limit, || {
                let found = find(context, pattern)?;
                Ok(found.map(|element| Evidence::ElementAppeared { element }))
            });
        }
        if let Some(pattern) = &self.gone {
            let before = find(context, pattern)?;
            return poll(context, limit, || {
                let gone = find(context, pattern)?.is_none();
                let evidence = match before {
                    Some(element) => Evidence::ElementDisappeared { element },
                    None => Evidence::NoChange,
                };
                Ok(gone.then_some(evidence))
            });
        }
        context.pause_for(limit)?;
        Ok(Outcome::changed())
    }
}

/// Primeiro elemento cujo nome contém uma das alternativas de `a|b`.
fn find(context: &ToolContext<'_>, pattern: &str) -> Result<Option<ElementId>, ToolError> {
    let wanted: Vec<String> = pattern
        .split('|')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    let tree = context.read_tree()?;
    let found = tree.nodes.iter().find(|node| {
        let name = node.name.to_lowercase();
        wanted.iter().any(|p| name.contains(p))
    });
    Ok(found.map(|node| node.id))
}

/// Repete `check` até dar resultado ou o tempo acabar.
fn poll(
    context: &ToolContext<'_>,
    limit: Duration,
    mut check: impl FnMut() -> Result<Option<Evidence>, ToolError>,
) -> Result<Outcome, ToolError> {
    let mut waited = Duration::ZERO;
    loop {
        context.check_cancelled()?;
        if let Some(evidence) = check()? {
            return Ok(Outcome::seen(evidence));
        }
        if waited >= limit {
            return Err(ToolError::TimedOut);
        }
        waited += context.pause_step();
    }
}

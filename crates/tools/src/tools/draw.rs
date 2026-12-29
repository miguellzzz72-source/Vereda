use serde::Deserialize;
use std::cell::Cell;
use vereda_domain::{Point, ToolName};
use vereda_platform::{InputAction, MouseButton, PlatformError};

use crate::args::{PointArg, require};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Draw {
    strokes: Vec<Vec<PointArg>>,
}

impl ToolHandler for Draw {
    const TOOL: ToolName = ToolName::Draw;

    fn validate(&self) -> Result<(), &'static str> {
        require((1..=64).contains(&self.strokes.len()), "de 1 a 64 traços")?;
        let sizes = self.strokes.iter().map(Vec::len);
        require(
            sizes.clone().all(|n| n >= 2),
            "cada traço precisa de 2 pontos ou mais",
        )?;
        require(sizes.sum::<usize>() <= 2_048, "no máximo 2048 pontos")
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        // Confere todos os pontos antes do primeiro toque.
        let checked: Vec<Vec<Point>> = self
            .strokes
            .iter()
            .map(|s| s.iter().map(|&p| context.inside_window(p.into())).collect())
            .collect::<Result<_, _>>()?;
        refuse_protected(context, &checked)?;
        checked
            .iter()
            .try_for_each(|points| stroke(context, points))?;
        Ok(Outcome::changed())
    }
}

/// Um traço: aperta, percorre e solta onde parou, mesmo que algo falhe no meio.
fn stroke(context: &ToolContext<'_>, points: &[Point]) -> Result<(), ToolError> {
    let Some((&first, rest)) = points.split_first() else {
        return Ok(());
    };
    let button = MouseButton::Left;
    let reached = Cell::new(first);
    let up = || InputAction::ButtonUp {
        at: reached.get(),
        button,
    };
    context.hold(&InputAction::ButtonDown { at: first, button }, &up, || {
        rest.iter().try_for_each(|&to| {
            context.send(&InputAction::MovePointer { to })?;
            reached.set(to);
            Ok(())
        })
    })
}

/// Um traço que começa num texto selecionado o arrastaria até a senha.
fn refuse_protected(context: &ToolContext<'_>, strokes: &[Vec<Point>]) -> Result<(), ToolError> {
    let tree = context.read_tree()?;
    let touched = tree.nodes.iter().filter(|n| n.state.protected).any(|n| {
        let mut points = strokes.iter().flatten();
        points.any(|p| n.bounds.contains(*p))
    });
    (!touched)
        .then_some(())
        .ok_or(PlatformError::ProtectedField.into())
}

use serde::Deserialize;
use vereda_domain::{Point, Rect, ToolName};
use vereda_platform::CaptureTarget;

use crate::args::require;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CaptureRegion {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl ToolHandler for CaptureRegion {
    const TOOL: ToolName = ToolName::CaptureRegion;

    fn validate(&self) -> Result<(), &'static str> {
        let size = 1..=4_096;
        require(
            size.contains(&self.width) && size.contains(&self.height),
            "lados de 1 a 4096",
        )
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        let region = Rect::new(self.x, self.y, self.width, self.height);
        // Os dois cantos dentro da janela-alvo.
        let edge = |start: i32, size: u32| {
            start.saturating_add(i32::try_from(size - 1).unwrap_or(i32::MAX))
        };
        context.inside_window(Point {
            x: self.x,
            y: self.y,
        })?;
        context.inside_window(Point {
            x: edge(self.x, self.width),
            y: edge(self.y, self.height),
        })?;
        super::capture(context, CaptureTarget::Region(region))
    }
}

use serde::Deserialize;
use vereda_domain::{Evidence, RiskTier, ToolName, WindowId};
use vereda_platform::WindowOp;

use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ControlWindow {
    action: Op,
    /// Sem valor, a janela-alvo.
    window: Option<u64>,
}

impl ToolHandler for ControlWindow {
    const TOOL: ToolName = ToolName::ControlWindow;

    /// Fechar pode perder trabalho não salvo.
    fn escalation(&self) -> Option<RiskTier> {
        matches!(self.action, Op::Close).then_some(RiskTier::Consequential)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        // Só a janela para a qual a ação foi autorizada. O número sozinho pode ter
        // sido reaproveitado pelo sistema, então `window` serve só de conferência.
        let identity = context.window().identity.clone();
        if self.window.is_some_and(|id| WindowId(id) != identity.id) {
            return Err(ToolError::WindowChanged);
        }
        let op = match self.action {
            Op::Focus => {
                context.effect(|p| p.focus_window(&identity))?;
                let front = context.platform().foreground_window()?;
                let focused = front.is_some_and(|w| w.identity.is_same_window(&identity));
                return Ok(if focused {
                    Outcome::seen(Evidence::WindowFocused {
                        window: identity.id,
                    })
                } else {
                    Outcome::unverified("a janela não ficou na frente")
                });
            }
            Op::Minimize => WindowOp::Minimize,
            Op::Maximize => WindowOp::Maximize,
            Op::Restore => WindowOp::Restore,
            Op::Close => WindowOp::Close,
        };
        context.effect(|p| p.control_window(&identity, op))?;
        Ok(Outcome::changed())
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Op {
    Focus,
    Minimize,
    Maximize,
    Restore,
    Close,
}

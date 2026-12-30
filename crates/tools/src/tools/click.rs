use serde::Deserialize;
use vereda_domain::{Capability, ElementAction, ElementId, Role, ToolName, UiNode};
use vereda_platform::{InputAction, MouseButton};

use crate::args::{Button, ElementRef, PointArg, exactly_one, require};
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Click {
    on: Option<ElementRef>,
    at: Option<PointArg>,
    #[serde(default)]
    button: Button,
    #[serde(default = "one")]
    count: u8,
}

impl ToolHandler for Click {
    const TOOL: ToolName = ToolName::Click;

    fn validate(&self) -> Result<(), &'static str> {
        exactly_one(self.on, self.at)?;
        require((1..=3).contains(&self.count), "count vai de 1 a 3")
    }

    fn element(&self) -> Option<ElementId> {
        self.on.map(|e| e.0)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        let button = MouseButton::from(self.button);
        if let Some(element) = self.on {
            let node = context.node(element.0)?;
            let plain = button == MouseButton::Left && self.count == 1;
            if let Some(action) = without_pointer(node).filter(|_| plain) {
                let handle = context.handle(element.0)?;
                context.effect(|p| p.invoke(&handle, &action))?;
                return Ok(Outcome::changed());
            }
        }
        let at = context.resolve(self.element(), self.at.map(Into::into))?;
        context.send(&InputAction::Click {
            at,
            button,
            count: self.count,
        })?;
        Ok(Outcome::changed())
    }
}

/// O que faz o mesmo que um clique neste elemento, sem tomar o ponteiro da pessoa.
///
/// Num item de lista não há garantia: escolher pode só marcar, e clicar, abrir.
fn without_pointer(node: &UiNode) -> Option<ElementAction> {
    let can = |capability| node.capabilities.contains(&capability);
    if can(Capability::Press) {
        return Some(ElementAction::Press);
    }
    match node.role {
        Role::CheckBox if can(Capability::Toggle) => node
            .state
            .checked
            .map(|checked| ElementAction::SetToggle(!checked)),
        Role::RadioButton | Role::Tab if can(Capability::Select) => Some(ElementAction::Select),
        _ => None,
    }
}

fn one() -> u8 {
    1
}

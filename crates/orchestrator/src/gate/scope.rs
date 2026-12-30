//! Até onde um modo vai. É o gate que cumpre: o modelo pode pedir o que quiser.

use vereda_domain::ToolName;

/// As ferramentas que existem para uma sessão e as que sempre perguntam. Só aperta: o que a
/// política já pergunta continua sendo perguntado.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scope {
    /// Sem valor, todas.
    tools: Option<&'static [ToolName]>,
    asks: &'static [ToolName],
}

impl Scope {
    pub const fn only(tools: &'static [ToolName], asks: &'static [ToolName]) -> Self {
        Self {
            tools: Some(tools),
            asks,
        }
    }

    pub fn has(&self, tool: ToolName) -> bool {
        self.tools.is_none_or(|tools| tools.contains(&tool))
    }

    pub fn asks(&self, tool: ToolName) -> bool {
        self.asks.contains(&tool)
    }
}

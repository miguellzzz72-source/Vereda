//! Um passo como o modelo o pediu, antes de os argumentos virarem tipos.

use std::fmt;

use crate::tool::ToolName;

/// Ferramenta conhecida e o texto JSON (um objeto) dos argumentos.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct RawStep {
    pub tool: ToolName,
    pub args: String,
}

impl fmt::Debug for RawStep {
    /// Os argumentos podem ter texto do usuário: só o tamanho aparece.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RawStep({}, <{} bytes>)",
            self.tool.as_str(),
            self.args.len()
        )
    }
}

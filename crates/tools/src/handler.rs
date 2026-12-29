//! Do passo cru do modelo a uma chamada tipada.

use std::fmt;

use serde::de::DeserializeOwned;
use vereda_domain::{ElementId, Hotkey, RawStep, RiskTier, ToolName};

use crate::context::ToolContext;
use crate::error::ToolError;
use crate::observed::{ObservedAction, Outcome};
use crate::tools::REGISTRY;

/// Uma ferramenta: o tipo são os próprios argumentos.
pub trait ToolHandler: DeserializeOwned + Send + Sync + 'static {
    const TOOL: ToolName;

    /// Faixas e combinações que o `serde` não expressa.
    fn validate(&self) -> Result<(), &'static str> {
        Ok(())
    }

    /// Risco que só os argumentos revelam. Só pode subir o nível da política.
    fn escalation(&self) -> Option<RiskTier> {
        None
    }

    fn element(&self) -> Option<ElementId> {
        None
    }

    fn hotkey(&self) -> Option<Hotkey> {
        None
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError>;
}

pub(crate) trait Tool: Send + Sync {
    fn name(&self) -> ToolName;
    fn escalation(&self) -> Option<RiskTier>;
    fn element(&self) -> Option<ElementId>;
    fn hotkey(&self) -> Option<Hotkey>;
    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError>;
}

impl<T: ToolHandler> Tool for T {
    fn name(&self) -> ToolName {
        T::TOOL
    }

    fn escalation(&self) -> Option<RiskTier> {
        ToolHandler::escalation(self)
    }

    fn element(&self) -> Option<ElementId> {
        ToolHandler::element(self)
    }

    fn hotkey(&self) -> Option<Hotkey> {
        ToolHandler::hotkey(self)
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        ToolHandler::run(self, context)
    }
}

pub(crate) type Decoder = fn(&str) -> Result<Box<dyn Tool>, String>;

pub(crate) const fn entry<T: ToolHandler>() -> (ToolName, Decoder) {
    (T::TOOL, decode::<T>)
}

fn decode<T: ToolHandler>(json: &str) -> Result<Box<dyn Tool>, String> {
    // O `serde` também aceitaria uma lista como campos em ordem. Aqui, não.
    if !json.trim_start().starts_with('{') {
        return Err("os argumentos precisam ser um objeto".into());
    }
    let tool: T = serde_json::from_str(json).map_err(|e| describe(&e))?;
    tool.validate()?;
    Ok(Box::new(tool))
}

/// Sem repetir o que veio do modelo: pode ter texto do usuário. Só saem os nomes
/// de campo que a própria ferramenta declara.
fn describe(error: &serde_json::Error) -> String {
    let message = error.to_string();
    if message.starts_with("unknown field") {
        // Depois da última ocorrência só há nomes declarados.
        let expected = message.rsplit_once(", expected ").map(|(_, names)| names);
        let expected = expected.unwrap_or("nenhum campo");
        return format!("campo desconhecido; esperado: {expected}");
    }
    let names_declared_field = ["duplicate field", "missing field"]
        .iter()
        .any(|prefix| message.starts_with(prefix));
    if names_declared_field {
        message
    } else {
        format!("valor inválido (coluna {})", error.column())
    }
}

/// Um passo com argumentos já conferidos.
pub struct ToolCall(Box<dyn Tool>);

impl fmt::Debug for ToolCall {
    /// Os argumentos podem ter texto do usuário: só a ferramenta aparece.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ToolCall({})", self.tool().as_str())
    }
}

impl ToolCall {
    pub fn parse(step: &RawStep) -> Result<Self, ToolError> {
        let (_, decoder) = REGISTRY
            .iter()
            .find(|(name, _)| *name == step.tool)
            .ok_or(ToolError::Unsupported)?;
        decoder(&step.args)
            .map(Self)
            .map_err(|detail| ToolError::InvalidArgs {
                tool: step.tool,
                detail,
            })
    }

    pub fn tool(&self) -> ToolName {
        self.0.name()
    }

    pub fn escalation(&self) -> Option<RiskTier> {
        self.0.escalation()
    }

    pub fn element(&self) -> Option<ElementId> {
        self.0.element()
    }

    pub fn hotkey(&self) -> Option<Hotkey> {
        self.0.hotkey()
    }

    /// Executa. Só o gate do orchestrator deve chamar isto.
    pub fn execute(&self, context: &ToolContext<'_>) -> ObservedAction {
        let result = context.check_cancelled().and_then(|()| self.0.run(context));
        ObservedAction::from_result(self.tool(), context, result)
    }
}

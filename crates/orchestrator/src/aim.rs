//! Do passo do modelo ao alvo que o gate confere.

use serde::Deserialize;
use vereda_domain::{ElementHandle, Point, RawStep, RiskTier, ToolName, UiSnapshot};
use vereda_policy::{ActionArgs, CallDetails, Place, TargetMismatch, TargetSpec};
use vereda_tools::{ToolCall, ToolError};

use crate::observe::View;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum AimError {
    #[error(transparent)]
    Tool(#[from] ToolError),
    #[error("argumentos inválidos")]
    Arguments,
    #[error("não há leitura da janela da frente em que se apoiar")]
    NoScreen,
    #[error("nenhuma janela aberta tem esse número")]
    NoSuchWindow,
    #[error("{0}")]
    Changed(TargetMismatch),
}

/// Um passo do modelo já conferido.
#[derive(Debug, Clone)]
pub(crate) struct Prepared {
    pub(crate) tool: ToolName,
    pub(crate) args: ActionArgs,
    pub(crate) hint: Option<RiskTier>,
    details: CallDetails,
}

impl Prepared {
    pub(crate) fn from_step(step: &RawStep) -> Result<Self, AimError> {
        let call = ToolCall::parse(step)?;
        let args = ActionArgs::parse(&step.args).map_err(|_| AimError::Arguments)?;
        let details = CallDetails::read(step.tool, &args).map_err(|_| AimError::Arguments)?;
        Ok(Self {
            tool: step.tool,
            args,
            hint: call.escalation(),
            details,
        })
    }

    /// O que a imagem pedida mostra e em que ponto da tela ela começa. A tela inteira
    /// pode começar em outro monitor, então dela não se sabe.
    pub(crate) fn picture_of(&self, now: &View) -> (&'static str, Option<Point>) {
        #[derive(Deserialize)]
        struct Capture {
            scope: Option<String>,
            x: Option<i32>,
            y: Option<i32>,
        }
        let capture = serde_json::from_str::<Capture>(self.args.canonical()).ok();
        match capture {
            Some(Capture {
                x: Some(x),
                y: Some(y),
                ..
            }) => ("Região pedida", Some(Point { x, y })),
            Some(Capture { scope, .. }) if scope.as_deref() != Some("screen") => {
                let corner = now.front.as_ref().map(|w| Point {
                    x: w.bounds.x,
                    y: w.bounds.y,
                });
                ("Janela da frente", corner)
            }
            _ => ("Tela inteira", None),
        }
    }

    /// O alvo na tela que o modelo viu, trazido para a de agora. Falha se o que ele
    /// escolheu mudou.
    pub(crate) fn aim(&self, seen: &View, now: &View) -> Result<TargetSpec, AimError> {
        let spec = self.planned(seen)?;
        let (Some(_), Some(before)) = (spec.generation(), &seen.snapshot) else {
            return Ok(spec);
        };
        let after = now.snapshot.as_ref().ok_or(AimError::NoScreen)?;
        let is_same = before.generation == after.generation
            && before
                .window
                .identity
                .is_same_window(&after.window.identity);
        if is_same {
            return Ok(spec);
        }
        // O gate confere o começo de um arrasto; o resto do caminho precisa ser o
        // mesmo que o modelo viu também.
        for place in &self.details.path {
            at(*place, before)
                .carry_to(before, after)
                .map_err(AimError::Changed)?;
        }
        spec.carry_to(before, after).map_err(AimError::Changed)
    }

    /// O alvo como o modelo o escolheu, sem olhar a tela de agora.
    pub(crate) fn planned(&self, seen: &View) -> Result<TargetSpec, AimError> {
        let snapshot = || seen.snapshot.as_ref().ok_or(AimError::NoScreen);
        if let Some(place) = self.details.place {
            return Ok(at(place, snapshot()?));
        }
        let front = || {
            let front = seen.front.as_ref();
            front.map(|w| w.identity.clone())
        };
        let focus = || {
            let snapshot = snapshot()?;
            Ok(TargetSpec::Focus {
                window: snapshot.window.identity.clone(),
                generation: snapshot.generation,
            })
        };
        match self.tool {
            ToolName::TypeText | ToolName::PressKeys | ToolName::HoldKey => focus(),
            ToolName::WriteClipboard | ToolName::CopyFiles if self.details.pastes => focus(),
            ToolName::ControlWindow => {
                let named = self.details.window.map(|id| {
                    let found = seen.windows.iter().find(|w| w.identity.id == id);
                    found.map(|w| w.identity.clone())
                });
                let window = named.unwrap_or_else(front);
                let window = window.ok_or(AimError::NoSuchWindow)?;
                Ok(TargetSpec::Window { window })
            }
            ToolName::Scroll | ToolName::Chess => {
                let window = front().ok_or(AimError::NoScreen)?;
                Ok(TargetSpec::Window { window })
            }
            ToolName::Inspect | ToolName::CaptureRegion => {
                Ok(front().map_or(TargetSpec::Desktop, |window| TargetSpec::Window { window }))
            }
            ToolName::Click
            | ToolName::SetToggle
            | ToolName::SelectOption
            | ToolName::Drag
            | ToolName::Draw => Err(AimError::Arguments),
            ToolName::WriteClipboard
            | ToolName::CopyFiles
            | ToolName::ReadClipboard
            | ToolName::LaunchApp
            | ToolName::OpenUrl
            | ToolName::OpenPath
            | ToolName::ListFiles
            | ToolName::ListWindows
            | ToolName::ListTabs
            | ToolName::FocusTab
            | ToolName::CaptureScreen
            | ToolName::Wait
            | ToolName::Finish => Ok(TargetSpec::Desktop),
        }
    }
}

fn at(place: Place, snapshot: &UiSnapshot) -> TargetSpec {
    let window = snapshot.window.identity.clone();
    match place {
        Place::Element(id) => TargetSpec::Element {
            handle: ElementHandle {
                window: window.id,
                generation: snapshot.generation,
                id,
            },
            window,
        },
        Place::Point(at) => TargetSpec::Point {
            window,
            generation: snapshot.generation,
            at,
        },
    }
}

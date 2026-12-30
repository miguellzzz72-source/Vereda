//! Tipos puros do Vereda. Nada aqui faz IO nem conhece o sistema operacional.

mod event;
mod exclusion;
mod hotkey;
mod ids;
mod model;
mod secret;
mod step;
mod tool;
mod ui;
mod web;

pub use event::{Delivery, Evidence, RunEvent, RunOutcome, RunPhase, TargetRef, TraceRecord};
pub use exclusion::Exclusions;
pub use hotkey::{Hotkey, HotkeyError, Key, Modifier, Modifiers};
pub use ids::{
    ActionKey, CancelGeneration, ElementId, IntentGeneration, PlanRevision, RunId,
    SnapshotGeneration, WindowId,
};
pub use model::{Effort, ModelId, ModelIdError, ProviderErrorKind, ProviderKind};
pub use secret::{SecretId, SecretIdError, SecretStore, SecretStoreError, SecretString, TypedText};
pub use step::RawStep;
pub use tool::{RiskTier, ToolName, UnknownTool};
pub use ui::{
    Capability, ElementAction, ElementHandle, ElementState, Point, Rect, Role, UiNode, UiSnapshot,
    WindowIdentity, WindowInfo,
};
pub use web::{WebUrl, WebUrlError};

//! Tipos puros do Vereda. Nada aqui faz IO nem conhece o sistema operacional.

mod event;
mod exclusion;
mod hotkey;
mod ids;
mod model;
mod secret;
mod tool;
mod ui;
mod web;

pub use event::{Delivery, Evidence, RunEvent, RunOutcome, RunPhase, TargetRef, TraceRecord};
pub use exclusion::Exclusions;
pub use hotkey::{Hotkey, HotkeyError, Key, Modifier, Modifiers};
pub use ids::{ActionKey, ElementId, PlanRevision, RunId, SnapshotGeneration, WindowId};
pub use model::{ModelId, ModelIdError, ProviderErrorKind, ProviderKind};
pub use secret::{SecretId, SecretIdError, SecretStore, SecretStoreError, SecretString, TypedText};
pub use tool::{RiskTier, ToolName, UnknownTool};
pub use ui::{
    Capability, ElementAction, ElementHandle, ElementState, Point, Rect, Role, UiNode, UiSnapshot,
    WindowIdentity, WindowInfo,
};
pub use web::{WebUrl, WebUrlError};

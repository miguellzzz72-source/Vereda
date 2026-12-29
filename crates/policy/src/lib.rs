//! Classificação de risco e autorização de ações.
//!
//! Tudo aqui falha fechado: informação ausente ou ilegível exige autorização.

mod args;
mod call;
mod classify;
mod consent;
mod label;
mod places;
mod rules;
mod submit;
mod surroundings;
mod target;
mod tier;

pub use args::{ActionArgs, ActionFingerprint, ArgsError};
pub use call::{CallDetails, ClickButton, Place, WindowOperation};
pub use classify::{ActionContext, Assessment, ClipboardState, RiskReason, classify};
pub use consent::{
    APPROVAL_LIFETIME, Authorization, AuthorizationMismatch, ConsentAuthority, ConsentRequest,
    ConsentSerial, ConsentVerifier, ForeignRequest, consent_channel,
};
pub use rules::{RuleError, RuleSet};
pub use target::{
    LiveDesktop, TargetMismatch, TargetSpec, VerifiedTarget, find_element, focused_node, node_at,
};
pub use tier::baseline_tier;

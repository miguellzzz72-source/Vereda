//! Fronteira do Vereda com o sistema operacional.
//!
//! A lógica de negócio só conhece os traits daqui. Cada sistema tem seu backend,
//! e [`fake`] permite testar tudo sem tocar na área de trabalho. O app sempre
//! usa o backend através de [`Shielded`].

mod error;
pub mod fake;
mod input;
mod shielded;
mod traits;

pub use error::PlatformError;
pub use input::{
    CaptureTarget, Frame, HeldKey, InputAction, LaunchTarget, MouseButton, Permission,
    PermissionReport,
};
pub use shielded::Shielded;
pub use traits::{
    Accessibility, Clipboard, DesktopPlatform, InputSynth, Launcher, Permissions, Screen,
    WindowManager,
};
pub use vereda_domain::TypedText;

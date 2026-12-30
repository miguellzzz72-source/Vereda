//! Fronteira do Vereda com o sistema operacional.
//!
//! A lógica de negócio só conhece os traits daqui. Cada sistema tem seu backend,
//! e [`fake`] permite testar tudo sem tocar na área de trabalho. O app sempre
//! usa o backend através de [`Shielded`].

mod desktop;
mod error;
pub mod fake;
mod input;
mod loan;
pub mod reading;
mod shielded;
mod traits;

pub use desktop::{
    BrowserTab, ClipboardContent, FOLDER_EXAMPLE, FileEntry, WindowOp, is_network_path,
};
pub use error::PlatformError;
pub use input::{
    CaptureTarget, Frame, HeldKey, InputAction, LaunchTarget, MouseButton, Permission,
    PermissionReport,
};
pub use loan::Loan;
pub use shielded::Shielded;
pub use traits::{
    Accessibility, Clipboard, DesktopPlatform, Files, InputSynth, Launcher, Permissions, Screen,
    Tabs, WindowManager,
};
pub use vereda_domain::TypedText;

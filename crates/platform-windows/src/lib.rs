//! Backend do Windows.
//!
//! O app usa [`WindowsDesktop`] sempre através de `vereda_platform::Shielded`:
//! aqui ficam só as conferências que dependem do sistema.
//!
//! # Threads e COM
//!
//! Nenhum objeto COM sai da thread que o criou. A automação roda numa thread
//! própria (`uia`); chamadas que podem travar por causa de outro programa rodam em
//! threads curtas com prazo (`bounded`). Entre threads só passam dados comuns, por
//! isso os tipos são `Send + Sync` sem nenhum `unsafe impl`.

#![cfg(windows)]

mod bounded;
mod capture;
mod clipboard;
mod confirm;
mod desktop;
mod dpi;
mod failure;
mod files;
mod geometry;
mod input;
mod launch;
mod layer;
mod paths;
mod permissions;
mod process;
mod secrets;
mod uia;
mod window;

pub use confirm::confirm;
pub use desktop::WindowsDesktop;
pub use input::INPUT_TAG;
pub use layer::{Part, clear_glass, make_layer, shape_layer};
pub use secrets::CredentialStore;

//! Backend do Linux, para sessões X11.
//!
//! Uma sessão Wayland não deixa um programa ver nem controlar as janelas dos outros, e
//! pelo XWayland só apareceria parte delas. Por isso [`LinuxDesktop::new`] recusa, em vez
//! de funcionar pela metade.
//!
//! Tudo aqui é Rust seguro: o X11 e o D-Bus são falados pelo soquete, sem bibliotecas do
//! sistema. Os módulos de dados compilam e são testados em qualquer sistema.

#![forbid(unsafe_code)]
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

mod a11y;
mod entries;
mod keysyms;
mod mounts;
mod offers;
mod shape;

#[cfg(target_os = "linux")]
mod atspi;
#[cfg(target_os = "linux")]
mod capture;
#[cfg(target_os = "linux")]
mod clipboard;
#[cfg(target_os = "linux")]
mod desktop;
#[cfg(target_os = "linux")]
mod dialog;
#[cfg(target_os = "linux")]
mod display;
#[cfg(target_os = "linux")]
mod files;
#[cfg(target_os = "linux")]
mod input;
#[cfg(target_os = "linux")]
mod launch;
#[cfg(target_os = "linux")]
mod layer;
#[cfg(target_os = "linux")]
mod secrets;
#[cfg(target_os = "linux")]
mod window;

#[cfg(target_os = "linux")]
pub use desktop::LinuxDesktop;
#[cfg(target_os = "linux")]
pub use dialog::confirm;
#[cfg(target_os = "linux")]
pub use layer::shape_layer;
#[cfg(target_os = "linux")]
pub use secrets::SecretService;
pub use shape::Part;

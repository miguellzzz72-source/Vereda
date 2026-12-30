//! O backend do sistema, sempre protegido.

use std::sync::Arc;

use vereda_domain::{Exclusions, SecretStore};
use vereda_platform::{DesktopPlatform, Shielded};

/// A área de trabalho real atrás de `Shielded`; `only_app` restringe a um programa.
pub fn open(
    exclusions: Exclusions,
    only_app: Option<&str>,
) -> Result<Arc<dyn DesktopPlatform>, String> {
    let shielded = Shielded::new(backend(&exclusions)?, exclusions);
    Ok(match only_app {
        Some(app) => Arc::new(shielded.confined_to(app)),
        None => Arc::new(shielded),
    })
}

#[cfg(windows)]
fn backend(exclusions: &Exclusions) -> Result<vereda_platform_windows::WindowsDesktop, String> {
    Ok(vereda_platform_windows::WindowsDesktop::new(
        exclusions.clone(),
    ))
}

#[cfg(target_os = "linux")]
fn backend(exclusions: &Exclusions) -> Result<vereda_platform_linux::LinuxDesktop, String> {
    vereda_platform_linux::LinuxDesktop::new(exclusions.clone()).map_err(|e| e.to_string())
}

/// O cofre de segredos do sistema.
pub fn secrets() -> Arc<dyn SecretStore> {
    #[cfg(windows)]
    let store = vereda_platform_windows::CredentialStore::default();
    #[cfg(target_os = "linux")]
    let store = vereda_platform_linux::SecretService;
    Arc::new(store)
}

/// Pergunta à pessoa em uma janela do sistema. `false` se ela negar.
pub fn confirm(question: &str) -> bool {
    #[cfg(windows)]
    use vereda_platform_windows::confirm as ask;

    #[cfg(target_os = "linux")]
    use vereda_platform_linux::confirm as ask;

    ask("Vereda", question)
}

/// Traz para a frente a janela do programa pedido.
pub fn focus_app(platform: &dyn DesktopPlatform, app: &str) -> Result<(), String> {
    let wanted = Exclusions::empty().with_app(app);
    let windows = platform.windows().map_err(|e| e.to_string())?;
    // Um programa pode ter janelas auxiliares, sem título (modificadores de
    // aparência criam barras próprias): vale a titulada e maior.
    let target = windows
        .iter()
        .filter(|w| !w.minimized && wanted.matches(&w.identity.process_name))
        .max_by_key(|w| {
            let area = u64::from(w.bounds.width) * u64::from(w.bounds.height);
            (!w.title.trim().is_empty(), area)
        })
        .ok_or_else(|| format!("nenhuma janela de {app} está aberta"))?;
    platform
        .focus_window(&target.identity)
        .map_err(|e| format!("não consegui focar {app}: {e}"))
}

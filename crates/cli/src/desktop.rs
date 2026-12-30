//! O backend do sistema, sempre protegido.

use std::sync::Arc;

use vereda_domain::{Exclusions, SecretStore};
use vereda_platform::{DesktopPlatform, Shielded};

/// A área de trabalho real atrás de `Shielded`; `only_app` restringe a um programa.
#[cfg(windows)]
pub fn open(
    exclusions: Exclusions,
    only_app: Option<&str>,
) -> Result<Arc<dyn DesktopPlatform>, String> {
    use vereda_platform_windows::WindowsDesktop;

    let backend = WindowsDesktop::new(exclusions.clone());
    let shielded = Shielded::new(backend, exclusions);
    Ok(match only_app {
        Some(app) => Arc::new(shielded.confined_to(app)),
        None => Arc::new(shielded),
    })
}

#[cfg(not(windows))]
pub fn open(_: Exclusions, _: Option<&str>) -> Result<Arc<dyn DesktopPlatform>, String> {
    Err("o backend deste sistema ainda não existe".into())
}

#[cfg(windows)]
pub fn secrets() -> Result<Arc<dyn SecretStore>, String> {
    Ok(Arc::new(vereda_platform_windows::CredentialStore::default()))
}

#[cfg(not(windows))]
pub fn secrets() -> Result<Arc<dyn SecretStore>, String> {
    Err("o cofre de segredos deste sistema ainda não existe".into())
}

/// Pergunta à pessoa em uma janela do sistema. `false` se ela negar.
#[cfg(windows)]
pub fn confirm(question: &str) -> bool {
    vereda_platform_windows::confirm("Vereda", question)
}

#[cfg(not(windows))]
pub fn confirm(_: &str) -> bool {
    false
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

//! O que o Windows deixa o agente fazer agora.

use vereda_platform::PermissionReport;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetUserObjectInformationW, HDESK,
    OpenInputDesktop, UOI_NAME,
};

use crate::launch::registry;

const MICROPHONE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

/// `false` na tela de bloqueio e no pedido de administrador, onde o Windows mostra
/// outra área de trabalho e descarta o que enviamos.
pub(crate) fn desktop_accepts_input() -> bool {
    // SAFETY: pede só leitura; o handle é fechado logo abaixo.
    let desktop = unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) };
    let Ok(desktop) = desktop else { return false };
    let usual = desktop_name(desktop).is_some_and(|name| name.eq_ignore_ascii_case("default"));
    // SAFETY: `desktop` foi aberto acima e não é usado depois.
    let _ = unsafe { CloseDesktop(desktop) };
    usual
}

fn desktop_name(desktop: HDESK) -> Option<String> {
    let mut buffer = [0u16; 64];
    let size = u32::try_from(size_of_val(&buffer)).ok()?;
    // SAFETY: ponteiro e tamanho em bytes descrevem `buffer`.
    unsafe {
        GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(buffer.as_mut_ptr().cast()),
            size,
            None,
        )
    }
    .ok()?;
    let end = buffer.iter().position(|c| *c == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end]))
}

/// As três chaves das configurações de privacidade precisam permitir. Sem resposta
/// clara, a permissão conta como ausente.
fn microphone() -> bool {
    let apps = format!(r"{MICROPHONE}\NonPackaged");
    let places = [
        (HKEY_LOCAL_MACHINE, MICROPHONE),
        (HKEY_CURRENT_USER, MICROPHONE),
        (HKEY_CURRENT_USER, apps.as_str()),
    ];
    places
        .into_iter()
        .all(|(root, key)| registry::text(root, key, "Value").as_deref() == Some("Allow"))
}

pub(crate) fn report(accessibility: bool) -> PermissionReport {
    let desktop = desktop_accepts_input();
    PermissionReport {
        accessibility,
        screen_capture: desktop,
        input: desktop,
        microphone: microphone(),
    }
}

//! Abrir apps, endereços, pastas e arquivos.
//!
//! Nenhuma linha de comando é montada aqui. Primeiro se descobre **o que** seria
//! aberto e se confere esse destino; só depois o item exato vai para o Windows.

mod names;
pub(crate) mod registry;
mod shell;

use std::path::{Path, PathBuf};
use std::time::Duration;

use vereda_domain::Exclusions;
use vereda_platform::{LaunchTarget, PlatformError, is_network_path};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;

use crate::{bounded, paths};
use names::refuse_excluded;
use shell::{App, Com, ItemId};

/// O pedido de administrador segura a chamada enquanto o usuário decide.
const LIMIT: Duration = Duration::from_secs(20);
const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
/// Atalhos que apontam para atalhos.
const MAX_SHORTCUTS: u32 = 4;

/// O destino já conferido.
enum Destination {
    App(App),
    File(PathBuf),
    Url(String),
}

pub(crate) fn launch(target: &LaunchTarget, exclusions: &Exclusions) -> Result<(), PlatformError> {
    let (target, exclusions) = (target.clone(), exclusions.clone());
    bounded::run(LIMIT, move |ticket| {
        let _com = Com::start();
        match resolve(&target, &exclusions)? {
            Destination::App(app) => shell::open_item(&app.item_id()?, None, ticket),
            Destination::Url(url) => shell::open_url(&url, ticket),
            Destination::File(path) => {
                let folder = path.parent().unwrap_or(&path);
                shell::open_item(&ItemId::of_path(&path)?, Some(folder), ticket)
            }
        }
    })
}

/// Só lê. Exige COM iniciado na thread.
fn resolve(target: &LaunchTarget, exclusions: &Exclusions) -> Result<Destination, PlatformError> {
    match target {
        LaunchTarget::App(name) => app(name, exclusions),
        LaunchTarget::Url(url) => web(url.as_str(), exclusions),
        LaunchTarget::Path(path) => file(&paths::exact(path)?, exclusions, MAX_SHORTCUTS),
    }
}

fn web(url: &str, exclusions: &Exclusions) -> Result<Destination, PlatformError> {
    let url = names::safe_url(url)?;
    let scheme = url.split(':').next().unwrap_or_default().to_lowercase();
    refuse_handlers(&scheme, exclusions)?;
    Ok(Destination::Url(url))
}

fn refuse_handlers(key: &str, exclusions: &Exclusions) -> Result<(), PlatformError> {
    let handlers = shell::handlers_of(key);
    refuse_excluded(exclusions, handlers.iter().map(|h| names::file_name(h)))
}

fn app(name: &str, exclusions: &Exclusions) -> Result<Destination, PlatformError> {
    let wanted = names::normalize(name).ok_or(PlatformError::UnsupportedAction)?;
    refuse_excluded(exclusions, [wanted.as_str()])?;
    let mut apps = shell::installed_apps()?;
    let labels = apps.iter().map(|app| (app.name.as_str(), app.id.as_str()));
    let found = names::exact(&wanted, labels)?.map(str::to_owned);
    if let Some(index) = found.and_then(|id| apps.iter().position(|app| app.id == id)) {
        let app = apps.swap_remove(index);
        check_app(&app, exclusions)?;
        return Ok(Destination::App(app));
    }
    let path = accessory(&wanted)
        .or_else(|| registered(&wanted))
        .ok_or(PlatformError::PathNotFound)?;
    file(&path, exclusions, MAX_SHORTCUTS)
}

fn check_app(app: &App, exclusions: &Exclusions) -> Result<(), PlatformError> {
    let target = app.target().unwrap_or_default();
    if is_network_path(Path::new(&target)) {
        return Err(PlatformError::NetworkPath);
    }
    let arguments = names::mentioned(&app.arguments().unwrap_or_default());
    let package = names::package_parts(&app.id);
    let known = [app.name.as_str(), names::file_name(&target)];
    let indirect = arguments.iter().chain(&package).map(String::as_str);
    refuse_excluded(exclusions, known.into_iter().chain(indirect))
}

fn accessory(name: &str) -> Option<PathBuf> {
    let relative = names::accessory(name)?;
    let mut buffer = [0u16; 512];
    // SAFETY: o sistema escreve no máximo o tamanho de `buffer`.
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut buffer)) } as usize;
    let folder = String::from_utf16(buffer.get(..length)?).ok()?;
    (length > 0).then(|| Path::new(&folder).join(relative))
}

/// Programas que se registraram para abrir pelo nome. `name` não tem barras.
fn registered(name: &str) -> Option<PathBuf> {
    let key = format!(r"{APP_PATHS}\{name}.exe");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| registry::text(root, &key, ""))
        .map(|path| PathBuf::from(path.trim().trim_matches('"')))
}

/// Confere o arquivo, o programa que o abre e, num atalho, o destino final.
fn file(path: &Path, exclusions: &Exclusions, depth: u32) -> Result<Destination, PlatformError> {
    let path = paths::local(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let extension = extension.to_lowercase();
    refuse_excluded(exclusions, [&*name])?;
    if path.is_dir() {
        refuse_excluded(exclusions, ["explorer.exe"])?;
        return Ok(Destination::File(path));
    }
    match extension.as_str() {
        "lnk" => {
            check_shortcut(&path, exclusions, depth)?;
        }
        "url" => {
            // Lê o endereço e ignora o resto, que poderia apontar para a rede.
            let contents = std::fs::read(&path).map_err(|e| paths::failure(&e))?;
            let contents = String::from_utf8_lossy(&contents);
            let url = names::internet_shortcut(&contents);
            return web(url.ok_or(PlatformError::UnsupportedAction)?, exclusions);
        }
        "" => {}
        _ => refuse_handlers(&format!(".{extension}"), exclusions)?,
    }
    Ok(Destination::File(path))
}

fn check_shortcut(path: &Path, exclusions: &Exclusions, depth: u32) -> Result<(), PlatformError> {
    let link = shell::read_link(path)?;
    if depth == 0 || link.target.as_os_str().is_empty() {
        // Sem saber qual programa abriria, não dá para dizer que ele é permitido.
        return Err(PlatformError::UnknownProcess);
    }
    let mentioned = names::mentioned(&link.arguments);
    refuse_excluded(exclusions, mentioned.iter().map(String::as_str))?;
    file(&link.target, exclusions, depth - 1).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vereda_domain::WebUrl;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    // Nenhum teste chama `launch`: só `resolve`, que nada abre.

    fn check(target: LaunchTarget) -> Result<Destination, PlatformError> {
        resolve(&target, &Exclusions::default())
    }

    fn refused(target: LaunchTarget) -> PlatformError {
        check(target).err().unwrap()
    }

    fn shortcut(at: &Path, target: &str, arguments: &str) {
        // SAFETY: cria um arquivo `.lnk` numa pasta temporária do teste.
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target)).unwrap();
            link.SetArguments(&HSTRING::from(arguments)).unwrap();
            let file: IPersistFile = link.cast().unwrap();
            file.Save(&HSTRING::from(at.as_os_str()), true).unwrap();
        }
    }

    #[test]
    fn acessorio_e_resolvido_sem_abrir_nada() {
        let _com = Com::start();
        let found = check(LaunchTarget::App("Notepad.exe".into())).unwrap();
        match found {
            Destination::File(path) => {
                assert!(
                    path.to_string_lossy()
                        .to_lowercase()
                        .ends_with("notepad.exe")
                );
            }
            // Em algum idioma, o menu Iniciar pode ter um app com esse nome.
            Destination::App(app) => assert_eq!(app.name.to_lowercase(), "notepad"),
            Destination::Url(_) => panic!("um app não é um endereço"),
        }
    }

    #[test]
    fn app_inexistente_com_caminho_ou_comando_e_recusado() {
        let _com = Com::start();
        for name in ["app que não existe 123", "logoff", "shutdown"] {
            let error = refused(LaunchTarget::App(name.into()));
            assert_eq!(error, PlatformError::PathNotFound, "{name}");
        }
        for name in [r"..\..\cmd", "C:\\Windows\\notepad.exe", "calc\" & x"] {
            let error = refused(LaunchTarget::App(name.into()));
            assert_eq!(error, PlatformError::UnsupportedAction, "{name}");
        }
    }

    #[test]
    fn app_excluido_e_recusado_pelo_nome() {
        let _com = Com::start();
        let error = refused(LaunchTarget::App("KeePass".into()));
        assert!(matches!(error, PlatformError::Excluded { .. }));
    }

    #[test]
    fn navegador_excluido_nao_abre_enderecos() {
        let _com = Com::start();
        let url = LaunchTarget::Url(WebUrl::parse("https://exemplo.com").unwrap());
        assert!(matches!(check(url.clone()), Ok(Destination::Url(_))));
        let handler = shell::handlers_of("https").remove(0);
        let exclusions = Exclusions::empty().with_app(names::file_name(&handler));
        let error = resolve(&url, &exclusions).err().unwrap();
        assert!(matches!(error, PlatformError::Excluded { .. }));
    }

    #[test]
    fn atalho_para_programa_excluido_e_recusado() {
        let _com = Com::start();
        let folder = tempfile::tempdir().unwrap();
        let vault = folder.path().join("KeePass.exe");
        std::fs::write(&vault, "").unwrap();
        let inner = folder.path().join("inocente.lnk");
        shortcut(&inner, vault.to_str().unwrap(), "");
        let error = refused(LaunchTarget::Path(inner.clone()));
        assert!(matches!(error, PlatformError::Excluded { .. }));

        let updater = folder.path().join("Update.exe");
        std::fs::write(&updater, "").unwrap();
        let indirect = folder.path().join("indireto.lnk");
        shortcut(
            &indirect,
            updater.to_str().unwrap(),
            "--processStart Bitwarden.exe",
        );
        let error = refused(LaunchTarget::Path(indirect));
        assert!(matches!(error, PlatformError::Excluded { .. }));
    }

    #[test]
    fn atalho_comum_passa() {
        let _com = Com::start();
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("nota.txt");
        std::fs::write(&note, "x").unwrap();
        let link = folder.path().join("nota.lnk");
        shortcut(&link, note.to_str().unwrap(), "");
        assert!(matches!(
            check(LaunchTarget::Path(link)),
            Ok(Destination::File(_))
        ));
    }

    #[test]
    fn atalho_de_internet_vira_endereco_e_so_web_passa() {
        let _com = Com::start();
        let folder = tempfile::tempdir().unwrap();
        let link = folder.path().join("site.url");
        std::fs::write(&link, "[InternetShortcut]\r\nURL=https://exemplo.com/\r\n").unwrap();
        let found = check(LaunchTarget::Path(link.clone())).unwrap();
        assert!(matches!(found, Destination::Url(url) if url == "https://exemplo.com/"));
        std::fs::write(&link, "[InternetShortcut]\r\nURL=file://srv/a.exe\r\n").unwrap();
        assert_eq!(
            refused(LaunchTarget::Path(link)),
            PlatformError::UnsupportedAction
        );
    }

    #[test]
    fn so_o_caminho_pedido_e_aberto() {
        let _com = Com::start();
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("cmd.exe"), "").unwrap();
        let plain = folder.path().join("cmd");
        assert_eq!(
            refused(LaunchTarget::Path(plain.clone())),
            PlatformError::PathNotFound
        );
        std::fs::create_dir(&plain).unwrap();
        // Pasta `cmd` ao lado de `cmd.exe`: o item do shell é a pasta.
        assert!(
            matches!(check(LaunchTarget::Path(plain.clone())), Ok(Destination::File(p)) if p.is_dir())
        );
        assert!(ItemId::of_path(&plain).is_ok());
        let mut slash = folder.path().join("cmd.exe").into_os_string();
        slash.push("\\");
        let error = refused(LaunchTarget::Path(slash.into()));
        assert_eq!(error, PlatformError::UnsupportedAction);
    }

    #[test]
    fn caminho_de_rede_e_recusado_sem_abrir() {
        let _com = Com::start();
        let share = LaunchTarget::Path(PathBuf::from(r"\\servidor\a.exe"));
        assert_eq!(refused(share), PlatformError::NetworkPath);
    }
}

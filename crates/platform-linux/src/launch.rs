//! Abrir programas, endereços, pastas e arquivos.
//!
//! Nenhuma linha de comando passa por um interpretador. Primeiro se descobre o que seria
//! aberto e se confere esse destino; só depois ele é aberto.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use vereda_domain::Exclusions;
use vereda_platform::{LaunchTarget, PlatformError};

use crate::display::backend;
use crate::entries::{self, Entry, file_name, normalize};
use crate::files;

/// Abrir um destes roda alguma coisa, mesmo sem a permissão de execução.
const RUNNABLE: &[&str] = &["appimage", "deb", "desktop", "jar", "rpm", "run", "sh"];

pub(crate) fn launch(target: &LaunchTarget, exclusions: &Exclusions) -> Result<(), PlatformError> {
    match target {
        LaunchTarget::App(name) => {
            let entry = app(name, exclusions)?;
            let (program, arguments) = entry
                .command
                .split_first()
                .ok_or(PlatformError::PathNotFound)?;
            start(program, arguments)
        }
        LaunchTarget::Url(url) => {
            let scheme = url.as_str().split(':').next().unwrap_or_default();
            refuse_handler(&format!("x-scheme-handler/{scheme}"), exclusions)?;
            start("xdg-open", [url.as_str()])
        }
        LaunchTarget::Path(path) => {
            let path = document(path)?;
            refuse(exclusions, [&*path.to_string_lossy()])?;
            let path = path.as_os_str();
            let kind = ask(
                "xdg-mime",
                [OsStr::new("query"), OsStr::new("filetype"), path],
            );
            // Sem saber qual programa abriria, não dá para dizer que ele é permitido.
            refuse_handler(&kind.ok_or(PlatformError::UnknownProcess)?, exclusions)?;
            start("xdg-open", [path])
        }
    }
}

fn refuse<'a>(
    exclusions: &Exclusions,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<(), PlatformError> {
    let mut names = names.into_iter().map(file_name);
    names
        .find(|name| exclusions.matches(name))
        .map_or(Ok(()), |name| {
            Err(PlatformError::Excluded {
                process: name.to_owned(),
            })
        })
}

fn refuse_entry(entry: &Entry, exclusions: &Exclusions) -> Result<(), PlatformError> {
    let parts = entry.names.iter().chain(&entry.command);
    // `env NOME=valor programa` e `--app=programa` também contam.
    let parts = parts.flat_map(|part| part.split(['=', ',', ' ']));
    refuse(exclusions, parts)
}

/// O programa que abre este tipo de arquivo ou endereço.
fn refuse_handler(kind: &str, exclusions: &Exclusions) -> Result<(), PlatformError> {
    let handler = ask("xdg-mime", ["query", "default", kind]);
    let handler = handler.ok_or(PlatformError::UnknownProcess)?;
    refuse(exclusions, [handler.as_str()])?;
    let file = folders().into_iter().map(|folder| folder.join(&handler));
    let entry = file.filter_map(|file| std::fs::read_to_string(file).ok());
    match entry.filter_map(|text| entries::parse(&text)).next() {
        Some(entry) => refuse_entry(&entry, exclusions),
        None => Ok(()),
    }
}

/// Onde ficam as descrições dos programas, das da pessoa para as do sistema.
fn folders() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let own = own.or_else(|| home.map(|home| home.join(".local/share")));
    let shared = std::env::var_os("XDG_DATA_DIRS");
    let shared = shared.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let all = own.into_iter().chain(std::env::split_paths(&shared));
    all.filter(|folder| folder.is_absolute())
        .map(|folder| folder.join("applications"))
        .collect()
}

/// O programa cujo nome é igual ao pedido: quem autorizou viu esse nome.
fn app(name: &str, exclusions: &Exclusions) -> Result<Entry, PlatformError> {
    let wanted = normalize(name).ok_or(PlatformError::UnsupportedAction)?;
    refuse(exclusions, [wanted.as_str()])?;
    let mut seen = HashSet::new();
    let mut found: Option<Entry> = None;
    for folder in folders() {
        for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let id = file.file_name();
            let is_entry = Path::new(&id).extension().is_some_and(|e| e == "desktop");
            // Um arquivo da pessoa substitui o do sistema com o mesmo nome.
            if !is_entry || !seen.insert(id) {
                continue;
            }
            let text = std::fs::read_to_string(file.path()).unwrap_or_default();
            let Some(entry) = entries::parse(&text) else {
                continue;
            };
            let same = |name: &String| normalize(name).as_ref() == Some(&wanted);
            if !entry.names.iter().any(same) {
                continue;
            }
            if found
                .as_ref()
                .is_some_and(|other| other.command != entry.command)
            {
                return Err(backend("há mais de um app com esse nome"));
            }
            found = Some(entry);
        }
    }
    let entry = found.ok_or(PlatformError::PathNotFound)?;
    refuse_entry(&entry, exclusions)?;
    Ok(entry)
}

/// Uma pasta ou um documento. Programas só abrem pelo nome.
fn document(path: &Path) -> Result<PathBuf, PlatformError> {
    let real = files::local(path)?;
    let info = std::fs::metadata(&real).map_err(|_| PlatformError::PathNotFound)?;
    if info.is_dir() {
        return Ok(real);
    }
    let extension = real.extension().unwrap_or_default().to_string_lossy();
    let runs = info.permissions().mode() & 0o111 != 0
        || RUNNABLE.contains(&extension.to_lowercase().as_str());
    (info.is_file() && !runs)
        .then_some(real)
        .ok_or(PlatformError::UnsupportedAction)
}

fn ask<A: AsRef<OsStr>>(program: &str, arguments: impl IntoIterator<Item = A>) -> Option<String> {
    let output = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (output.status.success() && !text.is_empty()).then(|| text.to_owned())
}

fn start<A: AsRef<OsStr>>(
    program: &str,
    arguments: impl IntoIterator<Item = A>,
) -> Result<(), PlatformError> {
    let child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Fora do nosso grupo: parar o Vereda não fecha o que ele abriu.
        .process_group(0)
        .spawn();
    let mut child = child.map_err(|_| PlatformError::PathNotFound)?;
    // Quem não espera pelo filho o deixa como zumbi.
    std::thread::spawn(move || child.wait());
    Ok(())
}

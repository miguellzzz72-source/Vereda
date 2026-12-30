//! Localiza o programa de verdade de cada CLI.
//!
//! No Windows o npm instala `claude.cmd` e afins, que abririam um `cmd.exe` no meio do
//! caminho, com outras regras para os argumentos e às vezes ajustes do usuário dentro.
//! Só executáveis nativos servem; o nome de um script leva ao que ele instala.

use std::path::{Path, PathBuf};

/// Onde procurar uma CLI, a partir de cada pasta do `PATH`.
#[derive(Debug)]
pub(crate) struct Program {
    pub(crate) name: &'static str,
    /// Executável nativo dentro de `node_modules`, ao lado dos scripts do npm.
    pub(crate) npm: &'static [&'static str],
}

/// Usa o caminho escolhido pelo usuário ou o primeiro achado no `PATH`.
pub(crate) fn find(program: &Program, chosen: Option<&Path>) -> Option<PathBuf> {
    match chosen {
        Some(path) => is_native(path).then(|| path.to_path_buf()),
        None => std::env::var_os("PATH")
            .and_then(|path| search(program, &path))
            .or_else(|| search(program, &std::env::join_paths(usual_folders()).ok()?)),
    }
}

/// Pastas onde os instaladores costumam pôr as CLIs. Um app aberto pelo menu Iniciar
/// não recebe o `PATH` do terminal.
fn usual_folders() -> Vec<PathBuf> {
    let under = |variable: &str, folders: &[&str]| {
        let base = std::env::var_os(variable).map(PathBuf::from);
        let join = |base: PathBuf| folders.iter().map(|f| base.join(f)).collect::<Vec<_>>();
        base.map(join).unwrap_or_default()
    };
    let mut folders = under("APPDATA", &["npm"]);
    folders.extend(under("LOCALAPPDATA", &["Kiro-Cli"]));
    for home in ["USERPROFILE", "HOME"] {
        folders.extend(under(
            home,
            &[".npm-global", ".npm-global/bin", ".local/bin", ".grok/bin"],
        ));
    }
    folders
}

fn search(program: &Program, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let file = format!("{}{}", program.name, std::env::consts::EXE_SUFFIX);
    std::env::split_paths(path)
        // Entradas relativas dependeriam da pasta atual, que pode ser de qualquer um.
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| {
            let modules = dir.join("node_modules");
            std::iter::once(dir.join(&file)).chain(program.npm.iter().map(move |p| modules.join(p)))
        })
        .find(|candidate| is_native(candidate))
}

#[cfg(windows)]
fn is_native(path: &Path) -> bool {
    let is_exe = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    is_exe && path.is_absolute() && path.is_file()
}

#[cfg(unix)]
fn is_native(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let is_script = path.extension().is_some_and(|extension| {
        ["cmd", "bat", "ps1"]
            .iter()
            .any(|script| extension.eq_ignore_ascii_case(script))
    });
    !is_script
        && path.is_absolute()
        && path
            .metadata()
            .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: Program = Program {
        name: "cli",
        npm: &["pacote/bin/cli.exe"],
    };

    #[test]
    fn acha_o_executavel_por_tras_do_script_do_npm() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("cli.cmd"), "script").unwrap();
        let path = std::env::join_paths([Path::new("relativa"), dir.path()]).unwrap();
        assert_eq!(search(&PROGRAM, &path), None);

        let native = dir.path().join("node_modules/pacote/bin/cli.exe");
        std::fs::create_dir_all(native.parent().unwrap()).unwrap();
        std::fs::copy(std::env::current_exe().unwrap(), &native).unwrap();
        let found = search(&PROGRAM, &path).unwrap();
        assert!(found.ends_with("node_modules/pacote/bin/cli.exe"));
    }
}

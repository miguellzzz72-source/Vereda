//! A única parte que muda de um sistema para outro: que instalador serve e como abri-lo.

use std::io;
use std::path::Path;
use std::process::Command;

/// Como termina o nome do instalador deste sistema. `None` onde o app não se atualiza.
pub fn installer_suffix() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some("-setup.exe")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(".dmg")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        // Os outros formatos são atualizados pelo sistema.
        std::env::var_os("APPIMAGE").map(|_| ".AppImage")
    } else {
        None
    }
}

/// Abre o instalador. Se der certo, o app deve encerrar logo em seguida.
pub(crate) fn open(installer: &Path) -> io::Result<()> {
    if cfg!(windows) {
        // Só a barra de progresso, por cima da versão atual, e abre o app no fim.
        Command::new(installer)
            .args(["/P", "/R", "/UPDATE"])
            .spawn()?;
    } else if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open").arg(installer).spawn()?;
    } else {
        let app = std::env::var_os("APPIMAGE").ok_or(io::ErrorKind::Unsupported)?;
        replace(installer, Path::new(&app))?;
        Command::new(app).spawn()?;
    }
    Ok(())
}

/// Troca o arquivo de uma vez, mantendo a permissão de execução.
fn replace(new: &Path, app: &Path) -> io::Result<()> {
    let beside = app.with_extension("novo");
    std::fs::copy(new, &beside)?;
    std::fs::set_permissions(&beside, std::fs::metadata(app)?.permissions())?;
    std::fs::rename(&beside, app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_troca_deixa_so_a_versao_nova() {
        let folder = tempfile::tempdir().unwrap();
        let (new, app) = (folder.path().join("baixado"), folder.path().join("app"));
        std::fs::write(&new, "nova").unwrap();
        std::fs::write(&app, "velha").unwrap();
        replace(&new, &app).unwrap();
        assert_eq!(std::fs::read_to_string(&app).unwrap(), "nova");
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
    }
}

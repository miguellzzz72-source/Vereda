//! Pasta privada e ambiente reduzido em que uma CLI roda.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::ProviderError;

/// O que qualquer CLI precisa para achar a própria conta e chegar à rede. Chaves de API,
/// tokens e variáveis da sessão de uma CLI que esteja rodando o Vereda ficam de fora por
/// não estarem aqui: a lista é do que passa, não do que é barrado.
const ALLOWED: [&str; 34] = [
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "USERNAME",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    // Onde cada CLI guarda a conta, se o usuário tiver mudado o lugar.
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
];

/// Variáveis que só a CLI dona pode receber.
const OWNED: [(&str, &str); 2] = [("CLAUDE_CONFIG_DIR", "claude"), ("CODEX_HOME", "codex")];

/// Pasta privada, apagada no descarte. A CLI roda em `work`, que fica vazia; o que o Vereda
/// precisa passar por arquivo fica fora dela.
#[derive(Debug)]
pub(crate) struct Workspace {
    root: PathBuf,
}

impl Workspace {
    pub(crate) fn create() -> Result<Self, ProviderError> {
        let dir = tempfile::Builder::new()
            .prefix("vereda-")
            .tempdir()
            .map_err(|_| ProviderError::UNKNOWN)?;
        for name in ["work", "tmp"] {
            std::fs::create_dir(dir.path().join(name)).map_err(|_| ProviderError::UNKNOWN)?;
        }
        Ok(Self { root: dir.keep() })
    }

    pub(crate) fn work_dir(&self) -> PathBuf {
        self.root.join("work")
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub(crate) fn write(&self, name: &str, text: &str) -> Result<PathBuf, ProviderError> {
        let path = self.root.join(name);
        let parent = path.parent().unwrap_or(&self.root);
        std::fs::create_dir_all(parent)
            .and_then(|()| std::fs::write(&path, text))
            .map_err(|_| ProviderError::UNKNOWN)?;
        Ok(path)
    }

    /// Ambiente completo do processo filho.
    pub(crate) fn environment(&self, program: &str) -> Vec<(OsString, OsString)> {
        isolated(std::env::vars_os(), program, &self.root)
    }
}

fn isolated(
    inherited: impl Iterator<Item = (OsString, OsString)>,
    program: &str,
    root: &Path,
) -> Vec<(OsString, OsString)> {
    let mut env: Vec<_> = inherited
        .filter(|(name, _)| {
            let same = |other: &str| {
                if cfg!(windows) {
                    name.eq_ignore_ascii_case(other)
                } else {
                    name == other
                }
            };
            let foreign = OWNED
                .iter()
                .any(|(owned, owner)| same(owned) && *owner != program);
            ALLOWED.iter().any(|allowed| same(allowed)) && !foreign
        })
        .collect();
    let temp = root.join("tmp");
    for name in ["TEMP", "TMP", "TMPDIR"] {
        env.push((name.into(), temp.clone().into()));
    }
    env.push(("PATH".into(), system_path()));
    env
}

/// Só as pastas do sistema: sem ferramentas, a CLI não tem o que procurar nas do usuário.
#[cfg(windows)]
fn system_path() -> OsString {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut path = OsString::from(Path::new(&root).join("System32"));
    path.push(";");
    path.push(root);
    path
}

#[cfg(unix)]
fn system_path() -> OsString {
    "/usr/bin:/bin".into()
}

impl Drop for Workspace {
    fn drop(&mut self) {
        // No Windows a pasta fica presa até o processo, já morto, terminar de sair.
        let root = std::mem::take(&mut self.root);
        if std::fs::remove_dir_all(&root).is_ok() {
            return;
        }
        std::thread::spawn(move || {
            for _ in 0..25 {
                std::thread::sleep(Duration::from_millis(200));
                if std::fs::remove_dir_all(&root).is_ok() || !root.exists() {
                    return;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_passa_o_que_esta_na_lista() {
        let inherited = [
            ("USERPROFILE", "u"),
            ("HOME", "h"),
            ("ANTHROPIC_API_KEY", "k"),
            ("ANTHROPIC_BASE_URL", "b"),
            ("OPENAI_API_KEY", "k"),
            ("GITHUB_TOKEN", "t"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_CODE_SESSION_ID", "s"),
            ("CLAUDE_CODE_ENTRYPOINT", "e"),
            ("CLAUDE_CONFIG_DIR", "c"),
            ("CODEX_HOME", "x"),
            ("OPENCODE_CONFIG_CONTENT", "{}"),
            ("NODE_OPTIONS", "--require x"),
            ("LD_PRELOAD", "x"),
            ("PATH", "/do/usuario"),
        ];
        let env = isolated(
            inherited.into_iter().map(|(n, v)| (n.into(), v.into())),
            "claude",
            Path::new("raiz"),
        );
        let mut names: Vec<_> = env.iter().map(|(name, _)| name.to_str().unwrap()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "CLAUDE_CONFIG_DIR",
                "HOME",
                "PATH",
                "TEMP",
                "TMP",
                "TMPDIR",
                "USERPROFILE"
            ]
        );
        assert!(!env.iter().any(|(_, value)| value == "/do/usuario"));
    }
}

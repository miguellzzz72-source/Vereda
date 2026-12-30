//! O reconhecimento do projeto: que provas ele já tem e como deixá-lo pronto para rodar.

use std::path::Path;

use serde_json::Value;

use crate::permit::is_secret_path;

const LARGEST: u64 = 60 * 1024;
const LISTED: usize = 600;

/// O que se sabe do projeto antes de pensar nele.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Survey {
    /// Baixa o que o projeto já declara, sem mudar a trava de versões.
    pub prepare: Vec<String>,
    /// Provas que o próprio projeto oferece.
    pub checks: Vec<String>,
    pub files: Vec<String>,
}

fn read(folder: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(folder.join(name)).ok()
}

/// Os roteiros do `package.json` que conferem alguma coisa e terminam sozinhos.
fn node(folder: &Path, survey: &mut Survey) {
    let Some(package) = read(folder, "package.json") else {
        return;
    };
    let Ok(package) = serde_json::from_str::<Value>(&package) else {
        return;
    };
    let locks = [
        ("package-lock.json", "npm", "npm ci"),
        ("pnpm-lock.yaml", "pnpm", "pnpm install --frozen-lockfile"),
        ("yarn.lock", "yarn", "yarn install --frozen-lockfile"),
        ("bun.lock", "bun", "bun install --frozen-lockfile"),
    ];
    let lock = locks.iter().find(|(file, ..)| folder.join(file).is_file());
    let tool = lock.map_or("npm", |(_, tool, _)| tool);
    survey
        .prepare
        .extend(lock.map(|(.., line)| (*line).to_owned()));
    for name in ["test", "typecheck", "type-check", "lint", "build"] {
        let script = package["scripts"][name].as_str().unwrap_or_default();
        // O `test` que o npm cria de fábrica só reclama que não há testes.
        if !script.is_empty() && !script.contains("no test specified") {
            survey.checks.push(format!("{tool} run {name}"));
        }
    }
}

/// Olha os arquivos que toda ferramenta conhece.
pub fn look(folder: &Path, files: &[String]) -> Survey {
    let mut survey = Survey {
        files: files
            .iter()
            .filter(|name| !is_secret_path(name))
            .take(LISTED)
            .cloned()
            .collect(),
        ..Survey::default()
    };
    node(folder, &mut survey);
    let has = |name: &str| folder.join(name).is_file();
    let mut add = |lines: &[&str]| {
        survey
            .checks
            .extend(lines.iter().map(|line| (*line).to_owned()))
    };
    if has("Cargo.toml") {
        add(&[
            "cargo test --workspace",
            "cargo clippy --workspace --all-targets",
        ]);
    }
    if has("go.mod") {
        add(&["go test ./...", "go vet ./..."]);
    }
    let python = ["pytest.ini", "conftest.py", "tests/conftest.py"]
        .iter()
        .any(|name| has(name));
    if python || read(folder, "pyproject.toml").is_some_and(|text| text.contains("pytest")) {
        add(&["python -m pytest"]);
    }
    if files
        .iter()
        .any(|name| name.ends_with(".sln") || name.ends_with(".csproj"))
    {
        add(&["dotnet test"]);
    }
    survey
}

/// Um arquivo do projeto, para quem planeja. Segredos e arquivos enormes ficam de fora.
pub(crate) fn open(folder: &Path, name: &str, files: &[String]) -> Result<String, &'static str> {
    // Só o que o git listou: um atalho para fora da cópia não é seguido por engano.
    if is_secret_path(name) || !files.iter().any(|known| known == name) {
        return Err("não existe ou não pode ser lido");
    }
    let path = folder.join(name);
    let about = std::fs::symlink_metadata(&path).map_err(|_| "não abriu")?;
    if !about.is_file() || about.len() > LARGEST {
        return Err("grande demais ou não é um arquivo comum");
    }
    std::fs::read_to_string(path).map_err(|_| "não é texto")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acha_as_provas_do_projeto() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write(
            "package.json",
            r#"{"scripts":{"test":"vitest run","lint":"eslint .","dev":"vite"}}"#,
        );
        write("pnpm-lock.yaml", "");
        write("go.mod", "module x");
        let files = ["package.json", ".env", "main.go"].map(String::from);
        let survey = look(dir.path(), &files);
        assert_eq!(survey.prepare, ["pnpm install --frozen-lockfile"]);
        let expected = [
            "pnpm run test",
            "pnpm run lint",
            "go test ./...",
            "go vet ./...",
        ];
        assert_eq!(survey.checks, expected);
        assert_eq!(survey.files, ["package.json", "main.go"]);
        assert!(open(dir.path(), "package.json", &files).is_ok());
        assert!(open(dir.path(), "../x", &files).is_err());
    }
}

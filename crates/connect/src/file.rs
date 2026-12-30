//! Os arquivos de ajustes dos outros programas.

use std::io::{self, Write};
use std::path::Path;

use serde_json::{Map, Value};

use crate::ConnectError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    /// Com ou sem comentários e vírgulas sobrando.
    Json,
    Toml,
}

fn text_of(path: &Path) -> Result<Option<String>, ConnectError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(unreadable(path, error)),
    }
}

fn unreadable(path: &Path, why: impl ToString) -> ConnectError {
    ConnectError::Unreadable {
        path: path.to_owned(),
        why: why.to_string(),
    }
}

/// `None` se o arquivo não existe ou está vazio.
pub(crate) fn read(path: &Path, format: Format) -> Result<Option<Value>, ConnectError> {
    let Some(text) = text_of(path)?.filter(|text| !text.trim().is_empty()) else {
        return Ok(None);
    };
    let parsed = match format {
        Format::Json => serde_json::from_str(&plain(&text)).map_err(|e| unreadable(path, e)),
        Format::Toml => toml::from_str(&text).map_err(|e| unreadable(path, e.message())),
    };
    parsed.map(Some)
}

/// Põe ou tira `name` em `shelf`. Recusa um arquivo com comentários, que se perderiam.
pub(crate) fn put(
    path: &Path,
    shelf: &[&str],
    name: &str,
    entry: Option<Value>,
) -> Result<(), ConnectError> {
    let text = text_of(path)?.unwrap_or_default();
    let mut document = if text.trim().is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_str(&text).map_err(|error| {
            if serde_json::from_str::<Value>(&plain(&text)).is_ok() {
                ConnectError::ByHand(path.to_owned())
            } else {
                unreadable(path, error)
            }
        })?
    };
    let mut at = &mut document;
    for key in shelf {
        let folder = at.as_object_mut();
        let folder = folder.ok_or_else(|| unreadable(path, "formato inesperado"))?;
        at = folder
            .entry(*key)
            .or_insert_with(|| Value::Object(Map::new()));
    }
    let servers = at.as_object_mut();
    let servers = servers.ok_or_else(|| unreadable(path, "formato inesperado"))?;
    match entry {
        Some(entry) => drop(servers.insert(name.to_owned(), entry)),
        None => drop(servers.remove(name)),
    }
    write(path, &format!("{document:#}\n")).map_err(|error| ConnectError::Unwritable {
        path: path.to_owned(),
        why: error.to_string(),
    })
}

/// Troca o arquivo de uma vez: uma queda no meio não deixa um pela metade.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

/// O mesmo JSON sem comentários nem vírgulas antes de um fechamento.
fn plain(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}');
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('"', _) => {
                out.push(c);
                while let Some(inside) = chars.next() {
                    out.push(inside);
                    match inside {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            ('/', Some('/')) => while chars.next_if(|c| *c != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for inside in chars.by_ref() {
                    if last == '*' && inside == '/' {
                        break;
                    }
                    last = inside;
                }
            }
            ('}' | ']', _) => {
                let kept = out.trim_end();
                if let Some(without) = kept.strip_suffix(',') {
                    out.truncate(without.len());
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn comentarios_e_virgulas_somem_so_fora_dos_textos() {
        let text =
            "\u{feff}{ // um\n \"a\": \"x // y, } \\\" /* z\", /* dois\n */ \"b\": [1, 2,], }";
        let value: Value = serde_json::from_str(&plain(text)).unwrap();
        assert_eq!(value, json!({"a": "x // y, } \" /* z", "b": [1, 2]}));
    }

    #[test]
    fn mexe_so_na_propria_entrada() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ajustes.json");
        let before = json!({"tema": "escuro", "mcpServers": {"outro": {"command": "x"}}});
        std::fs::write(&path, before.to_string()).unwrap();
        put(
            &path,
            &["mcpServers"],
            "vereda",
            Some(json!({"command": "v"})),
        )
        .unwrap();
        let now = read(&path, Format::Json).unwrap().unwrap();
        assert_eq!(now["mcpServers"]["vereda"]["command"], "v");
        put(&path, &["mcpServers"], "vereda", None).unwrap();
        assert_eq!(read(&path, Format::Json).unwrap().unwrap(), before);
    }

    #[test]
    fn nao_apaga_comentarios_nem_arquivos_que_nao_entende() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ajustes.json");
        for (text, by_hand) in [("{} // meu", true), ("{", false), ("[]", false)] {
            std::fs::write(&path, text).unwrap();
            let refused = put(&path, &["mcpServers"], "vereda", None).unwrap_err();
            assert_eq!(
                matches!(refused, ConnectError::ByHand(_)),
                by_hand,
                "{text}"
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
    }
}

//! O que se copia, nos formatos que os programas de Linux pedem. Só dados.

use std::path::PathBuf;

/// Formatos de texto, do melhor para o pior.
pub(crate) const TEXT: &[&str] = &["UTF8_STRING", "text/plain;charset=utf-8", "text/plain"];
/// Gerenciadores de senha marcam assim o que copiam.
pub(crate) const SECRET: &str = "x-kde-passwordManagerHint";
const URI_LIST: &str = "text/uri-list";
/// Os gerenciadores de arquivos precisam saber que é cópia, e não recorte.
const COPIED_FILES: &str = "x-special/gnome-copied-files";

/// O mesmo conteúdo em cada formato.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Offer(pub(crate) Vec<(&'static str, Vec<u8>)>);

impl std::fmt::Debug for Offer {
    /// O conteúdo pode ser privado.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(format, _)| format))
            .finish()
    }
}

impl Offer {
    pub(crate) fn text(text: &str) -> Self {
        let bytes = text.as_bytes();
        Self(
            TEXT.iter()
                .map(|format| (*format, bytes.to_vec()))
                .collect(),
        )
    }

    /// `None` se um caminho não é absoluto ou não é texto.
    pub(crate) fn files(paths: &[PathBuf]) -> Option<Self> {
        let addresses: Option<Vec<String>> = paths.iter().map(|path| address(path)).collect();
        let addresses = addresses?;
        let list: String = addresses.iter().map(|a| format!("{a}\r\n")).collect();
        let copied = format!("copy\n{}", addresses.join("\n"));
        Some(Self(vec![
            (URI_LIST, list.into_bytes()),
            (COPIED_FILES, copied.into_bytes()),
        ]))
    }
}

/// `file:///` com tudo o que não é letra, número ou pontuação simples codificado.
fn address(path: &std::path::Path) -> Option<String> {
    let text = path.to_str().filter(|text| text.starts_with('/'))?;
    let mut out = String::from("file://");
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arquivos_viram_enderecos_codificados() {
        let offer = Offer::files(&["/a b/ç.txt".into(), "/c".into()]).unwrap();
        let text = |index: usize| String::from_utf8(offer.0[index].1.clone()).unwrap();
        assert_eq!(text(0), "file:///a%20b/%C3%A7.txt\r\nfile:///c\r\n");
        assert_eq!(text(1), "copy\nfile:///a%20b/%C3%A7.txt\nfile:///c");
        assert_eq!(Offer::files(&["relativo".into()]), None);
    }

    #[test]
    fn debug_nao_mostra_o_conteudo() {
        assert!(!format!("{:?}", Offer::text("segredo")).contains("segredo"));
    }
}

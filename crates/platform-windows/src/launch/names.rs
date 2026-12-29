//! Contas com nomes e endereços de abertura, sem chamar o sistema.

use vereda_domain::Exclusions;
use vereda_platform::PlatformError;

/// Limite do Windows para um endereço (`INTERNET_MAX_URL_LENGTH`).
const MAX_URL: usize = 2083;

/// Acessórios do Windows pelos nomes que o modelo costuma usar, já que o menu
/// Iniciar os mostra traduzidos. Só entram programas que não fazem nada sozinhos:
/// `logoff` ou `shutdown`, por exemplo, ficam de fora.
const ACCESSORIES: &[(&str, &str)] = &[
    ("calc", r"System32\calc.exe"),
    ("calculator", r"System32\calc.exe"),
    ("charmap", r"System32\charmap.exe"),
    ("cmd", r"System32\cmd.exe"),
    ("command prompt", r"System32\cmd.exe"),
    ("control", r"System32\control.exe"),
    ("control panel", r"System32\control.exe"),
    ("explorer", "explorer.exe"),
    ("file explorer", "explorer.exe"),
    ("mspaint", r"System32\mspaint.exe"),
    ("notepad", r"System32\notepad.exe"),
    ("paint", r"System32\mspaint.exe"),
    (
        "powershell",
        r"System32\WindowsPowerShell\v1.0\powershell.exe",
    ),
    ("snippingtool", r"System32\SnippingTool.exe"),
    ("task manager", r"System32\Taskmgr.exe"),
    ("taskmgr", r"System32\Taskmgr.exe"),
];

/// Forma de comparar nomes: minúsculas, sem extensão e com espaços simples.
///
/// `None` para o que não é um nome de app, como um caminho.
pub(super) fn normalize(name: &str) -> Option<String> {
    let odd = |c: char| c.is_control() || "/\\\"%|<>*?".contains(c);
    if name.contains(odd) {
        return None;
    }
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let joined = words.join(" ");
    let stem = [".exe", ".lnk"]
        .iter()
        .find_map(|suffix| joined.strip_suffix(suffix))
        .unwrap_or(&joined);
    (!stem.is_empty()).then(|| stem.to_owned())
}

/// Caminho de um acessório, relativo à pasta do Windows.
pub(super) fn accessory(name: &str) -> Option<&'static str> {
    let found = ACCESSORIES.iter().find(|(known, _)| *known == name);
    found.map(|(_, path)| *path)
}

/// Escolhe o app cujo nome é **igual** ao pedido.
///
/// Nomes parecidos não servem: quem autorizou viu o nome pedido, e não o escolhido.
/// `Err` quando dois apps diferentes têm o mesmo nome.
pub(super) fn exact<'a, T: PartialEq>(
    wanted: &str,
    apps: impl IntoIterator<Item = (&'a str, T)>,
) -> Result<Option<T>, PlatformError> {
    let mut same = apps
        .into_iter()
        .filter(|(name, _)| normalize(name).as_deref() == Some(wanted))
        .map(|(_, app)| app);
    let first = same.next();
    if first.is_some() && same.any(|other| Some(&other) != first.as_ref()) {
        return Err(PlatformError::Backend(
            "há mais de um app com esse nome".into(),
        ));
    }
    Ok(first)
}

/// Último pedaço de um caminho.
pub(super) fn file_name(path: &str) -> &str {
    let path = path.trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Nomes que um atalho pode acabar abrindo, como em `Update.exe --start App.exe`.
pub(super) fn mentioned(arguments: &str) -> Vec<String> {
    arguments
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '=' | ',' | ';'))
        .map(file_name)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Partes do identificador de um app da loja que podem ser o nome dele.
pub(super) fn package_parts(id: &str) -> Vec<String> {
    let parts = id.split(['.', '_', '!']);
    parts.filter(|p| !p.is_empty()).map(str::to_owned).collect()
}

pub(super) fn refuse_excluded<'a>(
    exclusions: &Exclusions,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<(), PlatformError> {
    let excluded = names.into_iter().find(|name| exclusions.matches(name));
    excluded.map_or(Ok(()), |name| {
        Err(PlatformError::Excluded {
            process: name.to_owned(),
        })
    })
}

/// Endereço que nenhum navegador consegue confundir com opções de linha de comando.
///
/// O Windows monta `"navegador.exe" "endereço"`. Uma aspa ou uma barra invertida no
/// fim quebraria essas aspas, então tudo o que é especial vira `%XX`.
pub(super) fn safe_url(url: &str) -> Result<String, PlatformError> {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(PlatformError::UnsupportedAction);
    }
    let mut safe = String::with_capacity(url.len());
    for byte in url.bytes() {
        if byte.is_ascii_graphic() && !b"\"\\^`|<>{}".contains(&byte) {
            safe.push(char::from(byte));
        } else {
            safe.push_str(&format!("%{byte:02X}"));
        }
    }
    (safe.len() < MAX_URL)
        .then_some(safe)
        .ok_or(PlatformError::UnsupportedAction)
}

/// O endereço de um arquivo `.url`, que é um texto no formato INI.
pub(super) fn internet_shortcut(contents: &str) -> Option<&str> {
    let mut inside = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[InternetShortcut]");
        } else if inside
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("url")
        {
            return Some(value.trim());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nome_de_app_e_comparado_sem_extensao_nem_espacos_extras() {
        assert_eq!(
            normalize("  Bloco  de Notas "),
            Some("bloco de notas".into())
        );
        assert_eq!(normalize("Notepad.EXE"), Some("notepad".into()));
        assert_eq!(normalize("App: Edição"), Some("app: edição".into()));
    }

    #[test]
    fn caminho_ou_comando_nao_e_nome_de_app() {
        for name in [
            r"C:\Windows\notepad.exe",
            "../x",
            "a\" & calc",
            "%COMSPEC%",
            "a|b",
            "a\0b",
            "",
            "   ",
            ".exe",
        ] {
            assert_eq!(normalize(name), None, "{name:?}");
        }
    }

    #[test]
    fn so_nome_igual_serve() {
        let apps = [("Prompt de Comando", 1), ("Word", 2), ("Word Viewer", 3)];
        assert_eq!(exact("word", apps), Ok(Some(2)));
        assert_eq!(exact("prompt", apps), Ok(None));
    }

    #[test]
    fn dois_apps_diferentes_com_o_mesmo_nome_nao_sao_adivinhados() {
        assert_eq!(exact("a", [("A", 1), ("a", 1)]), Ok(Some(1)));
        assert!(exact("a", [("A", 1), ("a", 2)]).is_err());
    }

    #[test]
    fn programas_que_agem_sozinhos_nao_sao_acessorios() {
        for name in ["logoff", "shutdown", "format", "rundll32", "reg"] {
            assert_eq!(accessory(name), None, "{name}");
        }
        assert!(accessory("notepad").is_some());
        for (name, _) in ACCESSORIES {
            assert_eq!(normalize(name).as_deref(), Some(*name));
        }
    }

    #[test]
    fn atalho_que_abre_outro_programa_revela_o_nome() {
        let names = mentioned(r#"--processStart "C:\x\KeePass.exe" --a=b\Bitwarden.exe"#);
        let exclusions = Exclusions::default();
        for name in ["KeePass.exe", "Bitwarden.exe"] {
            assert!(names.iter().any(|n| n == name), "{name}");
        }
        assert!(refuse_excluded(&exclusions, names.iter().map(String::as_str)).is_err());
        assert!(refuse_excluded(&exclusions, ["notepad.exe"]).is_ok());
    }

    #[test]
    fn app_da_loja_excluido_e_reconhecido_pelo_identificador() {
        let parts = package_parts("Vendor.KeePassXC_abc123!App");
        assert!(refuse_excluded(&Exclusions::default(), parts.iter().map(String::as_str)).is_err());
    }

    #[test]
    fn endereco_nao_consegue_fechar_as_aspas_do_comando() {
        let url = safe_url(r#"https://a.b/?q="x" --flag\"#).unwrap();
        assert_eq!(url, "https://a.b/?q=%22x%22%20--flag%5C");
        assert_eq!(
            safe_url("https://a.b/%20é").unwrap(),
            "https://a.b/%20%C3%A9"
        );
    }

    #[test]
    fn endereco_comum_passa_sem_mudancas() {
        let url = "https://exemplo.com:8080/a-b/c.html?x=1&y=%2F'z'#fim";
        assert_eq!(safe_url(url).unwrap(), url);
    }

    #[test]
    fn so_endereco_web_e_de_tamanho_razoavel() {
        for url in ["file:///C:/x", "javascript:1", "ms-settings:", "é", ""] {
            assert!(safe_url(url).is_err(), "{url}");
        }
        assert!(safe_url(&format!("https://a/{}", "x".repeat(3000))).is_err());
    }

    #[test]
    fn atalho_de_internet_so_vale_na_secao_certa() {
        let file = "[Outra]\r\nURL=file://x\r\n[internetshortcut]\r\nIconFile=\\\\s\\a\r\nurl = https://a.b/\r\n";
        assert_eq!(internet_shortcut(file), Some("https://a.b/"));
        assert_eq!(internet_shortcut("URL=https://a"), None);
    }
}

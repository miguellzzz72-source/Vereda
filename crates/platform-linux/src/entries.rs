//! Arquivos `.desktop`, que descrevem os programas instalados. Só dados.
//!
//! O comando deles vira uma lista de argumentos aqui mesmo: nenhum texto passa por um
//! interpretador de comandos.

/// Um programa do menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// O nome geral e as traduções.
    pub(crate) names: Vec<String>,
    /// O programa e seus argumentos, sem os lugares de arquivo e endereço.
    pub(crate) command: Vec<String>,
}

/// `None` se o arquivo não descreve um programa que se possa abrir assim.
pub(crate) fn parse(text: &str) -> Option<Entry> {
    let mut inside = false;
    let (mut names, mut command) = (Vec::new(), None);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "Type" if value != "Application" => return None,
            "NoDisplay" | "Hidden" | "Terminal" if value == "true" => return None,
            "Exec" => command = arguments(&unescape(value)?),
            "Name" => names.push(unescape(value)?),
            _ if key.starts_with("Name[") => names.extend(unescape(value)),
            _ => {}
        }
    }
    let command = command.filter(|command| !command.is_empty())?;
    (!names.is_empty()).then_some(Entry { names, command })
}

/// As trocas que valem para qualquer texto do arquivo.
fn unescape(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            's' => out.push(' '),
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '\\' => out.push('\\'),
            // Outras valem só entre aspas, em `Exec`.
            other => out.extend(['\\', other]),
        }
    }
    Some(out)
}

/// Separa o comando como a especificação manda: só aspas duplas agrupam, e `%u`, `%F` e
/// parecidos são lugares de argumentos que não temos.
fn arguments(command: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.peek().copied() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut word = String::new();
        let quoted = c == '"';
        if quoted {
            chars.next();
        }
        let mut placeholder = false;
        loop {
            match chars.next() {
                None if quoted => return None,
                None => break,
                Some('"') if quoted => break,
                Some('\\') if quoted => word.push(chars.next()?),
                Some(c) if !quoted && c.is_whitespace() => break,
                Some('%') if !quoted => match chars.next()? {
                    '%' => word.push('%'),
                    _ => placeholder = true,
                },
                Some(c) => word.push(c),
            }
        }
        if !(placeholder && word.is_empty()) {
            out.push(word);
        }
    }
    Some(out)
}

/// Forma de comparar nomes: minúsculas e espaços simples. `None` para o que não é nome.
pub(crate) fn normalize(name: &str) -> Option<String> {
    if name.contains(|c: char| c.is_control() || "/\\\"$`|&;<>*?".contains(c)) {
        return None;
    }
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let joined = words.join(" ");
    let stem = joined.strip_suffix(".desktop").unwrap_or(&joined);
    (!stem.is_empty()).then(|| stem.to_owned())
}

/// Último pedaço de um caminho.
pub(crate) fn file_name(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDITOR: &str = "\
        # comentário\n[Desktop Entry]\nType=Application\nName=Text Editor\n\
        Name[pt_BR]=Editor de texto\nExec=\"/opt/meu editor/ed\" --new %U\n\
        [Desktop Action new]\nName=Outra\nExec=rm -rf /\n";

    #[test]
    fn le_nomes_e_comando_so_da_parte_principal() {
        let entry = parse(EDITOR).unwrap();
        assert_eq!(entry.names, ["Text Editor", "Editor de texto"]);
        assert_eq!(entry.command, ["/opt/meu editor/ed", "--new"]);
    }

    #[test]
    fn nada_passa_por_um_interpretador() {
        let command = arguments("app $(rm -rf /) ; b \"x \\\"y\\\"\" 100%%").unwrap();
        assert_eq!(
            command,
            ["app", "$(rm", "-rf", "/)", ";", "b", "x \"y\"", "100%"]
        );
        assert_eq!(arguments("app \"sem fim"), None);
    }

    #[test]
    fn escondidos_e_de_terminal_ficam_de_fora() {
        for line in [
            "NoDisplay=true",
            "Hidden=true",
            "Terminal=true",
            "Type=Link",
        ] {
            let text = format!("[Desktop Entry]\nName=a\nExec=a\n{line}\n");
            assert_eq!(parse(&text), None, "{line}");
        }
        assert_eq!(parse("[Desktop Entry]\nName=a\n"), None);
    }

    #[test]
    fn nomes_sao_comparados_sem_caixa_e_caminhos_nao_sao_nomes() {
        assert_eq!(
            normalize("  Text   EDITOR ").as_deref(),
            Some("text editor")
        );
        assert_eq!(normalize("/bin/sh"), None);
        assert_eq!(normalize("a; b"), None);
        assert_eq!(file_name("/usr/bin/gedit"), "gedit");
    }
}

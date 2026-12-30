//! Quem está pedindo. O nome é o que o outro programa diz de si: serve para a pessoa se
//! situar, nunca para decidir o que ele pode.

/// Um nome maior não caberia na tela.
const LONGEST: usize = 40;

const KNOWN: &[(&str, &str)] = &[
    ("claude-code", "Claude Code"),
    ("claude-ai", "Claude"),
    ("codex-mcp-client", "Codex"),
    ("opencode", "OpenCode"),
    ("grok-shell", "Grok"),
];

/// Uma conversa de outro programa com o Vereda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guest {
    /// Distingue duas conversas do mesmo programa.
    id: String,
    name: String,
}

impl Default for Guest {
    fn default() -> Self {
        Self::new("", "")
    }
}

impl Guest {
    pub fn new(id: &str, name: &str) -> Self {
        let clean: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || " .-_".contains(*c))
            .take(LONGEST)
            .collect();
        let known = KNOWN.iter().find(|(theirs, _)| *theirs == clean);
        let shown = match known {
            Some((_, shown)) => shown,
            None if clean.trim().is_empty() => "outro programa",
            None => clean.trim(),
        };
        Self {
            id: id.to_owned(),
            name: shown.to_owned(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Como vai no cabeçalho HTTP, entre o mensageiro e o app.
    pub(crate) fn header(&self) -> String {
        format!("{}/{}", self.id, self.name)
    }

    pub(crate) fn from_header(text: &str) -> Self {
        let (id, name) = text.split_once('/').unwrap_or(("", text));
        Self::new(id, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_nome_e_limpo_curto_e_reconhecido() {
        assert_eq!(Guest::new("1", "claude-code").name(), "Claude Code");
        assert_eq!(Guest::new("1", " <b>\n ").name(), "b");
        assert_eq!(Guest::default().name(), "outro programa");
        assert_eq!(Guest::new("1", &"x".repeat(500)).name().len(), LONGEST);
        let guest = Guest::new("12", "codex-mcp-client");
        assert_eq!(Guest::from_header(&guest.header()), guest);
    }
}

//! Comandos curtos que o app atende na hora, sem chamar o modelo.
//!
//! Só valem quando são a fala inteira: "pare" para, mas "pare de rolar e abra o e-mail"
//! é um pedido. Cada língua é um arquivo em `rules/`; as do usuário, no mesmo formato,
//! se somam a elas.

use std::path::Path;

use serde::Deserialize;

use crate::VoiceError;
use crate::labels::words;

const BUILTIN: &[&str] = &[
    include_str!("../rules/pt-BR.json"),
    include_str!("../rules/en-US.json"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    Stop,
    Hide,
    ScrollDown,
    ScrollUp,
    CloseTab,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageFile {
    language: String,
    #[serde(default)]
    courtesy: Vec<String>,
    commands: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    action: Command,
    phrases: Vec<String>,
    /// Como o reconhecedor costuma errar a frase quando ela vem sozinha.
    #[serde(default)]
    sounds_like: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Commands {
    phrases: Vec<(Vec<String>, Command)>,
    courtesy: Vec<Vec<String>>,
}

impl Commands {
    /// Os comandos das línguas pedidas, como `pt-BR`.
    pub fn builtin(languages: &[&str]) -> Result<Self, VoiceError> {
        let mut commands = Self::default();
        for text in BUILTIN {
            commands.add(text, languages)?;
        }
        Ok(commands)
    }

    /// Soma os arquivos `.json` de uma pasta do usuário. Ela pode não existir.
    pub fn with_folder(mut self, folder: &Path, languages: &[&str]) -> Result<Self, VoiceError> {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Ok(self);
        };
        for path in entries.flatten().map(|e| e.path()) {
            if path.extension().is_some_and(|e| e == "json") {
                let named = |e: String| VoiceError::Rules(format!("{}: {e}", path.display()));
                let text = std::fs::read_to_string(&path).map_err(|e| named(e.to_string()))?;
                self.add(&text, languages)
                    .map_err(|e| named(e.to_string()))?;
            }
        }
        Ok(self)
    }

    fn add(&mut self, json: &str, languages: &[&str]) -> Result<(), VoiceError> {
        let file: LanguageFile =
            serde_json::from_str(json).map_err(|e| VoiceError::Rules(e.to_string()))?;
        if !languages.contains(&file.language.as_str()) {
            return Ok(());
        }
        for entry in file.commands {
            for phrase in entry.phrases.iter().chain(&entry.sounds_like) {
                self.phrases.push((phrase_words(phrase)?, entry.action));
            }
        }
        for phrase in &file.courtesy {
            self.courtesy.push(phrase_words(phrase)?);
        }
        Ok(())
    }

    /// O comando, se a fala inteira for um.
    pub fn find(&self, said: &str) -> Option<Command> {
        let said = words(said);
        let mut said = &said[..];
        loop {
            let found = self.phrases.iter().find(|(phrase, _)| phrase == said);
            if let Some((_, command)) = found {
                return Some(*command);
            }
            // Tira uma cortesia de uma das pontas e tenta de novo.
            said = self.courtesy.iter().find_map(|polite| {
                said.strip_prefix(&polite[..])
                    .or_else(|| said.strip_suffix(&polite[..]))
            })?;
        }
    }
}

fn phrase_words(phrase: &str) -> Result<Vec<String>, VoiceError> {
    let words = words(phrase);
    if words.is_empty() {
        // Uma frase vazia casaria com qualquer silêncio.
        return Err(VoiceError::Rules(format!("frase vazia: {phrase:?}")));
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both() -> Commands {
        Commands::builtin(&["pt-BR", "en-US"]).unwrap()
    }

    #[test]
    fn entende_os_comandos_do_jeito_que_sao_falados_e_transcritos() {
        let commands = both();
        for (said, expected) in [
            ("Pare.", Command::Stop),
            ("Party.", Command::Stop),
            ("Para, por favor!", Command::Stop),
            ("Claude, pare agora", Command::Stop),
            ("Stop.", Command::Stop),
            ("Esconda o painel.", Command::Hide),
            ("Role para baixo.", Command::ScrollDown),
            ("Rhe para baixo.", Command::ScrollDown),
            ("DESÇA A PÁGINA", Command::ScrollDown),
            ("Scroll up, please.", Command::ScrollUp),
            ("Feche a aba.", Command::CloseTab),
        ] {
            assert_eq!(commands.find(said), Some(expected), "{said}");
        }
    }

    #[test]
    fn um_pedido_que_so_contem_o_comando_vai_para_o_modelo() {
        let commands = both();
        for said in [
            "Pare de rolar e abra o e-mail",
            "Para o João, escreve que chego às oito",
            "Role para baixo e clique em salvar",
            "Feche a aba do banco",
            "Stop the music",
            "por favor",
            "",
            "...",
        ] {
            assert_eq!(commands.find(said), None, "{said:?}");
        }
    }

    #[test]
    fn so_valem_as_linguas_escolhidas() {
        let english = Commands::builtin(&["en-US"]).unwrap();
        assert_eq!(english.find("Stop"), Some(Command::Stop));
        assert_eq!(english.find("Pare"), None);
    }

    #[test]
    fn uma_lingua_nova_entra_por_arquivo_sem_mudar_o_codigo() {
        let folder = tempfile::tempdir().unwrap();
        let file = r#"{"language":"es-ES","commands":[{"action":"stop","phrases":["detente"]}]}"#;
        std::fs::write(folder.path().join("es-ES.json"), file).unwrap();
        let languages = ["es-ES"];
        let commands = Commands::builtin(&languages).unwrap();
        let commands = commands.with_folder(folder.path(), &languages).unwrap();
        assert_eq!(commands.find("¡Detente!"), Some(Command::Stop));

        std::fs::write(folder.path().join("ruim.json"), "{").unwrap();
        let error = both().with_folder(folder.path(), &languages).unwrap_err();
        assert!(error.to_string().contains("ruim.json"), "{error}");
        let empty = r#"{"language":"es-ES","commands":[{"action":"stop","phrases":["..."]}]}"#;
        assert!(Commands::default().add(empty, &languages).is_err());
    }
}

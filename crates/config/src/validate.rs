//! Regras que envolvem faixas ou mais de um campo.

use std::collections::HashSet;

use vereda_domain::ProviderKind;

use crate::error::{Violation, Violations};
use crate::schema::Config;

const MAX_LANGUAGES: usize = 8;
const MAX_STEPS: u16 = 1_000;
const MAX_STALL_TURNS: u8 = 10;
const MAX_SHEET_FIELD: usize = 4_000;

impl Config {
    /// Junta todos os problemas, para o usuário corrigir de uma vez.
    pub fn validate(&self) -> Result<(), Violations> {
        let mut found = Vec::new();
        let mut require = |ok: bool, field, message| {
            if !ok {
                found.push(Violation { field, message });
            }
        };

        let unique: HashSet<_> = self.languages.iter().collect();
        require(
            (1..=MAX_LANGUAGES).contains(&self.languages.len())
                && unique.len() == self.languages.len(),
            "languages",
            "escolha de 1 a 8 idiomas, sem repetir",
        );
        require(
            !self.hotkeys.talk.modifiers().is_empty(),
            "hotkeys.talk",
            "o atalho de fala precisa de um modificador",
        );
        require(
            self.hotkeys.stop != self.hotkeys.talk,
            "hotkeys.stop",
            "parar e falar precisam de atalhos diferentes",
        );
        let api = self.provider.kind.is_some_and(ProviderKind::uses_api_key);
        require(
            api || self.provider.base_url.is_none(),
            "provider.base_url",
            "só provedores por API usam endpoint",
        );
        require(
            api || self.provider.api_key_ref.is_none(),
            "provider.api_key_ref",
            "só provedores por API usam chave",
        );
        require(
            !api || self.provider.effort.is_none(),
            "provider.effort",
            "só assinaturas usam nível de esforço",
        );
        require(
            self.limits
                .max_steps
                .is_none_or(|n| (1..=MAX_STEPS).contains(&n)),
            "limits.max_steps",
            "use de 1 a 1000, ou deixe sem valor",
        );
        require(
            (1..=MAX_STALL_TURNS).contains(&self.limits.stall_turns),
            "limits.stall_turns",
            "use de 1 a 10",
        );
        require(
            self.speech
                .model_dir
                .as_ref()
                .is_none_or(|p| p.is_absolute()),
            "speech.model_dir",
            "use um caminho absoluto",
        );
        require(
            self.privacy
                .excluded_apps
                .iter()
                .all(|app| !app.trim().is_empty()),
            "privacy.excluded_apps",
            "nomes de app não podem ser vazios",
        );

        require(
            self.modes
                .sales
                .fields()
                .iter()
                .all(|(_, text)| text.len() <= MAX_SHEET_FIELD),
            "modes.sales",
            "cada parte da ficha tem até 4 mil caracteres",
        );
        require(
            self.modes.project.as_ref().is_none_or(|p| p.is_absolute()),
            "modes.project",
            "use um caminho absoluto",
        );

        if found.is_empty() {
            Ok(())
        } else {
            Err(Violations(found))
        }
    }
}

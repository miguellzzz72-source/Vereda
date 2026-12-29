//! Tabela de regras, carregada de arquivos de dados.
//!
//! As embutidas ficam em `rules/*.json`. As do usuário usam o mesmo formato e só
//! se somam a elas. As únicas entradas que evitam uma pergunta são as listas
//! `submit_exempt_*`, que valem apenas para o Enter simples, e `search_pages`,
//! que aceitam uma busca no endereço.

use serde::Deserialize;
use vereda_domain::{Hotkey, RiskTier};

use crate::label::{Label, Position, words};

const BUILTIN: &[&str] = &[
    include_str!("../rules/pt-BR.json"),
    include_str!("../rules/en-US.json"),
    include_str!("../rules/sistema.json"),
];

#[derive(Debug, thiserror::Error)]
pub enum RuleError {
    #[error("arquivo de regras inválido: {0}")]
    Format(#[from] serde_json::Error),
    #[error("a regra `{rule}` tem uma lista vazia ou um texto sem nenhuma palavra")]
    Empty { rule: String },
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RuleFile {
    labels: Vec<LabelEntry>,
    hotkeys: Vec<HotkeyRule>,
    submit_exempt_fields: Vec<String>,
    submit_exempt_apps: Vec<String>,
    executable_extensions: Vec<String>,
    paste_keys: Vec<Hotkey>,
    paste_labels: Vec<String>,
    local_host_suffixes: Vec<String>,
    search_pages: Vec<String>,
    sensitive_names: Vec<String>,
    sensitive_extensions: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelEntry {
    id: String,
    tier: RiskTier,
    #[serde(default)]
    position: Position,
    phrases: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct LabelRule {
    pub(crate) id: String,
    pub(crate) tier: RiskTier,
    position: Position,
    phrases: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HotkeyRule {
    pub(crate) id: String,
    pub(crate) tier: RiskTier,
    pub(crate) keys: Vec<Hotkey>,
    /// Não vale com o foco num campo de texto.
    #[serde(default)]
    pub(crate) unless_editing: bool,
    /// Se houver apps, só vale neles ou quando o app é desconhecido.
    #[serde(default)]
    apps: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct Tables {
    labels: Vec<LabelRule>,
    hotkeys: Vec<HotkeyRule>,
    submit_exempt_fields: Vec<Vec<String>>,
    submit_exempt_apps: Vec<String>,
    executable_extensions: Vec<String>,
    paste_keys: Vec<Hotkey>,
    paste_labels: Vec<Vec<String>>,
    local_host_suffixes: Vec<String>,
    search_pages: Vec<String>,
    sensitive_names: Vec<String>,
    sensitive_extensions: Vec<String>,
}

/// Conjunto de regras em uso.
#[derive(Debug, Clone)]
pub struct RuleSet(Tables);

impl RuleSet {
    /// As regras que vêm com o Vereda.
    pub fn builtin() -> Result<Self, RuleError> {
        let mut rules = Self(Tables::default());
        for text in BUILTIN {
            rules.add(text)?;
        }
        Ok(rules)
    }

    /// Soma as regras do usuário. Um erro recusa o arquivo inteiro.
    pub fn with_user_rules(mut self, json: &str) -> Result<Self, RuleError> {
        self.add(json)?;
        Ok(self)
    }

    fn add(&mut self, json: &str) -> Result<(), RuleError> {
        let file: RuleFile = serde_json::from_str(json)?;
        for entry in file.labels {
            self.0.labels.push(LabelRule {
                phrases: phrases(&entry.id, &entry.phrases)?,
                id: entry.id,
                tier: entry.tier,
                position: entry.position,
            });
        }
        for mut rule in file.hotkeys {
            rule.apps = names(&rule.id, &rule.apps, app_name)?;
            if rule.keys.is_empty() {
                return Err(RuleError::Empty { rule: rule.id });
            }
            self.0.hotkeys.push(rule);
        }
        if !file.submit_exempt_fields.is_empty() {
            let fields = phrases("submit_exempt_fields", &file.submit_exempt_fields)?;
            self.0.submit_exempt_fields.extend(fields);
        }
        if !file.paste_labels.is_empty() {
            let labels = phrases("paste_labels", &file.paste_labels)?;
            self.0.paste_labels.extend(labels);
        }
        self.0.paste_keys.extend(file.paste_keys);
        for (rule, texts, table) in [
            (
                "local_host_suffixes",
                &file.local_host_suffixes,
                &mut self.0.local_host_suffixes,
            ),
            ("search_pages", &file.search_pages, &mut self.0.search_pages),
            (
                "sensitive_names",
                &file.sensitive_names,
                &mut self.0.sensitive_names,
            ),
            (
                "sensitive_extensions",
                &file.sensitive_extensions,
                &mut self.0.sensitive_extensions,
            ),
        ] {
            table.extend(names(rule, texts, |text| text.trim().to_lowercase())?);
        }
        let apps = names("submit_exempt_apps", &file.submit_exempt_apps, app_name)?;
        self.0.submit_exempt_apps.extend(apps);
        let extensions = names(
            "executable_extensions",
            &file.executable_extensions,
            |text| text.trim().trim_start_matches('.').to_lowercase(),
        )?;
        self.0.executable_extensions.extend(extensions);
        Ok(())
    }

    /// Regras de rótulo que casam. Em itens de conteúdo (`content`), o texto vem
    /// de terceiros e a frase só conta no início.
    pub(crate) fn labels(&self, label: &Label, content: bool) -> impl Iterator<Item = &LabelRule> {
        self.0.labels.iter().filter(move |rule| {
            let position = match rule.position {
                Position::Anywhere if content => Position::Start,
                position => position,
            };
            rule.phrases.iter().any(|p| label.matches(p, position))
        })
    }

    pub(crate) fn hotkeys(
        &self,
        hotkey: Hotkey,
        process: Option<&str>,
        editing: bool,
    ) -> impl Iterator<Item = &HotkeyRule> {
        let app = process.map(app_name).filter(|name| !name.is_empty());
        self.0.hotkeys.iter().filter(move |rule| {
            let app_applies =
                rule.apps.is_empty() || app.as_ref().is_none_or(|name| rule.apps.contains(name));
            rule.keys.contains(&hotkey) && app_applies && !(rule.unless_editing && editing)
        })
    }

    pub(crate) fn is_exempt_field(&self, label: &Label) -> bool {
        self.0
            .submit_exempt_fields
            .iter()
            .any(|name| label.matches(name, Position::Whole))
    }

    pub(crate) fn is_exempt_app(&self, process: &str) -> bool {
        self.0.submit_exempt_apps.contains(&app_name(process))
    }

    pub(crate) fn is_paste_key(&self, hotkey: Hotkey) -> bool {
        self.0.paste_keys.contains(&hotkey)
    }

    pub(crate) fn is_paste_label(&self, label: &Label) -> bool {
        let mut labels = self.0.paste_labels.iter();
        labels.any(|phrase| label.matches(phrase, Position::Anywhere))
    }

    pub(crate) fn has_local_suffix(&self, host: &str) -> bool {
        self.0.local_host_suffixes.iter().any(|suffix| {
            host.strip_suffix(suffix.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        })
    }

    pub(crate) fn is_search_page(&self, page: &str) -> bool {
        self.0.search_pages.iter().any(|known| known == page)
    }

    /// `name` é um pedaço de caminho, em minúsculas.
    pub(crate) fn is_sensitive_name(&self, name: &str) -> bool {
        let extension = name.rsplit_once('.').map(|(_, extension)| extension);
        self.0.sensitive_names.iter().any(|known| known == name)
            || extension.is_some_and(|e| self.0.sensitive_extensions.iter().any(|k| k == e))
            // `.env.local`, `id_rsa.bak`.
            || name.starts_with(".env.")
            || name.split_once('.').is_some_and(|(stem, _)| {
                stem.starts_with("id_") && self.0.sensitive_names.iter().any(|k| k == stem)
            })
    }

    /// `true` se o nome ou caminho termina numa extensão que roda código.
    pub(crate) fn is_executable(&self, path: &str) -> bool {
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
        // O Windows ignora ponto e espaço no fim e aceita `arquivo.exe::$DATA`.
        let file = file.split(':').next().unwrap_or(file);
        let file = file.trim_end_matches(['.', ' ']);
        file.rsplit_once('.').is_some_and(|(_, extension)| {
            let extension = extension.trim().to_lowercase();
            self.0.executable_extensions.contains(&extension)
        })
    }
}

fn phrases(rule: &str, texts: &[String]) -> Result<Vec<Vec<String>>, RuleError> {
    let phrases: Vec<Vec<String>> = texts.iter().map(|text| words(text, false)).collect();
    if phrases.is_empty() || phrases.iter().any(Vec::is_empty) {
        return Err(RuleError::Empty {
            rule: rule.to_owned(),
        });
    }
    Ok(phrases)
}

fn names(
    rule: &str,
    texts: &[String],
    normalize: impl Fn(&str) -> String,
) -> Result<Vec<String>, RuleError> {
    let names: Vec<String> = texts.iter().map(|text| normalize(text)).collect();
    if names.iter().any(String::is_empty) {
        return Err(RuleError::Empty {
            rule: rule.to_owned(),
        });
    }
    Ok(names)
}

fn app_name(process: &str) -> String {
    let lower = process.trim().to_lowercase();
    let stem = lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".app"));
    stem.unwrap_or(&lower).to_owned()
}

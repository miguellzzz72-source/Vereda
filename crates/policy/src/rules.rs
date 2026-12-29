//! Tabela de regras, carregada de arquivos de dados.
//!
//! As embutidas ficam em `rules/*.json`. As do usuário usam o mesmo formato e só
//! se somam a elas. As únicas entradas que evitam uma pergunta são as listas
//! `submit_exempt_*` e `address_fields`, que valem apenas para o Enter simples, e
//! `search_pages`, que aceitam uma busca no endereço.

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
    /// Barras de endereço: o Enter vale conforme o que está escrito nelas.
    address_fields: Vec<String>,
    /// Botões que gravam ou abrem o arquivo citado num campo.
    save_labels: Vec<String>,
    /// Nomes de programas em que um texto vira comando.
    command_apps: Vec<String>,
    /// Processos em que colar ou dar Enter executa.
    terminal_apps: Vec<String>,
    /// Processos em que abrir um item pode executá-lo.
    file_managers: Vec<String>,
    /// Processos cujo campo de busca executa comandos.
    launcher_apps: Vec<String>,
    /// Partes de um endereço que agem só de abri-lo.
    action_paths: Vec<String>,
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
    /// O mesmo que citar em `apps` todos os `terminal_apps`.
    #[serde(default)]
    in_terminals: bool,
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
    address_fields: Vec<Vec<String>>,
    save_labels: Vec<Vec<String>>,
    command_apps: Vec<Vec<String>>,
    terminal_apps: Vec<String>,
    file_managers: Vec<String>,
    launcher_apps: Vec<String>,
    action_paths: Vec<String>,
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
        self.0.paste_keys.extend(file.paste_keys);
        let tables = &mut self.0;
        for (rule, texts, table) in [
            (
                "submit_exempt_fields",
                &file.submit_exempt_fields,
                &mut tables.submit_exempt_fields,
            ),
            (
                "address_fields",
                &file.address_fields,
                &mut tables.address_fields,
            ),
            ("paste_labels", &file.paste_labels, &mut tables.paste_labels),
            ("save_labels", &file.save_labels, &mut tables.save_labels),
            ("command_apps", &file.command_apps, &mut tables.command_apps),
        ] {
            if !texts.is_empty() {
                table.extend(phrases(rule, texts)?);
            }
        }
        let lower: fn(&str) -> String = |text| text.trim().to_lowercase();
        let extension: fn(&str) -> String =
            |text| text.trim().trim_start_matches('.').to_lowercase();
        for (rule, normalize, texts, table) in [
            (
                "local_host_suffixes",
                lower,
                &file.local_host_suffixes,
                &mut tables.local_host_suffixes,
            ),
            (
                "search_pages",
                lower,
                &file.search_pages,
                &mut tables.search_pages,
            ),
            (
                "action_paths",
                lower,
                &file.action_paths,
                &mut tables.action_paths,
            ),
            (
                "sensitive_names",
                lower,
                &file.sensitive_names,
                &mut tables.sensitive_names,
            ),
            (
                "sensitive_extensions",
                lower,
                &file.sensitive_extensions,
                &mut tables.sensitive_extensions,
            ),
            (
                "executable_extensions",
                extension,
                &file.executable_extensions,
                &mut tables.executable_extensions,
            ),
            (
                "submit_exempt_apps",
                app_name,
                &file.submit_exempt_apps,
                &mut tables.submit_exempt_apps,
            ),
            (
                "terminal_apps",
                app_name,
                &file.terminal_apps,
                &mut tables.terminal_apps,
            ),
            (
                "file_managers",
                app_name,
                &file.file_managers,
                &mut tables.file_managers,
            ),
            (
                "launcher_apps",
                app_name,
                &file.launcher_apps,
                &mut tables.launcher_apps,
            ),
        ] {
            table.extend(names(rule, texts, normalize)?);
        }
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
            let app_applies = (rule.apps.is_empty() && !rule.in_terminals)
                || app.as_ref().is_none_or(|name| {
                    let terminals = &self.0.terminal_apps;
                    rule.apps.contains(name) || (rule.in_terminals && terminals.contains(name))
                });
            rule.keys.contains(&hotkey) && app_applies && !(rule.unless_editing && editing)
        })
    }

    pub(crate) fn is_exempt_field(&self, label: &Label) -> bool {
        self.0
            .submit_exempt_fields
            .iter()
            .any(|name| label.is_exactly(name))
    }

    pub(crate) fn is_address_field(&self, label: &Label) -> bool {
        let mut fields = self.0.address_fields.iter();
        fields.any(|name| label.is_exactly(name))
    }

    pub(crate) fn is_save_label(&self, label: &Label) -> bool {
        let mut labels = self.0.save_labels.iter();
        labels.any(|phrase| label.matches(phrase, Position::Anywhere))
    }

    /// O nome de um app em que um texto vira comando, em qualquer versão dele.
    pub(crate) fn is_command_app(&self, name: &str) -> bool {
        let label = Label::new(name);
        let mut apps = self.0.command_apps.iter();
        apps.any(|phrase| label.matches(phrase, Position::Anywhere))
    }

    pub(crate) fn is_terminal_app(&self, process: &str) -> bool {
        self.0.terminal_apps.contains(&app_name(process))
    }

    pub(crate) fn is_file_manager(&self, process: &str) -> bool {
        self.0.file_managers.contains(&app_name(process))
    }

    pub(crate) fn is_launcher_app(&self, process: &str) -> bool {
        self.0.launcher_apps.contains(&app_name(process))
    }

    /// `part` é um pedaço do endereço entre barras, em minúsculas.
    pub(crate) fn is_action_path(&self, part: &str) -> bool {
        self.0.action_paths.iter().any(|known| known == part)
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

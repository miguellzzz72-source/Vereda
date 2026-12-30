//! Formato do arquivo de configuração, na versão atual.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use vereda_domain::{Effort, Exclusions, Hotkey, ModelId, ProviderKind, SecretId};

use crate::latency::LatencyProfile;
use crate::types::{ApiBaseUrl, Face, LanguageTag, Mode, Motion, Theme};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub languages: Vec<LanguageTag>,
    pub hotkeys: Hotkeys,
    pub provider: ProviderSettings,
    pub privacy: PrivacySettings,
    pub limits: Limits,
    pub interface: Interface,
    pub latency: LatencyProfile,
    pub speech: Speech,
    pub updates: Updates,
    pub guests: Guests,
    pub modes: Modes,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            languages: vec![LanguageTag("pt-BR".into()), LanguageTag("en-US".into())],
            hotkeys: Hotkeys::default(),
            provider: ProviderSettings::default(),
            privacy: PrivacySettings::default(),
            limits: Limits::default(),
            interface: Interface::default(),
            latency: LatencyProfile::default(),
            speech: Speech::default(),
            updates: Updates::default(),
            guests: Guests::default(),
            modes: Modes::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    pub talk: Hotkey,
    pub stop: Hotkey,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            talk: Hotkey::ALT_Q,
            stop: Hotkey::ESCAPE,
        }
    }
}

/// Nenhum provedor é escolhido sem o usuário pedir.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderSettings {
    pub kind: Option<ProviderKind>,
    pub model: Option<ModelId>,
    /// Só para assinaturas. Sem valor, vale o padrão da conta.
    pub effort: Option<Effort>,
    pub base_url: Option<ApiBaseUrl>,
    /// Nome da chave no cofre do sistema. A chave em si nunca fica aqui.
    pub api_key_ref: Option<SecretId>,
}

/// O que pode sair da máquina rumo ao provedor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PrivacySettings {
    /// Desligado até o usuário ligar.
    pub send_screenshots: bool,
    pub send_ui_tree: bool,
    pub block_password_managers: bool,
    pub excluded_apps: Vec<String>,
}

impl Default for PrivacySettings {
    fn default() -> Self {
        Self {
            send_screenshots: false,
            send_ui_tree: true,
            block_password_managers: true,
            excluded_apps: Vec::new(),
        }
    }
}

impl PrivacySettings {
    pub fn exclusions(&self) -> Exclusions {
        let base = if self.block_password_managers {
            Exclusions::default()
        } else {
            Exclusions::empty()
        };
        self.excluded_apps
            .iter()
            .fold(base, |set, app| set.with_app(app))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Sem valor, a execução só para por falta de progresso.
    pub max_steps: Option<u16>,
    /// Turnos seguidos sem progresso antes de parar.
    pub stall_turns: u8,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_steps: None,
            stall_turns: 3,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Interface {
    pub face: Face,
    pub theme: Theme,
    pub motion: Motion,
    pub hide_hud: bool,
    pub close_to_tray: bool,
    pub answers_on_screen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Updates {
    /// Pergunta ao GitHub, uma vez por dia, se há versão nova, e a baixa. Instalar é
    /// sempre um pedido da pessoa.
    pub automatic: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self { automatic: true }
    }
}

/// O modo em uso e o que cada um sabe.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Modes {
    pub current: Mode,
    pub sales: SalesSheet,
    /// A pasta que o modo Programação lê.
    pub project: Option<PathBuf>,
}

/// O que pode ser dito a um cliente, com as palavras da pessoa.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SalesSheet {
    pub offer: String,
    pub prices: String,
    pub discount: String,
    pub delivery: String,
    pub tone: String,
    pub never: String,
}

impl SalesSheet {
    pub fn fields(&self) -> [(&'static str, &str); 6] {
        [
            ("o que é vendido", &self.offer),
            ("preços", &self.prices),
            ("desconto", &self.discount),
            ("entrega", &self.delivery),
            ("jeito de falar", &self.tone),
            ("nunca prometer", &self.never),
        ]
    }

    /// Sem produto nem preço não há o que responder.
    pub fn is_ready(&self) -> bool {
        !self.offer.trim().is_empty() && !self.prices.trim().is_empty()
    }
}

/// Outros programas que usam o computador através do Vereda.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Guests {
    /// Desligado até a pessoa conectar algum. O que eles pedem passa pelas mesmas
    /// perguntas e bloqueios.
    pub attend: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Speech {
    /// Com a voz ligada, o atalho de chamar abre o microfone. Desligada até a pessoa
    /// ligar e baixar o modelo.
    pub enabled: bool,
    /// O nome do microfone; sem valor, usa o padrão do sistema.
    pub microphone: Option<String>,
    /// Pasta absoluta dos modelos locais; sem valor, usa a pasta de dados do app.
    pub model_dir: Option<PathBuf>,
}

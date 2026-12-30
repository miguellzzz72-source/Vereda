//! Configuração do Vereda: versionada, validada e sem segredos no arquivo.

mod error;
mod latency;
mod migrate;
mod schema;
mod store;
mod types;
mod validate;

pub use error::{ConfigError, Violation, Violations};
pub use latency::{LatencyProfile, Timings};
pub use migrate::{MIGRATIONS, Migration};
pub use schema::{
    Config, Hotkeys, Interface, Limits, Modes, PrivacySettings, ProviderSettings, SCHEMA_VERSION,
    SalesSheet, Speech, Updates,
};
pub use store::{ConfigStore, Loaded, Origin};
pub use types::{
    ApiBaseUrl, ApiBaseUrlError, Face, LanguageTag, LanguageTagError, Mode, Motion, Theme,
};

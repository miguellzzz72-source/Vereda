//! Leitura e gravação do arquivo. Regra: nunca perder o que o usuário tinha.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use tempfile::NamedTempFile;

use crate::error::{ConfigError, describe};
use crate::migrate::{self, MIGRATIONS, Migration};
use crate::schema::{Config, SCHEMA_VERSION};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Não havia arquivo.
    Defaults,
    File,
    Migrated {
        from: u32,
        backup: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub config: Config,
    pub origin: Origin,
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
    migrations: &'static [Migration],
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self::with_migrations(path, MIGRATIONS)
    }

    pub fn with_migrations(path: PathBuf, migrations: &'static [Migration]) -> Self {
        Self { path, migrations }
    }

    pub fn load(&self) -> Result<Loaded, ConfigError> {
        let Some(bytes) = self.read()? else {
            return Ok(Loaded {
                config: Config::default(),
                origin: Origin::Defaults,
            });
        };
        let (doc, found) = self.header(&bytes)?;
        let version = u32::try_from(found)
            .ok()
            .filter(|v| *v <= SCHEMA_VERSION)
            .ok_or_else(|| ConfigError::FutureVersion {
                path: self.path.clone(),
                found,
                supported: SCHEMA_VERSION,
            })?;
        if version < SCHEMA_VERSION {
            return self.upgrade(doc, version, &bytes);
        }
        // Lido direto dos bytes: recusa campos repetidos e informa a linha.
        let config: Config = serde_json::from_slice(&bytes).map_err(|e| self.parse_error(&e))?;
        config.validate().map_err(ConfigError::Invalid)?;
        Ok(Loaded {
            config,
            origin: Origin::File,
        })
    }

    /// Grava uma configuração válida. Recusa substituir um arquivo que não entende.
    pub fn save(&self, config: &Config) -> Result<(), ConfigError> {
        config.validate().map_err(ConfigError::Invalid)?;
        self.load()?;
        self.write(config)
    }

    /// Substitui o arquivo mesmo que esteja ilegível, guardando uma cópia antes.
    pub fn reset(&self, config: &Config) -> Result<Option<PathBuf>, ConfigError> {
        config.validate().map_err(ConfigError::Invalid)?;
        let backup = match self.read()? {
            Some(bytes) => Some(self.backup(".reset", &bytes)?),
            None => None,
        };
        self.write(config)?;
        Ok(backup)
    }

    fn upgrade(
        &self,
        mut doc: Map<String, Value>,
        from: u32,
        original: &[u8],
    ) -> Result<Loaded, ConfigError> {
        migrate::run(&mut doc, from, SCHEMA_VERSION, self.migrations)?;
        let config: Config =
            serde_json::from_value(Value::Object(doc)).map_err(|e| self.parse_error(&e))?;
        config.validate().map_err(ConfigError::Invalid)?;
        let backup = self.backup(&format!(".v{from}"), original)?;
        self.write(&config)?;
        Ok(Loaded {
            config,
            origin: Origin::Migrated { from, backup },
        })
    }

    fn read(&self) -> Result<Option<Vec<u8>>, ConfigError> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(ConfigError::Read {
                path: self.path.clone(),
                source,
            }),
        }
    }

    fn header(&self, bytes: &[u8]) -> Result<(Map<String, Value>, u64), ConfigError> {
        let value: Value = serde_json::from_slice(bytes).map_err(|e| self.parse_error(&e))?;
        let Value::Object(doc) = value else {
            return Err(ConfigError::Parse {
                path: self.path.clone(),
                detail: "o arquivo precisa ser um objeto JSON".into(),
            });
        };
        let version = doc
            .get("schema_version")
            .and_then(Value::as_u64)
            .ok_or_else(|| ConfigError::MissingVersion {
                path: self.path.clone(),
            })?;
        Ok((doc, version))
    }

    fn parse_error(&self, error: &serde_json::Error) -> ConfigError {
        ConfigError::Parse {
            path: self.path.clone(),
            detail: describe(error),
        }
    }

    /// Cria uma cópia nova; nunca reaproveita o nome de uma cópia anterior.
    fn backup(&self, tag: &str, bytes: &[u8]) -> Result<PathBuf, ConfigError> {
        let base = self.path.as_os_str();
        let mut attempt = 0_u32;
        loop {
            let mut name = base.to_owned();
            name.push(tag);
            if attempt > 0 {
                name.push(format!(".{attempt}"));
            }
            name.push(".bak");
            let target = PathBuf::from(name);
            let opened = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target);
            match opened {
                Ok(mut file) => {
                    file.write_all(bytes)
                        .and_then(|()| file.sync_all())
                        .map_err(|source| write_error(&target, source))?;
                    return Ok(target);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
                Err(source) => return Err(write_error(&target, source)),
            }
        }
    }

    /// Grava num temporário ao lado e troca de uma vez.
    fn write(&self, config: &Config) -> Result<(), ConfigError> {
        let fail = |source| write_error(&self.path, source);
        let json = serde_json::to_vec_pretty(config).map_err(|e| fail(e.into()))?;
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent).map_err(fail)?;
        let mut temp = NamedTempFile::new_in(parent).map_err(fail)?;
        temp.write_all(&json).map_err(fail)?;
        temp.as_file().sync_all().map_err(fail)?;
        temp.persist(&self.path).map_err(|e| fail(e.error))?;
        Ok(())
    }
}

fn write_error(path: &Path, source: io::Error) -> ConfigError {
    ConfigError::Write {
        path: path.to_owned(),
        source,
    }
}

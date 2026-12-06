use std::path::{Path, PathBuf};

use super::Config;
use crate::{Error, Result};

/// Loads and saves [`Config`] at the platform config dir
/// (`~/.config/patchbay`, `%APPDATA%\patchbay`, `~/Library/Application Support/...`),
/// or at the path in the `PATCHBAY_CONFIG` environment variable.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn default_location() -> Result<Self> {
        if let Some(path) = std::env::var_os("PATCHBAY_CONFIG") {
            return Ok(Self::at(path));
        }
        let dirs = directories::ProjectDirs::from("", "", "patchbay")
            .ok_or_else(|| Error::Config("no home directory".into()))?;
        Ok(Self {
            path: dirs.config_dir().join("patchbay.toml"),
        })
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Path of the copy of the previous version, written on every save.
    pub fn backup_path(&self) -> PathBuf {
        self.path.with_extension("toml.bak")
    }

    /// Loads the config; without a config file (first start) that's
    /// [`Config::first_start`] with the example commands. Servers and commands written by hand usually have no
    /// `id`; they get one here and the file is saved once, so ids (and with them
    /// keyring entries) stay the same across restarts.
    pub async fn load(&self) -> Result<Config> {
        let text = match tokio::fs::read_to_string(&self.path).await {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Config::first_start());
            }
            Err(e) => return Err(e.into()),
        };
        let config: Config = toml::from_str(&text).map_err(|e| Error::Config(e.to_string()))?;
        if missing_ids(&text) {
            tracing::info!(path = ?self.path, "assigning ids to servers/commands");
            self.save(&config).await?;
        }
        Ok(config)
    }

    /// Atomic write (temp file + rename) that keeps the previous file as `.toml.bak`.
    pub async fn save(&self, config: &Config) -> Result<()> {
        let text = toml::to_string_pretty(config).map_err(|e| Error::Config(e.to_string()))?;
        if let Some(dir) = self.path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let tmp = self.path.with_extension("toml.tmp");
        tokio::fs::write(&tmp, text).await?;
        if tokio::fs::try_exists(&self.path).await? {
            tokio::fs::copy(&self.path, self.backup_path()).await?;
        }
        tokio::fs::rename(&tmp, &self.path).await?;
        Ok(())
    }
}

fn missing_ids(text: &str) -> bool {
    let Ok(table) = text.parse::<toml::Table>() else {
        return false;
    };
    ["server", "command"].iter().any(|key| {
        table
            .get(*key)
            .and_then(|v| v.as_array())
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|i| i.as_table().is_some_and(|t| !t.contains_key("id")))
            })
    })
}

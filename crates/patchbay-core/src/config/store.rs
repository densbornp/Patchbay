use std::path::{Path, PathBuf};

use super::Config;
use crate::{Error, Result};

/// Loads and saves [`Config`] at the platform config dir
/// (`~/.config/patchbay`, `%APPDATA%\patchbay`, `~/Library/Application Support/...`),
/// or at the path in the `PATCHBAY_CONFIG` environment variable.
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

    pub async fn load(&self) -> Result<Config> {
        match tokio::fs::read_to_string(&self.path).await {
            Ok(text) => toml::from_str(&text).map_err(|e| Error::Config(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Atomic write: temp file + rename, so a crash never leaves a half-written config.
    pub async fn save(&self, config: &Config) -> Result<()> {
        let text = toml::to_string_pretty(config).map_err(|e| Error::Config(e.to_string()))?;
        if let Some(dir) = self.path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let tmp = self.path.with_extension("toml.tmp");
        tokio::fs::write(&tmp, text).await?;
        tokio::fs::rename(&tmp, &self.path).await?;
        Ok(())
    }
}

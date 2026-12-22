//! What the last "Check for updates" found on each server.
//!
//! Kept in one JSON file next to the history, so the overview is there after a restart.

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::history::{HistoryStore, write_private};
use crate::ssh::OutputLine;
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStatus {
    pub checked_at: DateTime<Utc>,
    /// e.g. "Debian GNU/Linux 12 (bookworm)".
    pub os: String,
    /// Packages with a newer version.
    pub updates: u32,
    /// How many of them fix security problems.
    pub security: u32,
    /// The server should be restarted to finish earlier updates.
    pub restart: bool,
    /// A command that may have changed the server ran after the check, so the numbers
    /// can't be trusted any more.
    #[serde(default)]
    pub outdated: bool,
}

impl ServerStatus {
    /// Reads the `patchbay:key=value` lines of the check (`exec/check.sh`).
    /// `None` if the output is incomplete.
    pub fn from_output(lines: &[OutputLine], checked_at: DateTime<Utc>) -> Option<Self> {
        let get = |key: &str| {
            lines.iter().find_map(|l| match l {
                OutputLine::Stdout(l) => l
                    .strip_prefix("patchbay:")?
                    .strip_prefix(key)?
                    .strip_prefix('='),
                OutputLine::Stderr(_) => None,
            })
        };
        Some(Self {
            checked_at,
            os: get("os")?.trim().to_string(),
            updates: get("updates")?.trim().parse().ok()?,
            security: get("security")?.trim().parse().ok()?,
            restart: get("reboot")? == "yes",
            outdated: false,
        })
    }

    pub fn needs_updates(&self) -> bool {
        !self.outdated && self.updates > 0
    }

    pub fn needs_restart(&self) -> bool {
        !self.outdated && self.restart
    }
}

pub type StatusMap = HashMap<Uuid, ServerStatus>;

#[derive(Debug, Clone)]
pub struct StatusStore {
    path: PathBuf,
}

impl StatusStore {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `status.json` next to the history folder.
    pub fn next_to(history: &HistoryStore) -> Self {
        Self::at(history.dir().with_file_name("status.json"))
    }

    /// Empty if nothing was saved yet or the file can't be read: a new check fixes that.
    pub async fn load(&self) -> StatusMap {
        let bytes = match tokio::fs::read(&self.path).await {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return StatusMap::new(),
            Err(e) => {
                tracing::warn!(path = ?self.path, error = %e, "could not read server status");
                return StatusMap::new();
            }
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            tracing::warn!(path = ?self.path, error = %e, "ignoring unreadable server status");
            StatusMap::new()
        })
    }

    pub async fn save(&self, status: &StatusMap) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let json = serde_json::to_vec(status).map_err(|e| Error::Config(e.to_string()))?;
        let tmp = self.path.with_extension("json.tmp");
        write_private(&tmp, &json).await?;
        tokio::fs::rename(&tmp, &self.path).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(lines: &[&str]) -> Vec<OutputLine> {
        lines
            .iter()
            .map(|l| OutputLine::Stdout(l.to_string()))
            .collect()
    }

    #[test]
    fn reads_the_report() {
        let s = ServerStatus::from_output(
            &out(&[
                "patchbay:os=Debian GNU/Linux 12 (bookworm)",
                "bash  5.2-1 -> 5.2-2",
                "patchbay:updates=12",
                "patchbay:security=3",
                "patchbay:reboot=yes",
            ]),
            Utc::now(),
        )
        .unwrap();
        assert_eq!(s.os, "Debian GNU/Linux 12 (bookworm)");
        assert_eq!((s.updates, s.security, s.restart), (12, 3, true));
        assert!(s.needs_updates() && s.needs_restart());
        let outdated = ServerStatus {
            outdated: true,
            ..s
        };
        assert!(!outdated.needs_updates() && !outdated.needs_restart());
    }

    #[test]
    fn incomplete_report_is_not_up_to_date() {
        let lines = out(&["patchbay:os=Debian", "patchbay:updates="]);
        assert_eq!(ServerStatus::from_output(&lines, Utc::now()), None);
    }

    #[tokio::test]
    async fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("patchbay-status-{}", Uuid::new_v4()));
        let store = StatusStore::at(dir.join("status.json"));
        assert!(store.load().await.is_empty());
        let status = ServerStatus {
            checked_at: Utc::now(),
            os: "Fedora".into(),
            updates: 1,
            security: 0,
            restart: false,
            outdated: false,
        };
        let map = StatusMap::from([(Uuid::new_v4(), status)]);
        store.save(&map).await.unwrap();
        assert_eq!(store.load().await, map);
        std::fs::write(dir.join("status.json"), "broken").unwrap();
        assert!(store.load().await.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}

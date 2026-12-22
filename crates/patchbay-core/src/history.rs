//! Past jobs, one JSON file per job, newest `keep` kept.
//!
//! Location: `history/` in the platform data dir (`~/.local/share/patchbay` on Linux),
//! or next to the config file when `PATCHBAY_CONFIG` is set.

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::exec::RunStatus;
use crate::ssh::OutputLine;
use crate::{Error, Result};

/// A finished (or partly finished) job with all its output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: Uuid,
    pub started_at: DateTime<Utc>,
    pub command_id: Uuid,
    pub command_name: String,
    pub script: String,
    pub sudo: bool,
    pub servers: Vec<ServerRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerRecord {
    pub id: Uuid,
    pub name: String,
    pub host: String,
    /// `None` if the server never finished (app closed mid-run).
    pub status: Option<RunStatus>,
    #[serde(with = "millis")]
    pub duration: Duration,
    /// Lines dropped from the start because the output was too long.
    #[serde(default)]
    pub dropped: usize,
    pub output: Vec<OutputLine>,
}

/// What the history list shows, without the output.
#[derive(Debug, Clone)]
pub struct JobSummary {
    pub path: PathBuf,
    pub started_at: DateTime<Utc>,
    pub command_name: String,
    pub servers: usize,
    pub succeeded: usize,
}

impl JobRecord {
    pub fn summary(&self, path: PathBuf) -> JobSummary {
        JobSummary {
            path,
            started_at: self.started_at,
            command_name: self.command_name.clone(),
            servers: self.servers.len(),
            succeeded: self
                .servers
                .iter()
                .filter(|s| s.status == Some(RunStatus::Success))
                .count(),
        }
    }

    fn file_name(&self) -> String {
        format!(
            "{}_{}.json",
            self.started_at.format("%Y%m%dT%H%M%S%.3fZ"),
            self.id
        )
    }

    /// Plain-text report: a header, then every server's status and output.
    pub fn to_text(&self) -> String {
        use std::fmt::Write;
        let mut t = String::new();
        let started = self.started_at.with_timezone(&Local);
        let _ = writeln!(t, "Patchbay – {}", self.command_name);
        let _ = writeln!(t, "Started: {}", started.format("%Y-%m-%d %H:%M:%S %Z"));
        let _ = writeln!(
            t,
            "Command: {}{}",
            if self.sudo { "(sudo) " } else { "" },
            self.script
        );
        for s in &self.servers {
            let _ = writeln!(t, "\n=== {} ({}) ===", s.name, s.host);
            let _ = writeln!(
                t,
                "Status: {} · {:.1}s",
                s.status.as_ref().map_or("did not finish".into(), describe),
                s.duration.as_secs_f32()
            );
            if s.dropped > 0 {
                let _ = writeln!(t, "[{} earlier lines dropped]", s.dropped);
            }
            for line in &s.output {
                let _ = match line {
                    OutputLine::Stdout(l) => writeln!(t, "{l}"),
                    OutputLine::Stderr(l) => writeln!(t, "[stderr] {l}"),
                };
            }
        }
        t
    }
}

/// Short human-readable status.
pub fn describe(status: &RunStatus) -> String {
    match status {
        RunStatus::Success => "ok (exit 0)".into(),
        RunStatus::ExitCode { code } => format!("failed (exit {code})"),
        RunStatus::Failed { error } | RunStatus::AuthFailed { error } => format!("error: {error}"),
        RunStatus::Cancelled => "cancelled".into(),
        RunStatus::Skipped => "skipped".into(),
        RunStatus::JumpHost { name, problem, .. } => {
            format!("jump host {name}: {}", describe(problem))
        }
        RunStatus::TimedOut => "timed out".into(),
        RunStatus::HostKeyUnknown { .. } => "host key not trusted".into(),
        RunStatus::HostKeyChanged { fingerprint } => format!("HOST KEY CHANGED ({fingerprint})"),
        RunStatus::NeedsSecret { kind } => format!("{} needed", kind.label()),
        RunStatus::SecretRejected { kind } => format!("{} rejected", kind.label()),
    }
}

#[derive(Debug, Clone)]
pub struct HistoryStore {
    dir: PathBuf,
    keep: usize,
}

impl HistoryStore {
    pub const DEFAULT_KEEP: usize = 100;

    pub fn at(dir: impl Into<PathBuf>, keep: usize) -> Self {
        Self {
            dir: dir.into(),
            keep,
        }
    }

    /// Data dir, or next to the config file if `PATCHBAY_CONFIG` is set.
    pub fn default_location(config_file: &Path) -> Result<Self> {
        let dir = if std::env::var_os("PATCHBAY_CONFIG").is_some() {
            config_file
                .parent()
                .unwrap_or(Path::new("."))
                .join("history")
        } else {
            directories::ProjectDirs::from("", "", "patchbay")
                .ok_or_else(|| Error::Config("no home directory".into()))?
                .data_dir()
                .join("history")
        };
        // Folders created by older versions may be readable by other users.
        if dir.is_dir()
            && let Err(e) = make_private(&dir)
        {
            tracing::warn!(?dir, error = %e, "could not restrict access to the history");
        }
        Ok(Self::at(dir, Self::DEFAULT_KEEP))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Saves (or overwrites) a job, then deletes the oldest beyond `keep`.
    pub async fn save(&self, record: &JobRecord) -> Result<PathBuf> {
        tokio::fs::create_dir_all(&self.dir).await?;
        make_private(&self.dir)?;
        let path = self.dir.join(record.file_name());
        let json = serde_json::to_vec(record).map_err(|e| Error::Config(e.to_string()))?;
        let tmp = path.with_extension("json.tmp");
        write_private(&tmp, &json).await?;
        tokio::fs::rename(&tmp, &path).await?;
        self.prune().await?;
        Ok(path)
    }

    /// File names start with the timestamp, so name order is age order.
    async fn files(&self) -> Result<Vec<PathBuf>> {
        let mut files = vec![];
        let mut dir = match tokio::fs::read_dir(&self.dir).await {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
            Err(e) => return Err(e.into()),
        };
        while let Some(entry) = dir.next_entry().await? {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json") {
                files.push(path);
            }
        }
        files.sort();
        Ok(files)
    }

    async fn prune(&self) -> Result<()> {
        let files = self.files().await?;
        let excess = files.len().saturating_sub(self.keep);
        for old in &files[..excess] {
            let _ = tokio::fs::remove_file(old).await;
        }
        Ok(())
    }

    /// All jobs, newest first. Unreadable files are skipped.
    pub async fn list(&self) -> Result<Vec<JobSummary>> {
        let mut out = vec![];
        for path in self.files().await?.into_iter().rev() {
            match load(&path).await {
                Ok(r) => out.push(r.summary(path)),
                Err(e) => tracing::warn!(?path, error = %e, "skipping unreadable history file"),
            }
        }
        Ok(out)
    }
}

/// Command output can contain sensitive data: only the user may enter the folder.
/// (On Windows the user's profile folder is already private.)
fn make_private(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

/// Writes a new file that only the user can read.
pub(crate) async fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    // A leftover from a crash would keep its old permissions.
    let _ = tokio::fs::remove_file(path).await;
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path).await?;
    file.write_all(data).await?;
    file.flush().await
}

pub async fn load(path: &Path) -> Result<JobRecord> {
    let bytes = tokio::fs::read(path).await?;
    serde_json::from_slice(&bytes).map_err(|e| Error::Config(format!("{}: {e}", path.display())))
}

mod millis {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(d: &Duration, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(d.as_millis() as u64)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
        Ok(Duration::from_millis(u64::deserialize(d)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(minutes_ago: i64, ok: bool) -> JobRecord {
        JobRecord {
            id: Uuid::new_v4(),
            started_at: Utc::now() - chrono::Duration::minutes(minutes_ago),
            command_id: Uuid::new_v4(),
            command_name: format!("cmd {minutes_ago}"),
            script: "uptime".into(),
            sudo: false,
            servers: vec![ServerRecord {
                id: Uuid::new_v4(),
                name: "web-01".into(),
                host: "10.0.0.1".into(),
                status: Some(if ok {
                    RunStatus::Success
                } else {
                    RunStatus::ExitCode { code: 3 }
                }),
                duration: Duration::from_millis(1500),
                dropped: 0,
                output: vec![
                    OutputLine::Stdout("hello".into()),
                    OutputLine::Stderr("oops".into()),
                ],
            }],
        }
    }

    #[tokio::test]
    async fn save_list_load_and_prune() {
        let dir = std::env::temp_dir().join(format!("patchbay-hist-{}", Uuid::new_v4()));
        let store = HistoryStore::at(&dir, 3);
        for m in [50, 40, 30, 20, 10] {
            store.save(&record(m, m != 20)).await.unwrap();
        }
        let list = store.list().await.unwrap();
        assert_eq!(list.len(), 3, "only the newest 3 are kept");
        let names: Vec<_> = list.iter().map(|s| s.command_name.as_str()).collect();
        assert_eq!(names, ["cmd 10", "cmd 20", "cmd 30"], "newest first");
        assert_eq!(list[1].succeeded, 0);

        let loaded = load(&list[1].path).await.unwrap();
        assert_eq!(
            loaded.servers[0].status,
            Some(RunStatus::ExitCode { code: 3 })
        );
        assert_eq!(loaded.servers[0].duration, Duration::from_millis(1500));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn saving_twice_overwrites() {
        let dir = std::env::temp_dir().join(format!("patchbay-hist-{}", Uuid::new_v4()));
        let store = HistoryStore::at(&dir, 10);
        let mut r = record(1, false);
        store.save(&r).await.unwrap();
        r.servers[0].status = Some(RunStatus::Success);
        store.save(&r).await.unwrap();
        let list = store.list().await.unwrap();
        assert_eq!((list.len(), list[0].succeeded), (1, 1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn only_the_user_can_read_history() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let dir = std::env::temp_dir().join(format!("patchbay-hist-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = HistoryStore::at(&dir, 3)
            .save(&record(1, true))
            .await
            .unwrap();
        assert_eq!((mode(&dir), mode(&path)), (0o700, 0o600));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn text_export_contains_everything() {
        let t = record(0, false).to_text();
        assert!(t.contains("cmd 0"));
        assert!(t.contains("=== web-01 (10.0.0.1) ==="));
        assert!(t.contains("failed (exit 3)"));
        assert!(t.contains("hello\n[stderr] oops"));
    }
}

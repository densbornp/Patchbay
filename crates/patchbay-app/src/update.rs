//! GUI state of the self-update: the found version, its release notes (parsed once)
//! and how far downloading/installing got. The work itself is in
//! [`patchbay_core::update`].

use std::path::PathBuf;

use iced::Task;
use iced::widget::markdown;
use patchbay_core::update::{self, Install, Progress, Source, Update};

use crate::message::Message;

// TOKEN_KEY / TOKEN_MASKED, written by build.rs.
include!(concat!(env!("OUT_DIR"), "/update_token.rs"));

/// Read-only token for the (private) repository: `PATCHBAY_UPDATE_TOKEN` at run time
/// (for testing), else the one embedded at build time. `None` in local builds.
fn token() -> Option<String> {
    let runtime = std::env::var("PATCHBAY_UPDATE_TOKEN")
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    runtime.or_else(embedded)
}

/// The token from build time, unmasked.
fn embedded() -> Option<String> {
    (!TOKEN_MASKED.is_empty()).then(|| {
        TOKEN_MASKED
            .iter()
            .zip(TOKEN_KEY)
            .map(|(m, k)| char::from(m ^ k))
            .collect()
    })
}

pub fn source() -> Source {
    Source::github(token())
}

/// Result of the last check from the settings dialog ("Check now").
#[derive(Debug, Clone, Default, PartialEq)]
pub enum CheckState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Failed(String),
}

/// A newer version was found.
pub struct Available {
    pub update: Update,
    pub notes: Vec<Notes>,
    pub phase: Phase,
}

pub struct Notes {
    pub version: String,
    pub date: Option<String>,
    pub items: Vec<markdown::Item>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Ready,
    Downloading { done: u64, total: Option<u64> },
    Installing,
    Failed(String),
}

impl From<&update::ReleaseNotes> for Notes {
    fn from(n: &update::ReleaseNotes) -> Self {
        Self {
            version: n.version.to_string(),
            date: n.date.clone(),
            items: markdown::parse(&n.body).collect(),
        }
    }
}

/// Changelog of this build (`CHANGELOG.md`, embedded at compile time), up to the
/// running version.
pub fn changelog() -> Vec<Notes> {
    const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
    update::parse_changelog(CHANGELOG, &update::current_version())
        .iter()
        .map(Notes::from)
        .collect()
}

impl Available {
    pub fn new(update: Update) -> Self {
        let notes = update.notes.iter().map(Notes::from).collect();
        Self {
            update,
            notes,
            phase: Phase::Ready,
        }
    }

    /// Downloading or installing: can't be started twice.
    pub fn in_progress(&self) -> bool {
        matches!(self.phase, Phase::Downloading { .. } | Phase::Installing)
    }

    /// Short text for the badge.
    pub fn badge_label(&self) -> String {
        match &self.phase {
            Phase::Ready => format!("Update to {}", self.update.version),
            Phase::Downloading { done, total } => match percent(*done, *total) {
                Some(p) => format!("Downloading {p}%"),
                None => "Downloading…".into(),
            },
            Phase::Installing => "Installing…".into(),
            Phase::Failed(_) => format!("Update to {} failed", self.update.version),
        }
    }
}

pub fn percent(done: u64, total: Option<u64>) -> Option<u64> {
    total
        .filter(|&t| t > 0)
        .map(|t| (done.saturating_mul(100) / t).min(100))
}

pub fn check(install: Install, manual: bool) -> Task<Message> {
    Task::perform(
        async move {
            update::check(&source(), &update::current_version(), &install)
                .await
                .map_err(|e| format!("{e:#}"))
        },
        move |result| Message::UpdateChecked { manual, result },
    )
}

/// Downloads the package, reporting progress, then [`Message::UpdateDownloaded`].
pub fn download(update: Update, install: &Install) -> Task<Message> {
    let dir = install.download_dir();
    Task::run(
        iced::stream::channel(64, async move |mut out| {
            use futures::SinkExt;
            let (tx, mut rx) = tokio::sync::mpsc::channel::<Progress>(64);
            let mut progress_out = out.clone();
            let forward = async move {
                while let Some(p) = rx.recv().await {
                    let _ = progress_out.send(Message::UpdateProgress(p)).await;
                }
            };
            let source = source();
            let (result, ()) =
                futures::join!(update::download(&source, &update, &dir, tx), forward);
            let _ = out
                .send(Message::UpdateDownloaded(
                    result.map_err(|e| format!("{e:#}")),
                ))
                .await;
        }),
        |m| m,
    )
}

/// Installs the downloaded package (waits for the package manager / polkit prompt).
pub fn install(install: Install, package: PathBuf) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || update::install(&install, &package))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| format!("{e:#}"))
        },
        Message::UpdateInstalled,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_token_round_trips() {
        let built_with = option_env!("PATCHBAY_UPDATE_TOKEN").unwrap_or("").trim();
        assert_eq!(embedded().unwrap_or_default(), built_with);
    }

    #[test]
    fn embedded_changelog_has_the_running_version() {
        let notes = changelog();
        assert_eq!(
            notes.first().map(|n| n.version.clone()),
            Some(update::current_version().to_string()),
            "CHANGELOG.md needs a section for the version in Cargo.toml"
        );
    }

    #[test]
    fn percent_handles_unknown_and_zero_totals() {
        assert_eq!(percent(50, Some(200)), Some(25));
        assert_eq!(percent(300, Some(200)), Some(100));
        assert_eq!(percent(5, None), None);
        assert_eq!(percent(5, Some(0)), None);
    }

    #[test]
    fn notes_are_parsed_once() {
        let u = Update {
            version: update::Version::new(0, 2, 0),
            page: "https://example.com".into(),
            notes: vec![update::ReleaseNotes {
                version: update::Version::new(0, 2, 0),
                date: None,
                body: "### Added\n- Self-update".into(),
            }],
            asset: None,
            checksums: None,
        };
        let a = Available::new(u);
        assert_eq!(a.notes.len(), 1);
        assert!(!a.notes[0].items.is_empty());
        assert_eq!(a.badge_label(), "Update to 0.2.0");
    }
}

//! Host-key verification.
//!
//! A server key is trusted if it is in the user's `~/.ssh/known_hosts` **or** in
//! Patchbay's own known_hosts file (`<config dir>/known_hosts`). Keys the user
//! accepts in Patchbay are written only to Patchbay's file, so the OpenSSH file is
//! never modified. An unknown key must be accepted by the user (trust on first use);
//! a *changed* key is always a hard failure.

use std::path::{Path, PathBuf};

use russh::keys::known_hosts::{check_known_hosts_path, learn_known_hosts_path};
use russh::keys::{HashAlg, PublicKey};

use crate::{Error, Result};

/// Outcome of checking a server's host key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyStatus {
    Trusted,
    /// First contact: show the SHA256 fingerprint and ask the user.
    Unknown {
        fingerprint: String,
        key: String,
    },
    /// Key differs from the stored one: possible MITM, refuse to connect.
    Changed {
        fingerprint: String,
    },
}

/// Where host keys are looked up.
#[derive(Debug, Clone)]
pub struct KnownHosts {
    /// Read-only: the user's OpenSSH file.
    pub openssh: Option<PathBuf>,
    /// Read-write: keys accepted inside Patchbay.
    pub own: PathBuf,
}

impl KnownHosts {
    /// Patchbay's own file lives next to the config file.
    pub fn next_to(config_file: &Path) -> Self {
        let openssh = directories::BaseDirs::new().map(|d| d.home_dir().join(".ssh/known_hosts"));
        let dir = config_file.parent().unwrap_or(Path::new("."));
        Self {
            openssh,
            own: dir.join("known_hosts"),
        }
    }

    pub fn check(&self, host: &str, port: u16, key: &PublicKey) -> HostKeyStatus {
        let fingerprint = fingerprint(key);
        let files = self.openssh.iter().chain(std::iter::once(&self.own));
        for path in files {
            match check_known_hosts_path(host, port, key, path) {
                Ok(true) => return HostKeyStatus::Trusted,
                Ok(false) => {}
                Err(russh::keys::Error::KeyChanged { line }) => {
                    tracing::warn!(host, port, ?path, line, "host key changed");
                    return HostKeyStatus::Changed { fingerprint };
                }
                // Unreadable / unparsable file: treat as "not found here", but log it.
                Err(e) => tracing::warn!(?path, error = %e, "could not read known_hosts"),
            }
        }
        HostKeyStatus::Unknown {
            fingerprint,
            key: key.to_openssh().unwrap_or_default(),
        }
    }

    /// Remember `key` (OpenSSH format, as in [`HostKeyStatus::Unknown`]) for this host.
    pub fn trust(&self, host: &str, port: u16, key: &str) -> Result<()> {
        let key = PublicKey::from_openssh(key).map_err(|e| Error::Key(e.to_string()))?;
        learn_known_hosts_path(host, port, &key, &self.own).map_err(|e| Error::Key(e.to_string()))
    }
}

pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

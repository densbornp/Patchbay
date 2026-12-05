//! Host-key verification.
//!
//! Reads the user's `~/.ssh/known_hosts` plus Patchbay's own known_hosts file.
//! Unknown keys are surfaced to the GUI as a fingerprint the user must accept
//! (trust on first use); a *changed* key is always a hard failure.

/// Outcome of checking a server's host key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyStatus {
    Trusted,
    /// First contact: show the SHA256 fingerprint and ask the user.
    Unknown {
        fingerprint: String,
    },
    /// Key differs from the stored one: possible MITM, refuse to connect.
    Changed {
        fingerprint: String,
    },
}

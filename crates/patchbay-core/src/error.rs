use thiserror::Error;

/// Which secret a connection attempt is missing. The GUI asks the user for it
/// (later: reads it from the OS keyring) and retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    KeyPassphrase,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("config: {0}")]
    Config(String),
    #[error("could not connect to {host}: {reason}")]
    Connect { host: String, reason: String },
    #[error("authentication failed for {user}@{host}: {reason}")]
    Auth {
        user: String,
        host: String,
        reason: String,
    },
    #[error("{kind:?} required")]
    SecretRequired { kind: SecretKind },
    #[error("host key of {host} is not known yet ({fingerprint})")]
    HostKeyUnknown {
        host: String,
        fingerprint: String,
        /// The key in OpenSSH format, so the user can accept it.
        key: String,
    },
    #[error(
        "HOST KEY OF {host} HAS CHANGED ({fingerprint}) – possible man-in-the-middle attack, refusing to connect"
    )]
    HostKeyChanged { host: String, fingerprint: String },
    #[error("key file: {0}")]
    Key(String),
    #[error("command timed out after {0:?}")]
    Timeout(std::time::Duration),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Ssh(#[from] russh::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

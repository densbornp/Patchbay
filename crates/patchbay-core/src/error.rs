use thiserror::Error;

use crate::secrets::SecretKind;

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
    #[error("{} required", kind.label())]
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
    /// Connecting to a server's jump host failed.
    #[error("jump host {name}: {source}")]
    Jump {
        server: uuid::Uuid,
        name: String,
        source: Box<Error>,
    },
    /// The connection died before a command could be started.
    #[error("connection lost: {0}")]
    ConnectionLost(String),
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

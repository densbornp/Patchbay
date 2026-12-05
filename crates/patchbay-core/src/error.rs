use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("config: {0}")]
    Config(String),
    #[error("could not connect to {host}: {reason}")]
    Connect { host: String, reason: String },
    #[error("authentication failed for {user}@{host}")]
    Auth { user: String, host: String },
    #[error("host key for {host} is unknown or has changed")]
    HostKey { host: String },
    #[error("command timed out after {0:?}")]
    Timeout(std::time::Duration),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Ssh(#[from] russh::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

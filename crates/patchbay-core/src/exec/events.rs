use std::time::Duration;

use uuid::Uuid;

use crate::SecretKind;
use crate::ssh::OutputLine;

/// One "run this command on these servers" request.
pub type JobId = Uuid;

/// Everything the GUI needs to render progress. Emitted per server, in order.
#[derive(Debug, Clone)]
pub enum ExecEvent {
    Connecting {
        job: JobId,
        server: Uuid,
    },
    Started {
        job: JobId,
        server: Uuid,
    },
    Output {
        job: JobId,
        server: Uuid,
        line: OutputLine,
    },
    Finished {
        job: JobId,
        server: Uuid,
        status: RunStatus,
        duration: Duration,
    },
    /// All servers of the job are done.
    JobDone {
        job: JobId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStatus {
    Success,
    ExitCode(u32),
    Failed(String),
    /// Server rejected the login (e.g. agent keys not authorized).
    AuthFailed(String),
    Cancelled,
    TimedOut,
    /// The user must accept the server's host key, then the run can be retried.
    HostKeyUnknown {
        fingerprint: String,
        key: String,
    },
    /// The server's key changed. Never auto-retried.
    HostKeyChanged {
        fingerprint: String,
    },
    /// A password / passphrase is needed, then the run can be retried.
    NeedsSecret(SecretKind),
    /// The stored secret was wrong (and has been forgotten); ask again and retry.
    SecretRejected(SecretKind),
}

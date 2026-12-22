use std::time::Duration;

use serde::{Deserialize, Serialize};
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
    /// The command is done; waiting until the server has restarted.
    Restarting {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RunStatus {
    Success,
    ExitCode {
        code: u32,
    },
    Failed {
        error: String,
    },
    /// Server rejected the login (e.g. agent keys not authorized).
    AuthFailed {
        error: String,
    },
    Cancelled,
    /// Not started, because the command failed on another server before.
    Skipped,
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
    NeedsSecret {
        kind: SecretKind,
    },
    /// The stored secret was wrong (and has been forgotten); ask again and retry.
    SecretRejected {
        kind: SecretKind,
    },
    /// The jump host could not be used, for the reason in `problem`.
    JumpHost {
        server: Uuid,
        name: String,
        problem: Box<RunStatus>,
    },
}

impl RunStatus {
    /// What went wrong, no matter if on the server itself or its jump host.
    pub fn problem(&self) -> &RunStatus {
        match self {
            RunStatus::JumpHost { problem, .. } => problem.problem(),
            other => other,
        }
    }
}

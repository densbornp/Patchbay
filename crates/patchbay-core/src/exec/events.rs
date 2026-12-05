use uuid::Uuid;

use crate::ssh::session::OutputLine;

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
    Cancelled,
    TimedOut,
}

use tokio::sync::mpsc;

use super::{ExecEvent, JobId};
use crate::config::{CommandTemplate, Server, Settings};

/// Fans a command out to many servers with bounded parallelism
/// (`Settings::max_parallel`) and reports progress as [`ExecEvent`]s.
pub struct Executor {
    settings: Settings,
    events: mpsc::Sender<ExecEvent>,
}

impl Executor {
    pub fn new(settings: Settings, events: mpsc::Sender<ExecEvent>) -> Self {
        Self { settings, events }
    }

    /// Starts the job in the background and returns its id immediately.
    pub fn run(&self, command: &CommandTemplate, servers: &[Server]) -> JobId {
        let job = JobId::new_v4();
        let _ = (command, servers, &self.settings, &self.events);
        // phase 3: spawn one task per server behind a Semaphore(max_parallel),
        // each: Session::connect -> exec -> Finished; finally JobDone.
        job
    }

    pub fn cancel(&self, job: JobId) {
        let _ = job; // phase 3: CancellationToken per job
    }
}

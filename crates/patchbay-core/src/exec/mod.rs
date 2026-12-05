//! Running commands on one or many servers.

mod events;
mod executor;

pub use events::{ExecEvent, JobId, RunStatus};
pub use executor::Executor;

//! Running commands on one or many servers.

mod builtin;
mod command;
mod events;
mod job;
mod restart;
mod run;

pub use builtin::{CHECK_ID, RESTART_ID, builtin};
pub use command::{Plan, plan, shell_quote};
pub use events::{ExecEvent, JobId, RunStatus};
pub use job::run_job;
pub use run::{RunRequest, run_on_server, test_connection};

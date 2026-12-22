//! Waiting for a server that is restarting.

use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use super::run::{connect_error, open};
use super::{ExecEvent, RunRequest, RunStatus};
use crate::ssh::{ExitStatus, OutputLine, Session};
use crate::{Error, Result};

/// Pause between two connection attempts.
const RETRY: Duration = Duration::from_secs(3);
/// The same after a refused login, so that tools like fail2ban don't lock us out.
const RETRY_AUTH: Duration = Duration::from_secs(10);
/// Servers refuse logins for a while when shutting down and booting (`pam_nologin`);
/// after this long it's a real problem.
const AUTH_PATIENCE: Duration = Duration::from_secs(120);
/// A server still running after this long is not going to restart.
const SHUTDOWN_PATIENCE: Duration = Duration::from_secs(300);

/// Prints an id that is different after every boot (Linux, macOS).
const BOOT_ID: &str =
    "cat /proc/sys/kernel/random/boot_id 2>/dev/null || sysctl -n kern.bootsessionuuid";

/// `None` if the server has no such id.
pub async fn boot_id(session: &Session) -> Result<Option<String>> {
    let (status, out) = session.exec_output(BOOT_ID).await?;
    let id = out.trim();
    Ok((status == ExitStatus::Code(0) && !id.is_empty()).then(|| id.to_string()))
}

/// How the wait ended.
pub enum Restart {
    Done,
    /// The server is still running since before the command.
    DidNotHappen,
    Failed(RunStatus),
}

/// Waits until the server can be reached again and has a boot id other than `before`.
pub async fn wait(req: &RunRequest, before: &str, events: &mpsc::Sender<ExecEvent>) -> Restart {
    let (job, server) = (req.job, req.server.id);
    let say = async |text: String| {
        let line = OutputLine::Stdout(format!("[Patchbay] {text}"));
        let _ = events.send(ExecEvent::Output { job, server, line }).await;
    };
    let _ = events.send(ExecEvent::Restarting { job, server }).await;
    say("Waiting for the server to restart…".into()).await;

    let started = Instant::now();
    let limit = Duration::from_secs(req.settings.restart_timeout_secs);
    let mut refused_since = None::<Instant>;
    loop {
        // Not `connect`: a login refused while booting must not delete the password.
        let attempt = async {
            let session = open(req.route()).await?;
            let id = boot_id(&session).await;
            let _ = session.disconnect().await;
            id
        };
        let mut pause = RETRY;
        let problem = match attempt.await {
            Ok(Some(id)) if id != before => {
                say(format!("Back after {} s.", started.elapsed().as_secs())).await;
                return Restart::Done;
            }
            Ok(_) => {
                refused_since = None;
                if started.elapsed() >= SHUTDOWN_PATIENCE.min(limit) {
                    return Restart::DidNotHappen;
                }
                None
            }
            Err(e) => {
                let cause = match &e {
                    Error::Jump { source, .. } => source,
                    e => e,
                };
                match cause {
                    Error::Auth { .. } => {
                        let since = *refused_since.get_or_insert_with(Instant::now);
                        if since.elapsed() >= AUTH_PATIENCE {
                            return Restart::Failed(connect_error(e));
                        }
                        pause = RETRY_AUTH;
                    }
                    // Waiting doesn't help here.
                    Error::HostKeyUnknown { .. }
                    | Error::HostKeyChanged { .. }
                    | Error::SecretRequired { .. } => {
                        return Restart::Failed(connect_error(e));
                    }
                    _ => refused_since = None,
                }
                Some(e)
            }
        };
        if started.elapsed() >= limit {
            let reason = problem.map_or(String::new(), |e| format!(": {e}"));
            return Restart::Failed(RunStatus::Failed {
                error: format!(
                    "the server did not come back within {} s{reason}",
                    limit.as_secs()
                ),
            });
        }
        tokio::time::sleep(pause).await;
    }
}

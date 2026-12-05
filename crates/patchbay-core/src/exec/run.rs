use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::command::remote_command;
use super::{ExecEvent, JobId, RunStatus};
use crate::Error;
use crate::config::{CommandTemplate, Server, Settings};
use crate::ssh::{ConnectOptions, ExitStatus, Interrupt, KnownHosts, OutputLine, Session};

/// Everything needed to run one command on one server.
#[derive(Debug, Clone)]
pub struct RunRequest {
    pub job: JobId,
    pub server: Server,
    pub command: CommandTemplate,
    pub settings: Settings,
    pub known_hosts: KnownHosts,
    pub secret: Option<String>,
}

/// Connects, runs the command and reports every step as an [`ExecEvent`].
/// Never returns an error: failures end up as [`ExecEvent::Finished`].
pub async fn run_on_server(
    req: RunRequest,
    events: mpsc::Sender<ExecEvent>,
    cancel: CancellationToken,
) {
    let (job, server_id) = (req.job, req.server.id);
    let started = Instant::now();
    let status = run(req, &events, &cancel).await;
    let _ = events
        .send(ExecEvent::Finished {
            job,
            server: server_id,
            status,
            duration: started.elapsed(),
        })
        .await;
}

async fn run(
    req: RunRequest,
    events: &mpsc::Sender<ExecEvent>,
    cancel: &CancellationToken,
) -> RunStatus {
    let (job, server) = (req.job, req.server.id);
    if cancel.is_cancelled() {
        return RunStatus::Cancelled;
    }
    let _ = events.send(ExecEvent::Connecting { job, server }).await;

    let opts = ConnectOptions {
        timeout: Duration::from_secs(req.settings.connect_timeout_secs),
        known_hosts: req.known_hosts,
        secret: req.secret,
    };
    let session = tokio::select! {
        r = Session::connect(&req.server, opts) => match r {
            Ok(s) => s,
            Err(e) => return connect_error(e),
        },
        _ = cancel.cancelled() => return RunStatus::Cancelled,
    };
    let _ = events.send(ExecEvent::Started { job, server }).await;

    let (tx, mut rx) = mpsc::channel::<OutputLine>(256);
    let forward = {
        let events = events.clone();
        tokio::spawn(async move {
            while let Some(line) = rx.recv().await {
                let _ = events.send(ExecEvent::Output { job, server, line }).await;
            }
        })
    };

    let timeout = Duration::from_secs(
        req.command
            .timeout_secs
            .unwrap_or(req.settings.command_timeout_secs),
    );
    let result = session
        .exec(&remote_command(&req.command), tx, cancel, timeout)
        .await;
    let _ = forward.await;
    let _ = session.disconnect().await;

    match result {
        Err(e) => RunStatus::Failed(e.to_string()),
        Ok((_, Some(Interrupt::Cancelled))) => RunStatus::Cancelled,
        Ok((_, Some(Interrupt::TimedOut))) => RunStatus::TimedOut,
        Ok((ExitStatus::Code(0), None)) => RunStatus::Success,
        Ok((ExitStatus::Code(n), None)) => RunStatus::ExitCode(n),
        Ok((ExitStatus::Signal(s), None)) => RunStatus::Failed(format!("killed by signal {s}")),
        Ok((ExitStatus::Unknown, None)) => {
            RunStatus::Failed("connection closed without exit status".into())
        }
    }
}

fn connect_error(e: Error) -> RunStatus {
    match e {
        Error::HostKeyUnknown {
            fingerprint, key, ..
        } => RunStatus::HostKeyUnknown { fingerprint, key },
        Error::HostKeyChanged { fingerprint, .. } => RunStatus::HostKeyChanged { fingerprint },
        Error::SecretRequired { kind } => RunStatus::NeedsSecret(kind),
        Error::Auth { reason, .. } => RunStatus::AuthFailed(reason),
        other => RunStatus::Failed(other.to_string()),
    }
}

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::command::{CANCEL_LINE, Plan, SUDO_NOPASSWD_CHECK, SUDO_PASSWORD_CHECK, plan};
use super::{ExecEvent, JobId, RunStatus};
use crate::config::{AuthMethod, CommandTemplate, Server, Settings};
use crate::ssh::{
    ConnectOptions, ExitStatus, Interrupt, KnownHosts, OutputLine, Session, SessionPool,
};
use crate::{Error, SecretKind, SecretStore};

/// Everything needed to run one command on one server.
#[derive(Debug, Clone)]
pub struct RunRequest {
    pub job: JobId,
    pub server: Server,
    pub command: CommandTemplate,
    pub settings: Settings,
    pub known_hosts: KnownHosts,
    pub secrets: Arc<SecretStore>,
    pub pool: Arc<SessionPool>,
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

/// The secret the server's login method may need.
fn login_secret_kind(server: &Server) -> Option<SecretKind> {
    match server.auth {
        AuthMethod::Agent => None,
        AuthMethod::KeyFile { .. } => Some(SecretKind::KeyPassphrase),
        AuthMethod::Password => Some(SecretKind::Password),
    }
}

/// Reads a secret without blocking the async runtime (keyring calls block).
async fn get_secret(
    secrets: &Arc<SecretStore>,
    server: uuid::Uuid,
    kind: SecretKind,
) -> Option<String> {
    let secrets = secrets.clone();
    tokio::task::spawn_blocking(move || secrets.get(server, kind))
        .await
        .ok()
        .flatten()
}

async fn forget_secret(secrets: &Arc<SecretStore>, server: uuid::Uuid, kind: SecretKind) {
    let secrets = secrets.clone();
    let _ = tokio::task::spawn_blocking(move || secrets.forget(server, kind)).await;
}

/// Connects to a server and disconnects again; used by "Test connection".
pub async fn test_connection(
    server: Server,
    settings: Settings,
    known_hosts: KnownHosts,
    secrets: Arc<SecretStore>,
) -> RunStatus {
    match connect(&server, &settings, known_hosts, &secrets).await {
        Ok(session) => {
            let _ = session.disconnect().await;
            RunStatus::Success
        }
        Err(status) => status,
    }
}

async fn connect(
    server: &Server,
    settings: &Settings,
    known_hosts: KnownHosts,
    secrets: &Arc<SecretStore>,
) -> Result<Session, RunStatus> {
    let kind = login_secret_kind(server);
    let secret = match kind {
        Some(kind) => get_secret(secrets, server.id, kind).await,
        None => None,
    };
    let used_secret = secret.is_some();
    let opts = ConnectOptions {
        timeout: Duration::from_secs(settings.connect_timeout_secs),
        known_hosts,
        secret,
    };
    match Session::connect(server, opts).await {
        Ok(s) => Ok(s),
        // A stored password/passphrase was wrong: forget it so the user is asked again.
        Err(Error::Auth { .. }) if used_secret => {
            let kind = kind.expect("secret implies kind");
            forget_secret(secrets, server.id, kind).await;
            Err(RunStatus::SecretRejected { kind })
        }
        Err(e) => Err(connect_error(e)),
    }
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
    // A pooled connection may have died since its last use (server rebooted, network
    // change). Nothing has run then, so reconnect once and try again.
    for attempt in 0..2 {
        let connect = || async {
            let _ = events.send(ExecEvent::Connecting { job, server }).await;
            connect(
                &req.server,
                &req.settings,
                req.known_hosts.clone(),
                &req.secrets,
            )
            .await
        };
        let (session, reused) = tokio::select! {
            r = req.pool.get(&req.server, connect) => match r {
                Ok(s) => s,
                Err(status) => return status,
            },
            _ = cancel.cancelled() => return RunStatus::Cancelled,
        };

        // The sudo checks are short and can simply be abandoned on cancel; the command
        // itself is terminated on cancel (see `Running::collect`).
        let prepared = tokio::select! {
            p = prepare(&session, &req) => p,
            _ = cancel.cancelled() => Err(Outcome::Done(RunStatus::Cancelled)),
        };
        let outcome = match prepared {
            Ok((command, stdin)) => execute(&session, &req, &command, stdin, events, cancel).await,
            Err(outcome) => outcome,
        };
        match outcome {
            Outcome::Lost(reason) => {
                req.pool.invalidate(server).await;
                if !(reused && attempt == 0) {
                    return RunStatus::Failed {
                        error: format!("connection lost: {reason}"),
                    };
                }
                tracing::info!(%server, %reason, "pooled connection was dead, reconnecting");
            }
            Outcome::Done(status) => {
                req.pool.release(server).await;
                return status;
            }
        }
    }
    unreachable!("second attempt always returns")
}

enum Outcome {
    Done(RunStatus),
    /// The connection died before the command started.
    Lost(String),
}

impl From<Error> for Outcome {
    fn from(e: Error) -> Self {
        match e {
            Error::ConnectionLost(reason) => Outcome::Lost(reason),
            other => Outcome::Done(RunStatus::Failed {
                error: other.to_string(),
            }),
        }
    }
}

/// Decides the exact command line (and stdin) to run, checking sudo first if needed.
async fn prepare(
    session: &Session,
    req: &RunRequest,
) -> Result<(String, Option<Vec<u8>>), Outcome> {
    let server = req.server.id;
    Ok(match plan(&req.command) {
        Plan::Plain(cmd) => (cmd, None),
        Plan::Sudo {
            no_password,
            with_password,
        } => match session.exec_quiet(SUDO_NOPASSWD_CHECK, None).await {
            Err(e) => return Err(e.into()),
            Ok(ExitStatus::Code(0)) => (no_password, None),
            Ok(_) => {
                let kind = SecretKind::SudoPassword;
                let Some(password) = get_secret(&req.secrets, server, kind).await else {
                    return Err(Outcome::Done(RunStatus::NeedsSecret { kind }));
                };
                let stdin = format!("{password}\n").into_bytes();
                match session.exec_quiet(SUDO_PASSWORD_CHECK, Some(&stdin)).await {
                    Err(e) => return Err(e.into()),
                    Ok(ExitStatus::Code(0)) => (with_password, Some(stdin)),
                    Ok(_) => {
                        forget_secret(&req.secrets, server, kind).await;
                        return Err(Outcome::Done(RunStatus::SecretRejected { kind }));
                    }
                }
            }
        },
    })
}

async fn execute(
    session: &Session,
    req: &RunRequest,
    command: &str,
    stdin: Option<Vec<u8>>,
    events: &mpsc::Sender<ExecEvent>,
    cancel: &CancellationToken,
) -> Outcome {
    let (job, server) = (req.job, req.server.id);
    // SIGTERM can't reach a command that runs as root; sudo commands watch stdin.
    let cancel_line = req.command.sudo.then_some(CANCEL_LINE);
    let running = match session.start(command, stdin.as_deref(), cancel_line).await {
        Ok(r) => r,
        Err(e) => return e.into(),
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
    let result = running.collect(tx, cancel, timeout).await;
    let _ = forward.await;

    Outcome::Done(match result {
        (_, Some(Interrupt::Cancelled)) => RunStatus::Cancelled,
        (_, Some(Interrupt::TimedOut)) => RunStatus::TimedOut,
        (ExitStatus::Code(0), None) => RunStatus::Success,
        (ExitStatus::Code(n), None) => RunStatus::ExitCode { code: n },
        (ExitStatus::Signal(s), None) => RunStatus::Failed {
            error: format!("killed by signal {s}"),
        },
        (ExitStatus::Unknown, None) => RunStatus::Failed {
            error: "connection closed without exit status".into(),
        },
    })
}

fn connect_error(e: Error) -> RunStatus {
    match e {
        Error::HostKeyUnknown {
            fingerprint, key, ..
        } => RunStatus::HostKeyUnknown { fingerprint, key },
        Error::HostKeyChanged { fingerprint, .. } => RunStatus::HostKeyChanged { fingerprint },
        Error::SecretRequired { kind } => RunStatus::NeedsSecret { kind },
        Error::Auth { reason, .. } => RunStatus::AuthFailed { error: reason },
        other => RunStatus::Failed {
            error: other.to_string(),
        },
    }
}

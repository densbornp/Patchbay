use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::command::{
    CANCEL_LINE, Plan, SUDO_NOPASSWD_CHECK, SUDO_PASSWORD_CHECK, plan, shell_quote,
};
use super::restart::{self, Restart};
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
    /// Jump hosts to go through, outermost first ([`crate::config::Config::jump_hosts`]).
    pub jump_hosts: Vec<Server>,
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

/// How to reach and log in to a server.
#[derive(Clone, Copy)]
pub(super) struct Route<'a> {
    pub server: &'a Server,
    /// Jump hosts to go through, outermost first.
    pub jump_hosts: &'a [Server],
    pub settings: &'a Settings,
    pub known_hosts: &'a KnownHosts,
    pub secrets: &'a Arc<SecretStore>,
    /// Keeps the jump hosts' connections, so all servers behind one share it.
    pub pool: &'a SessionPool,
}

impl RunRequest {
    pub(super) fn route(&self) -> Route<'_> {
        Route {
            server: &self.server,
            jump_hosts: &self.jump_hosts,
            settings: &self.settings,
            known_hosts: &self.known_hosts,
            secrets: &self.secrets,
            pool: &self.pool,
        }
    }
}

/// Connects to a server and disconnects again; used by "Test connection".
pub async fn test_connection(
    server: Server,
    jump_hosts: Vec<Server>,
    settings: Settings,
    known_hosts: KnownHosts,
    secrets: Arc<SecretStore>,
    pool: Arc<SessionPool>,
) -> RunStatus {
    let route = Route {
        server: &server,
        jump_hosts: &jump_hosts,
        settings: &settings,
        known_hosts: &known_hosts,
        secrets: &secrets,
        pool: &pool,
    };
    match connect(route).await {
        Ok(session) => {
            let _ = session.disconnect().await;
            RunStatus::Success
        }
        Err(status) => status,
    }
}

/// Connects to one server with its stored secret, if there is one.
async fn login(
    route: Route<'_>,
    server: &Server,
    via: Option<Arc<Session>>,
) -> crate::Result<Session> {
    let secret = match login_secret_kind(server) {
        Some(kind) => get_secret(route.secrets, server.id, kind).await,
        None => None,
    };
    let opts = ConnectOptions {
        timeout: Duration::from_secs(route.settings.connect_timeout_secs),
        known_hosts: route.known_hosts.clone(),
        secret,
        via,
    };
    Session::connect(server, opts).await
}

/// Connects through all jump hosts. Never deletes a stored secret.
pub(super) async fn open(route: Route<'_>) -> crate::Result<Session> {
    let mut retried = false;
    loop {
        let mut jumps: Vec<Arc<Session>> = vec![];
        let result = async {
            for jump in route.jump_hosts {
                let via = jumps.last().cloned();
                let connect = || login(route, jump, via);
                let (session, _) =
                    route
                        .pool
                        .get(jump, connect)
                        .await
                        .map_err(|e| Error::Jump {
                            server: jump.id,
                            name: jump.name.clone(),
                            source: Box::new(e),
                        })?;
                jumps.push(session);
            }
            login(route, route.server, jumps.last().cloned()).await
        }
        .await;
        // A pooled connection to a jump host may have died unnoticed: once more, afresh.
        if result.is_err() && !retried && jumps.iter().any(|j| j.is_closed()) {
            retried = true;
            for jump in route.jump_hosts {
                route.pool.invalidate(jump.id).await;
            }
            continue;
        }
        return result;
    }
}

/// Like [`open`], but a stored secret that is rejected is deleted, so the user is asked
/// again.
async fn connect(route: Route<'_>) -> Result<Session, RunStatus> {
    let error = match open(route).await {
        Ok(session) => return Ok(session),
        Err(e) => e,
    };
    let (server, cause) = match &error {
        Error::Jump { server, source, .. } => (
            route.jump_hosts.iter().find(|j| j.id == *server),
            source.as_ref(),
        ),
        e => (Some(route.server), e),
    };
    if let (Error::Auth { .. }, Some(server)) = (cause, server)
        && let Some(kind) = login_secret_kind(server)
        && get_secret(route.secrets, server.id, kind).await.is_some()
    {
        forget_secret(route.secrets, server.id, kind).await;
        let rejected = RunStatus::SecretRejected { kind };
        return Err(match error {
            Error::Jump { server, name, .. } => RunStatus::JumpHost {
                server,
                name,
                problem: Box::new(rejected),
            },
            _ => rejected,
        });
    }
    Err(connect_error(error))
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
            connect(req.route()).await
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
            Ok(prepared) => execute(&session, &req, prepared, events, cancel).await,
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
            Outcome::Restarting { boot_id, status } => {
                req.pool.invalidate(server).await;
                return tokio::select! {
                    r = restart::wait(&req, &boot_id, events) => match r {
                        Restart::Done => RunStatus::Success,
                        Restart::Failed(status) => status,
                        Restart::DidNotHappen if status != RunStatus::Success => status,
                        Restart::DidNotHappen => RunStatus::Failed {
                            error: "the command finished, but the server did not restart".into(),
                        },
                    },
                    _ = cancel.cancelled() => RunStatus::Cancelled,
                };
            }
        }
    }
    unreachable!("second attempt always returns")
}

enum Outcome {
    Done(RunStatus),
    /// The connection died before the command started.
    Lost(String),
    /// The command ended with `status` and the server should be restarting now.
    Restarting {
        boot_id: String,
        status: RunStatus,
    },
}

/// What exactly to run on the server.
struct Prepared {
    command: String,
    stdin: Option<Vec<u8>>,
    /// See [`Session::start`].
    cancel_line: Option<&'static str>,
    /// Set if the command restarts the server: the boot id before that.
    boot_id: Option<String>,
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
async fn prepare(session: &Session, req: &RunRequest) -> Result<Prepared, Outcome> {
    let server = req.server.id;
    let boot_id = if req.command.wait_for_restart {
        let id = restart::boot_id(session).await?;
        if id.is_none() {
            let error = "nothing was run: this server doesn't tell when it was started, so \
                         Patchbay can't wait for its restart";
            return Err(Outcome::Done(RunStatus::Failed {
                error: error.into(),
            }));
        }
        id
    } else {
        None
    };
    // SIGTERM can't reach a command that runs as root; sudo commands watch stdin.
    let mut cancel_line = Some(CANCEL_LINE);
    let (command, stdin) = match plan(&req.command) {
        Plan::Plain(cmd) => {
            cancel_line = None;
            (cmd, None)
        }
        // Already root: sudo is not needed and may not even be installed.
        Plan::Sudo { .. } if req.server.user == "root" => {
            cancel_line = None;
            (format!("sh -c {}", shell_quote(&req.command.script)), None)
        }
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
    };
    Ok(Prepared {
        command,
        stdin,
        cancel_line,
        boot_id,
    })
}

async fn execute(
    session: &Session,
    req: &RunRequest,
    prepared: Prepared,
    events: &mpsc::Sender<ExecEvent>,
    cancel: &CancellationToken,
) -> Outcome {
    let (job, server) = (req.job, req.server.id);
    let Prepared {
        command,
        stdin,
        cancel_line,
        boot_id,
    } = prepared;
    let running = match session.start(&command, stdin.as_deref(), cancel_line).await {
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

    // A shutdown ends the connection or kills the command, sometimes before it's done. If
    // the server vanishes silently, the command seems to hang until its timeout.
    let may_restart = matches!(
        result,
        (_, Some(Interrupt::TimedOut))
            | (ExitStatus::Unknown | ExitStatus::Signal(_), None)
            | (ExitStatus::Code(0 | 129..), None)
    );
    let status = match result {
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
    };
    match boot_id {
        Some(boot_id) if may_restart => Outcome::Restarting { boot_id, status },
        _ => Outcome::Done(status),
    }
}

pub(super) fn connect_error(e: Error) -> RunStatus {
    match e {
        Error::HostKeyUnknown {
            fingerprint, key, ..
        } => RunStatus::HostKeyUnknown { fingerprint, key },
        Error::Jump {
            server,
            name,
            source,
        } => RunStatus::JumpHost {
            server,
            name,
            problem: Box::new(connect_error(*source)),
        },
        Error::HostKeyChanged { fingerprint, .. } => RunStatus::HostKeyChanged { fingerprint },
        Error::SecretRequired { kind } => RunStatus::NeedsSecret { kind },
        Error::Auth { reason, .. } => RunStatus::AuthFailed { error: reason },
        other => RunStatus::Failed {
            error: other.to_string(),
        },
    }
}

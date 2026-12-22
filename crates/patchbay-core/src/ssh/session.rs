use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::PublicKeyOrCertificate;
use russh::{ChannelMsg, Disconnect, Sig};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::auth;
use super::known_hosts::{HostKeyStatus, KnownHosts};
use crate::config::Server;
use crate::{Error, Result};

/// A line of remote output.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputLine {
    Stdout(String),
    Stderr(String),
}

/// How a remote command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitStatus {
    Code(u32),
    Signal(String),
    /// Channel closed without reporting a status.
    Unknown,
}

/// Why a command was stopped before it finished on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interrupt {
    Cancelled,
    TimedOut,
}

/// After `SIGTERM`, how long the remote command gets to exit before the channel is closed.
const TERM_GRACE: Duration = Duration::from_secs(5);

/// One authenticated SSH connection to a server. Several commands can be run on
/// it one after another without reconnecting.
pub struct Session {
    handle: Handle<Client>,
    /// The jump host's connection this one runs through; kept open as long as it is used.
    _via: Option<Arc<Session>>,
}

/// russh event handler: only verifies the host key.
struct Client {
    host: String,
    port: u16,
    known_hosts: KnownHosts,
    /// What `check_server_key` saw, so `connect` can report *why* it failed.
    verdict: Arc<Mutex<Option<HostKeyStatus>>>,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let status = self
            .known_hosts
            .check(&self.host, self.port, &key.public_key());
        let trusted = status == HostKeyStatus::Trusted;
        *self.verdict.lock().unwrap() = Some(status);
        Ok(trusted)
    }
}

pub struct ConnectOptions {
    pub timeout: Duration,
    pub known_hosts: KnownHosts,
    /// Password or key passphrase, depending on the server's auth method.
    pub secret: Option<String>,
    /// Connection to the jump host, if the server is only reachable through one.
    pub via: Option<Arc<Session>>,
}

impl Session {
    pub async fn connect(server: &Server, opts: ConnectOptions) -> Result<Self> {
        let config = Arc::new(client::Config {
            keepalive_interval: Some(Duration::from_secs(30)),
            ..Default::default()
        });
        let verdict = Arc::new(Mutex::new(None));
        let handler = Client {
            host: server.host.clone(),
            port: server.port,
            known_hosts: opts.known_hosts,
            verdict: verdict.clone(),
        };

        let connect = async {
            let Some(via) = &opts.via else {
                return client::connect(config, (server.host.as_str(), server.port), handler).await;
            };
            let tunnel = via
                .handle
                .channel_open_direct_tcpip(&server.host, server.port.into(), "127.0.0.1", 0)
                .await?;
            client::connect_stream(config, tunnel.into_stream(), handler).await
        };
        let result = tokio::time::timeout(opts.timeout, connect)
            .await
            .map_err(|_| Error::Connect {
                host: server.host.clone(),
                reason: format!("timed out after {:?}", opts.timeout),
            })?;

        let mut handle = match result {
            Ok(handle) => handle,
            Err(e) => {
                return Err(match verdict.lock().unwrap().take() {
                    Some(HostKeyStatus::Unknown { fingerprint, key }) => Error::HostKeyUnknown {
                        host: server.host.clone(),
                        fingerprint,
                        key,
                    },
                    Some(HostKeyStatus::Changed { fingerprint }) => Error::HostKeyChanged {
                        host: server.host.clone(),
                        fingerprint,
                    },
                    _ => Error::Connect {
                        host: server.host.clone(),
                        reason: e.to_string(),
                    },
                });
            }
        };

        auth::authenticate(&mut handle, server, opts.secret.as_deref()).await?;
        Ok(Self {
            handle,
            _via: opts.via,
        })
    }

    /// Starts `command` in a new channel. `stdin` (e.g. a sudo password) is written
    /// first, then stdin is closed, so commands that wait for more input fail fast
    /// instead of hanging.
    ///
    /// With `cancel_line`, stdin stays open and an interrupt writes that line to it
    /// instead of sending `SIGTERM`; the command has to stop itself when it reads it.
    ///
    /// Fails with [`Error::ConnectionLost`] if the connection is gone – nothing has
    /// run on the server then, so the caller may safely reconnect and try again.
    pub async fn start(
        &self,
        command: &str,
        stdin: Option<&[u8]>,
        cancel_line: Option<&'static str>,
    ) -> Result<Running> {
        let lost = |e: russh::Error| Error::ConnectionLost(e.to_string());
        let channel = self.handle.channel_open_session().await.map_err(lost)?;
        channel.exec(true, command).await.map_err(lost)?;
        if let Some(data) = stdin {
            channel.data_bytes(data.to_vec()).await?;
        }
        if cancel_line.is_none() {
            channel.eof().await?;
        }
        Ok(Running {
            channel,
            cancel_line,
        })
    }

    /// [`start`](Self::start) + [`Running::collect`].
    pub async fn exec(
        &self,
        command: &str,
        stdin: Option<&[u8]>,
        out: mpsc::Sender<OutputLine>,
        cancel: &CancellationToken,
        timeout: Duration,
    ) -> Result<(ExitStatus, Option<Interrupt>)> {
        Ok(self
            .start(command, stdin, None)
            .await?
            .collect(out, cancel, timeout)
            .await)
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    /// Runs a short helper command (e.g. a sudo check), discarding its output.
    pub async fn exec_quiet(&self, command: &str, stdin: Option<&[u8]>) -> Result<ExitStatus> {
        let (tx, mut rx) = mpsc::channel(16);
        let drain = tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let never = CancellationToken::new();
        let (status, _) = self
            .exec(command, stdin, tx, &never, Duration::from_secs(30))
            .await?;
        let _ = drain.await;
        Ok(status)
    }

    /// Runs a short helper command and returns what it printed.
    pub async fn exec_output(&self, command: &str) -> Result<(ExitStatus, String)> {
        let (tx, mut rx) = mpsc::channel(16);
        let read = tokio::spawn(async move {
            let mut text = String::new();
            while let Some(line) = rx.recv().await {
                if let OutputLine::Stdout(line) = line {
                    text.push_str(&line);
                    text.push('\n');
                }
            }
            text
        });
        let never = CancellationToken::new();
        let (status, _) = self
            .exec(command, None, tx, &never, Duration::from_secs(30))
            .await?;
        Ok((status, read.await.unwrap_or_default()))
    }

    pub async fn disconnect(&self) -> Result<()> {
        self.handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await?;
        Ok(())
    }
}

/// A command running on the server.
pub struct Running {
    channel: russh::Channel<client::Msg>,
    /// Stops the command when written to its stdin; `None`: send `SIGTERM`.
    cancel_line: Option<&'static str>,
}

impl Running {
    async fn terminate(&self) {
        let _ = match self.cancel_line {
            Some(line) => self.channel.data_bytes(format!("{line}\n")).await,
            None => self.channel.signal(Sig::TERM).await,
        };
    }

    /// Sends every output line to `out` as it arrives and returns how the command
    /// ended. When `cancel` fires or `timeout` elapses, the remote process gets
    /// `SIGTERM` and [`TERM_GRACE`] to exit (its last output is still collected),
    /// then the channel is closed and a warning is added to the output.
    pub async fn collect(
        mut self,
        out: mpsc::Sender<OutputLine>,
        cancel: &CancellationToken,
        timeout: Duration,
    ) -> (ExitStatus, Option<Interrupt>) {
        let mut stdout = LineBuffer::default();
        let mut stderr = LineBuffer::default();
        let mut status = ExitStatus::Unknown;
        let mut interrupt = None;
        let mut still_running = false;
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        let mut grace = None::<std::pin::Pin<Box<tokio::time::Sleep>>>;

        loop {
            let msg = tokio::select! {
                msg = self.channel.wait() => msg,
                _ = cancel.cancelled(), if interrupt.is_none() => {
                    interrupt = Some(Interrupt::Cancelled);
                    self.terminate().await;
                    grace = Some(Box::pin(tokio::time::sleep(TERM_GRACE)));
                    continue;
                }
                _ = &mut deadline, if interrupt.is_none() => {
                    interrupt = Some(Interrupt::TimedOut);
                    self.terminate().await;
                    grace = Some(Box::pin(tokio::time::sleep(TERM_GRACE)));
                    continue;
                }
                _ = async { grace.as_mut().unwrap().await }, if grace.is_some() => {
                    let _ = self.channel.close().await;
                    still_running = true;
                    break;
                }
            };
            let Some(msg) = msg else { break };
            match msg {
                ChannelMsg::Data { data } => {
                    for line in stdout.push(&data) {
                        let _ = out.send(OutputLine::Stdout(line)).await;
                    }
                }
                ChannelMsg::ExtendedData { data, ext: 1 } => {
                    for line in stderr.push(&data) {
                        let _ = out.send(OutputLine::Stderr(line)).await;
                    }
                }
                ChannelMsg::ExitStatus { exit_status } => status = ExitStatus::Code(exit_status),
                ChannelMsg::ExitSignal {
                    signal_name,
                    error_message,
                    ..
                } => status = ExitStatus::Signal(format!("{signal_name:?} {error_message}")),
                _ => {}
            }
        }
        if let Some(line) = stdout.finish() {
            let _ = out.send(OutputLine::Stdout(line)).await;
        }
        if let Some(line) = stderr.finish() {
            let _ = out.send(OutputLine::Stderr(line)).await;
        }
        if still_running {
            let warning = "[Patchbay] The command did not stop in time and may still be \
                           running on the server.";
            let _ = out.send(OutputLine::Stderr(warning.into())).await;
        }
        (status, interrupt)
    }
}

/// Splits a byte stream into lines. `\r` (progress bars of apt, dnf, ...) also
/// ends a line so that progress updates show up instead of piling up.
#[derive(Default)]
struct LineBuffer {
    pending: Vec<u8>,
    after_cr: bool,
}

impl LineBuffer {
    fn push(&mut self, data: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for &b in data {
            match b {
                // "\r\n": the "\r" already ended the line.
                b'\n' if self.after_cr => {}
                b'\n' | b'\r' => {
                    lines.push(String::from_utf8_lossy(&self.pending).into_owned());
                    self.pending.clear();
                }
                _ => self.pending.push(b),
            }
            self.after_cr = b == b'\r';
        }
        lines
    }

    fn finish(&mut self) -> Option<String> {
        (!self.pending.is_empty())
            .then(|| String::from_utf8_lossy(&std::mem::take(&mut self.pending)).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::LineBuffer;

    #[test]
    fn splits_lines_across_chunks() {
        let mut b = LineBuffer::default();
        assert_eq!(b.push(b"hel"), Vec::<String>::new());
        assert_eq!(b.push(b"lo\nwor"), vec!["hello"]);
        assert_eq!(b.push(b"ld\r\n\n"), vec!["world", ""]);
        assert_eq!(b.push(b"tail"), Vec::<String>::new());
        assert_eq!(b.finish().as_deref(), Some("tail"));
    }

    #[test]
    fn utf8_split_across_chunks_survives() {
        let mut b = LineBuffer::default();
        let bytes = "äö\n".as_bytes();
        b.push(&bytes[..1]);
        assert_eq!(b.push(&bytes[1..]), vec!["äö"]);
    }
}

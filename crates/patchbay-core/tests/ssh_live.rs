//! End-to-end tests against a real, throwaway `sshd`.
//!
//! The test starts the system's `sshd` as the current (unprivileged) user on a
//! random localhost port with its own host key and authorized_keys file. It is
//! skipped automatically where `sshd`/`ssh-keygen` are missing (e.g. Windows).

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use patchbay_core::SecretKind;
use patchbay_core::config::{AuthMethod, CommandTemplate, Server, Settings};
use patchbay_core::exec::{ExecEvent, RunRequest, RunStatus, run_on_server};
use patchbay_core::ssh::{KnownHosts, OutputLine};
use tokio::sync::mpsc;

const SSHD_CANDIDATES: &[&str] = &["/usr/sbin/sshd", "/usr/bin/sshd", "/sbin/sshd"];

struct TestSshd {
    child: Child,
    dir: PathBuf,
    port: u16,
}

impl Drop for TestSshd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn keygen(path: &Path, passphrase: &str) {
    let ok = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", passphrase, "-f"])
        .arg(path)
        .status()
        .expect("ssh-keygen")
        .success();
    assert!(ok);
}

/// Returns `None` (test skipped) if no sshd is installed.
fn start_sshd() -> Option<TestSshd> {
    let sshd = SSHD_CANDIDATES.iter().find(|p| Path::new(p).exists())?;
    Command::new("ssh-keygen")
        .arg("-?")
        .stderr(Stdio::null())
        .status()
        .ok()?;

    let dir = std::env::temp_dir().join(format!("patchbay-sshd-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    keygen(&dir.join("host_key"), "");
    keygen(&dir.join("client_key"), "");
    keygen(&dir.join("client_key_enc"), "s3cret");
    let mut authorized = std::fs::read_to_string(dir.join("client_key.pub")).unwrap();
    authorized += &std::fs::read_to_string(dir.join("client_key_enc.pub")).unwrap();
    std::fs::write(dir.join("authorized_keys"), authorized).unwrap();

    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let config = format!(
        "Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/host_key\nPidFile {d}/sshd.pid\n\
         AuthorizedKeysFile {d}/authorized_keys\nStrictModes no\nUsePAM no\n\
         PasswordAuthentication no\nKbdInteractiveAuthentication no\n",
        d = dir.display()
    );
    std::fs::write(dir.join("sshd_config"), config).unwrap();

    let child = Command::new(sshd)
        .args(["-D", "-e", "-f"])
        .arg(dir.join("sshd_config"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Wait until it accepts connections.
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some(TestSshd { child, dir, port });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

fn server(sshd: &TestSshd, key: &str) -> Server {
    Server {
        id: uuid::Uuid::new_v4(),
        name: "test".into(),
        host: "127.0.0.1".into(),
        port: sshd.port,
        user: std::env::var("USER").unwrap_or_else(|_| "root".into()),
        auth: AuthMethod::KeyFile {
            path: sshd.dir.join(key).display().to_string(),
        },
        tags: vec![],
    }
}

fn command(script: &str) -> CommandTemplate {
    toml::from_str(&format!("name = \"t\"\nscript = {script:?}")).unwrap()
}

/// Runs `script` and returns (status, output lines).
async fn run(
    sshd: &TestSshd,
    srv: Server,
    script: &str,
    secret: Option<&str>,
) -> (RunStatus, Vec<OutputLine>) {
    let (tx, mut rx) = mpsc::channel(1024);
    let req = RunRequest {
        job: uuid::Uuid::new_v4(),
        server: srv,
        command: command(script),
        settings: Settings::default(),
        known_hosts: known_hosts(sshd),
        secret: secret.map(Into::into),
    };
    tokio::spawn(run_on_server(req, tx));
    let mut lines = vec![];
    while let Some(ev) = rx.recv().await {
        match ev {
            ExecEvent::Output { line, .. } => lines.push(line),
            ExecEvent::Finished { status, .. } => return (status, lines),
            _ => {}
        }
    }
    panic!("no Finished event");
}

fn known_hosts(sshd: &TestSshd) -> KnownHosts {
    KnownHosts {
        openssh: None,
        own: sshd.dir.join("known_hosts"),
    }
}

macro_rules! sshd_or_skip {
    () => {
        match start_sshd() {
            Some(s) => s,
            None => {
                eprintln!("sshd not available – skipping");
                return;
            }
        }
    };
}

#[tokio::test]
async fn unknown_host_key_then_trusted_run_streams_output() {
    let sshd = sshd_or_skip!();
    let srv = server(&sshd, "client_key");

    // 1st contact: host key must be approved.
    let (status, _) = run(&sshd, srv.clone(), "true", None).await;
    let RunStatus::HostKeyUnknown { fingerprint, key } = status else {
        panic!("expected HostKeyUnknown, got {status:?}");
    };
    assert!(fingerprint.starts_with("SHA256:"));
    known_hosts(&sshd).trust(&srv.host, srv.port, &key).unwrap();

    // 2nd: runs, streams stdout + stderr, reports the exit code.
    let (status, lines) = run(
        &sshd,
        srv,
        "echo hello; echo oops >&2; printf 'a\\r\\nb'; exit 3",
        None,
    )
    .await;
    assert_eq!(status, RunStatus::ExitCode(3));
    assert!(lines.contains(&OutputLine::Stdout("hello".into())));
    assert!(lines.contains(&OutputLine::Stderr("oops".into())));
    assert!(lines.contains(&OutputLine::Stdout("a".into())));
    assert!(lines.contains(&OutputLine::Stdout("b".into())));
}

#[tokio::test]
async fn changed_host_key_is_refused() {
    let sshd = sshd_or_skip!();
    let srv = server(&sshd, "client_key");
    // Pretend we had seen a different key for this host before.
    let other = std::fs::read_to_string(sshd.dir.join("client_key.pub")).unwrap();
    known_hosts(&sshd)
        .trust(&srv.host, srv.port, other.trim())
        .unwrap();

    let (status, _) = run(&sshd, srv, "true", None).await;
    assert!(
        matches!(status, RunStatus::HostKeyChanged { .. }),
        "{status:?}"
    );
}

#[tokio::test]
async fn encrypted_key_needs_passphrase() {
    let sshd = sshd_or_skip!();
    let srv = server(&sshd, "client_key_enc");
    let host_key = std::fs::read_to_string(sshd.dir.join("host_key.pub")).unwrap();
    known_hosts(&sshd)
        .trust(&srv.host, srv.port, host_key.trim())
        .unwrap();

    let (status, _) = run(&sshd, srv.clone(), "true", None).await;
    assert_eq!(status, RunStatus::NeedsSecret(SecretKind::KeyPassphrase));

    let (status, _) = run(&sshd, srv.clone(), "true", Some("wrong")).await;
    assert!(matches!(status, RunStatus::AuthFailed(_)), "{status:?}");

    let (status, _) = run(&sshd, srv, "echo ok", Some("s3cret")).await;
    assert_eq!(status, RunStatus::Success);
}

#[tokio::test]
async fn connection_refused_is_reported() {
    let sshd = sshd_or_skip!();
    let mut srv = server(&sshd, "client_key");
    srv.port = 1; // nothing listens there
    let (status, _) = run(&sshd, srv, "true", None).await;
    assert!(matches!(status, RunStatus::Failed(_)), "{status:?}");
}

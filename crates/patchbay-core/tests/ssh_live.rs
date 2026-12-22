//! End-to-end tests against a real, throwaway `sshd`.
//!
//! The test starts the system's `sshd` as the current (unprivileged) user on a
//! random localhost port with its own host key and authorized_keys file. It is
//! skipped automatically where `sshd`/`ssh-keygen` are missing (e.g. Windows).

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use std::sync::Arc;

use patchbay_core::config::{AuthMethod, CommandTemplate, Server, Settings};
use patchbay_core::exec::{ExecEvent, RunRequest, RunStatus, run_job, run_on_server};
use patchbay_core::ssh::{KnownHosts, OutputLine, SessionPool};
use patchbay_core::{SecretKind, SecretStore};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const SSHD_CANDIDATES: &[&str] = &["/usr/sbin/sshd", "/usr/bin/sshd", "/sbin/sshd"];

struct TestSshd {
    child: Child,
    dir: PathBuf,
    port: u16,
}

impl TestSshd {
    /// Drops all connections of this test's own sshd: its per-connection processes
    /// are its direct children (`pkill -P <its pid>` touches nothing else).
    fn drop_connections(&self) {
        let _ = Command::new("pkill")
            .args(["-TERM", "-P", &self.child.id().to_string()])
            .status();
    }
}

fn spawn_sshd(sshd: &Path, dir: &Path) -> Option<Child> {
    Command::new(sshd)
        .args(["-D", "-e", "-f"])
        .arg(dir.join("sshd_config"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

fn wait_for_port(port: u16) -> bool {
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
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

    // Fake `sudo` first in PATH: accepts password "sudopw" via -S, or none at all
    // if the file `nopasswd` exists. Mimics real sudo closely enough for the protocol.
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(
        bin.join("sudo"),
        r#"#!/bin/sh
nopw=0; readpw=0
while [ $# -gt 0 ]; do
  case "$1" in -n) nopw=1;; -S) readpw=1;; -k) ;; -p) shift;; *) break;; esac
  shift
done
# Like root's processes, a command in its own session can't be reached by sshd's SIGTERM.
[ -f "$FAKE_SUDO_DIR/isolate" ] && set -- setsid -w "$@"
[ -f "$FAKE_SUDO_DIR/nopasswd" ] && exec "$@"
if [ $nopw = 1 ]; then echo "sudo: a password is required" >&2; exit 1; fi
if [ $readpw = 1 ]; then
  IFS= read -r pw
  [ "$pw" = sudopw ] || { echo "sudo: incorrect password" >&2; exit 1; }
  exec "$@"
fi
exit 1
"#,
    )
    .unwrap();
    // Fake `cat`: the file `boot_id`, if it exists, stands in for the kernel's boot id.
    std::fs::write(
        bin.join("cat"),
        "#!/bin/sh\nPATH=/usr/bin:/bin\nif [ \"$1\" = /proc/sys/kernel/random/boot_id ] && \
         [ -f \"$FAKE_SUDO_DIR/boot_id\" ]; then exec cat \"$FAKE_SUDO_DIR/boot_id\"; fi\n\
         exec cat \"$@\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    for tool in ["sudo", "cat"] {
        std::fs::set_permissions(bin.join(tool), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let config = format!(
        "Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/host_key\nPidFile {d}/sshd.pid\n\
         AuthorizedKeysFile {d}/authorized_keys\nStrictModes no\nUsePAM no\n\
         PasswordAuthentication no\nKbdInteractiveAuthentication no\n\
         SetEnv PATH={d}/bin:/usr/local/bin:/usr/bin:/bin FAKE_SUDO_DIR={d}\n",
        d = dir.display()
    );
    std::fs::write(dir.join("sshd_config"), config).unwrap();

    let child = spawn_sshd(Path::new(sshd), &dir)?;
    let test = TestSshd { child, dir, port };
    wait_for_port(port).then_some(test)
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
        jump_host: None,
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
    let req = request(sshd, srv, command(script));
    if let Some(secret) = secret {
        req.secrets
            .set(
                req.server.id,
                SecretKind::KeyPassphrase,
                secret.into(),
                false,
            )
            .unwrap();
    }
    tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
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

fn request(sshd: &TestSshd, server: Server, command: CommandTemplate) -> RunRequest {
    RunRequest {
        job: uuid::Uuid::new_v4(),
        server,
        jump_hosts: vec![],
        command,
        settings: Settings::default(),
        known_hosts: known_hosts(sshd),
        secrets: Arc::new(SecretStore::memory_only()),
        pool: Arc::new(SessionPool::disabled()),
    }
}

/// A server whose host key is already trusted.
fn trusted_server(sshd: &TestSshd) -> Server {
    let srv = server(sshd, "client_key");
    let host_key = std::fs::read_to_string(sshd.dir.join("host_key.pub")).unwrap();
    known_hosts(sshd)
        .trust(&srv.host, srv.port, host_key.trim())
        .unwrap();
    srv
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
    assert_eq!(status, RunStatus::ExitCode { code: 3 });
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
    assert_eq!(
        status,
        RunStatus::NeedsSecret {
            kind: SecretKind::KeyPassphrase
        }
    );

    let (status, _) = run(&sshd, srv.clone(), "true", Some("wrong")).await;
    assert_eq!(
        status,
        RunStatus::SecretRejected {
            kind: SecretKind::KeyPassphrase
        }
    );

    let (status, _) = run(&sshd, srv, "echo ok", Some("s3cret")).await;
    assert_eq!(status, RunStatus::Success);
}

#[tokio::test]
async fn connection_refused_is_reported() {
    let sshd = sshd_or_skip!();
    let mut srv = server(&sshd, "client_key");
    srv.port = 1; // nothing listens there
    let (status, _) = run(&sshd, srv, "true", None).await;
    assert!(
        matches!(status, RunStatus::Failed { error: _ }),
        "{status:?}"
    );
}

/// Collects all events of a job until `JobDone`.
async fn collect(mut rx: mpsc::Receiver<ExecEvent>) -> Vec<ExecEvent> {
    let mut events = vec![];
    while let Some(ev) = rx.recv().await {
        let done = matches!(ev, ExecEvent::JobDone { .. });
        events.push(ev);
        if done {
            break;
        }
    }
    events
}

fn statuses(events: &[ExecEvent]) -> Vec<RunStatus> {
    events
        .iter()
        .filter_map(|e| match e {
            ExecEvent::Finished { status, .. } => Some(status.clone()),
            _ => None,
        })
        .collect()
}

/// `n` server entries pointing at the same sshd (distinct ids, like distinct hosts).
fn servers(sshd: &TestSshd, n: usize) -> Vec<Server> {
    let base = trusted_server(sshd);
    (0..n)
        .map(|i| Server {
            id: uuid::Uuid::new_v4(),
            name: format!("srv-{i}"),
            ..base.clone()
        })
        .collect()
}

#[tokio::test]
async fn job_respects_max_parallel() {
    let sshd = sshd_or_skip!();
    let job = uuid::Uuid::new_v4();
    let cmd = command("sleep 1; echo done");
    let reqs = servers(&sshd, 4)
        .into_iter()
        .map(|s| RunRequest {
            job,
            ..request(&sshd, s, cmd.clone())
        })
        .collect();
    let (tx, rx) = mpsc::channel(1024);
    let started = std::time::Instant::now();
    tokio::spawn(run_job(job, reqs, 2, tx, CancellationToken::new()));
    let events = collect(rx).await;

    assert_eq!(statuses(&events), vec![RunStatus::Success; 4]);
    // Never more than 2 commands running at once.
    let (mut running, mut peak) = (0i32, 0i32);
    for e in &events {
        match e {
            ExecEvent::Started { .. } => running += 1,
            ExecEvent::Finished { .. } => running -= 1,
            _ => {}
        }
        peak = peak.max(running);
    }
    assert_eq!(peak, 2);
    // 4 × 1 s in 2 slots: about 2 s, clearly less than sequential (4 s).
    let took = started.elapsed();
    assert!(
        took >= Duration::from_secs(2) && took < Duration::from_millis(3800),
        "{took:?}"
    );
}

#[tokio::test]
async fn cancel_terminates_running_and_skips_queued() {
    let sshd = sshd_or_skip!();
    let job = uuid::Uuid::new_v4();
    // The trap proves that SIGTERM really reaches the remote process.
    let cmd = command("trap 'echo got-term; exit 143' TERM; echo started; sleep 30 & wait");
    let reqs = servers(&sshd, 3)
        .into_iter()
        .map(|s| RunRequest {
            job,
            ..request(&sshd, s, cmd.clone())
        })
        .collect();
    let (tx, rx) = mpsc::channel(1024);
    let cancel = CancellationToken::new();
    tokio::spawn(run_job(job, reqs, 1, tx, cancel.clone()));
    let collector = tokio::spawn(collect(rx));

    tokio::time::sleep(Duration::from_millis(1500)).await;
    let cancelled_at = std::time::Instant::now();
    cancel.cancel();
    let events = collector.await.unwrap();

    assert!(
        cancelled_at.elapsed() < Duration::from_secs(4),
        "cancel took too long"
    );
    assert_eq!(statuses(&events), vec![RunStatus::Cancelled; 3]);
    let got_term = events.iter().any(
        |e| matches!(e, ExecEvent::Output { line: OutputLine::Stdout(l), .. } if l == "got-term"),
    );
    assert!(
        got_term,
        "remote process did not receive SIGTERM: {events:#?}"
    );
    // Only the first server ever started.
    let started = events
        .iter()
        .filter(|e| matches!(e, ExecEvent::Started { .. }))
        .count();
    assert_eq!(started, 1);
}

#[tokio::test]
async fn command_timeout_is_enforced() {
    let sshd = sshd_or_skip!();
    let srv = trusted_server(&sshd);
    let mut cmd = command("sleep 30");
    cmd.timeout_secs = Some(1);
    let (tx, mut rx) = mpsc::channel(1024);
    let started = std::time::Instant::now();
    tokio::spawn(run_on_server(
        request(&sshd, srv, cmd),
        tx,
        CancellationToken::new(),
    ));
    let status = loop {
        if let Some(ExecEvent::Finished { status, .. }) = rx.recv().await {
            break status;
        }
    };
    assert_eq!(status, RunStatus::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(8));
}

/// Runs a sudo command with the given store and returns (status, output).
async fn run_sudo(
    sshd: &TestSshd,
    srv: &Server,
    secrets: &Arc<SecretStore>,
    script: &str,
) -> (RunStatus, Vec<OutputLine>) {
    let mut cmd = command(script);
    cmd.sudo = true;
    let mut req = request(sshd, srv.clone(), cmd);
    req.secrets = secrets.clone();
    let (tx, mut rx) = mpsc::channel(1024);
    tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
    let mut lines = vec![];
    loop {
        match rx.recv().await.expect("Finished") {
            ExecEvent::Output { line, .. } => lines.push(line),
            ExecEvent::Finished { status, .. } => return (status, lines),
            _ => {}
        }
    }
}

#[tokio::test]
async fn sudo_password_flow() {
    let sshd = sshd_or_skip!();
    let srv = trusted_server(&sshd);
    let secrets = Arc::new(SecretStore::memory_only());
    let kind = SecretKind::SudoPassword;

    let (status, _) = run_sudo(&sshd, &srv, &secrets, "echo hi").await;
    assert_eq!(status, RunStatus::NeedsSecret { kind });

    secrets.set(srv.id, kind, "wrong".into(), false).unwrap();
    let (status, _) = run_sudo(&sshd, &srv, &secrets, "echo hi").await;
    assert_eq!(status, RunStatus::SecretRejected { kind });
    assert_eq!(
        secrets.get(srv.id, kind),
        None,
        "rejected secret must be forgotten"
    );

    secrets.set(srv.id, kind, "sudopw".into(), false).unwrap();
    // `cat` would print anything left on stdin: the password must not be there.
    let (status, lines) = run_sudo(&sshd, &srv, &secrets, "cat; echo as-root").await;
    assert_eq!(status, RunStatus::Success);
    assert_eq!(lines, vec![OutputLine::Stdout("as-root".into())]);
}

#[tokio::test]
async fn sudo_without_password_needs_no_secret() {
    let sshd = sshd_or_skip!();
    std::fs::write(sshd.dir.join("nopasswd"), "").unwrap();
    let srv = trusted_server(&sshd);
    let secrets = Arc::new(SecretStore::memory_only());
    let (status, lines) = run_sudo(&sshd, &srv, &secrets, "echo 'it''s' ok").await;
    assert_eq!(status, RunStatus::Success);
    assert_eq!(lines, vec![OutputLine::Stdout("its ok".into())]);

    // `wait` must not wait for Patchbay's own cancel watcher.
    let (status, _) = tokio::time::timeout(
        Duration::from_secs(10),
        run_sudo(&sshd, &srv, &secrets, "sleep 0.1 & wait"),
    )
    .await
    .expect("`wait` hangs");
    assert_eq!(status, RunStatus::Success);
}

/// SIGTERM through the SSH channel doesn't reach root's processes, so sudo commands
/// need their own way to be stopped, including the children of the script.
#[cfg(target_os = "linux")] // needs `setsid`
#[tokio::test]
async fn cancel_terminates_sudo_commands() {
    let sshd = sshd_or_skip!();
    std::fs::write(sshd.dir.join("isolate"), "").unwrap();
    for nopasswd in [false, true] {
        if nopasswd {
            std::fs::write(sshd.dir.join("nopasswd"), "").unwrap();
        }
        let srv = trusted_server(&sshd);
        let pid_file = sshd.dir.join("child.pid");
        let mut cmd = command(&format!(
            "sh -c 'echo $$ > {}; exec sleep 30'; echo not-reached",
            pid_file.display()
        ));
        cmd.sudo = true;
        let req = request(&sshd, srv.clone(), cmd);
        req.secrets
            .set(srv.id, SecretKind::SudoPassword, "sudopw".into(), false)
            .unwrap();
        let (tx, rx) = mpsc::channel(1024);
        let cancel = CancellationToken::new();
        tokio::spawn(run_on_server(req, tx, cancel.clone()));
        let collector = tokio::spawn(collect(rx));
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let pid = std::fs::read_to_string(&pid_file).expect("command started");
        cancel.cancel();
        let events = collector.await.unwrap();

        assert_eq!(statuses(&events), vec![RunStatus::Cancelled]);
        assert!(
            !events.iter().any(|e| matches!(
                e,
                ExecEvent::Output {
                    line: OutputLine::Stdout(_),
                    ..
                }
            )),
            "{events:#?}"
        );
        let gave_up = |e: &ExecEvent| matches!(e, ExecEvent::Output { line: OutputLine::Stderr(l), .. } if l.starts_with("[Patchbay]"));
        assert!(!events.iter().any(gave_up), "did not stop in time");
        // A killed process stays visible until its parent has collected it.
        let process = Path::new("/proc").join(pid.trim());
        for _ in 0..100 {
            if !process.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!process.exists(), "the script's child is still running");
    }
}

/// Runs a command with `wait_for_restart` on a fake server whose boot id is "one".
async fn run_restart(script: &str, limit_secs: u64) -> Option<(RunStatus, Vec<ExecEvent>)> {
    let sshd = start_sshd()?;
    let boot_id = sshd.dir.join("boot_id");
    std::fs::write(&boot_id, "one\n").unwrap();
    let mut cmd = command(&script.replace("BOOT_ID", &boot_id.display().to_string()));
    cmd.wait_for_restart = true;
    let mut req = request(&sshd, trusted_server(&sshd), cmd);
    req.settings.restart_timeout_secs = limit_secs;
    let (tx, rx) = mpsc::channel(1024);
    tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
    let events = collect(rx).await;
    Some((statuses(&events).pop().unwrap(), events))
}

#[tokio::test]
async fn restart_waits_for_a_new_boot() {
    // "Restarts" after 4 s; the first attempts still see the old boot id.
    let script = "(sleep 4; echo two > BOOT_ID) >/dev/null 2>&1 & echo bye";
    let started = std::time::Instant::now();
    let Some((status, events)) = run_restart(script, 30).await else {
        return;
    };
    assert_eq!(status, RunStatus::Success, "{events:#?}");
    assert!(started.elapsed() >= Duration::from_secs(4));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ExecEvent::Restarting { .. }))
    );
}

/// Like a real reboot: the connection dies while the command runs, and for a while
/// nothing listens on the port.
#[tokio::test]
async fn restart_survives_lost_and_refused_connections() {
    let mut sshd = sshd_or_skip!();
    std::fs::write(sshd.dir.join("boot_id"), "one\n").unwrap();
    let mut cmd = command("echo going down; sleep 30");
    cmd.wait_for_restart = true;
    let req = request(&sshd, trusted_server(&sshd), cmd);
    let (tx, rx) = mpsc::channel(1024);
    tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
    let collector = tokio::spawn(collect(rx));

    tokio::time::sleep(Duration::from_millis(1500)).await;
    sshd.drop_connections();
    let _ = sshd.child.kill();
    let _ = sshd.child.wait();
    std::fs::write(sshd.dir.join("boot_id"), "two\n").unwrap();
    tokio::time::sleep(Duration::from_secs(4)).await;
    let path = SSHD_CANDIDATES
        .iter()
        .find(|p| Path::new(p).exists())
        .unwrap();
    sshd.child = spawn_sshd(Path::new(path), &sshd.dir).unwrap();

    let events = tokio::time::timeout(Duration::from_secs(20), collector)
        .await
        .expect("keeps waiting")
        .unwrap();
    assert_eq!(statuses(&events), [RunStatus::Success], "{events:#?}");
}

/// The server vanishes without closing the connection: the command runs into its timeout,
/// but the restart was successful.
#[tokio::test]
async fn restart_counts_even_if_the_command_timed_out() {
    let sshd = sshd_or_skip!();
    let boot_id = sshd.dir.join("boot_id");
    std::fs::write(&boot_id, "one\n").unwrap();
    let mut cmd = command(&format!("echo two > {}; sleep 30", boot_id.display()));
    cmd.wait_for_restart = true;
    cmd.timeout_secs = Some(1);
    let req = request(&sshd, trusted_server(&sshd), cmd);
    let (tx, rx) = mpsc::channel(1024);
    tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
    assert_eq!(statuses(&collect(rx).await), [RunStatus::Success]);
}

#[tokio::test]
async fn restart_that_does_not_happen_is_a_failure() {
    let Some((status, _)) = run_restart("echo nothing", 1).await else {
        return;
    };
    assert!(
        matches!(&status, RunStatus::Failed { error } if error.contains("did not restart")),
        "{status:?}"
    );
    // The command itself failed: no waiting.
    let (status, events) = run_restart("exit 3", 30).await.unwrap();
    assert_eq!(status, RunStatus::ExitCode { code: 3 });
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, ExecEvent::Restarting { .. }))
    );
}

/// Runs `script` with a given pool, returns the status.
async fn run_pooled(
    sshd: &TestSshd,
    srv: &Server,
    pool: &Arc<SessionPool>,
    script: &str,
) -> RunStatus {
    let mut req = request(sshd, srv.clone(), command(script));
    req.pool = pool.clone();
    let (tx, mut rx) = mpsc::channel(1024);
    tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
    loop {
        if let ExecEvent::Finished { status, .. } = rx.recv().await.expect("Finished") {
            return status;
        }
    }
}

#[tokio::test]
async fn pool_reuses_connections() {
    let sshd = sshd_or_skip!();
    let srv = trusted_server(&sshd);
    let pool = Arc::new(SessionPool::new(Duration::from_secs(60)));
    for _ in 0..3 {
        assert_eq!(
            run_pooled(&sshd, &srv, &pool, "true").await,
            RunStatus::Success
        );
    }
    assert_eq!(pool.connects(), 1);
    assert_eq!(pool.open_connections(), 1);

    // Changed connection settings: not reused.
    let mut other_user = srv.clone();
    other_user.user = "someone-else".into();
    let _ = run_pooled(&sshd, &other_user, &pool, "true").await;
    assert_eq!(pool.connects(), 1, "failed connect is not counted");
    assert_eq!(pool.open_connections(), 0, "old connection was replaced");
}

#[tokio::test]
async fn pool_reconnects_when_connection_died() {
    let sshd = sshd_or_skip!();
    let srv = trusted_server(&sshd);
    let pool = Arc::new(SessionPool::new(Duration::from_secs(60)));
    assert_eq!(
        run_pooled(&sshd, &srv, &pool, "true").await,
        RunStatus::Success
    );

    sshd.drop_connections();
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(
        run_pooled(&sshd, &srv, &pool, "echo again").await,
        RunStatus::Success
    );
    assert_eq!(pool.connects(), 2);
}

#[tokio::test]
async fn pool_evicts_idle_connections() {
    let sshd = sshd_or_skip!();
    let srv = trusted_server(&sshd);
    let pool = Arc::new(SessionPool::new(Duration::from_millis(200)));
    assert_eq!(
        run_pooled(&sshd, &srv, &pool, "true").await,
        RunStatus::Success
    );
    assert_eq!(pool.evict_idle(), 0);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(pool.evict_idle(), 1);
    assert_eq!(pool.open_connections(), 0);
}

/// A command may run longer than the idle timeout; its connection is not idle.
#[tokio::test]
async fn pool_keeps_connections_in_use() {
    let sshd = sshd_or_skip!();
    let srv = trusted_server(&sshd);
    let pool = Arc::new(SessionPool::new(Duration::from_millis(200)));
    let evict = {
        let pool = pool.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            pool.evict_idle()
        })
    };
    let status = run_pooled(&sshd, &srv, &pool, "sleep 2; echo done").await;
    assert_eq!(status, RunStatus::Success);
    assert_eq!(evict.await.unwrap(), 0);
}

#[tokio::test]
async fn jump_host_is_shared_and_stays_open() {
    let sshd = sshd_or_skip!();
    let jump = trusted_server(&sshd);
    let pool = Arc::new(SessionPool::new(Duration::from_millis(200)));
    for _ in 0..2 {
        let mut srv = server(&sshd, "client_key");
        srv.jump_host = Some(jump.id);
        // The server sees the jump host's connection, not ours.
        let mut req = request(&sshd, srv, command("sleep 1; echo ok"));
        req.jump_hosts = vec![jump.clone()];
        req.pool = pool.clone();
        let (tx, rx) = mpsc::channel(1024);
        tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
        let events = tokio::spawn(collect(rx));
        tokio::time::sleep(Duration::from_millis(700)).await;
        pool.evict_idle(); // must leave both connections alone, they are in use
        assert_eq!(statuses(&events.await.unwrap()), [RunStatus::Success]);
    }
    assert_eq!(pool.connects(), 3, "one jump host, two servers");

    // The jump host's connection died: reconnect instead of failing.
    sshd.drop_connections();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut req = request(&sshd, server(&sshd, "client_key"), command("true"));
    req.jump_hosts = vec![jump];
    req.pool = pool;
    let (tx, rx) = mpsc::channel(1024);
    tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
    assert_eq!(statuses(&collect(rx).await), [RunStatus::Success]);
}

#[tokio::test]
async fn jump_host_problems_name_the_jump_host() {
    let sshd = sshd_or_skip!();
    let srv = trusted_server(&sshd);
    let mut jump = server(&sshd, "client_key_enc");
    jump.name = "bastion".into();
    let run = async |jump: &Server, secret: Option<&str>| {
        let mut req = request(&sshd, srv.clone(), command("true"));
        req.jump_hosts = vec![jump.clone()];
        if let Some(s) = secret {
            let kind = SecretKind::KeyPassphrase;
            req.secrets.set(jump.id, kind, s.into(), false).unwrap();
        }
        let (tx, rx) = mpsc::channel(1024);
        tokio::spawn(run_on_server(req, tx, CancellationToken::new()));
        statuses(&collect(rx).await).pop().unwrap()
    };
    let kind = SecretKind::KeyPassphrase;
    let expect = |problem| RunStatus::JumpHost {
        server: jump.id,
        name: "bastion".into(),
        problem: Box::new(problem),
    };
    assert_eq!(
        run(&jump, None).await,
        expect(RunStatus::NeedsSecret { kind })
    );
    assert_eq!(
        run(&jump, Some("wrong")).await,
        expect(RunStatus::SecretRejected { kind })
    );
    assert_eq!(run(&jump, Some("s3cret")).await, RunStatus::Success);
}

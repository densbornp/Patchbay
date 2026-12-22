# Patchbay – Implementation Plan

Patchbay is a native desktop app (Linux, Windows, macOS) for running predefined
commands, mainly system updates, on one server or on many servers at once over SSH.

## 1. Tech stack

| Concern            | Choice                         | Why |
|--------------------|--------------------------------|-----|
| Language           | Rust (edition 2024)            | Native speed, one static binary per OS, no runtime |
| GUI                | [iced] 0.14                    | Pure-Rust, GPU-rendered (wgpu), no webview, cross-platform, Elm-style state model |
| SSH                | [russh] 0.66                   | Pure-Rust async SSH client: no OpenSSH/libssh2 needed on Windows; includes agent + key handling |
| Async runtime      | tokio                          | Fan-out to many servers concurrently, shared with iced via its `tokio` feature |
| Config             | TOML (`serde` + `toml`)        | Human-editable, diff-able, easy to back up |
| Secrets            | `keyring` crate                | Secret Service (Linux), Credential Manager (Windows), Keychain (macOS) |
| Paths              | `directories`                  | Correct per-OS config location |
| Logging            | `tracing`                      | `RUST_LOG=patchbay=debug` |

[iced]: https://github.com/iced-rs/iced
[russh]: https://github.com/Eugeny/russh

## 2. Project structure

```
Patchbay/
├── Cargo.toml                    # workspace, shared dependency versions, release profile
├── crates/
│   ├── patchbay-core/            # library: NO GUI code, fully testable
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── error.rs          # Error / Result types
│   │   │   ├── secrets.rs        # passwords: memory + OS keyring
│   │   │   ├── status.rs         # result of the last update check per server
│   │   │   ├── history.rs        # past jobs as JSON, text export
│   │   │   ├── config/
│   │   │   │   ├── model.rs      # Config, Settings, Server, AuthMethod, CommandTemplate
│   │   │   │   ├── ssh_config.rs # import hosts from ~/.ssh/config
│   │   │   │   └── store.rs      # load/save TOML (atomic write, .bak)
│   │   │   ├── ssh/
│   │   │   │   ├── session.rs    # connect, exec (streams output), disconnect
│   │   │   │   ├── pool.rs       # keeps connections open between commands
│   │   │   │   ├── auth.rs       # agent / key file / password → credentials
│   │   │   │   └── known_hosts.rs# host-key verification (TOFU, changed key = hard fail)
│   │   │   └── exec/
│   │   │       ├── run.rs        # one command on one server -> ExecEvents
│   │   │       ├── command.rs    # remote command line (sudo wrapping, quoting)
│   │   │       ├── job.rs        # fan-out with bounded parallelism, cancellation
│   │   │       └── events.rs     # ExecEvent stream the GUI renders
│   │   └── tests/                # config.rs, ssh_live.rs (real sshd)
│   └── patchbay-app/             # binary `patchbay`: iced GUI
│       └── src/
│           ├── main.rs
│           ├── app.rs            # App state + update()
│           ├── message.rs        # all UI messages
│           ├── forms.rs          # server/command/settings editor state + validation
│           ├── theme.rs          # theme presets, accents, resolve(appearance, os mode)
│           ├── style.rs          # widget styles derived from the palette
│           ├── icons.rs          # built-in SVG icons
│           ├── dev.rs            # `screenshot` feature: render a scene to PNG
│           └── views/            # servers | commands | output panes, dialogs, forms
├── assets/icons/                 # app icon: SVG source + generated PNG/ICO/ICNS
├── packaging/                    # linux (.desktop, metainfo), macos (Info.plist), windows (.wxs)
├── scripts/
│   ├── dev-sshd.sh               # local throwaway sshd + demo config for GUI testing
│   ├── make-icons.sh             # regenerate icons from the SVG
│   ├── package-linux.sh          # .deb, .rpm, AppImage, .tar.gz (release)
│   ├── package-appimage.sh       # Linux AppImage
│   └── package-macos.sh          # universal .app + .dmg
├── examples/patchbay.example.toml
├── docs/IMPLEMENTATION_PLAN.md
└── .github/workflows/
    ├── ci.yml                    # fmt, clippy, test on Linux; all three OSes on demand
    └── release.yml               # packages + draft GitHub release on tag
```

**Key design rule:** the GUI never touches SSH directly. It hands a list of
`RunRequest`s to `exec::run_job` and renders the resulting `ExecEvent` stream. This keeps the UI responsive, makes the core unit-testable,
and leaves the door open for a `patchbay` CLI later.

## 3. UI concept

```
┌──────────────────┬──────────────────────┬──────────────────────────────────────┐
│ Servers          │ Commands             │ Output                               │
│ [x] Select all   │ Target: 3 servers    │ [web-01 ✔] [web-02 ⟳] [db-01 ✖]      │
│ [x] web-01  prod │ ▸ Check for updates  │ ──────────────────────────────────── │
│ [x] web-02  prod │ ▸ Upgrade (apt)   ⚠  │ Reading package lists... Done        │
│ [ ] db-01   prod │ ▸ Reboot required?   │ 12 packages can be upgraded.         │
│ [x] lab-01  test │ ▸ Reboot          ⚠  │ ...                                  │
│ + Add server     │ + Add command        │ [Cancel]                 exit 0 · 14s│
└──────────────────┴──────────────────────┴──────────────────────────────────────┘
```

- Click a server name → **single-server mode** (focused server, interactive feel).
- Tick checkboxes → **broadcast mode**: the command runs on all selected servers.
- Filter/select by tag (e.g. "all `debian` servers").
- Commands with `only_tags` are only offered where they apply.
- `confirm = true` commands (upgrade, reboot) show a confirmation dialog listing all target servers.
- Output pane has one tab per server with a live status icon; a summary table shows exit code and duration per server.

## 4. Phases

### Phase 1 – Skeleton ✅
- Cargo workspace, core/app split, config model + TOML store with tests.
- iced window with the three panes, loading servers/commands from config.
- CI on Linux for every change, on all three OSes before a release.

### Phase 2 – SSH to a single server ✅
- `Session::connect`: TCP connect with timeout → host-key check → authenticate.
- Auth: ssh-agent (OpenSSH agent / Pageant on Windows), key file (`~` expanded,
  encrypted keys ask for the passphrase), password.
- `known_hosts.rs`: reads `~/.ssh/known_hosts` (never modified) + Patchbay's own
  `known_hosts` next to the config file. Unknown key → dialog with SHA256 fingerprint;
  changed key → refused, no override.
- `Session::exec`: streams stdout/stderr line by line (`\r` progress lines handled),
  stdin closed so commands can't hang waiting for input, exit status / signal reported.
- `sudo = true` runs `sudo -n sh -c '<script>'` (fails fast if sudo needs a password).
- `exec::run_on_server` turns one run into an `ExecEvent` stream; GUI shows live output,
  status, duration, and dialogs for confirmation, host key and password/passphrase
  (kept in memory only until phase 4).
- Tests: `tests/ssh_live.rs` starts a throwaway unprivileged `sshd` (Linux/macOS) and
  covers TOFU, changed host key, encrypted key, wrong passphrase, refused connection,
  stdout/stderr/exit code. `scripts/dev-sshd.sh` does the same for manual GUI testing.
- Not covered by automated tests yet: ssh-agent auth, password auth, Windows agent.

### Phase 3 – Parallel jobs & broadcast ✅
- `exec::run_job`: one tokio task per server, `Semaphore(max_parallel)`, one
  `CancellationToken` per job. Every server ends with exactly one `Finished` event
  (also if its task panics), the job with `JobDone`.
- Cancel / timeout: the remote process gets `SIGTERM` through the SSH channel and
  5 s to exit (its last output is still shown), then the channel is closed. That signal
  can't reach root's processes, so sudo commands get a small watcher that runs as root
  and terminates their process group when Patchbay writes a cancel line to stdin.
  Servers still waiting for a slot are skipped immediately.
- Targets: ticked servers, or the focused server if none is ticked. Commands are
  offered if they apply to at least one target; servers they don't apply to (tags)
  are listed as skipped in the confirmation.
- Every broadcast (and every `confirm = true` command) needs confirmation;
  cancelling asks too, with a warning about interrupted package managers.
- Output pane: summary tab (status + duration per server) and one tab per server
  with a status icon; header with progress; "Re-run on N unsuccessful" button.
- Host-key and password prompts raised during a broadcast are queued and shown one
  after another while the other servers keep running; answering one re-runs only
  that server within the same job.
- Tests: max_parallel is respected (peak concurrency and wall time), cancel delivers
  SIGTERM to the remote process and skips queued servers, command timeout.

### Phase 4 – Management UI & secrets ✅
- Add / edit / delete servers and commands in dialogs with validation (required
  fields, port range, unique names, timeout), saved via `ConfigStore`.
- Every save keeps the previous file as `patchbay.toml.bak`. Servers/commands
  without an `id` get one on first load and the file is saved once, so ids (and
  keyring entries keyed by them) are stable. Comments in a hand-written file are
  lost on that first save (the original stays in the `.bak`).
- "Test connection" in the server dialog, with inline host-key trust.
- `secrets::SecretStore`: memory + OS keyring (service `patchbay`, account
  `<server id>/<password|key-passphrase|sudo-password>`), memory-only fallback if no
  keyring is reachable. Keyring calls run off the UI thread. Prompts and the server
  dialog have a "Remember in the system keyring" option. A rejected secret is deleted
  from memory and keyring, and the user is asked again.
- sudo: `sudo -n true` decides whether a password is needed (locale-independent).
  If so, the stored sudo password is verified with `sudo -S -k -p '' true` and the
  command runs as `sudo -S -p '' sh -c '<cancel watcher>; <script>'` (stdin: /dev/null) with the password
  on stdin – it never appears in argv, and the script can't read it from stdin.
- Servers pane: tag chips select/deselect all servers with that tag.
- Tests: fake `sudo` in the test sshd covers needs-password, wrong password
  (forgotten), correct password, password not readable by the script, NOPASSWD;
  form validation; stable ids + backup; ignored test for the real OS keyring
  (`cargo test -p patchbay-core -- --ignored keyring`).

### Phase 5 – Polish ✅
- `ssh::SessionPool`: one connection per server is kept open and reused (5 min idle
  timeout, checked every 30 s). Not reused if host/port/user/auth changed. If a pooled
  connection turns out dead before the command starts, Patchbay reconnects once
  automatically; nothing ran on the server in that case, so this is safe.
- `history::HistoryStore`: every finished job (all servers, status, duration,
  output) is saved as JSON in `~/.local/share/patchbay/history` (platform data dir;
  next to the config with `PATCHBAY_CONFIG`). The newest 100 are kept. History dialog
  opens past jobs read-only; "Re-run on unsuccessful" works from there too.
- Output: "Copy" (current server, or whole job on the summary tab) and "Export…"
  (plain-text report via the native save dialog, `rfd`).
- Import from `~/.ssh/config`: concrete `Host` aliases with HostName (`%h`), User,
  Port, IdentityFile, ProxyJump, applying wildcard/negated blocks with ssh's first-value-wins
  rule. Already added hosts and hosts that need `ProxyCommand` are
  shown but can't be ticked.
- Theme follows the OS light/dark setting (iced default, incl. Linux portal);
  replaced by the theme settings below.
- Keyboard shortcuts (see README).
- Tests: pool reuse / settings change / reconnect after dropped connection / idle
  eviction, history save/list/prune/overwrite/text export, ssh_config parsing.

### UI redesign & themes ✅
- Modern look: sidebar with search and tag chips, command cards with badges and a
  primary Run button, output header card with progress/stats, segmented server tabs,
  always-dark terminal, modal dialogs with icons. Hand-drawn SVG icon set (`icons.rs`),
  all widget styles in `style.rs` derived from the active palette, so every theme works.
- Settings dialog (`Ctrl+,`): theme (System, Patchbay Light/Dark, all iced built-ins),
  accent colour override, interface size (0.9 / 1.0 / 1.15), plus the connection
  settings (servers at once, timeouts). Live preview, Cancel restores. Stored in
  `[appearance]` in the config.
- Dev feature `screenshot` renders scenes to PNG for visual checks.
- Tests: theme resolution (system follows OS mode, built-in by name with accent, every
  offered option resolves).

### Phase 6 – Packaging & release ✅
- App icon (`assets/icons/patchbay.svg` → PNG/ICO/ICNS via `scripts/make-icons.sh`),
  used as window icon, embedded in the Windows `.exe` (`build.rs`, `winresource`) and
  in the macOS bundle. Release builds on Windows have no console window.
- Linux: `.desktop` file and AppStream metainfo (`com.burningstack.Patchbay`, also
  the Wayland app id), `.deb` (`cargo-deb`), `.rpm` (`cargo-generate-rpm`), AppImage
  (`scripts/package-appimage.sh`), plain `.tar.gz`. Built on Ubuntu 22.04 (glibc 2.35).
- Windows: `.msi` (WiX v5, per-machine, Start menu shortcut, upgrades in place) and a
  portable `.zip`.
- macOS: universal (x86_64 + arm64) `Patchbay.app` in a `.dmg`, ad-hoc signed; optional
  Developer ID signing via `MACOS_SIGN_IDENTITY`. Not notarized.
- `.github/workflows/release.yml`: on `v*` tag (must match the Cargo version) builds all
  packages and creates a draft GitHub release with `SHA256SUMS.txt`. See
  `docs/RELEASING.md`.

### Self-update ✅
- [x] Check GitHub releases at start (`patchbay-core::update`), optional in the settings, plus "Check now"
- [x] Private repo: read-only fine-grained token from the `PATCHBAY_UPDATE_TOKEN` secret, embedded (masked) at build time
- [x] Dialog with the new version and the notes of every version since the running one (markdown)
- [x] "Later" → gradient badge in the top right corner; shows download progress
- [x] Download the package for this install type, verify against `SHA256SUMS.txt`, install (AppImage swap, `pkexec dpkg/rpm`, `msiexec`, `.dmg` bundle swap), restart
- [x] Release notes come from `CHANGELOG.md` (`scripts/changelog.sh`)

### Server status & restart ✅
- [x] Built-in commands (`exec::builtin`) with fixed ids run as normal jobs: same prompts, cancel, parallelism and output
- [x] "Check for updates": `exec/check.sh` (apt, dnf 4 and 5, zypper, pacman, apk) prints `patchbay:key=value` lines, parsed by `status::ServerStatus`. A repository that can't be reached is an error, never "up to date". Restart needed: `/var/run/reboot-required`, `dnf needs-restarting -r`, or a newer installed kernel
- [x] Results are kept in `status.json` next to the history; checks are not added to the history. A sudo/root command on a server marks its result as outdated
- [x] Overview in the right panel (`views/overview.rs`), short hint in the sidebar
- [x] `wait_for_restart` on commands (`exec/restart.rs`): done once the server answers with a different boot id. Refused logins while booting never delete a stored password and are retried slowly
- [x] zypper, pacman (private copy of the database, never `-Sy` on the system) and apk
- [x] Scheduled checks (`schedule.rs`) while the app is open: skipped while something runs or a dialog is open, never prompt; notification (`notify-rust`) only for news

### Careful runs & jump hosts ✅
- [x] "Try one server first" in the confirmation: `App::advance` starts waiting servers after the first success and marks them `Skipped` after a failure. An open password / host-key prompt counts as neither
- [x] `Server::jump_host`: SSH over `direct-tcpip` through another server's pooled connection, any number of hops. Problems are reported as `RunStatus::JumpHost`; one prompt answers for all servers behind it
- [x] `SessionPool` never closes a connection that is in use (running command or jump host)

## 5. Security considerations

- **No secrets in the config file.** Only the keyring holds passwords/passphrases.
- **Host keys are always verified.** A changed key blocks the connection; there is no "ignore" switch.
- **Commands are fixed templates.** No string interpolation of user input into shell commands in v1.
- **Broadcasts and destructive commands require confirmation** listing every target.
- sudo passwords are sent over the channel's stdin, never in argv (would show in `ps`).
- Prefer ssh-agent so private keys never enter Patchbay's memory.
- **Updates are verified** against the release's `SHA256SUMS.txt` before installing. The embedded update token can be extracted from any binary, so it is read-only and limited to this repository (see `docs/RELEASING.md`).

## 6. Open questions

1. Should single-server mode also offer a full interactive terminal (PTY)? Would need a terminal widget (e.g. `iced_term`); currently out of scope.
2. ~~Jump hosts / bastion (`ProxyJump`) support needed?~~ Done in 1.2.0.
3. Should command output be persisted per run (history) from the start, or only in phase 5?

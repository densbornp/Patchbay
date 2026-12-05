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
│   │   │   ├── config/
│   │   │   │   ├── model.rs      # Config, Settings, Server, AuthMethod, CommandTemplate
│   │   │   │   └── store.rs      # load/save TOML (atomic write)
│   │   │   ├── ssh/
│   │   │   │   ├── session.rs    # connect, exec (streams output), disconnect
│   │   │   │   ├── auth.rs       # agent / key file / password → credentials
│   │   │   │   └── known_hosts.rs# host-key verification (TOFU, changed key = hard fail)
│   │   │   └── exec/
│   │   │       ├── executor.rs   # fan-out with bounded parallelism, cancellation
│   │   │       └── events.rs     # ExecEvent stream the GUI renders
│   │   └── tests/config.rs
│   └── patchbay-app/             # binary `patchbay`: iced GUI
│       └── src/
│           ├── main.rs
│           ├── app.rs            # App state + update()
│           ├── message.rs        # all UI messages
│           └── views/            # servers | commands | output panes
├── examples/patchbay.example.toml
├── docs/IMPLEMENTATION_PLAN.md
└── .github/workflows/ci.yml      # fmt, clippy, test on Linux/Windows/macOS
```

**Key design rule:** the GUI never touches SSH directly. It hands a
`(CommandTemplate, [Server])` to `Executor::run` and renders the resulting
`ExecEvent` stream. This keeps the UI responsive, makes the core unit-testable,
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

### Phase 1 – Skeleton ✅ (this commit)
- Cargo workspace, core/app split, config model + TOML store with tests.
- iced window with the three panes, loading servers/commands from config.
- CI on all three OSes.

### Phase 2 – SSH to a single server
- `Session::connect`: TCP connect with timeout → host-key check → authenticate.
- Auth order: ssh-agent (Pageant on Windows) → key file (`~` expanded) → password.
- `known_hosts.rs`: read `~/.ssh/known_hosts` + Patchbay's own file; unknown key →
  `HostKeyStatus::Unknown` shown to the user with SHA256 fingerprint; changed key → refuse.
- `Session::exec`: open channel, run script, stream stdout/stderr line by line, return exit status.
- **Done when:** clicking a server and a command runs it and shows live output.
- Tests: integration test against a throwaway `sshd` in Docker (CI Linux only).

### Phase 3 – Executor & broadcast
- `Executor::run`: one tokio task per server, `Semaphore(max_parallel)`,
  per-command timeout, `CancellationToken` per job.
- Bridge `mpsc::Receiver<ExecEvent>` into iced via `Subscription::run`.
- Output pane with per-server tabs, status icons, summary (exit code / duration).
- Confirmation dialog for `confirm = true` and for any broadcast.
- **Done when:** "Upgrade" runs on 5 selected servers in parallel, each with own output, and can be cancelled.

### Phase 4 – Management UI & secrets
- Add / edit / delete servers and commands in the GUI (forms + validation), saved via `ConfigStore`.
- "Test connection" button.
- Passwords / key passphrases / sudo passwords stored in the OS keyring (service `patchbay`, key = server id).
- `sudo` handling: prefer `sudo -n` (NOPASSWD); otherwise `sudo -S` and write the password
  from the keyring to stdin, never into the command line.
- Tag filter and "select by tag".

### Phase 5 – Polish
- Keep sessions open in a connection pool (faster repeated commands), idle timeout.
- Run history (last N jobs, output saved to the data dir), export output as text.
- Optional: import hosts from `~/.ssh/config`.
- Dark/light theme following the OS, keyboard shortcuts.

### Phase 6 – Packaging & release
- GitHub Actions release workflow on tag:
  Linux AppImage + `.deb`/`.rpm` (`cargo-deb`, `cargo-generate-rpm`),
  Windows `.msi` (`cargo-wix`), macOS `.dmg` (universal binary, code signing optional).
- App icon, `.desktop` file.

## 5. Security considerations

- **No secrets in the config file.** Only the keyring holds passwords/passphrases.
- **Host keys are always verified.** A changed key blocks the connection; there is no "ignore" switch.
- **Commands are fixed templates.** No string interpolation of user input into shell commands in v1.
- **Broadcasts and destructive commands require confirmation** listing every target.
- sudo passwords are sent over the channel's stdin, never in argv (would show in `ps`).
- Prefer ssh-agent so private keys never enter Patchbay's memory.

## 6. Open questions

1. Should single-server mode also offer a full interactive terminal (PTY)? Would need a terminal widget (e.g. `iced_term`); currently out of scope.
2. Jump hosts / bastion (`ProxyJump`) support needed?
3. Should command output be persisted per run (history) from the start, or only in phase 5?

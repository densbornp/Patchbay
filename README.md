# Patchbay
Connect to your servers over SSH and run predefined update commands on one host or many at once.

Native desktop app for Linux, Windows and macOS, written in Rust ([iced](https://github.com/iced-rs/iced) GUI, [russh](https://github.com/Eugeny/russh) SSH).

## Status

Single-server runs, parallel broadcasts, in-app editing, keyring and sudo passwords, connection reuse, history, export, ~/.ssh/config import and themes and release packages for all three OSes (phase 6) are done. See [docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md).

## Install

Download a package for your system from the
[releases page](https://github.com/densbornp/Patchbay/releases):

- **Linux**: `.deb` (Debian/Ubuntu), `.rpm` (Fedora/openSUSE), `.AppImage` (any distro), or `.tar.gz`
- **Windows**: `.msi` installer or portable `.zip`
- **macOS**: universal `.dmg` (Intel and Apple Silicon). The app is not notarized yet:
  right-click → Open on first start.

To build from source: `cargo build --release -p patchbay` (binary in `target/release/`).
See [docs/RELEASING.md](docs/RELEASING.md) for packaging.

## Server status

**Check all** (`Ctrl+R`) looks for updates on every server, or on the ticked ones, and
shows pending updates, security updates and whether a restart is needed. It refreshes the
package lists with sudo but installs nothing. Supported: apt, dnf, zypper,
pacman and apk.

From there you can select all servers with updates, or restart those that need it.
Patchbay waits until a restarted server is back. For your own commands that restart a
server, tick "Restarts the server: wait until it is back" (`wait_for_restart = true` in the
config file). After a command that ran with sudo, a server's status is marked as outdated
until the next check.

Settings → Server status turns on regular checks while Patchbay is open, with a desktop
notification when there is something new. These checks never ask for passwords, so store
them in the keyring (or use an SSH agent and passwordless sudo).

## Several servers

Running a command on several servers asks for confirmation. Tick **Try … first** there to
start with one server: the others follow once it succeeded, and no more are started as
soon as one fails.

## Jump hosts

If a server is only reachable through another one, add that one first and pick it under
**Connect through** in the server editor. All servers behind a jump host share its
connection. Hosts with `ProxyJump` can be imported from `~/.ssh/config`. In the config file
it's `jump_host = "<id of the other server>"`.

## Sharing commands

The import and export buttons above the command list save all commands to a JSON
file and read such files back (format: `patchbay-commands`, see
`crates/patchbay-core/src/config/commands_file.rs`). On import you pick which commands
to add; commands that are already in your list (same name, or same script) and
repeats within the file are shown but can't be selected.

## Updates

Patchbay checks for a new version when it starts (Settings → Updates turns that off or
checks by hand). If there is one, a dialog shows the version and what changed. **Update
now** downloads the package that matches your install (.deb, .rpm, AppImage, MSI or
.dmg), verifies it, installs it and restarts Patchbay; Linux packages and the MSI ask
for your password. **Later** leaves a colourful badge in the top right corner that
opens the dialog again. Click the version at the bottom of the sidebar to see what
changed up to the version you're running. Portable copies (zip, tarball) link to the download page instead.

## Themes

Open **Settings** (sliders icon next to the logo, or `Ctrl+,`) to pick a theme, an accent
colour and the interface size. Changes are previewed live and saved to the config file.

- **System** (default) follows the OS light/dark setting with the Patchbay Light/Dark themes.
- **Patchbay Light** / **Patchbay Dark**, **Neon Cyberpunk** (dark, neon yellow, cyan and red)
  and **Pocket Adventure** (red, white and black), plus iced's built-in themes (Dracula, Nord,
  Solarized, Gruvbox, Catppuccin, Tokyo Night, Kanagawa, Moonfly, Nightfly, Oxocarbon, Ferra …).
- The accent colour (buttons, selection, progress) can be overridden for any theme.

```toml
[appearance]
theme = "system"      # or "patchbay-light", "neon-cyberpunk", "pocket-adventure", "Tokyo Night", ...
accent = "teal"       # optional: indigo, blue, teal, green, amber, orange, rose, violet
scale = 1.0           # 0.9 compact, 1.0 normal, 1.15 large
```

## Keyboard shortcuts

`Ctrl` is `Cmd` on macOS.

| Keys | Action |
|---|---|
| `Ctrl+A` / `Ctrl+Shift+A` | Select all servers / none |
| `Ctrl+N` / `Ctrl+Shift+N` | Add server / add command |
| `Ctrl+R` | Check the ticked servers (or all) for updates |
| `Ctrl+H` | History |
| `Ctrl+Shift+C` | Copy output |
| `Ctrl+E` | Export output |
| `Ctrl+,` | Settings |
| `Enter` | Confirm the open confirmation / import dialog |
| `Esc` | Close dialog, or cancel the running command (asks first) |

## Development

```bash
cargo run -p patchbay          # start the GUI
cargo test --workspace         # run tests
```

Copy [`examples/patchbay.example.toml`](examples/patchbay.example.toml) to your config directory
(`~/.config/patchbay/patchbay.toml` on Linux) to get some servers and commands into the UI,
or point `PATCHBAY_CONFIG` at any config file.

To try it without real servers, start a throwaway local sshd with a demo config
(inside it, `sudo` is a fake script with password `sudopw`):

```bash
scripts/dev-sshd.sh
PATCHBAY_CONFIG=target/dev-sshd/patchbay.toml cargo run -p patchbay
```

For UI work, the `screenshot` feature renders a scene to a PNG and exits
(scenes: `main`, `run`, `terminal`, `follow`, `paused`, `other`, `confirm`, `settings`, `server`, `command`, `history`, `update`, `badge`, `downloading`, `update-settings`, `changelog`, `changelog-update`, `import-commands`, `overview`, `check`, `menu`):

```bash
PATCHBAY_CONFIG=target/dev-sshd/patchbay.toml PATCHBAY_SCREENSHOT=shot.png \
  PATCHBAY_SCENE=run PATCHBAY_THEME="Tokyo Night" cargo run -p patchbay --features screenshot
```

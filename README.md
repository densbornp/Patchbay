# Patchbay
Connect to your servers over SSH and run predefined update commands on one host or many at once.

Native desktop app for Linux, Windows and macOS, written in Rust ([iced](https://github.com/iced-rs/iced) GUI, [russh](https://github.com/Eugeny/russh) SSH).

## Status

Single-server runs, parallel broadcasts, in-app editing, keyring and sudo passwords, connection reuse, history, export and ~/.ssh/config import work (phase 5). See [docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md).

## Keyboard shortcuts

`Ctrl` is `Cmd` on macOS.

| Keys | Action |
|---|---|
| `Ctrl+A` / `Ctrl+Shift+A` | Select all servers / none |
| `Ctrl+N` / `Ctrl+Shift+N` | Add server / add command |
| `Ctrl+H` | History |
| `Ctrl+Shift+C` | Copy output |
| `Ctrl+E` | Export output |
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

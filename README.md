# Patchbay
Connect to your servers over SSH and run predefined update commands on one host or many at once.

Native desktop app for Linux, Windows and macOS, written in Rust ([iced](https://github.com/iced-rs/iced) GUI, [russh](https://github.com/Eugeny/russh) SSH).

## Status

Single-server runs, parallel broadcasts, in-app server/command editing, keyring and sudo passwords work (phase 4). See [docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md).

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

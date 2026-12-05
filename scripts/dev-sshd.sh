#!/usr/bin/env bash
# Starts a throwaway sshd on localhost (as your user, no root needed) and writes a
# Patchbay config that points at it, so the GUI can be tried without real servers:
#
#   scripts/dev-sshd.sh
#   PATCHBAY_CONFIG=target/dev-sshd/patchbay.toml cargo run -p patchbay
#
# Stop it with:  kill "$(cat target/dev-sshd/sshd.pid)"
set -euo pipefail

DIR="$(cd "$(dirname "$0")/.." && pwd)/target/dev-sshd"
PORT="${PORT:-2222}"
SSHD="$(command -v sshd || echo /usr/sbin/sshd)"

mkdir -p "$DIR"
[[ -f "$DIR/host_key" ]] || ssh-keygen -q -t ed25519 -N "" -f "$DIR/host_key"
[[ -f "$DIR/client_key" ]] || ssh-keygen -q -t ed25519 -N "" -f "$DIR/client_key"
[[ -f "$DIR/client_key_enc" ]] || ssh-keygen -q -t ed25519 -N "patchbay" -f "$DIR/client_key_enc"
cat "$DIR/client_key.pub" "$DIR/client_key_enc.pub" > "$DIR/authorized_keys"

cat > "$DIR/sshd_config" <<CFG
Port $PORT
ListenAddress 127.0.0.1
HostKey $DIR/host_key
PidFile $DIR/sshd.pid
AuthorizedKeysFile $DIR/authorized_keys
StrictModes no
UsePAM no
PasswordAuthentication no
CFG

{
  # Several "servers" that all point at the same local sshd, to try broadcasts.
  for name in web-01 web-02 web-03 db-01; do
    tag=debian; [[ $name == db-01 ]] && tag=fedora
    cat <<CFG
[[server]]
name = "$name"
host = "127.0.0.1"
port = $PORT
user = "$USER"
tags = ["$tag"]
auth = { type = "key_file", path = "$DIR/client_key" }

CFG
  done
  cat <<CFG
[[server]]
name = "encrypted key (passphrase: patchbay)"
host = "127.0.0.1"
port = $PORT
user = "$USER"
tags = ["debian"]
auth = { type = "key_file", path = "$DIR/client_key_enc" }

[[server]]
name = "offline"
host = "127.0.0.1"
port = 1
user = "$USER"
tags = ["debian"]

[settings]
max_parallel = 3
connect_timeout_secs = 5
command_timeout_secs = 600

[[command]]
name = "Uptime"
script = "uptime"

[[command]]
name = "Simulated update (slow output)"
description = "Prints a line every 0.3 s and some stderr"
script = "for i in \$(seq 1 20); do echo \"Upgrading package \$i/20\"; sleep 0.3; done; echo 'warning: demo' >&2"
confirm = true

[[command]]
name = "Debian-only command"
description = "Only offered for servers tagged debian"
script = "echo 'pretending to run apt'"
only_tags = ["debian"]

[[command]]
name = "Long running (try Cancel)"
script = "trap 'echo got SIGTERM, cleaning up; exit 143' TERM; for i in \$(seq 1 60); do echo tick \$i; sleep 1; done & wait"

[[command]]
name = "Failing command"
script = "echo 'about to fail'; exit 42"
CFG
} > "$DIR/patchbay.toml"

if [[ -f "$DIR/sshd.pid" ]] && kill -0 "$(cat "$DIR/sshd.pid")" 2>/dev/null; then
  echo "dev sshd already running on 127.0.0.1:$PORT"
else
  "$SSHD" -f "$DIR/sshd_config" -E "$DIR/sshd.log"
  echo "dev sshd started on 127.0.0.1:$PORT (log: $DIR/sshd.log)"
fi
echo "Run:  PATCHBAY_CONFIG=$DIR/patchbay.toml cargo run -p patchbay"

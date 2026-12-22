# Built-in "Check for updates": refreshes the package lists and reports what is pending.
# Installs nothing. Runs as root with sh; lines starting with "patchbay:" are parsed
# by status.rs, the rest is for people reading the output.
export LC_ALL=C
report() { printf 'patchbay:%s\n' "$1"; }
fail() { printf '%s\n' "$1" >&2; exit 1; }

# Without one of these, an empty result would look like "up to date".
for tool in sed grep sort tail; do
  command -v $tool >/dev/null || fail "$tool is not installed on this server."
done

# A newer kernel of the same flavour (generic, amd64, ...) than the running one is installed.
newer_kernel() {
  running=$(uname -r)
  flavour=$(printf '%s\n' "$running" | sed 's/^[0-9.-]*//')
  newest=$(for f in /boot/vmlinuz-*; do printf '%s\n' "${f#/boot/vmlinuz-}"; done |
    while read -r k; do
      [ "$(printf '%s\n' "$k" | sed 's/^[0-9.-]*//')" = "$flavour" ] && printf '%s\n' "$k"
    done | sort -V | tail -n 1)
  [ -n "$newest" ] && [ "$newest" != "$running" ]
}

# There are kernels, but the running one has been replaced.
kernel_removed() {
  [ -n "$(ls -A /lib/modules 2>/dev/null)" ] && [ ! -d "/lib/modules/$(uname -r)" ]
}

os=$( [ -r /etc/os-release ] && . /etc/os-release; printf '%s' "$PRETTY_NAME")
report "os=${os:-$(uname -sr)}"

# Not known for every package manager.
security=0
reboot=no
if command -v apt-get >/dev/null; then
  out=$(apt-get update 2>&1) || fail "$out"
  # apt-get exits with 0 even if it could not reach a repository.
  if printf '%s\n' "$out" | grep -Eq '^(Err:|W: (Failed to fetch|Some index files|GPG error))'; then
    fail "$out"
  fi
  sim=$(apt-get -s dist-upgrade 2>&1) || fail "$sim"
  # "Inst <name> [<old version>] (<new version> <origin> ...": without [] it is a new package.
  pending=$(printf '%s\n' "$sim" | grep '^Inst [^ ]* \[')
  security=$(printf '%s\n' "$pending" | grep -ci 'security')
  pending=$(printf '%s\n' "$pending" | sed 's/^Inst \([^ ]*\) \[\([^]]*\)\] (\([^ ]*\) .*/\1  \2 -> \3/')
  if [ -e /var/run/reboot-required ] || newer_kernel; then reboot=yes; fi
elif command -v dnf >/dev/null; then
  # check-update exits with 100 if there are updates. "name.arch  version  repository"
  list() { dnf -q check-update "$@"; rc=$?; [ $rc = 0 ] || [ $rc = 100 ]; }
  packages() { sed -n '/^Obsoleting/q; s/^\([^ ]*\.[^ ]*\)  *\([^ ]*\)  *[^ ][^ ]* *$/\1  \2/p'; }
  out=$(list --refresh) || fail "dnf check-update failed"
  pending=$(printf '%s\n' "$out" | packages)
  out=$(list --security) || fail "dnf check-update --security failed"
  security=$(printf '%s\n' "$out" | packages | grep -c .)
  if out=$(dnf -q needs-restarting -r 2>&1); then :
  elif printf '%s\n' "$out" | grep -q 'Reboot is required' || newer_kernel; then reboot=yes
  fi
elif command -v zypper >/dev/null; then
  zypper -nq refresh >/dev/null || fail "zypper refresh failed"
  # "v | repository | name | current | available | arch"
  out=$(zypper -nq list-updates) || fail "zypper list-updates failed"
  pending=$(printf '%s\n' "$out" | 
    sed -n 's/^v *|[^|]*| *\([^ |]*\) *| *\([^ |]*\) *| *\([^ |]*\) *|.*/\1  \2 -> \3/p')
  out=$(zypper -nq list-patches --category security) || fail "zypper list-patches failed"
  security=$(printf '%s\n' "$out" | grep -c '| *needed *|')
  zypper -nq needs-rebooting >/dev/null 2>&1
  if [ $? = 102 ] || newer_kernel; then reboot=yes; fi
elif command -v pacman >/dev/null; then
  # Never `pacman -Sy` the system's database: installing something later would be a partial
  # upgrade. Use a private copy, like `checkupdates` does.
  db=$(mktemp -d) || fail "mktemp failed"
  trap 'rm -rf "$db"' EXIT
  ln -s "$(pacman-conf DBPath)local" "$db/local"
  out=$(pacman -Sy --dbpath "$db" --logfile /dev/null --disable-sandbox 2>&1) ||
    out=$(pacman -Sy --dbpath "$db" --logfile /dev/null 2>&1) || fail "$out"
  # Exits with 1 if there is nothing to update.
  pending=$(pacman -Qu --dbpath "$db" | grep -v '\[ignored\]$')
  # Arch replaces the modules of the running kernel when it is updated.
  if kernel_removed; then reboot=yes; fi
elif command -v apk >/dev/null; then
  out=$(apk update 2>&1) || fail "$out"
  if printf '%s\n' "$out" | grep -Eq '^(WARNING|ERROR):'; then fail "$out"; fi
  pending=$(apk version -l '<' | sed -n 's/ *< */ -> /p')
  if kernel_removed; then reboot=yes; fi
else
  fail "No supported package manager found (apt, dnf, zypper, pacman or apk)."
fi

updates=$(printf '%s\n' "$pending" | grep -c .)
[ "$updates" = 0 ] || printf '%s\n' "$pending"
report "updates=$updates"
report "security=$security"
report "reboot=$reboot"

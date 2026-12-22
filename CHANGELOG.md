# Changelog

User-facing changes per version. The section of a version becomes the text of its
GitHub release and is shown in the app's "Update available" dialog, so write it for
users. Markdown works (headings, lists, **bold**, `code`, links).

## 1.2.1 - 2026-12-22

### Fixed
- Looking for updates keeps working when the access token built into Patchbay has expired.

## 1.2.0 - 2026-12-22

### Added
- **Server status**: "Check all" shows for every server how many updates are waiting, how
  many of them fix security problems, and whether it needs a restart. Select everything
  that needs updates with one click, then run your update command. Works with apt,
  dnf, zypper, pacman and apk (the last two don't tell which updates are security fixes).
  Checking needs sudo, but installs nothing. Shortcut: `Ctrl+R`.
- **Restart and wait**: restart the servers that need it from the server status. Patchbay
  waits until each one is really back before it reports success.
- Your own commands can do the same: tick "Restarts the server: wait until it is back" in
  the command editor. How long to wait is in the settings (15 minutes by default).
- **Scheduled checks**: let Patchbay check all servers every few hours, every day or every
  week while it is open (Settings → Server status, off by default). A notification tells
  you when there is something new.
- **One server first**: when running a command on several servers, tick "Try … first" in
  the confirmation. The others start once it succeeded, and as soon as a server fails no
  more are started.
- **Jump hosts**: reach servers through another server ("Connect through" in the server
  editor). Import from `~/.ssh/config` understands `ProxyJump`.

### Fixed
- Commands that ran longer than about five minutes could lose their connection in the
  middle and were shown as failed. On the server, such a command may have been
  interrupted, so check servers where a long update failed with "connection closed without
  exit status".

### Changed
- Servers you log in to as root no longer need `sudo` installed.
- The Debian example command for new users now also installs updates that need additional
  packages, such as new kernels.

## 1.1.2 - 2026-12-21

### Fixed
- **Cancel** and timeouts now really stop commands that run with sudo. Before, Patchbay
  said "Cancelled" while programs such as `apt` could keep running on the server.
- If a command doesn't stop within 5 seconds, the output now says that it may still be
  running.
- "Re-run on unsuccessful" asks for confirmation like a normal run: for commands that
  need it and whenever there is more than one server.
- The example commands for new users no longer show a successful Fedora update as failed
  when a reboot is recommended, work without Flatpak, and no longer stop at questions
  about changed config files on Debian (your version of the file is kept). Commands you
  already have are not changed.

### Security
- On Linux and macOS, the history (which contains command output) can now only be read
  by your own user account.

## 1.1.1 - 2026-12-06

### Security
- Updates are now downloaded into your own cache folder instead of a shared
  temporary folder. On Linux computers with several user accounts, another user
  could otherwise have swapped the package before it was installed as root.
- An update whose download can't be verified (no checksum file in the release) is
  now refused instead of installed. The dialog links to the release page instead.

## 1.1.0 - 2026-12-06

### Added
- Two new themes: **Neon Cyberpunk** (dark, neon yellow, cyan and red) and
  **Pocket Adventure** (red, white and black). Pick them in Settings → Theme.

## 1.0.0 - 2026-12-06

### Added
- Right-click in the output for **Copy** (the selection) and **Copy all**.
- A close button (✕) in the job header clears the right pane once the command has
  finished or when viewing a job from the history.

### Changed
- "Follow output" only appears after you scroll up, no longer when you select text.
- "Remember in the system keyring" is now unchecked by default.
- The Debian example command for new users is now
  `apt-get update && apt-get upgrade -y && apt-get autoremove -y`.

## 0.3.0 - 2026-12-06

### Added
- Import and export commands as a JSON file. On import you choose which commands to
  add; ones you already have are shown but can't be imported twice.
- The output can be selected and copied in parts (Ctrl+C); "Copy all" above the output
  copies all of it.
- The version is shown at the bottom of the sidebar; click it to see what changed.
- New users start with two example commands: "Update Debian based servers" and
  "Update Fedora based servers" (for servers tagged `debian` / `fedora`).

## 0.2.0 - 2026-12-06

### Added
- Patchbay checks for a new version when it starts and shows what changed. "Update now"
  downloads and installs it and restarts Patchbay; "Later" leaves a badge in the top
  right corner. Settings → Updates turns the check off or runs it by hand.
- Commands limited to tags no current server has are listed under **Other commands**.

### Changed
- The output follows new lines until you scroll up; "Follow output" jumps back down.

## 0.1.0

First release: servers and commands, one server or many at once, live output, history,
host-key checks, keyring support, themes, packages for Linux, Windows and macOS.

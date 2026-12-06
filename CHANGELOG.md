# Changelog

User-facing changes per version. The section of a version becomes the text of its
GitHub release and is shown in the app's "Update available" dialog, so write it for
users. Markdown works (headings, lists, **bold**, `code`, links).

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

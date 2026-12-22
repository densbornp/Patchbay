# Releasing Patchbay

## Cutting a release

1. Bump `version` in the root `Cargo.toml` (`[workspace.package]`) and add a
   `<release>` entry to `packaging/linux/com.burningstack.Patchbay.metainfo.xml`.
2. Rename `## Unreleased` in `CHANGELOG.md` to the version (`## 0.3.0 - 2026-12-20`). It becomes
   the release text on GitHub and is what users see in the app's update dialog
   (`scripts/changelog.sh 0.2.0` prints it). The workflow fails without it.
3. Merge this with a pull request (`main` takes no direct pushes), then test `main` on all
   three systems. Pull requests are tested on Linux only:
   ```bash
   gh workflow run ci.yml --ref main
   ```
4. When that passes, tag the merged commit and push the tag (only admins can):
   ```bash
   git switch main && git pull
   git tag v0.2.0
   git push origin v0.2.0
   ```
5. The **Release** workflow (`.github/workflows/release.yml`) checks that the tag matches
   the version, builds everything below on GitHub's runners and creates a **draft**
   release with the files and `SHA256SUMS.txt`. Review it on GitHub and publish it.

"Run workflow" on the Release workflow builds the same packages as workflow artifacts,
without creating a release – useful to test packaging changes.

Only **published** releases count for the in-app update: drafts and pre-releases (and
versions like `0.3.0-rc.1`) are never offered.

## Update token (private repository)

The repository is public now, so new builds don't need a token. **Don't delete the old
one**: versions 0.2.0 to 1.2.0 always send it, GitHub refuses an invalid token even for a
public repository, and those versions then find no updates. Later versions ask again
without the token.

While the repository is private, the app needs a token to read its releases. The
release workflow embeds it at build time from the repository secret
`PATCHBAY_UPDATE_TOKEN`; without the secret the packages build fine but can't check for
updates (the workflow warns).

1. GitHub → Settings → Developer settings → **Fine-grained personal access tokens** →
   Generate new token.
   - Repository access: **Only select repositories** → `Patchbay`.
   - Permissions → Repository permissions → **Contents: Read-only** (Metadata:
     Read-only is added automatically). Nothing else.
   - Expiration: as long as you're comfortable with. **When it expires, installed
     copies can no longer check for updates** while the repository is private; ship a
     release with a new token before that date.
2. Repository → Settings → Secrets and variables → Actions → New repository secret:
   name `PATCHBAY_UPDATE_TOKEN`, value the token.

The token is XOR-masked in the binary, which only keeps it out of `strings` output:
**anyone who has a Patchbay binary can extract it and read the repository** (code and
releases). That's why it must stay read-only and limited to this one repository. To
revoke access, delete the token on GitHub; old builds then stop finding updates.

To test the update check locally, run a build with an older version and the token at
run time: `PATCHBAY_UPDATE_TOKEN=github_pat_… cargo run -p patchbay`.

### How the app updates itself

`patchbay-core/src/update.rs` lists the releases, picks the newest one above the
running version and the package that matches how Patchbay was installed, downloads it
into the user's cache directory (the AppImage: next to the old one), checks it against
`SHA256SUMS.txt`, installs it and starts the new version. A release without
`SHA256SUMS.txt` is refused, so never publish one without it:

| Installed as | Detected by | Installed with |
|---|---|---|
| AppImage | `$APPIMAGE` | the file is replaced in place |
| .deb | `/usr/bin/patchbay` + `/var/lib/dpkg/info/patchbay.list` | `pkexec dpkg -i` (password prompt) |
| .rpm | `/usr/bin/patchbay` + `rpm -q patchbay` | `pkexec rpm -U` (password prompt) |
| Windows MSI | exe in `Program Files\Patchbay` | `msiexec /passive` (UAC prompt), then restarts |
| macOS app | exe inside a `.app` bundle | bundle replaced from the `.dmg` (`hdiutil`, `ditto`) |
| tarball, portable zip, `cargo run` | anything else | not automatic: the dialog links the release page |

The asset file names in the release workflow and `Install::asset_suffix` must match
(a unit test checks the current names).

## What gets built

| OS | Files | How |
|---|---|---|
| Linux x86_64 | `.deb`, `.rpm`, `.AppImage`, `.tar.gz` | `scripts/package-linux.sh`: `cargo deb`, `cargo generate-rpm` (metadata in `crates/patchbay-app/Cargo.toml`), `scripts/package-appimage.sh` |
| Windows x64 | `.msi`, portable `.zip` | WiX Toolset v5, `packaging/windows/patchbay.wxs` |
| macOS (Intel + Apple Silicon) | universal `.dmg` | `scripts/package-macos.sh` (`lipo`, `Info.plist` from `packaging/macos/`, `hdiutil`) |

Linux builds run on Ubuntu 22.04, so the binary needs glibc 2.35 or newer. It links
only glibc; Wayland/X11, xkbcommon and Vulkan/GL are loaded at runtime and are listed
as recommended packages.

## Signing

Nothing is signed with a paid certificate yet:

- **macOS**: the app is ad-hoc signed. On first start, right-click the app → Open
  (or `xattr -dr com.apple.quarantine /Applications/Patchbay.app`). To sign properly,
  run `scripts/package-macos.sh` with `MACOS_SIGN_IDENTITY` set to a Developer ID
  identity; notarization would still have to be added.
- **Windows**: SmartScreen may warn about an unknown publisher ("More info" → "Run anyway").

## Icons

`assets/icons/patchbay.svg` is the source. After changing it, run
`scripts/make-icons.sh` (needs ImageMagick with librsvg) to regenerate the PNGs,
`patchbay.ico` and `patchbay.icns`, and commit them.

## Building packages locally (Linux)

```bash
cargo install --locked cargo-deb cargo-generate-rpm
scripts/package-linux.sh       # all packages into dist/; the AppImage needs appimagetool in PATH
```

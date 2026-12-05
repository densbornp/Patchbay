# Releasing Patchbay

## Cutting a release

1. Bump `version` in the root `Cargo.toml` (`[workspace.package]`) and add a
   `<release>` entry to `packaging/linux/com.burningstack.Patchbay.metainfo.xml`.
2. Commit, then tag and push:
   ```bash
   git tag v0.2.0
   git push origin main v0.2.0
   ```
3. The **Release** workflow (`.github/workflows/release.yml`) checks that the tag matches
   the version, builds everything below on GitHub's runners and creates a **draft**
   release with the files and `SHA256SUMS.txt`. Review it on GitHub and publish it.

"Run workflow" on the Release workflow builds the same packages as workflow artifacts,
without creating a release – useful to test packaging changes.

The **CI** workflow also builds the Linux packages (`.deb`, `.rpm`, `.AppImage`,
`.tar.gz`) on every push to `main` and every pull request, checks their contents and
keeps them as the `linux-packages` artifact for 7 days.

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

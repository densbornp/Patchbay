//! Self-update from GitHub releases.
//!
//! * [`check`] lists the releases and returns the newest one that is newer than the
//!   running version, with the release notes of every version in between.
//! * [`download`] fetches the package that fits this installation ([`Install`]) into a
//!   folder only this user can write to and verifies it against the release's
//!   `SHA256SUMS.txt`. A release without that file is refused.
//! * [`install`] installs it (and starts the new version); the caller then exits.
//!
//! The repository may be private: [`Source::token`] is then a read-only token. GitHub
//! rejects an expired token even for a public repository, so a refused request is
//! repeated without it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
pub use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

/// The repository releases come from.
pub const REPO: &str = "densbornp/Patchbay";

/// Checksums file attached to every release by the release workflow.
const CHECKSUMS: &str = "SHA256SUMS.txt";

/// Where to look for releases.
#[derive(Clone)]
pub struct Source {
    /// API root, `https://api.github.com`.
    pub api: String,
    /// `owner/name`.
    pub repo: String,
    /// Token with read access to the repository's contents (needed if it's private).
    pub token: Option<String>,
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Source")
            .field("api", &self.api)
            .field("repo", &self.repo)
            .field("token", &self.token.as_ref().map(|_| "…"))
            .finish()
    }
}

impl Source {
    pub fn github(token: Option<String>) -> Self {
        Self {
            api: "https://api.github.com".into(),
            repo: REPO.into(),
            token,
        }
    }

    fn client(&self, timeout: Option<Duration>) -> Result<reqwest::Client> {
        let mut b = reqwest::Client::builder()
            .user_agent(concat!("Patchbay/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15));
        if let Some(t) = timeout {
            b = b.timeout(t);
        }
        Ok(b.build()?)
    }

    /// GET with the API headers. reqwest drops `Authorization` when a redirect goes to
    /// another host (asset downloads redirect to a storage host), so the token stays
    /// with GitHub.
    ///
    /// If GitHub refuses the token, asks again without it. When that doesn't help
    /// either, returns the first answer: it says what is wrong with the token.
    async fn get(
        &self,
        client: &reqwest::Client,
        url: &str,
        accept: &str,
    ) -> reqwest::Result<reqwest::Response> {
        let request = || {
            client
                .get(url)
                .header("Accept", accept)
                .header("X-GitHub-Api-Version", "2022-11-28")
        };
        let Some(token) = &self.token else {
            return request().send().await;
        };
        let resp = request().bearer_auth(token).send().await?;
        if !matches!(resp.status().as_u16(), 401 | 403 | 404 | 429) {
            return Ok(resp);
        }
        match request().send().await {
            Ok(anonymous) if anonymous.status().is_success() => {
                tracing::info!(
                    "GitHub refused the update token ({}), continuing without it",
                    resp.status()
                );
                Ok(anonymous)
            }
            _ => Ok(resp),
        }
    }
}

/// A file attached to a release.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    /// API URL; download it with `Accept: application/octet-stream`.
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

/// What changed in one version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseNotes {
    pub version: Version,
    /// Release date, `YYYY-MM-DD`.
    pub date: Option<String>,
    /// Markdown.
    pub body: String,
}

/// A newer version than the running one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    /// Release page on GitHub.
    pub page: String,
    /// Notes of every version newer than the running one, newest first.
    pub notes: Vec<ReleaseNotes>,
    /// Package for this installation; `None` = no fitting package, update by hand.
    pub asset: Option<Asset>,
    pub checksums: Option<Asset>,
}

/// The running version.
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("crate version is semver")
}

/// Asks GitHub for releases newer than `current`.
pub async fn check(
    source: &Source,
    current: &Version,
    install: &Install,
) -> Result<Option<Update>> {
    let client = source.client(Some(Duration::from_secs(30)))?;
    let url = format!("{}/repos/{}/releases?per_page=30", source.api, source.repo);
    let resp = source
        .get(&client, &url, "application/vnd.github+json")
        .await
        .context("could not reach GitHub")?;
    let status = resp.status();
    if !status.is_success() {
        bail!(match status.as_u16() {
            401 => "GitHub rejected the update token (expired or revoked?)".to_string(),
            403 | 429 => format!("GitHub refused the request ({status}), try again later"),
            404 => "release list not found (does the update token have access?)".to_string(),
            _ => format!("GitHub answered {status}"),
        });
    }
    let releases: Vec<ApiRelease> = resp.json().await.context("unexpected answer from GitHub")?;
    Ok(newest(releases, current, install))
}

/// Picks the newest stable release above `current` and collects the notes in between.
fn newest(releases: Vec<ApiRelease>, current: &Version, install: &Install) -> Option<Update> {
    let mut newer: Vec<(Version, ApiRelease)> = releases
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let v = Version::parse(r.tag_name.trim_start_matches('v')).ok()?;
            (v.pre.is_empty() && v > *current).then_some((v, r))
        })
        .collect();
    newer.sort_by(|a, b| b.0.cmp(&a.0));
    let (version, latest) = newer.first()?.clone();
    let notes = newer
        .iter()
        .map(|(v, r)| ReleaseNotes {
            version: v.clone(),
            date: r
                .published_at
                .as_ref()
                .map(|d| d.chars().take(10).collect()),
            body: release_body(r),
        })
        .collect();
    let find = |name: &str| latest.assets.iter().find(|a| a.name == name).cloned();
    Some(Update {
        asset: install
            .asset_suffix()
            .and_then(|suffix| latest.assets.iter().find(|a| a.name.ends_with(&suffix)))
            .cloned(),
        checksums: find(CHECKSUMS),
        page: latest.html_url,
        notes,
        version,
    })
}

fn release_body(r: &ApiRelease) -> String {
    let body = r.body.as_deref().unwrap_or("").trim();
    if body.is_empty() {
        r.name.clone().unwrap_or_else(|| "No release notes.".into())
    } else {
        body.replace("\r\n", "\n")
    }
}

/// Reads `CHANGELOG.md` (`## 0.2.0 - 2026-12-06` headings) and returns the sections
/// up to and including `up_to`, newest first. Text before the first version and
/// headings that aren't a version are skipped.
pub fn parse_changelog(markdown: &str, up_to: &Version) -> Vec<ReleaseNotes> {
    let mut notes: Vec<ReleaseNotes> = vec![];
    let mut current: Option<ReleaseNotes> = None;
    let finish = |n: Option<ReleaseNotes>, notes: &mut Vec<ReleaseNotes>| {
        if let Some(mut n) = n {
            n.body = n.body.trim().to_string();
            notes.push(n);
        }
    };
    for line in markdown.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            finish(current.take(), &mut notes);
            let (version, rest) = heading
                .trim()
                .split_once(char::is_whitespace)
                .unwrap_or((heading.trim(), ""));
            let version = version.trim_matches(|c| c == '[' || c == ']');
            let date = rest
                .trim()
                .trim_start_matches(['-', '–'])
                .split_whitespace()
                .next()
                .filter(|d| d.len() == 10 && d.chars().next().is_some_and(|c| c.is_ascii_digit()))
                .map(str::to_string);
            current = Version::parse(version).ok().map(|version| ReleaseNotes {
                version,
                date,
                body: String::new(),
            });
        } else if let Some(n) = &mut current {
            n.body.push_str(line);
            n.body.push('\n');
        }
    }
    finish(current, &mut notes);
    notes.retain(|n| n.version <= *up_to);
    notes.sort_by(|a, b| b.version.cmp(&a.version));
    notes
}

/// How the running copy of Patchbay was installed, which decides the package to fetch.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Install {
    /// Linux AppImage at this path (replaced in place).
    AppImage(PathBuf),
    /// Linux .deb package (installed with `pkexec dpkg -i`).
    Deb,
    /// Linux .rpm package (installed with `pkexec rpm -U`).
    Rpm,
    /// Windows MSI install; `exe` is started again afterwards.
    Msi { exe: PathBuf },
    /// macOS app bundle at this path (replaced from the .dmg).
    MacApp(PathBuf),
    /// Built from source, portable zip or tarball: the user updates by hand.
    #[default]
    Manual,
}

impl Install {
    /// Looks at the running executable. Call it early: on Linux the path of a binary
    /// replaced by a package update gets a " (deleted)" suffix.
    pub fn detect() -> Self {
        let Ok(exe) = std::env::current_exe() else {
            return Install::Manual;
        };
        detect_for(&exe)
    }

    /// Short name for the UI.
    pub fn label(&self) -> &'static str {
        match self {
            Install::AppImage(_) => "AppImage",
            Install::Deb => "Debian package",
            Install::Rpm => "RPM package",
            Install::Msi { .. } => "Windows installer",
            Install::MacApp(_) => "macOS disk image",
            Install::Manual => "manual download",
        }
    }

    /// End of the release asset's file name (see the release workflow).
    pub fn asset_suffix(&self) -> Option<String> {
        let arch = std::env::consts::ARCH;
        let (deb, msi) = match arch {
            "x86_64" => ("amd64", "x64"),
            "aarch64" => ("arm64", "arm64"),
            other => (other, other),
        };
        Some(match self {
            Install::AppImage(_) => format!("-{arch}.AppImage"),
            Install::Deb => format!("_{deb}.deb"),
            Install::Rpm => format!(".{arch}.rpm"),
            Install::Msi { .. } => format!("-{msi}.msi"),
            Install::MacApp(_) => "-macos-universal.dmg".into(),
            Install::Manual => return None,
        })
    }

    /// Directory to download into. The AppImage goes next to the old one, so it can be
    /// swapped with a rename. Packages go to the user's cache directory, never to a
    /// fixed name in the shared temp directory: on Linux `/tmp` is writable by every
    /// user, and a package that is installed as root must not be swappable by them
    /// between the checksum check and the install.
    pub fn download_dir(&self) -> PathBuf {
        match self {
            Install::AppImage(path) => path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(std::env::temp_dir),
            _ => directories::ProjectDirs::from("", "", "patchbay")
                .map(|d| d.cache_dir().join("update"))
                .unwrap_or_else(|| {
                    // No home directory: a fresh, unguessable name in the temp dir.
                    std::env::temp_dir().join(format!("patchbay-update-{}", uuid::Uuid::new_v4()))
                }),
        }
    }
}

#[cfg(target_os = "linux")]
fn detect_for(exe: &Path) -> Install {
    if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|p| !p.is_empty()) {
        return Install::AppImage(appimage.into());
    }
    if exe != Path::new("/usr/bin/patchbay") {
        return Install::Manual;
    }
    if Path::new("/var/lib/dpkg/info/patchbay.list").exists() {
        return Install::Deb;
    }
    let rpm = Command::new("rpm")
        .args(["-q", "--quiet", "patchbay"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if rpm.is_ok_and(|s| s.success()) {
        return Install::Rpm;
    }
    Install::Manual
}

#[cfg(windows)]
fn detect_for(exe: &Path) -> Install {
    // The MSI installs into "Program Files\Patchbay"; anything else is the portable zip.
    let dir = exe.parent();
    let in_program_files = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .is_some_and(|pf| dir == Some(pf.join("Patchbay").as_path()));
    if in_program_files {
        Install::Msi {
            exe: exe.to_path_buf(),
        }
    } else {
        Install::Manual
    }
}

#[cfg(target_os = "macos")]
fn detect_for(exe: &Path) -> Install {
    // …/Patchbay.app/Contents/MacOS/patchbay
    let bundle = exe.ancestors().nth(3);
    match bundle {
        Some(b) if b.extension().is_some_and(|e| e == "app") => Install::MacApp(b.into()),
        _ => Install::Manual,
    }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn detect_for(_: &Path) -> Install {
    Install::Manual
}

/// Download progress: bytes so far and the total size (if known).
pub type Progress = (u64, Option<u64>);

/// Downloads the update's package into `dir`, checks its SHA-256 against the release's
/// checksums file and returns its path.
pub async fn download(
    source: &Source,
    update: &Update,
    dir: &Path,
    progress: mpsc::Sender<Progress>,
) -> Result<PathBuf> {
    let asset = update
        .asset
        .as_ref()
        .ok_or_else(|| anyhow!("no package for this installation"))?;
    // Never install what can't be verified.
    let sums = update.checksums.as_ref().ok_or_else(|| {
        anyhow!(
            "this release has no {CHECKSUMS}, so the download can't be verified. \
             Please update by hand: {}",
            update.page
        )
    })?;
    prepare_dir(dir)?;
    let client = source.client(None)?;
    let text = fetch(source, &client, sums).await?.text().await?;
    let expected = checksum_for(&text, &asset.name)
        .ok_or_else(|| anyhow!("{} is not listed in {CHECKSUMS}", asset.name))?;

    let dest = dir.join(&asset.name);
    let part = dir.join(format!(".{}.part", asset.name));
    // A leftover from an interrupted download; create_new below refuses anything that
    // is still there (e.g. a symlink planted by someone else).
    let _ = tokio::fs::remove_file(&part).await;
    let result = async {
        let mut resp = fetch(source, &client, asset).await?;
        let total = resp.content_length().or(Some(asset.size));
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .await
            .with_context(|| format!("cannot write to {}", dir.display()))?;
        let mut hasher = Sha256::new();
        let mut done = 0u64;
        let _ = progress.send((0, total)).await;
        while let Some(chunk) = resp.chunk().await.context("download interrupted")? {
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
            done += chunk.len() as u64;
            // Never block the download on a slow UI.
            let _ = progress.try_send((done, total));
        }
        file.flush().await?;
        drop(file);
        let actual = hex(&hasher.finalize());
        if !expected.eq_ignore_ascii_case(&actual) {
            bail!("the download is damaged (checksum mismatch), please try again");
        }
        tokio::fs::rename(&part, &dest).await?;
        Ok(dest.clone())
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    result
}

/// Creates the download directory (only the user can enter a new one) and refuses one
/// that other users could write to: they could swap the package after it was checked.
/// A sticky directory (like `/tmp` itself) is fine, there nobody can replace or delete
/// another user's files.
fn prepare_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        let mode = std::fs::metadata(dir)
            .with_context(|| format!("cannot read {}", dir.display()))?
            .permissions()
            .mode();
        if mode & 0o022 != 0 && mode & 0o1000 == 0 {
            bail!(
                "{} can be written by other users, refusing to download the update there",
                dir.display()
            );
        }
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    Ok(())
}

async fn fetch(
    source: &Source,
    client: &reqwest::Client,
    asset: &Asset,
) -> Result<reqwest::Response> {
    let resp = source
        .get(client, &asset.url, "application/octet-stream")
        .await
        .with_context(|| format!("could not download {}", asset.name))?;
    let status = resp.status();
    if !status.is_success() {
        bail!("could not download {} ({status})", asset.name);
    }
    Ok(resp)
}

/// Finds `name`'s hash in `sha256sum` output (`<hash>  <name>` or `<hash> *<name>`).
fn checksum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == name).then(|| hash.to_string())
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Installs the downloaded package and starts the new version. Blocks (it waits for
/// the package manager), so call it from a blocking task; the app should exit right
/// after it returns `Ok`.
pub fn install(install: &Install, package: &Path) -> Result<()> {
    match install {
        #[cfg(unix)]
        Install::AppImage(target) => {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(package, std::fs::Permissions::from_mode(0o755))?;
            std::fs::rename(package, target)
                .with_context(|| format!("cannot replace {}", target.display()))?;
            relaunch(Command::new(target))
        }
        #[cfg(target_os = "linux")]
        Install::Deb => {
            pkexec(&["dpkg", "-i"], package)?;
            relaunch(Command::new("/usr/bin/patchbay"))
        }
        #[cfg(target_os = "linux")]
        Install::Rpm => {
            pkexec(&["rpm", "-U"], package)?;
            relaunch(Command::new("/usr/bin/patchbay"))
        }
        #[cfg(windows)]
        Install::Msi { exe } => install_msi(package, exe),
        #[cfg(target_os = "macos")]
        Install::MacApp(bundle) => install_dmg(package, bundle),
        _ => bail!("this installation can't be updated automatically"),
    }
}

/// Starts the new version, detached from this process.
fn relaunch(mut cmd: Command) -> Result<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("updated, but could not start the new version")?;
    Ok(())
}

/// Runs a package manager as root; polkit asks for the password in a dialog.
#[cfg(target_os = "linux")]
fn pkexec(cmd: &[&str], package: &Path) -> Result<()> {
    let out = Command::new("pkexec")
        .args(cmd)
        .arg(package)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            anyhow!(
                "could not run pkexec ({e}). Install the package by hand: {}",
                package.display()
            )
        })?;
    match out.status.code() {
        Some(0) => Ok(()),
        // pkexec: 126 = dialog dismissed, 127 = not authorised.
        Some(126 | 127) => bail!("installation was not authorised"),
        _ => {
            let err = String::from_utf8_lossy(&out.stderr);
            let last = err
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("");
            bail!("{} failed: {}", cmd.join(" "), last.trim())
        }
    }
}

/// Hands over to msiexec (which asks for elevation and shows its own progress) and
/// starts Patchbay again when it's done. Returns at once: the app must exit so the
/// installer can replace patchbay.exe.
#[cfg(windows)]
fn install_msi(package: &Path, exe: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // `cmd /S /C "…"` strips only the outer quotes. `&` (not `&&`): if the user
    // cancels the elevation prompt, the old version simply starts again.
    let line = format!(
        r#"/S /C "msiexec /i "{}" /passive /norestart & start "" "{}"""#,
        package.display(),
        exe.display()
    );
    Command::new("cmd")
        .raw_arg(line)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("could not start the installer")?;
    Ok(())
}

/// Mounts the disk image, swaps the app bundle and starts the new one.
#[cfg(target_os = "macos")]
fn install_dmg(dmg: &Path, bundle: &Path) -> Result<()> {
    let mount = std::env::temp_dir().join(format!("patchbay-update-{}", std::process::id()));
    std::fs::create_dir_all(&mount)?;
    run(Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&mount)
        .arg(dmg))?;
    let result: Result<()> = (|| {
        let app = std::fs::read_dir(&mount)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .ok_or_else(|| anyhow!("no app in the disk image"))?;
        let new = bundle.with_extension("app.new");
        let old = bundle.with_extension("app.old");
        let _ = std::fs::remove_dir_all(&new);
        let _ = std::fs::remove_dir_all(&old);
        run(Command::new("ditto").arg(&app).arg(&new)).with_context(|| {
            format!(
                "cannot write next to {} (open the disk image and drag Patchbay to Applications)",
                bundle.display()
            )
        })?;
        std::fs::rename(bundle, &old)?;
        if let Err(e) = std::fs::rename(&new, bundle) {
            let _ = std::fs::rename(&old, bundle);
            return Err(e.into());
        }
        let _ = std::fs::remove_dir_all(&old);
        Ok(())
    })();
    let _ = run(Command::new("hdiutil").arg("detach").arg(&mount));
    let _ = std::fs::remove_dir(&mount);
    result?;
    let mut open = Command::new("open");
    open.arg("-n").arg(bundle);
    relaunch(open)
}

#[cfg(target_os = "macos")]
fn run(cmd: &mut Command) -> Result<()> {
    let out = cmd.stdin(Stdio::null()).output()?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, assets: &[&str]) -> ApiRelease {
        ApiRelease {
            tag_name: tag.into(),
            name: Some(format!("Patchbay {tag}")),
            body: Some(format!("Changes in {tag}\r\n")),
            html_url: format!("https://example.com/{tag}"),
            draft: false,
            prerelease: false,
            published_at: Some("2026-12-01T10:00:00Z".into()),
            assets: assets
                .iter()
                .map(|n| Asset {
                    name: n.to_string(),
                    url: format!("https://api.example.com/{n}"),
                    size: 1,
                })
                .collect(),
        }
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn nothing_newer_means_no_update() {
        let r = vec![release("v0.1.0", &[]), release("v0.0.9", &[])];
        assert_eq!(newest(r, &v("0.1.0"), &Install::Deb), None);
    }

    #[test]
    fn picks_newest_and_collects_notes_in_between() {
        let mut draft = release("v0.4.0", &[]);
        draft.draft = true;
        let mut pre = release("v0.3.1", &[]);
        pre.prerelease = true;
        let r = vec![
            draft,
            pre,
            release("v0.2.0", &[]),
            release("v0.3.0", &["patchbay_0.3.0-1_amd64.deb", "SHA256SUMS.txt"]),
            release("v0.1.0", &[]),
            release("v0.3.0-rc.1", &[]),
            release("nightly", &[]),
        ];
        let u = newest(r, &v("0.1.0"), &Install::Deb).unwrap();
        assert_eq!(u.version, v("0.3.0"));
        assert_eq!(u.page, "https://example.com/v0.3.0");
        let versions: Vec<_> = u.notes.iter().map(|n| n.version.to_string()).collect();
        assert_eq!(versions, ["0.3.0", "0.2.0"]);
        assert_eq!(u.notes[0].body, "Changes in v0.3.0");
        assert_eq!(u.notes[0].date.as_deref(), Some("2026-12-01"));
        assert_eq!(u.checksums.unwrap().name, "SHA256SUMS.txt");
        if std::env::consts::ARCH == "x86_64" {
            assert_eq!(u.asset.unwrap().name, "patchbay_0.3.0-1_amd64.deb");
        }
    }

    #[test]
    fn manual_installs_get_no_package() {
        let r = vec![release("v1.0.0", &["patchbay_1.0.0-1_amd64.deb"])];
        let u = newest(r, &v("0.1.0"), &Install::Manual).unwrap();
        assert_eq!(u.asset, None);
    }

    #[test]
    fn asset_names_match_the_release_workflow() {
        if std::env::consts::ARCH != "x86_64" {
            return;
        }
        let names = [
            "patchbay_0.2.0-1_amd64.deb",
            "patchbay-0.2.0-1.x86_64.rpm",
            "Patchbay-0.2.0-x86_64.AppImage",
            "Patchbay-0.2.0-linux-x86_64.tar.gz",
            "Patchbay-0.2.0-x64.msi",
            "Patchbay-0.2.0-windows-x64.zip",
            "Patchbay-0.2.0-macos-universal.dmg",
        ];
        let pick = |i: Install| {
            let s = i.asset_suffix()?;
            names.iter().find(|n| n.ends_with(&s)).copied()
        };
        assert_eq!(pick(Install::Deb), Some(names[0]));
        assert_eq!(pick(Install::Rpm), Some(names[1]));
        assert_eq!(pick(Install::AppImage("/x".into())), Some(names[2]));
        assert_eq!(pick(Install::Msi { exe: "x".into() }), Some(names[4]));
        assert_eq!(pick(Install::MacApp("/x".into())), Some(names[6]));
        assert_eq!(pick(Install::Manual), None);
    }

    #[test]
    fn changelog_sections_up_to_a_version() {
        let md = "# Changelog\n\nIntro.\n\n## 0.3.0 - unreleased\n- Future\n\n\
                  ## [0.2.0] - 2026-12-06\n\n### Added\n- Updates\n\n## Notes\nignored\n\n\
                  ## 0.1.0\n\nFirst release.\n";
        let n = parse_changelog(md, &v("0.2.0"));
        let versions: Vec<_> = n.iter().map(|n| n.version.to_string()).collect();
        assert_eq!(versions, ["0.2.0", "0.1.0"]);
        assert_eq!(n[0].date.as_deref(), Some("2026-12-06"));
        assert_eq!(n[0].body, "### Added\n- Updates");
        assert_eq!(n[1].date, None);
        assert_eq!(n[1].body, "First release.");
    }

    #[test]
    fn checksum_lookup() {
        let sums = "abc123  Patchbay-0.2.0-x64.msi\ndef456 *patchbay_0.2.0-1_amd64.deb\n";
        assert_eq!(
            checksum_for(sums, "patchbay_0.2.0-1_amd64.deb").as_deref(),
            Some("def456")
        );
        assert_eq!(
            checksum_for(sums, "Patchbay-0.2.0-x64.msi").as_deref(),
            Some("abc123")
        );
        assert_eq!(checksum_for(sums, "missing"), None);
    }

    #[test]
    fn empty_notes_fall_back_to_the_title() {
        let mut r = release("v0.2.0", &[]);
        r.body = Some("  ".into());
        assert_eq!(release_body(&r), "Patchbay v0.2.0");
    }

    fn deb_update(checksums: Option<Asset>) -> Update {
        let asset = |name: &str| Asset {
            name: name.into(),
            url: "http://127.0.0.1:9/unreachable".into(),
            size: 1,
        };
        Update {
            version: v("9.0.0"),
            page: "https://example.com/release".into(),
            notes: vec![],
            asset: Some(asset("patchbay_9.0.0-1_amd64.deb")),
            checksums: checksums.map(|_| asset(CHECKSUMS)),
        }
    }

    fn scratch_dir() -> PathBuf {
        std::env::temp_dir().join(format!("patchbay-update-test-{}", uuid::Uuid::new_v4()))
    }

    #[tokio::test]
    async fn refuses_release_without_checksums() {
        let dir = scratch_dir();
        let (tx, _rx) = mpsc::channel(1);
        let err = download(&Source::github(None), &deb_update(None), &dir, tx)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains(CHECKSUMS), "{err}");
        assert!(err.contains("https://example.com/release"), "{err}");
        assert!(
            !dir.exists(),
            "nothing may be created for an unverifiable update"
        );
    }

    #[test]
    fn package_downloads_stay_out_of_the_shared_temp_dir() {
        for install in [Install::Deb, Install::Rpm] {
            assert_ne!(
                install.download_dir(),
                std::env::temp_dir().join("patchbay-update")
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn download_dir_is_private_and_others_writable_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch_dir().join("nested");
        prepare_dir(&dir).unwrap();
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        let err = prepare_dir(&dir).unwrap_err().to_string();
        assert!(err.contains("other users"), "{err}");

        // Sticky, like /tmp: allowed.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o1777)).unwrap();
        prepare_dir(&dir).unwrap();
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn token_is_not_debug_printed() {
        let s = Source::github(Some("github_pat_secret".into()));
        assert!(!format!("{s:?}").contains("secret"));
    }

    /// A stand-in for GitHub with one release. Requests with a token get
    /// `with_token`, the others `without_token`; 200 serves the content. Returns the
    /// address and, per request, whether it had a token.
    async fn fake_github(
        with_token: u16,
        without_token: u16,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<bool>>>) {
        use tokio::io::AsyncReadExt;
        const PACKAGE: &str = "the package";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let (base, log) = (api.clone(), seen.clone());
        tokio::spawn(async move {
            loop {
                let (mut conn, _) = listener.accept().await.unwrap();
                let mut request = vec![];
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(conn.read_u8().await.unwrap());
                }
                let request = String::from_utf8(request).unwrap().to_lowercase();
                let has_token = request.contains("authorization: bearer");
                log.lock().unwrap().push(has_token);
                let status = if has_token { with_token } else { without_token };
                let body = if status != 200 {
                    "{}".to_string()
                } else if request.starts_with("get /repos/") {
                    let suffix = Install::Rpm.asset_suffix().unwrap();
                    format!(
                        r#"[{{"tag_name":"v9.0.0","html_url":"{base}/page","assets":[
                        {{"name":"patchbay{suffix}","url":"{base}/package","size":11}},
                        {{"name":"{CHECKSUMS}","url":"{base}/sums","size":1}}]}}]"#
                    )
                } else if request.starts_with("get /sums") {
                    let suffix = Install::Rpm.asset_suffix().unwrap();
                    format!("{}  patchbay{suffix}\n", hex(&Sha256::digest(PACKAGE)))
                } else {
                    PACKAGE.to_string()
                };
                let answer = format!(
                    "HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                conn.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        (api, seen)
    }

    fn source_with_token(api: String) -> Source {
        Source {
            api,
            ..Source::github(Some("expired".into()))
        }
    }

    #[tokio::test]
    async fn refused_token_is_dropped_for_check_and_download() {
        for refused in [401, 403, 404, 429] {
            let (api, seen) = fake_github(refused, 200).await;
            let source = source_with_token(api);
            let u = check(&source, &v("1.0.0"), &Install::Rpm)
                .await
                .unwrap()
                .expect("an update");
            assert_eq!(u.version, v("9.0.0"));
            assert_eq!(*seen.lock().unwrap(), [true, false], "{refused}");

            let dir = scratch_dir();
            let (tx, _rx) = mpsc::channel(8);
            let file = download(&source, &u, &dir, tx).await.unwrap();
            assert_eq!(std::fs::read_to_string(file).unwrap(), "the package");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[tokio::test]
    async fn accepted_token_is_used_and_not_repeated() {
        // Like a private repository: nothing to see without the token.
        let (api, seen) = fake_github(200, 404).await;
        let u = check(&source_with_token(api), &v("1.0.0"), &Install::Rpm).await;
        assert!(u.unwrap().is_some());
        assert_eq!(*seen.lock().unwrap(), [true]);
    }

    #[tokio::test]
    async fn refused_token_is_reported_if_going_without_fails_too() {
        let (api, seen) = fake_github(401, 404).await;
        let err = check(&source_with_token(api), &v("1.0.0"), &Install::Rpm)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("rejected the update token"), "{err}");
        assert_eq!(*seen.lock().unwrap(), [true, false]);
    }

    /// The real GitHub refuses a made-up token even for our public repository:
    /// `cargo test -p patchbay-core --lib -- --ignored live_`
    #[tokio::test]
    #[ignore]
    async fn live_check_with_an_invalid_token() {
        let source = Source::github(Some("github_pat_invalid".into()));
        let client = source.client(None).unwrap();
        let url = format!("{}/repos/{REPO}/releases", source.api);
        let refused = client.get(url).bearer_auth("github_pat_invalid").send();
        assert_eq!(refused.await.unwrap().status(), 401);
        let u = check(&source, &v("0.0.1"), &Install::Deb).await.unwrap();
        assert!(u.expect("Patchbay has releases").checksums.is_some());
    }

    /// Talks to the real GitHub API with a public repository (no token needed):
    /// `cargo test -p patchbay-core --lib -- --ignored live_`
    #[tokio::test]
    #[ignore]
    async fn live_check_and_download_from_a_public_repo() {
        let source = Source {
            api: "https://api.github.com".into(),
            repo: "BurntSushi/ripgrep".into(),
            token: None,
        };
        let u = check(&source, &v("0.0.1"), &Install::Deb)
            .await
            .unwrap()
            .expect("ripgrep has releases");
        assert!(u.notes.len() > 1);
        assert!(u.asset.is_some(), "ripgrep ships a .deb");
        // ripgrep publishes per-file .sha256 files, no SHA256SUMS.txt: must be refused.
        assert_eq!(u.checksums, None);
        let (tx, _rx) = mpsc::channel(1024);
        let err = download(&source, &u, &scratch_dir(), tx).await.unwrap_err();
        assert!(err.to_string().contains(CHECKSUMS));
    }
}

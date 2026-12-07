//! Encore updating itself, from its own signed releases ([`feed`]: the public releases of Charelene/Encore-Launcher, signed by the
//! Signer with Encore's own key) since 2.1.8, the first build that trusts that key; up to 2.1.7 from the FH3MP releases that carried 2.0.x
//! (their `encore` and `encore-linux` entries, FH3MP's key: [`own_releases`]), which is how those builds reach 2.1.8. A release's manifest carries an entry `{version, name, sha256, size}` for
//! each way Encore updates:
//!
//! - `encore-app` (Windows, installed by Setup with the stub, encore-stub): the zip `Encore-<version>-windows-x64.zip`, whose entry also
//!   lists its `files` `[{name, sha256, size}]`. It is unpacked beside the running Encore into `versions\<version>\` and every file
//!   checked; the stub starts the newest healthy version, so the update is a restart.
//! - `encore`: the Windows installer `EncoreSetup-<version>.exe` (Inno Setup, per user), started with [`INSTALLER_FLAGS`]: it closes
//!   Encore, installs, and starts the new Encore. For an Encore that does not run from Setup's layout.
//! - `encore-linux`: the AppImage `Encore-<version>-x86_64.AppImage` (packaging/linux). It takes the place of the AppImage this Encore
//!   runs from (a rename: the running Encore keeps its open copy), under the same path and name, so a Steam shortcut (Gaming Mode on a
//!   Steam Deck) or a menu entry that names it still starts it; and is started once this Encore has exited. An Encore not started from an AppImage (a cargo build) does not update itself.
//!
//! An update is ready in two steps, Battle.net's way: [`prepare`] downloads and puts it in place while Encore runs (sizes and SHA-256
//! checked as every download is, and every unpacked file again), then [`restart`] starts it, never while a game Encore started is
//! running. The dev channel reads the highest tag, the stable one GitHub's latest release, and a manifest older than one the channel
//! already served is refused (manifest.rs `refuse_replay`).

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::download::{DownloadError, Entry, plain_name, sha256_file};
use crate::manifest::{ManifestError, Releases, entry, refuse_replay};
use crate::version::{newer, vkey};

/// Where Encore's releases are: the repository the Signer publishes them to (encore-signer products/encore.json `public`), PTR as
/// pre-releases and Live as the latest release (promote.yml).
pub const RELEASES_REPO: &str = "Charelene/Encore-Launcher";
/// The public half of Encore's release key (encore-signer products/encore.json `publicKey`; it verifies the Signer's v2.1.7 manifest,
/// testdata/encore-2.1.7-release). The private half exists only in the Signer's protected environment (encore-signer) and, offline, in the
/// maintainer's password manager. `ENCORE_RELEASE_PUBKEY` replaces it for tests.
pub const RELEASE_PUBKEY_B64: &str = "yc5SkJAZCqiMCuCtKsS7Y1pEjesA/70G7Fj/g3wDLuw=";

/// The key this build trusts for its own updates (what `--cli release-key` prints, for the Signer's check).
pub fn release_pubkey() -> String {
    std::env::var("ENCORE_RELEASE_PUBKEY").unwrap_or_else(|_| RELEASE_PUBKEY_B64.to_string())
}

/// The releases that carried Encore before it had its own (2.0.x read them, and so does every build without Encore's release key): the
/// FH3MP releases, whose signed manifest (FH3MP's server/cmd/fh3mp-release `manifest -encore -encore-appimage`) names Encore's installer
/// as `encore` and its AppImage as `encore-linux`. The key is FH3MP's release key (encore-fh3 RELEASE_PUBKEY_B64, the same);
/// `FH3MP_RELEASE_PUBKEY` replaces it for tests, as for FH3's pack.
pub const CARRIER_REPO: &str = "Charelene/FH3MP";
pub const CARRIER_PUBKEY_B64: &str = "aqlOiXlQwthqMQdpvEIgA+UYgf/QpoOo2a7z6AfTDHo=";

/// Encore updates from its own releases (Charelene/Encore-Launcher, signed by the Signer) when this build trusts a key for them: from
/// 2.1.8 (the user, 2026-12-07: launcher updates are separate from FH3MP's). 2.1.0 to 2.1.7 had none (2.1.0 shipped before the Signer
/// was set up: the user, 2026-11-20) and read the FH3MP releases, as 2.0.x did; one FH3MP release carries 2.1.8 to them.
pub fn own_releases() -> bool {
    !release_pubkey().trim().is_empty()
}

/// Where Encore's updates come from ([`own_releases`]): Encore's own releases with its key, else the FH3MP releases with FH3MP's.
/// `ENCORE_RELEASES_URL` (a local release server: `scrutineer serve`, release/update-feed.sh) replaces GitHub for tests: releases at
/// `<url>/<repo>/releases/...`, the API at `<url>/api`.
pub fn feed() -> Releases {
    let mut r = if own_releases() {
        let mut r = Releases::github(RELEASES_REPO);
        r.pubkey = release_pubkey();
        r
    } else {
        let mut r = Releases::github(CARRIER_REPO);
        r.pubkey = std::env::var("FH3MP_RELEASE_PUBKEY").unwrap_or_else(|_| CARRIER_PUBKEY_B64.to_string());
        r
    };
    if let Ok(url) = std::env::var("ENCORE_RELEASES_URL") {
        let url = url.trim_end_matches('/');
        r.base = url.to_string();
        r.api = format!("{url}/api");
    }
    r
}

/// How Encore runs its installer: silent, no message boxes, no reboot, Encore closed for it and started again after it.
pub const INSTALLER_FLAGS: [&str; 5] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/RELAUNCH"];

/// What an Encore updates itself with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Windows outside Setup's layout: the installer.
    Installer,
    /// Linux: the AppImage.
    AppImage,
    /// Windows as Setup installs it (the stub and `versions\`): the app's zip, unpacked beside the running Encore.
    App,
}

impl Kind {
    /// The kind of this Encore (whether or not it can use it: [`supported`]). The FH3MP releases carry no app zip: from them a
    /// Windows Encore takes the installer also in Setup's layout, which installs the new version into this one's folder ([`restart`]).
    pub fn here() -> Kind {
        if !cfg!(windows) {
            Kind::AppImage
        } else if app_layout().is_some() && own_releases() {
            Kind::App
        } else {
            Kind::Installer
        }
    }

    /// The manifest's entry for it.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Installer => "encore",
            Kind::AppImage => "encore-linux",
            Kind::App => "encore-app",
        }
    }

    /// Its file name for `version`.
    pub fn file_name(self, version: &str) -> String {
        match self {
            Kind::Installer => installer_name(version),
            Kind::AppImage => appimage_name(version),
            Kind::App => app_zip_name(version),
        }
    }

    /// What it is started with.
    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Kind::Installer => &INSTALLER_FLAGS,
            Kind::AppImage | Kind::App => &[],
        }
    }
}

/// The app's zip for `version` (release.yml).
pub fn app_zip_name(version: &str) -> String {
    format!("Encore-{version}-windows-x64.zip")
}

/// Setup's layout around `exe` (an app's path): `<install folder>\versions\<version>\` with the stub as `<install folder>\Encore.exe`.
/// -> (the install folder, the version's folder).
pub fn layout_of(exe: &Path) -> Option<(PathBuf, PathBuf)> {
    let vdir = exe.parent()?;
    let versions = vdir.parent()?;
    let name = vdir.file_name()?.to_str()?;
    if versions.file_name()? != encore_stub::VERSIONS || vkey(name) == vkey("") || name.ends_with(encore_stub::PARTIAL) {
        return None;
    }
    let root = versions.parent()?;
    root.join(encore_stub::APP).is_file().then(|| (root.to_path_buf(), vdir.to_path_buf()))
}

/// Setup's layout around this Encore ([`layout_of`] its own exe).
pub fn app_layout() -> Option<(PathBuf, PathBuf)> {
    layout_of(&std::env::current_exe().ok()?)
}

/// This Encore drew its first frame: in Setup's layout its version is proven for the stub (`.started`), and of the older versions only
/// the newest proven one stays, as the stub's fallback ([`prune`]).
pub fn app_started() {
    let Some((root, vdir)) = app_layout() else { return };
    match encore_stub::mark_started(&vdir) {
        Ok(()) => {
            let removed = prune(&root, &vdir.file_name().unwrap_or_default().to_string_lossy());
            tracing::info!(target: "update", version = crate::VERSION, removed = %removed.join(" "), "update.version_proven");
        }
        Err(e) => tracing::warn!(target: "update", version = crate::VERSION, error = %e, "update.not_marked_started"),
    }
}

/// Of the versions older than `current` under `root\versions`, the newest proven one stays (the stub's fallback) and the others go.
/// Newer ones (an update not yet started) stay; a newer bad one keeps only its `.bad`, so it is not fetched again. -> what went.
pub fn prune(root: &Path, current: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(root.join(encore_stub::VERSIONS)) else {
        return Vec::new();
    };
    let mut older: Vec<(String, PathBuf)> = Vec::new();
    let mut removed = Vec::new();
    for e in rd.flatten().filter(|e| e.path().is_dir()) {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(encore_stub::PARTIAL) || vkey(&name) == vkey("") || name == current {
            continue;
        }
        let dir = e.path();
        if newer(&name, current) {
            if dir.join(encore_stub::BAD).exists() {
                for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                    if f.file_name() != encore_stub::BAD {
                        let p = f.path();
                        let _ = if p.is_dir() {
                            std::fs::remove_dir_all(p)
                        } else {
                            std::fs::remove_file(p)
                        };
                    }
                }
            }
            continue;
        }
        older.push((name, dir));
    }
    older.sort_by_key(|(n, _)| std::cmp::Reverse(vkey(n)));
    let keep = older
        .iter()
        .position(|(_, d)| encore_stub::proven(d) && !d.join(encore_stub::BAD).exists());
    for (i, (name, dir)) in older.into_iter().enumerate() {
        if Some(i) != keep && std::fs::remove_dir_all(&dir).is_ok() {
            removed.push(name);
        }
    }
    removed
}

/// This Encore can update itself: on Windows, and on Linux when it runs from an AppImage ([`running_appimage`]).
pub fn supported() -> bool {
    cfg!(windows) || running_appimage().is_some()
}

/// The installer's file name for `version`.
pub fn installer_name(version: &str) -> String {
    format!("EncoreSetup-{version}.exe")
}

/// The AppImage's file name for `version` (packaging/linux/build-appimage.sh).
pub fn appimage_name(version: &str) -> String {
    format!("Encore-{version}-x86_64.AppImage")
}

/// The AppImage this Encore runs from: `$APPIMAGE`, which the AppImage runtime sets, only when this program is inside the runtime's
/// `$APPDIR` and the file is an AppImage (ELF with the type 2 mark "AI\x02" at byte 8). A program started from another AppImage (a terminal
/// of an AppImage editor) inherits that one's `$APPIMAGE`, and must never take it for its own.
pub fn running_appimage() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let dir = std::fs::canonicalize(std::env::var_os("APPDIR")?).ok()?;
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).ok()?;
    (exe.starts_with(&dir) && is_appimage(&image)).then_some(image)
}

fn is_appimage(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 11];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head[..4] == *b"\x7fELF" && head[8..] == *b"AI\x02"
}

/// Where the settings remember the newest tag a channel served Encore's update from: `encore-releases:` for Encore's own releases,
/// `encore:` for the FH3MP releases ([`own_releases`]), the key 2.0.x kept their tags under, so a 2.0.x install that becomes 2.1.0 goes
/// on comparing FH3MP tags with FH3MP tags.
pub fn seen_key(channel: &str) -> String {
    seen_key_for(own_releases(), channel)
}

/// [`seen_key`] for Encore's own releases (`own`) or the FH3MP releases.
pub fn seen_key_for(own: bool, channel: &str) -> String {
    if own {
        format!("encore-releases:{channel}")
    } else {
        format!("encore:{channel}")
    }
}

/// A newer Encore in a signed release.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    /// The release that carries it.
    pub tag: String,
    pub entry: Entry,
    pub kind: Kind,
    /// [`Kind::App`]: the files in the zip, each checked once unpacked.
    pub files: Vec<Entry>,
}

/// The `files` of an `encore-app` entry: relative paths of plain names joined by `/` (no `..`, no drive), each once, the app among them.
fn app_files(e: &Value) -> Result<Vec<Entry>, String> {
    let list = e.get("files").and_then(Value::as_array).ok_or("the release's app entry lists no files")?;
    let mut files = Vec::new();
    for f in list {
        let ent = entry(f).ok_or("a file of the release's app entry is not readable")?;
        if !ent.name.split('/').all(plain_name) || files.iter().any(|x: &Entry| x.name.eq_ignore_ascii_case(&ent.name)) {
            return Err(format!("the release's app entry names the file {:?}", ent.name));
        }
        files.push(ent);
    }
    if !files.iter().any(|f| f.name == encore_stub::APP) {
        return Err(format!("the release's app entry has no {}", encore_stub::APP));
    }
    Ok(files)
}

/// Where releases come from: GitHub's (`Releases`), or a test's.
pub trait Feed {
    fn highest_tag(&self) -> Result<String, ManifestError>;
    fn fetch_manifest(&self, tag: Option<&str>) -> Result<Value, ManifestError>;
    fn download(
        &self,
        tag: &str,
        e: &Entry,
        dir: &Path,
        progress: &mut dyn FnMut(u64, u64),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<PathBuf, DownloadError>;
}

impl Feed for Releases {
    fn highest_tag(&self) -> Result<String, ManifestError> {
        Releases::highest_tag(self)
    }
    fn fetch_manifest(&self, tag: Option<&str>) -> Result<Value, ManifestError> {
        Releases::fetch_manifest(self, tag)
    }
    fn download(
        &self,
        tag: &str,
        e: &Entry,
        dir: &Path,
        progress: &mut dyn FnMut(u64, u64),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<PathBuf, DownloadError> {
        Releases::download(self, tag, e, dir, progress, cancelled)
    }
}

/// What a signed manifest offers a build of version `have` that updates with `kind`: None without its entry or when the entry's version
/// is not newer. An entry that is not `{version, name, sha256, size}` with the kind's file name for its version is refused.
pub fn offered(m: &Value, have: &str, kind: Kind) -> Result<Option<Update>, String> {
    let Some(e) = m.get(kind.key()) else { return Ok(None) };
    let version = e.get("version").and_then(Value::as_str).unwrap_or("");
    let ent = entry(e).ok_or("the release's Encore entry is not readable")?;
    if vkey(version) == vkey("") || ent.name != kind.file_name(version) {
        return Err(format!("the release's Encore entry names {} for version {version:?}", ent.name));
    }
    let files = if kind == Kind::App { app_files(e)? } else { Vec::new() };
    if !newer(version, have) {
        return Ok(None);
    }
    Ok(Some(Update {
        version: version.to_string(),
        tag: m["tag"].as_str().unwrap_or("").to_string(),
        entry: ent,
        kind,
        files,
    }))
}

/// The result of a check.
#[derive(Debug, PartialEq)]
pub struct Check {
    pub update: Option<Update>,
    /// The tag to remember as the channel's newest (see [`seen_key`]).
    pub seen: String,
}

/// The channel's newest signed manifest (dev: the highest tag), a replay refused against `seen`, and what it offers over `have` for
/// `kind`.
pub fn check(feed: &dyn Feed, channel: &str, seen: Option<&str>, have: &str, kind: Kind) -> Result<Check, String> {
    let r = (|| {
        let tag = if channel == "dev" {
            Some(feed.highest_tag().map_err(|e| e.0)?)
        } else {
            None
        };
        let m = feed.fetch_manifest(tag.as_deref()).map_err(|e| e.0)?;
        let seen = refuse_replay(seen, &seen_key(channel), &m).map_err(|e| e.0)?;
        let update = offered(&m, have, kind)?;
        Ok(Check { update, seen })
    })();
    match &r {
        Ok(c) => tracing::info!(target: "update", channel, tag = %c.seen, have, entry = kind.key(),
            offered = c.update.as_ref().map_or("none", |u| u.version.as_str()), "update.checked"),
        Err(e) => tracing::warn!(target: "update", channel, have, entry = kind.key(), error = %e, "update.check_failed"),
    }
    r
}

/// [`check`] with the settings of the launcher (`dev`: the dev launcher's): its channel, and the tag it remembers, saved when it moved;
/// for this system's [`Kind`].
pub fn check_saved(feed: &dyn Feed, dev: bool, have: &str) -> Result<Option<Update>, String> {
    let config = crate::paths::config_dir(dev);
    let s = crate::settings::Settings::load(&config, Some(&crate::keystore::config_dir(dev)), dev);
    let key = seen_key(&s.channel);
    let c = check(feed, &s.channel, s.seen_release.get(&key).map(String::as_str), have, Kind::here())?;
    if s.seen_release.get(&key) != Some(&c.seen) {
        // the check took seconds on the network: only this tag is written into the settings as they are now, so a setting the player
        // changed meanwhile stays
        let seen = c.seen.clone();
        if let Err(e) = crate::settings::Settings::edit(&config, dev, |now| {
            now.seen_release.insert(key, seen);
        }) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
    }
    Ok(c.update)
}

/// Why an update is not ready or did not start.
#[derive(Debug, PartialEq)]
pub enum InstallError {
    /// A game Encore started is running.
    GameRunning,
    Download(DownloadError),
    /// The app's zip did not unpack into exactly its signed files.
    Unpack(String),
    /// The stub already found this version broken (its `.bad`): it is not fetched again.
    Bad(String),
    /// The update could not be put in place or started.
    Start(String),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::GameRunning => f.write_str("a game is running"),
            InstallError::Download(e) => e.fmt(f),
            InstallError::Unpack(e) => write!(f, "the update is not as signed ({e})"),
            InstallError::Bad(v) => write!(f, "Encore {v} did not start on this PC before"),
            InstallError::Start(e) => write!(f, "the update did not start ({e})"),
        }
    }
}

impl std::error::Error for InstallError {}

/// The file on disk is the entry's: its size and SHA-256.
fn matches(path: &Path, e: &Entry) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == e.size) && sha256_file(path).is_ok_and(|h| h.eq_ignore_ascii_case(&e.sha256))
}

/// Where this Encore's update goes ([`prepare`]'s `place`): the install folder in Setup's layout, the running AppImage, nothing for the
/// installer.
pub fn place(kind: Kind) -> Option<PathBuf> {
    match kind {
        Kind::App => app_layout().map(|(root, _)| root),
        Kind::AppImage => running_appimage(),
        Kind::Installer => None,
    }
}

/// An update in place, waiting for [`restart`].
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub update: Update,
    /// App: its version's folder under `versions\`; Installer: the downloaded Setup; AppImage: the new AppImage where the old one was.
    pub path: PathBuf,
}

/// Gets the update ready while Encore keeps running: downloads its file into `cache` and checks it against the signed entry, then
/// - App: unpacks it into `<place>\versions\<version>.partial`, checks every file against the entry's `files` (nothing more, nothing
///   less), and renames the folder to `<place>\versions\<version>`. A version already there whole is not fetched again; one the stub
///   marked bad is refused.
/// - AppImage: puts it in the place of `place`, the running AppImage ([`replace_appimage`]).
/// - Installer: leaves it in the cache.
pub fn prepare(
    feed: &dyn Feed,
    u: &Update,
    cache: &Path,
    place: Option<&Path>,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Prepared, InstallError> {
    let ready = |path: PathBuf| {
        tracing::info!(target: "update", version = %u.version, entry = u.kind.key(), path = %path.display(), "update.ready");
        Ok(Prepared { update: u.clone(), path })
    };
    let need_place = || place.ok_or_else(|| InstallError::Start("this Encore does not run from a place it can update".into()));
    if u.kind == Kind::App {
        let target = need_place()?.join(encore_stub::VERSIONS).join(&u.version);
        if target.join(encore_stub::BAD).exists() {
            tracing::warn!(target: "update", version = %u.version, reason = "the stub marked it bad", "update.refused");
            return Err(InstallError::Bad(u.version.clone()));
        }
        if u.files.iter().all(|f| matches(&target.join(&f.name), f)) {
            return ready(target);
        }
    }
    let path = feed.download(&u.tag, &u.entry, cache, progress, cancelled).map_err(|e| {
        tracing::warn!(target: "update", version = %u.version, name = %u.entry.name, error = %e, "update.download_failed");
        InstallError::Download(e)
    })?;
    if !matches(&path, &u.entry) {
        let _ = std::fs::remove_file(&path);
        tracing::warn!(target: "update", version = %u.version, name = %u.entry.name, size = u.entry.size,
            reason = "the file does not match its signed entry", "update.download_failed");
        return Err(InstallError::Download(DownloadError::Mismatch));
    }
    tracing::info!(target: "update", version = %u.version, tag = %u.tag, path = %path.display(), size = u.entry.size, "update.downloaded");
    match u.kind {
        Kind::Installer => ready(path),
        Kind::AppImage => {
            let current = need_place()?;
            let new = replace_appimage(&path, current, &u.entry, &u.version).map_err(|e| InstallError::Start(e.to_string()))?;
            tracing::info!(target: "update", from = %current.display(), to = %new.display(), version = %u.version, "update.appimage_replaced");
            ready(new)
        }
        Kind::App => {
            let r = unpack(&path, need_place()?, u);
            let _ = std::fs::remove_file(&path);
            ready(r?)
        }
    }
}

/// The app's zip into `<root>\versions\<version>`, through `<version>.partial`: every file of the zip must be one of the entry's
/// `files` with its size and SHA-256, and every one of them must be in it.
fn unpack(zip: &Path, root: &Path, u: &Update) -> Result<PathBuf, InstallError> {
    use std::io::Read;
    let versions = root.join(encore_stub::VERSIONS);
    let target = versions.join(&u.version);
    let partial = versions.join(format!("{}{}", u.version, encore_stub::PARTIAL));
    let _ = std::fs::remove_dir_all(&partial);
    let r = (|| -> Result<(), String> {
        std::fs::create_dir_all(&partial).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let mut found: Vec<String> = Vec::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(|e| e.to_string())?;
            if f.is_dir() {
                continue;
            }
            let name = f.name().map_err(|e| e.to_string())?.replace('\\', "/");
            let want = u
                .files
                .iter()
                .find(|e| e.name == name)
                .ok_or_else(|| format!("{name} is not one of its files"))?;
            if found.contains(&name) {
                return Err(format!("{name} is in it twice"));
            }
            let out = partial.join(&name);
            if let Some(d) = out.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut (&mut f).take(want.size + 1), &mut w).map_err(|e| e.to_string())?;
            drop(w);
            if !matches(&out, want) {
                return Err(format!("{name} is not the signed file"));
            }
            found.push(name);
        }
        match u.files.iter().find(|e| !found.contains(&e.name)) {
            Some(m) => Err(format!("{} is missing", m.name)),
            None => Ok(()),
        }
    })();
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&partial);
        tracing::warn!(target: "update", version = %u.version, error = %e, "update.unpack_failed");
        return Err(InstallError::Unpack(e));
    }
    // an incomplete copy from before (not a bad one: prepare refuses those) makes way
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&partial, &target).map_err(|e| InstallError::Start(e.to_string()))?;
    tracing::info!(target: "update", version = %u.version, folder = %target.display(), files = u.files.len(), "update.unpacked");
    Ok(target)
}

/// How a restart starts its program: (kind, program, arguments). The real one is [`start_prepared`].
pub type Starter<'a> = dyn FnMut(Kind, &Path, &[String]) -> std::io::Result<()> + 'a;

/// Setup's command line: [`INSTALLER_FLAGS`], and for an Encore in Setup's layout (`root`, the folder of its stub) `/DIR=<root>`, so
/// the new version goes into that folder: a portable folder (the FH2MP launcher's, which build.ps1's portable zip made Encore) as well
/// as Setup's own install, whose folder Setup would take anyway.
pub fn installer_args(root: Option<&Path>) -> Vec<String> {
    let mut a: Vec<String> = INSTALLER_FLAGS.iter().map(|f| f.to_string()).collect();
    if let Some(r) = root {
        a.push(format!("/DIR={}", r.display()));
    }
    a
}

/// Starts the prepared update through `run`; the caller exits next. App: the stub with `--after <this process>` and `extra` (the new
/// version waits for this Encore to end before it takes the one-dash lock). Installer: Setup with [`installer_args`]. AppImage: the
/// new AppImage, once this Encore has exited. Never while a game Encore started is running.
pub fn restart(p: &Prepared, extra: &[String], game_running: &dyn Fn() -> bool, run: &mut Starter<'_>) -> Result<(), InstallError> {
    let u = &p.update;
    if game_running() {
        tracing::warn!(target: "update", version = %u.version, reason = "a game Encore started is running", "update.not_started");
        return Err(InstallError::GameRunning);
    }
    let (program, args): (PathBuf, Vec<String>) = match u.kind {
        Kind::App => {
            let root = p
                .path
                .parent()
                .and_then(Path::parent)
                .ok_or_else(|| InstallError::Start("no install folder".into()))?;
            let mut a = vec!["--after".to_string(), std::process::id().to_string()];
            a.extend(extra.iter().cloned());
            (root.join(encore_stub::APP), a)
        }
        Kind::Installer => (p.path.clone(), installer_args(app_layout().as_ref().map(|(root, _)| root.as_path()))),
        Kind::AppImage => (p.path.clone(), Vec::new()),
    };
    run(u.kind, &program, &args).map_err(|e| {
        tracing::warn!(target: "update", program = %program.display(), error = %e, "update.restart_failed");
        InstallError::Start(e.to_string())
    })?;
    tracing::info!(target: "update", version = %u.version, program = %program.display(), args = %args.join(" "),
        effect = "Encore exits for the update", "update.restarting");
    Ok(())
}

/// The real `run` of [`restart`]: the stub or Setup started on their own; the AppImage once this Encore has exited.
pub fn start_prepared(kind: Kind, program: &Path, args: &[String]) -> std::io::Result<()> {
    match kind {
        Kind::App => std::process::Command::new(program).args(args).spawn().map(|_| ()),
        Kind::Installer => start_installer(program, &args.iter().map(String::as_str).collect::<Vec<_>>()),
        Kind::AppImage => start_when_gone(program),
    }
}

/// Waits up to `limit` for the process `pid` to end (`--after`: the Encore an update restarted from). -> it ended (or was never there).
pub fn wait_for_exit(pid: u32, limit: std::time::Duration) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
        // SAFETY: the handle is checked and closed; waiting on a process handle has no other effect.
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if h.is_null() {
                return true;
            }
            let ended = WaitForSingleObject(h, limit.as_millis().min(u32::MAX as u128) as u32) == WAIT_OBJECT_0;
            CloseHandle(h);
            ended
        }
    }
    #[cfg(not(windows))]
    {
        let end = std::time::Instant::now() + limit;
        while Path::new(&format!("/proc/{pid}")).exists() {
            if std::time::Instant::now() >= end {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        true
    }
}

/// Starts the installer and leaves it running on its own.
pub fn start_installer(path: &Path, flags: &[&str]) -> std::io::Result<()> {
    if !cfg!(windows) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Encore's installer runs on Windows only",
        ));
    }
    std::process::Command::new(path).args(flags).spawn().map(|_| ())
}

/// Puts the downloaded AppImage `new` (checked against `e`) in the place of `current`, under its path and name even when that names
/// the old version (Encore-2.0.0-x86_64.AppImage holds 2.0.1 then): a Steam shortcut, the menu entry or a script that starts it keeps
/// working, where a new name left a Deck's Gaming Mode shortcut on a file that was gone (the user, 2026-11-20). Through a temporary file
/// in that folder and a rename, so the running Encore keeps its open copy and a failure leaves `current` as it was. -> the new
/// AppImage's path, `current`.
pub fn replace_appimage(new: &Path, current: &Path, e: &Entry, version: &str) -> std::io::Result<PathBuf> {
    let dir = current.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let target = current.to_path_buf();
    let tmp = dir.join(format!(".{}.new{}", appimage_name(version), std::process::id()));
    let r = (|| {
        if std::fs::rename(new, &tmp).is_err() {
            // another file system than the cache's
            std::fs::copy(new, &tmp)?;
            let _ = std::fs::remove_file(new);
        }
        if !matches(&tmp, e) {
            return Err(std::io::Error::other("the AppImage does not match its signed entry"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        // written out before it takes the old one's name (a handle that may write: Windows refuses to flush a read-only one)
        std::fs::OpenOptions::new().write(true).open(&tmp)?.sync_all()?;
        std::fs::rename(&tmp, &target)
    })();
    if let Err(err) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(std::io::Error::new(
            err.kind(),
            format!("{} could not be replaced: {err}", current.display()),
        ));
    }
    Ok(target)
}

/// Starts `appimage` once this process has exited (it holds the channel's instance lock, so a new Encore started now would only hand its
/// start over to it), within a minute either way; outside the AppImage's environment and in a process group of its own.
fn start_when_gone(appimage: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let wait = r#"i=0; while kill -0 "$1" 2>/dev/null && [ "$i" -lt 300 ]; do sleep 0.2; i=$((i+1)); done; exec "$2""#;
        std::process::Command::new("/bin/sh")
            .args(["-c", wait, "sh", &std::process::id().to_string()])
            .arg(appimage)
            .env_clear()
            .envs(crate::launch::host_env())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(unix))]
    {
        let _ = appimage;
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "AppImages are Linux programs"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::sha256_bytes;
    use crate::manifest::verify_manifest;
    use std::cell::RefCell;

    /// The public half of the test key the fixture was signed with (`fh3mp-release keygen`, FH3MP server/cmd/fh3mp-release).
    const FIXTURE_PUB: &str = "z+0H4XB+Fr/CUbvGWH4y9mV89qWoG93MdyoEyUgWexo=";
    /// The installer the fixture names: these 15 bytes as EncoreSetup-2.0.1.exe.
    const SETUP: &[u8] = b"MZ encore setup";

    /// testdata/fh3mp-encore-update: made by the FH3MP release tool (`fh3mp-release manifest -tag v0.2.0 ... -encore EncoreSetup-2.0.1.exe`).
    fn fixture() -> Value {
        let d = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/fh3mp-encore-update/");
        let raw = std::fs::read(format!("{d}manifest.json")).unwrap();
        let sig = std::fs::read_to_string(format!("{d}manifest.json.sig")).unwrap();
        verify_manifest(&raw, &sig, FIXTURE_PUB).unwrap()
    }

    /// A feed with one manifest per tag and the installer's bytes as its download; it records what was asked of it.
    struct Fake {
        manifests: Vec<Value>,
        highest: String,
        latest: String,
        file: Vec<u8>,
        asked: RefCell<Vec<String>>,
    }

    impl Fake {
        fn new(manifests: Vec<Value>, highest: &str, latest: &str) -> Fake {
            Fake {
                manifests,
                highest: highest.into(),
                latest: latest.into(),
                file: SETUP.to_vec(),
                asked: RefCell::new(Vec::new()),
            }
        }
    }

    impl Feed for Fake {
        fn highest_tag(&self) -> Result<String, ManifestError> {
            self.asked.borrow_mut().push("highest".into());
            Ok(self.highest.clone())
        }
        fn fetch_manifest(&self, tag: Option<&str>) -> Result<Value, ManifestError> {
            let want = tag.unwrap_or(&self.latest);
            self.asked.borrow_mut().push(format!("manifest {want}"));
            self.manifests
                .iter()
                .find(|m| m["tag"] == want)
                .cloned()
                .ok_or_else(|| ManifestError("no such release".into()))
        }
        fn download(
            &self,
            tag: &str,
            e: &Entry,
            dir: &Path,
            _progress: &mut dyn FnMut(u64, u64),
            _cancelled: &dyn Fn() -> bool,
        ) -> Result<PathBuf, DownloadError> {
            self.asked.borrow_mut().push(format!("download {tag} {}", e.name));
            std::fs::create_dir_all(dir).unwrap();
            let p = dir.join(&e.name);
            std::fs::write(&p, &self.file).unwrap();
            Ok(p)
        }
    }

    fn with_encore(tag: &str, version: &str) -> Value {
        let mut m = fixture();
        m["tag"] = tag.into();
        m["encore"]["version"] = version.into();
        m["encore"]["name"] = installer_name(version).into();
        m
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-selfupdate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn the_release_tools_manifest_offers_its_installer_to_an_older_encore_only() {
        let m = fixture();
        let u = offered(&m, "2.0.0", Kind::Installer).unwrap().expect("2.0.1 is newer than 2.0.0");
        assert_eq!(
            u,
            Update {
                version: "2.0.1".into(),
                tag: "v0.2.0".into(),
                entry: Entry {
                    name: "EncoreSetup-2.0.1.exe".into(),
                    sha256: sha256_bytes(SETUP),
                    size: 15,
                },
                kind: Kind::Installer,
                files: Vec::new(),
            }
        );
        assert_eq!(offered(&m, "2.0.0", Kind::AppImage).unwrap(), None, "no AppImage in this release");
        assert_eq!(offered(&m, "2.0.1", Kind::Installer).unwrap(), None, "the same version");
        assert_eq!(offered(&m, "2.1.0", Kind::Installer).unwrap(), None, "an older one");
        assert!(offered(&m, "2.0.1-rc3", Kind::Installer).unwrap().is_some(), "a release candidate of it");
        let mut no = m.clone();
        no.as_object_mut().unwrap().remove("encore");
        assert_eq!(offered(&no, "2.0.0", Kind::Installer).unwrap(), None, "no entry");
    }

    #[test]
    fn an_entry_whose_name_is_not_its_versions_installer_is_refused() {
        let mut m = fixture();
        m["encore"]["name"] = "EncoreSetup-9.9.9.exe".into();
        assert!(offered(&m, "2.0.0", Kind::Installer).is_err());
        m["encore"]["name"] = "evil.exe".into();
        assert!(offered(&m, "2.0.0", Kind::Installer).is_err());
        let mut m = fixture();
        m["encore"]["version"] = "latest".into();
        m["encore"]["name"] = "EncoreSetup-latest.exe".into();
        assert!(offered(&m, "2.0.0", Kind::Installer).is_err());
        let mut m = fixture();
        m["encore"].as_object_mut().unwrap().remove("sha256");
        assert!(offered(&m, "2.0.0", Kind::Installer).is_err());
    }

    #[test]
    fn dev_reads_the_highest_tag_stable_the_latest_and_a_replay_is_refused() {
        let feed = Fake::new(
            vec![with_encore("v0.3.0-rc1", "2.1.0-rc1"), with_encore("v0.2.0", "2.0.1")],
            "v0.3.0-rc1",
            "v0.2.0",
        );
        let c = check(&feed, "dev", None, "2.0.0", Kind::Installer).unwrap();
        assert_eq!(
            (c.seen.as_str(), c.update.map(|u| u.version)),
            ("v0.3.0-rc1", Some("2.1.0-rc1".to_string()))
        );
        assert_eq!(*feed.asked.borrow(), ["highest", "manifest v0.3.0-rc1"]);

        let c = check(&feed, "stable", None, "2.0.0", Kind::Installer).unwrap();
        assert_eq!((c.seen.as_str(), c.update.map(|u| u.version)), ("v0.2.0", Some("2.0.1".to_string())));

        // the channel already served v0.3.0-rc1: v0.2.0 is a replay
        assert!(check(&feed, "stable", Some("v0.3.0-rc1"), "2.0.0", Kind::Installer).is_err());
        assert_eq!(check(&feed, "stable", Some("v0.1.0"), "2.0.1", Kind::Installer).unwrap().update, None);
    }

    /// Records what `restart` would start.
    type Ran = Vec<(Kind, PathBuf, String)>;

    fn recorder(ran: &mut Ran) -> impl FnMut(Kind, &Path, &[String]) -> std::io::Result<()> + '_ {
        |k, p, a| {
            ran.push((k, p.to_path_buf(), a.join(" ")));
            Ok(())
        }
    }

    #[test]
    fn the_installer_is_checked_then_runs_with_the_contract_flags() {
        let dir = temp("ok");
        let feed = Fake::new(vec![fixture()], "v0.2.0", "v0.2.0");
        let u = offered(&fixture(), "2.0.0", Kind::Installer).unwrap().unwrap();
        let p = prepare(&feed, &u, &dir, None, &mut |_, _| {}, &|| false).unwrap();
        assert_eq!(p.path, dir.join("EncoreSetup-2.0.1.exe"));
        let mut ran = Ran::new();
        restart(&p, &[], &|| false, &mut recorder(&mut ran)).unwrap();
        assert_eq!(
            ran,
            [(
                Kind::Installer,
                dir.join("EncoreSetup-2.0.1.exe"),
                "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /RELAUNCH".to_string()
            )]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// From the FH3MP releases an Encore in Setup's layout (Setup's own install, or a portable folder) updates through Setup, which
    /// must install into that folder.
    #[test]
    fn setup_installs_into_the_folder_of_an_encore_in_its_layout() {
        let root = Path::new(r"S:\Games\FH2MP Launcher");
        assert_eq!(
            installer_args(Some(root)).join(" "),
            r"/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /RELAUNCH /DIR=S:\Games\FH2MP Launcher"
        );
        assert_eq!(installer_args(None), INSTALLER_FLAGS);
    }

    /// From 2.1.8 the build trusts Encore's own release key: the feed is the Signer's releases on Charelene/Encore-Launcher with that key,
    /// and the newest tag is kept under `encore-releases:`. Builds without a key (2.1.0 to 2.1.7) read the FH3MP releases with FH3MP's key
    /// under 2.0.x's `encore:`, and the FH3MP release that carries 2.1.8 to them is the FH3MP release tool's manifest below.
    #[test]
    fn with_its_own_key_encore_reads_its_own_releases() {
        assert!(!RELEASE_PUBKEY_B64.is_empty(), "this test describes a build with the Signer's key");
        if std::env::var_os("ENCORE_RELEASE_PUBKEY").is_none() {
            assert!(own_releases());
            let f = feed();
            assert_eq!((f.repo.as_str(), f.pubkey.as_str()), (RELEASES_REPO, RELEASE_PUBKEY_B64));
            assert_eq!(RELEASES_REPO, "Charelene/Encore-Launcher");
            assert_eq!(seen_key("stable"), "encore-releases:stable");
        }
        // 2.0.x's key (cutover's selfupdate.rs seen_key) and the release's own
        assert_eq!(seen_key_for(false, "dev"), "encore:dev");
        assert_eq!(seen_key_for(true, "stable"), "encore-releases:stable");
        // the FH3MP release tool's manifest offers its installer and AppImage, as to 2.0.x
        let m = serde_json::json!({
            "schema": 1, "tag": "v0.1.2", "version": "0.1.2",
            "encore": {"version": "2.1.1", "name": "EncoreSetup-2.1.1.exe", "sha256": "00".repeat(32), "size": 10},
            "encore-linux": {"version": "2.1.1", "name": "Encore-2.1.1-x86_64.AppImage", "sha256": "11".repeat(32), "size": 20},
        });
        assert_eq!(offered(&m, "2.1.0", Kind::Installer).unwrap().unwrap().tag, "v0.1.2");
        assert_eq!(
            offered(&m, "2.1.0", Kind::AppImage).unwrap().unwrap().entry.name,
            "Encore-2.1.1-x86_64.AppImage"
        );
        assert_eq!(offered(&m, "2.1.0", Kind::App).unwrap(), None, "no app zip in the FH3MP releases");
        assert_eq!(offered(&m, "2.1.1", Kind::Installer).unwrap(), None);
    }

    #[test]
    fn an_installer_with_another_hash_is_removed_and_never_ready() {
        let dir = temp("bad");
        let mut feed = Fake::new(vec![fixture()], "v0.2.0", "v0.2.0");
        feed.file = b"MZ encore other".to_vec(); // the same size, other bytes
        let u = offered(&fixture(), "2.0.0", Kind::Installer).unwrap().unwrap();
        let r = prepare(&feed, &u, &dir, None, &mut |_, _| {}, &|| false);
        assert_eq!(r, Err(InstallError::Download(DownloadError::Mismatch)));
        assert!(!dir.join("EncoreSetup-2.0.1.exe").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_restarts_while_a_game_runs() {
        let dir = temp("game");
        let feed = Fake::new(vec![fixture()], "v0.2.0", "v0.2.0");
        let u = offered(&fixture(), "2.0.0", Kind::Installer).unwrap().unwrap();
        // the download goes on while a game runs; only the restart waits
        let p = prepare(&feed, &u, &dir, None, &mut |_, _| {}, &|| false).unwrap();
        let mut ran = Ran::new();
        assert_eq!(restart(&p, &[], &|| true, &mut recorder(&mut ran)), Err(InstallError::GameRunning));
        assert!(ran.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An AppImage's first bytes (ELF, the type 2 mark at byte 8) and a little more.
    const APPIMAGE: &[u8] = b"\x7fELF\x02\x01\x01\x00AI\x02 encore 2.0.1";

    /// The fixture with an `encore-linux` entry for `bytes` as Encore-`version`-x86_64.AppImage, as the release tool writes it next to
    /// the installer's.
    fn with_appimage(version: &str, bytes: &[u8]) -> Value {
        let mut m = fixture();
        m["encore-linux"] = serde_json::json!({
            "version": version, "name": appimage_name(version), "sha256": sha256_bytes(bytes), "size": bytes.len(),
        });
        m
    }

    #[test]
    fn an_appimage_build_takes_the_linux_entry_replaces_itself_then_starts_without_flags() {
        let m = with_appimage("2.0.1", APPIMAGE);
        let u = offered(&m, "2.0.0", Kind::AppImage).unwrap().expect("2.0.1 is newer");
        assert_eq!((u.kind, u.entry.name.as_str()), (Kind::AppImage, "Encore-2.0.1-x86_64.AppImage"));
        assert_eq!(offered(&m, "2.0.1", Kind::AppImage).unwrap(), None);
        assert_eq!(
            offered(&m, "2.0.0", Kind::Installer).unwrap().map(|u| u.entry.name),
            Some("EncoreSetup-2.0.1.exe".into()),
            "Windows keeps its own entry"
        );
        let mut bad = m.clone();
        bad["encore-linux"]["name"] = "EncoreSetup-2.0.1.exe".into();
        assert!(offered(&bad, "2.0.0", Kind::AppImage).is_err(), "an installer under the AppImage's entry");

        let dir = temp("appimage");
        std::fs::create_dir_all(&dir).unwrap();
        // the running AppImage, whose path and name the new one keeps (a Steam shortcut names it)
        let running = dir.join(appimage_name("2.0.0"));
        std::fs::write(&running, b"old").unwrap();
        let mut feed = Fake::new(vec![m], "v0.2.0", "v0.2.0");
        feed.file = APPIMAGE.to_vec();
        let p = prepare(&feed, &u, &dir.join("cache"), Some(&running), &mut |_, _| {}, &|| false).unwrap();
        assert_eq!(p.path, running);
        assert_eq!(
            std::fs::read(&running).unwrap(),
            APPIMAGE,
            "the new AppImage under the old one's name, while this Encore keeps its open copy"
        );
        let mut ran = Ran::new();
        restart(&p, &[], &|| false, &mut recorder(&mut ran)).unwrap();
        assert_eq!(ran, [(Kind::AppImage, running.clone(), String::new())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app's zip with `files` (name, bytes), and the signed `encore-app` entry for it at `version`.
    fn app_release(version: &str, files: &[(&str, &[u8])]) -> (Vec<u8>, Value) {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let list: Vec<Value> = files
            .iter()
            .map(|(n, b)| serde_json::json!({"name": n, "sha256": sha256_bytes(b), "size": b.len()}))
            .collect();
        let mut m = fixture();
        m["encore-app"] = serde_json::json!({
            "version": version, "name": app_zip_name(version), "sha256": sha256_bytes(&bytes), "size": bytes.len(), "files": list,
        });
        (bytes, m)
    }

    /// An install folder in Setup's layout with `version` running (proven): (the folder, the version's folder).
    fn installed_at(name: &str, version: &str) -> (PathBuf, PathBuf) {
        let root = temp(name);
        let v = root.join(encore_stub::VERSIONS).join(version);
        std::fs::create_dir_all(&v).unwrap();
        std::fs::write(root.join(encore_stub::APP), b"stub").unwrap();
        std::fs::write(v.join(encore_stub::APP), b"app").unwrap();
        encore_stub::mark_started(&v).unwrap();
        (root, v)
    }

    #[test]
    fn setups_layout_is_recognised_around_the_app() {
        let (root, v) = installed_at("layout", "2.1.0");
        assert_eq!(layout_of(&v.join(encore_stub::APP)), Some((root.clone(), v.clone())));
        // a cargo build, or the stub missing
        assert_eq!(layout_of(&root.join("target").join("encore-launcher.exe")), None);
        std::fs::remove_file(root.join(encore_stub::APP)).unwrap();
        assert_eq!(layout_of(&v.join(encore_stub::APP)), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_apps_zip_is_unpacked_beside_the_running_version_and_every_file_checked() {
        let app = encore_stub::APP;
        let (zip, m) = app_release("2.1.1", &[(app, b"MZ app 2.1.1"), ("guide/FH2MPGuide.dll", b"MZ guide")]);
        let u = offered(&m, "2.1.0", Kind::App).unwrap().expect("2.1.1 is newer");
        assert_eq!((u.entry.name.as_str(), u.files.len()), ("Encore-2.1.1-windows-x64.zip", 2));
        let (root, _) = installed_at("app", "2.1.0");
        let mut feed = Fake::new(vec![m.clone()], "v0.2.0", "v0.2.0");
        feed.file = zip;
        let p = prepare(&feed, &u, &root.join("cache"), Some(&root), &mut |_, _| {}, &|| false).unwrap();
        let v = root.join(encore_stub::VERSIONS).join("2.1.1");
        assert_eq!(p.path, v);
        assert_eq!(std::fs::read(v.join(app)).unwrap(), b"MZ app 2.1.1");
        assert_eq!(std::fs::read(v.join("guide").join("FH2MPGuide.dll")).unwrap(), b"MZ guide");
        assert!(
            !root.join("cache").join("Encore-2.1.1-windows-x64.zip").exists(),
            "the zip goes once unpacked"
        );
        // the stub would start it next
        assert_eq!(encore_stub::installed(&root)[0].version, "2.1.1");
        // already in place whole: nothing is fetched again
        feed.asked.borrow_mut().clear();
        prepare(&feed, &u, &root.join("cache"), Some(&root), &mut |_, _| {}, &|| false).unwrap();
        assert!(feed.asked.borrow().is_empty());
        // the restart is the stub, told to wait for this Encore
        let mut ran = Ran::new();
        restart(&p, &["--dev".into()], &|| false, &mut recorder(&mut ran)).unwrap();
        assert_eq!(ran, [(Kind::App, root.join(app), format!("--after {} --dev", std::process::id()))]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_zip_that_is_not_exactly_its_signed_files_is_never_put_in_place() {
        let app = encore_stub::APP;
        let (root, _) = installed_at("unpack", "2.1.0");
        let v = root.join(encore_stub::VERSIONS).join("2.1.1");
        let partial = root.join(encore_stub::VERSIONS).join("2.1.1.partial");
        let try_zip = |zip: Vec<u8>, m: &Value| {
            let u = offered(m, "2.1.0", Kind::App).unwrap().unwrap();
            let mut feed = Fake::new(vec![m.clone()], "v0.2.0", "v0.2.0");
            feed.file = zip;
            prepare(&feed, &u, &root.join("cache"), Some(&root), &mut |_, _| {}, &|| false)
        };
        // a file the entry does not list
        let (zip, _) = app_release("2.1.1", &[(app, b"MZ app"), ("extra.dll", b"MZ")]);
        let (_, mut m) = app_release("2.1.1", &[(app, b"MZ app")]);
        m["encore-app"]["sha256"] = sha256_bytes(&zip).into();
        m["encore-app"]["size"] = zip.len().into();
        assert!(matches!(try_zip(zip, &m), Err(InstallError::Unpack(e)) if e.contains("extra.dll")));
        // a listed file with other bytes
        let (zip, mut m) = app_release("2.1.1", &[(app, b"MZ app")]);
        m["encore-app"]["files"][0]["sha256"] = sha256_bytes(b"MZ apq").into();
        assert!(matches!(try_zip(zip, &m), Err(InstallError::Unpack(e)) if e.contains("not the signed file")));
        // a listed file missing
        let (zip, mut m) = app_release("2.1.1", &[(app, b"MZ app")]);
        let more = serde_json::json!({"name": "more.dll", "sha256": sha256_bytes(b"x"), "size": 1});
        m["encore-app"]["files"].as_array_mut().unwrap().push(more);
        assert!(matches!(try_zip(zip, &m), Err(InstallError::Unpack(e)) if e.contains("more.dll is missing")));
        assert!(!v.exists() && !partial.exists());
        assert_eq!(encore_stub::installed(&root)[0].version, "2.1.0");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_app_entry_must_list_plain_files_with_the_app_among_them() {
        let app = encore_stub::APP;
        let (_, m) = app_release("2.1.1", &[("other.dll", b"MZ")]);
        assert!(offered(&m, "2.1.0", Kind::App).is_err(), "no app");
        for evil in ["../Encore.exe", "C:/x.dll", "/abs.dll", "a//b.dll", ".hidden", "a\\b.dll"] {
            let (_, mut m) = app_release("2.1.1", &[(app, b"MZ")]);
            let f = serde_json::json!({"name": evil, "sha256": sha256_bytes(b"x"), "size": 1});
            m["encore-app"]["files"].as_array_mut().unwrap().push(f);
            assert!(offered(&m, "2.1.0", Kind::App).is_err(), "{evil}");
        }
        let (_, mut m) = app_release("2.1.1", &[(app, b"MZ")]);
        m["encore-app"].as_object_mut().unwrap().remove("files");
        assert!(offered(&m, "2.1.0", Kind::App).is_err(), "no list");
    }

    #[test]
    fn a_version_the_stub_marked_bad_is_not_fetched_again() {
        let app = encore_stub::APP;
        let (zip, m) = app_release("2.1.1", &[(app, b"MZ app 2.1.1")]);
        let (root, _) = installed_at("badver", "2.1.0");
        let v = root.join(encore_stub::VERSIONS).join("2.1.1");
        std::fs::create_dir_all(&v).unwrap();
        encore_stub::mark_bad(&v, "exited with 3 before it drew a frame");
        let u = offered(&m, "2.1.0", Kind::App).unwrap().unwrap();
        let mut feed = Fake::new(vec![m.clone()], "v0.2.0", "v0.2.0");
        feed.file = zip;
        assert_eq!(
            prepare(&feed, &u, &root.join("cache"), Some(&root), &mut |_, _| {}, &|| false),
            Err(InstallError::Bad("2.1.1".into()))
        );
        assert!(feed.asked.borrow().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn of_the_older_versions_only_the_newest_proven_one_stays() {
        let (root, _) = installed_at("prune", "2.1.3");
        let versions = root.join(encore_stub::VERSIONS);
        let add = |v: &str, proven: bool| {
            let d = versions.join(v);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(encore_stub::APP), b"app").unwrap();
            if proven {
                encore_stub::mark_started(&d).unwrap();
            }
            d
        };
        add("2.0.9", true);
        add("2.1.1", true);
        add("2.1.2", false); // never proven: not the fallback
        add("2.1.4", false); // an update not started yet
        let bad = add("2.1.5", false);
        encore_stub::mark_bad(&bad, "test");
        std::fs::create_dir_all(versions.join("2.1.6.partial")).unwrap();
        let mut removed = prune(&root, "2.1.3");
        removed.sort();
        assert_eq!(removed, ["2.0.9", "2.1.2"]);
        let mut left: Vec<String> = std::fs::read_dir(&versions)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["2.1.1", "2.1.3", "2.1.4", "2.1.5", "2.1.6.partial"]);
        assert!(
            bad.join(encore_stub::BAD).exists() && !bad.join(encore_stub::APP).exists(),
            "a bad one keeps only its mark"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn waiting_for_a_process_that_is_gone_returns_at_once() {
        // far above any pid in use
        assert!(wait_for_exit(0x7fff_fff0, std::time::Duration::from_secs(5)));
    }

    /// testdata/encore-release-vector: an Encore 2.1.1 release as the Signer writes and signs it (encore-signer testdata/vector, the
    /// master: `scrutineer manifest` and `sign` with a fixed test key; regenerate it there and copy it here).
    #[test]
    fn the_signers_release_verifies_and_unpacks_here() {
        let d = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/encore-release-vector/");
        let raw = std::fs::read(format!("{d}manifest.json")).unwrap();
        let sig = std::fs::read_to_string(format!("{d}manifest.json.sig")).unwrap();
        let key = std::fs::read_to_string(format!("{d}pubkey.txt")).unwrap();
        let m = verify_manifest(&raw, &sig, key.trim()).expect("the Signer's signature verifies");
        let mut spoiled = raw.clone();
        let at = spoiled.iter().position(|&b| b == b'2').unwrap();
        spoiled[at] = b'3';
        assert!(verify_manifest(&spoiled, &sig, key.trim()).is_err(), "one byte changed");
        assert!(
            verify_manifest(&raw, &sig, RELEASE_PUBKEY_B64).is_err(),
            "Encore's own key never takes the test key's signature"
        );
        // the key this build trusts is the one the Signer really signs with: its v2.1.7 manifest as published on Charelene/Encore-Launcher
        // (testdata/encore-2.1.7-release) verifies with it, offers 2.1.7 to a 2.1.6, and FH3MP's key does not take it
        let r = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/encore-2.1.7-release/");
        let real = std::fs::read(format!("{r}manifest.json")).unwrap();
        let real_sig = std::fs::read_to_string(format!("{r}manifest.json.sig")).unwrap();
        let live = verify_manifest(&real, &real_sig, RELEASE_PUBKEY_B64).expect("Encore's own key verifies the Signer's v2.1.7 release");
        assert!(
            verify_manifest(&real, &real_sig, CARRIER_PUBKEY_B64).is_err(),
            "FH3MP's key does not take Encore's own releases"
        );
        assert_eq!(
            offered(&live, "2.1.6", Kind::Installer).unwrap().unwrap().entry.name,
            "EncoreSetup-2.1.7.exe"
        );
        assert_eq!(offered(&live, "2.1.7", Kind::Installer).unwrap(), None);
        assert_eq!(
            offered(&m, "2.1.0", Kind::Installer).unwrap().unwrap().entry.name,
            "EncoreSetup-2.1.1.exe"
        );
        assert_eq!(offered(&m, "2.1.0", Kind::AppImage).unwrap().unwrap().entry.name, appimage_name("2.1.1"));
        if cfg!(windows) {
            // the app is Encore.exe on Windows: the zip the Signer described unpacks here
            let u = offered(&m, "2.1.0", Kind::App).unwrap().unwrap();
            let (root, _) = installed_at("vector", "2.1.0");
            let mut feed = Fake::new(vec![m.clone()], "v2.1.1", "v2.1.1");
            feed.file = std::fs::read(format!("{d}Encore-2.1.1-windows-x64.zip")).unwrap();
            let p = prepare(&feed, &u, &root.join("cache"), Some(&root), &mut |_, _| {}, &|| false).unwrap();
            assert_eq!(std::fs::read(p.path.join(encore_stub::APP)).unwrap(), b"MZ app 2.1.1");
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn the_new_appimage_takes_the_old_ones_place_under_its_path() {
        let dir = temp("replace");
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        let e = Entry {
            name: appimage_name("2.0.1"),
            sha256: sha256_bytes(APPIMAGE),
            size: APPIMAGE.len() as u64,
        };
        let fresh = |name: &str| {
            let p = dir.join("cache").join(name);
            std::fs::write(&p, APPIMAGE).unwrap();
            p
        };
        let listing = || {
            let mut v: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };

        // the file keeps its path even when its name says the old version: a Steam shortcut or the menu entry names that path
        let old = dir.join("Encore-2.0.0-x86_64.AppImage");
        std::fs::write(&old, b"old").unwrap();
        let got = replace_appimage(&fresh(&e.name), &old, &e, "2.0.1").unwrap();
        assert_eq!(got, old);
        assert_eq!(std::fs::read(&got).unwrap(), APPIMAGE);
        assert_eq!(listing(), ["Encore-2.0.0-x86_64.AppImage", "cache"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&got).unwrap().permissions().mode() & 0o777, 0o755);
        }

        // a name of the player's own stays
        let own = dir.join("Encore.AppImage");
        std::fs::rename(&got, &own).unwrap();
        assert_eq!(replace_appimage(&fresh(&e.name), &own, &e, "2.0.1").unwrap(), own);
        assert_eq!(listing(), ["Encore.AppImage", "cache"]);

        // a file that is not the signed one leaves the old AppImage and nothing else
        std::fs::write(&own, b"old").unwrap();
        let wrong = dir.join("cache").join("other");
        std::fs::write(&wrong, b"\x7fELF\x02\x01\x01\x00AI\x02 encore 2.0.X").unwrap();
        assert!(replace_appimage(&wrong, &own, &e, "2.0.1").is_err());
        assert_eq!(std::fs::read(&own).unwrap(), b"old");
        assert_eq!(listing(), ["Encore.AppImage", "cache"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_an_elf_with_the_appimage_mark_is_an_appimage() {
        let dir = temp("mark");
        std::fs::create_dir_all(&dir).unwrap();
        for (bytes, want) in [
            (APPIMAGE, true),
            (b"\x7fELF\x02\x01\x01\x00\x00\x00\x00 a plain ELF".as_slice(), false),
            (b"MZ", false),
        ] {
            std::fs::write(dir.join("f"), bytes).unwrap();
            assert_eq!(is_appimage(&dir.join("f")), want, "{bytes:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

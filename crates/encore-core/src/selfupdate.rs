//! Encore updating itself. A signed release manifest may carry an `encore` entry, `{version, name, sha256, size}`, naming Encore's
//! installer `EncoreSetup-<version>.exe` (Inno Setup, per user). When its version is newer than this build's, the installer is downloaded
//! into the cache (size and SHA-256 checked as every download is, and again on disk before it runs) and started with
//! [`INSTALLER_FLAGS`]: it closes Encore, installs, and starts the new Encore. Never while a game Encore started is running.
//!
//! Nothing here names a game or a repository: the feed is given (Encore's releases are FH3MP's, `encore_fh3::releases()`). The dev
//! channel reads the highest tag, the stable one GitHub's latest release, and a manifest older than one the channel already served is
//! refused (manifest.rs `refuse_replay`).

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::download::{DownloadError, Entry, sha256_file};
use crate::manifest::{ManifestError, Releases, entry, refuse_replay};
use crate::version::{newer, vkey};

/// How Encore runs its installer: silent, no message boxes, no reboot, Encore closed for it and started again after it.
pub const INSTALLER_FLAGS: [&str; 5] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/RELAUNCH"];

/// The installer is a Windows program: elsewhere Encore does not update itself.
pub fn supported() -> bool {
    cfg!(windows)
}

/// The installer's file name for `version`.
pub fn installer_name(version: &str) -> String {
    format!("EncoreSetup-{version}.exe")
}

/// Where the settings remember the newest tag a channel served Encore's update from.
pub fn seen_key(channel: &str) -> String {
    format!("encore:{channel}")
}

/// A newer Encore in a signed release.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    /// The release that carries it.
    pub tag: String,
    pub entry: Entry,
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

/// What a signed manifest offers a build of version `have`: None without an `encore` entry or when its version is not newer. An entry
/// that is not `{version, name, sha256, size}` with the name `EncoreSetup-<version>.exe` is refused.
pub fn offered(m: &Value, have: &str) -> Result<Option<Update>, String> {
    let Some(e) = m.get("encore") else { return Ok(None) };
    let version = e.get("version").and_then(Value::as_str).unwrap_or("");
    let ent = entry(e).ok_or("the release's Encore entry is not readable")?;
    if vkey(version) == vkey("") || ent.name != installer_name(version) {
        return Err(format!("the release's Encore entry names {} for version {version:?}", ent.name));
    }
    if !newer(version, have) {
        return Ok(None);
    }
    Ok(Some(Update {
        version: version.to_string(),
        tag: m["tag"].as_str().unwrap_or("").to_string(),
        entry: ent,
    }))
}

/// The result of a check.
#[derive(Debug, PartialEq)]
pub struct Check {
    pub update: Option<Update>,
    /// The tag to remember as the channel's newest (see [`seen_key`]).
    pub seen: String,
}

/// The channel's newest signed manifest (dev: the highest tag), a replay refused against `seen`, and what it offers over `have`.
pub fn check(feed: &dyn Feed, channel: &str, seen: Option<&str>, have: &str) -> Result<Check, String> {
    let r = (|| {
        let tag = if channel == "dev" {
            Some(feed.highest_tag().map_err(|e| e.0)?)
        } else {
            None
        };
        let m = feed.fetch_manifest(tag.as_deref()).map_err(|e| e.0)?;
        let seen = refuse_replay(seen, &seen_key(channel), &m).map_err(|e| e.0)?;
        let update = offered(&m, have)?;
        Ok(Check { update, seen })
    })();
    match &r {
        Ok(c) => tracing::info!(target: "update", channel, tag = %c.seen, have,
            offered = c.update.as_ref().map_or("none", |u| u.version.as_str()), "update.checked"),
        Err(e) => tracing::warn!(target: "update", channel, have, error = %e, "update.check_failed"),
    }
    r
}

/// [`check`] with the settings of the launcher (`dev`: the dev launcher's): its channel, and the tag it remembers, saved when it moved.
pub fn check_saved(feed: &dyn Feed, dev: bool, have: &str) -> Result<Option<Update>, String> {
    let config = crate::paths::config_dir(dev);
    let mut s = crate::settings::Settings::load(&config, Some(&crate::keystore::config_dir(dev)), dev);
    let key = seen_key(&s.channel);
    let c = check(feed, &s.channel, s.seen_release.get(&key).map(String::as_str), have)?;
    if s.seen_release.get(&key) != Some(&c.seen) {
        s.seen_release.insert(key, c.seen);
        if let Err(e) = s.save(&config) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
    }
    Ok(c.update)
}

/// Why an update did not start.
#[derive(Debug, PartialEq)]
pub enum InstallError {
    /// A game Encore started is running.
    GameRunning,
    Download(DownloadError),
    /// The installer could not be started.
    Start(String),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::GameRunning => f.write_str("a game is running"),
            InstallError::Download(e) => e.fmt(f),
            InstallError::Start(e) => write!(f, "the installer did not start ({e})"),
        }
    }
}

impl std::error::Error for InstallError {}

/// The file on disk is the entry's: its size and SHA-256.
fn matches(path: &Path, e: &Entry) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == e.size) && sha256_file(path).is_ok_and(|h| h.eq_ignore_ascii_case(&e.sha256))
}

/// Downloads the update's installer into `dir`, checks it, and starts it with [`INSTALLER_FLAGS`] through `run` (the real one is
/// [`start_installer`]). `game_running` is asked before the download and again just before the start. -> the installer's path; the
/// caller exits next.
pub fn install(
    feed: &dyn Feed,
    u: &Update,
    dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
    game_running: &dyn Fn() -> bool,
    run: &mut dyn FnMut(&Path, &[&str]) -> std::io::Result<()>,
) -> Result<PathBuf, InstallError> {
    let refuse = |when: &str| {
        tracing::warn!(target: "update", version = %u.version, when, reason = "a game Encore started is running", "update.not_started");
        Err(InstallError::GameRunning)
    };
    if game_running() {
        return refuse("before the download");
    }
    let path = feed.download(&u.tag, &u.entry, dir, progress, cancelled).map_err(|e| {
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
    if game_running() {
        return refuse("after the download");
    }
    run(&path, &INSTALLER_FLAGS).map_err(|e| {
        tracing::warn!(target: "update", path = %path.display(), error = %e, "update.installer_failed");
        InstallError::Start(e.to_string())
    })?;
    tracing::info!(target: "update", version = %u.version, path = %path.display(), flags = %INSTALLER_FLAGS.join(" "),
        effect = "Encore exits for the installer", "update.installer_started");
    Ok(path)
}

/// Starts the installer and leaves it running on its own.
pub fn start_installer(path: &Path, flags: &[&str]) -> std::io::Result<()> {
    if !supported() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Encore's installer runs on Windows only",
        ));
    }
    std::process::Command::new(path).args(flags).spawn().map(|_| ())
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
        let u = offered(&m, "2.0.0").unwrap().expect("2.0.1 is newer than 2.0.0");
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
            }
        );
        assert_eq!(offered(&m, "2.0.1").unwrap(), None, "the same version");
        assert_eq!(offered(&m, "2.1.0").unwrap(), None, "an older one");
        assert!(offered(&m, "2.0.1-rc3").unwrap().is_some(), "a release candidate of it");
        let mut no = m.clone();
        no.as_object_mut().unwrap().remove("encore");
        assert_eq!(offered(&no, "2.0.0").unwrap(), None, "no entry");
    }

    #[test]
    fn an_entry_whose_name_is_not_its_versions_installer_is_refused() {
        let mut m = fixture();
        m["encore"]["name"] = "EncoreSetup-9.9.9.exe".into();
        assert!(offered(&m, "2.0.0").is_err());
        m["encore"]["name"] = "evil.exe".into();
        assert!(offered(&m, "2.0.0").is_err());
        let mut m = fixture();
        m["encore"]["version"] = "latest".into();
        m["encore"]["name"] = "EncoreSetup-latest.exe".into();
        assert!(offered(&m, "2.0.0").is_err());
        let mut m = fixture();
        m["encore"].as_object_mut().unwrap().remove("sha256");
        assert!(offered(&m, "2.0.0").is_err());
    }

    #[test]
    fn dev_reads_the_highest_tag_stable_the_latest_and_a_replay_is_refused() {
        let feed = Fake::new(
            vec![with_encore("v0.3.0-rc1", "2.1.0-rc1"), with_encore("v0.2.0", "2.0.1")],
            "v0.3.0-rc1",
            "v0.2.0",
        );
        let c = check(&feed, "dev", None, "2.0.0").unwrap();
        assert_eq!(
            (c.seen.as_str(), c.update.map(|u| u.version)),
            ("v0.3.0-rc1", Some("2.1.0-rc1".to_string()))
        );
        assert_eq!(*feed.asked.borrow(), ["highest", "manifest v0.3.0-rc1"]);

        let c = check(&feed, "stable", None, "2.0.0").unwrap();
        assert_eq!((c.seen.as_str(), c.update.map(|u| u.version)), ("v0.2.0", Some("2.0.1".to_string())));

        // the channel already served v0.3.0-rc1: v0.2.0 is a replay
        assert!(check(&feed, "stable", Some("v0.3.0-rc1"), "2.0.0").is_err());
        assert_eq!(check(&feed, "stable", Some("v0.1.0"), "2.0.1").unwrap().update, None);
    }

    #[test]
    fn the_installer_runs_with_the_contract_flags_after_its_hash_is_checked() {
        let dir = temp("ok");
        let feed = Fake::new(vec![fixture()], "v0.2.0", "v0.2.0");
        let u = offered(&fixture(), "2.0.0").unwrap().unwrap();
        let mut ran = Vec::new();
        let p = install(&feed, &u, &dir, &mut |_, _| {}, &|| false, &|| false, &mut |p, f| {
            ran.push((p.to_path_buf(), f.join(" ")));
            Ok(())
        })
        .unwrap();
        assert_eq!(p, dir.join("EncoreSetup-2.0.1.exe"));
        assert_eq!(
            ran,
            [(
                dir.join("EncoreSetup-2.0.1.exe"),
                "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /RELAUNCH".to_string()
            )]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_installer_with_another_hash_is_removed_and_never_run() {
        let dir = temp("bad");
        let mut feed = Fake::new(vec![fixture()], "v0.2.0", "v0.2.0");
        feed.file = b"MZ encore other".to_vec(); // the same size, other bytes
        let u = offered(&fixture(), "2.0.0").unwrap().unwrap();
        let mut ran = 0;
        let r = install(&feed, &u, &dir, &mut |_, _| {}, &|| false, &|| false, &mut |_, _| {
            ran += 1;
            Ok(())
        });
        assert_eq!(r, Err(InstallError::Download(DownloadError::Mismatch)));
        assert_eq!(ran, 0);
        assert!(!dir.join("EncoreSetup-2.0.1.exe").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_downloaded_or_run_while_a_game_runs() {
        let dir = temp("game");
        let feed = Fake::new(vec![fixture()], "v0.2.0", "v0.2.0");
        let u = offered(&fixture(), "2.0.0").unwrap().unwrap();
        let mut ran = 0;
        let r = install(&feed, &u, &dir, &mut |_, _| {}, &|| false, &|| true, &mut |_, _| {
            ran += 1;
            Ok(())
        });
        assert_eq!(r, Err(InstallError::GameRunning));
        assert_eq!(ran, 0);
        assert!(feed.asked.borrow().is_empty(), "{:?}", feed.asked.borrow());

        // a game started while the installer downloaded (the second question): it is downloaded, not run
        let asked = std::cell::Cell::new(0);
        let running = || {
            asked.set(asked.get() + 1);
            asked.get() > 1
        };
        let r = install(&feed, &u, &dir, &mut |_, _| {}, &|| false, &running, &mut |_, _| {
            ran += 1;
            Ok(())
        });
        assert_eq!(r, Err(InstallError::GameRunning));
        assert_eq!((ran, asked.get()), (0, 2));
        assert_eq!(*feed.asked.borrow(), ["download v0.2.0 EncoreSetup-2.0.1.exe"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! The per-game mod manager: a game's mod registry (Forza Horizon 2's is fh2mods.com, schema 1), verified downloads, and a record of
//! every file an install wrote, so an uninstall removes exactly those and nothing a player put there. Where a mod's files go is the game
//! pack's (`Layout`); which mods the launcher keeps at its own pins is the pack's too (`locked`).
//!
//! One-click installs only when the registry's download metadata is `direct` with a sha256 digest, and the file is checked against it. An
//! executable download (a standalone tool) is never installed or run: the player gets its page.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::download::{self, Entry, sha256_bytes, sha256_file};
use crate::paths::atomic_write;

/// One mod as the registry lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RegistryMod {
    pub id: String,
    pub name: String,
    pub author: String,
    pub summary: String,
    pub category: String,
    pub version: String,
    pub tags: Vec<String>,
    pub verified: bool,
    pub dependencies: Vec<Dependency>,
    pub conflicts: Vec<Value>,
    pub conflict_details: Vec<ConflictDetail>,
    pub links: Links,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Dependency {
    pub id: String,
    pub required: bool,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ConflictDetail {
    pub slug: String,
    pub severity: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Links {
    pub page: String,
    pub download_metadata: String,
    /// The mod's own record (`/api/mods/<slug>`): its description and screenshots.
    pub api: String,
}

/// What `/download?format=json` says.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DownloadMeta {
    pub url: String,
    pub filename: String,
    pub version: String,
    pub size: u64,
    pub digest: String,
    pub direct: bool,
    pub reason: String,
}

/// Why a mod cannot be installed with one click; the player gets its page instead.
#[derive(Clone, Debug, PartialEq)]
pub enum NotInstallable {
    /// The registry has no direct, checked file for it (an external host, several candidate files).
    NoDirectFile(String),
    /// A standalone program, not a mod.
    Program,
    /// The launcher keeps this mod at its own pin (online play depends on it).
    Locked,
}

#[derive(Debug, PartialEq)]
pub struct ModError(pub String);

impl std::fmt::Display for ModError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ModError {}

/// The body of `url`, at most `limit` bytes; only over https.
pub fn get_bytes(url: &str, limit: u64) -> Result<Vec<u8>, ModError> {
    if !url.starts_with("https://") {
        return Err(ModError("the mod registry is only read over https".into()));
    }
    let resp =
        crate::api::get_stream(url, std::time::Duration::from_secs(20)).map_err(|e| ModError(format!("cannot reach the mod registry ({e})")))?;
    resp.into_body()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| ModError(format!("cannot reach the mod registry ({e})")))
}

fn get_json(url: &str, limit: u64) -> Result<Value, ModError> {
    serde_json::from_slice(&get_bytes(url, limit)?).map_err(|_| ModError("the mod registry sent something unexpected".into()))
}

/// The first screenshot a mod's own record (`links.api`) names, over https; None when it has none.
pub fn screenshot_url(record: &Value) -> Option<String> {
    record["screenshots"]
        .as_array()?
        .iter()
        .filter_map(|s| s["src"].as_str())
        .find(|u| u.starts_with("https://"))
        .map(str::to_string)
}

/// The address of `m`'s first screenshot, read from its own record; None when it has none.
pub fn fetch_screenshot_url(m: &RegistryMod) -> Result<Option<String>, ModError> {
    if m.links.api.is_empty() {
        return Ok(None);
    }
    Ok(screenshot_url(&get_json(&m.links.api, 2_000_000)?))
}

/// The registry's list for `game` (its `game` field must match).
pub fn fetch_registry(url: &str, game: &str) -> Result<Vec<RegistryMod>, ModError> {
    parse_registry(get_json(url, 8_000_000)?, game)
}

/// The registry's list as `fetch_registry` reads it from the body it got (a recorded body too).
pub fn parse_registry(v: Value, game: &str) -> Result<Vec<RegistryMod>, ModError> {
    if v["schemaVersion"] != 1 || v["game"] != game {
        return Err(ModError(format!("the mod registry is not schema 1 for {game}")));
    }
    serde_json::from_value(v["mods"].clone()).map_err(|e| ModError(format!("the mod registry's list is not readable ({e})")))
}

pub fn fetch_download_meta(m: &RegistryMod) -> Result<DownloadMeta, ModError> {
    parse_download_meta(get_json(&m.links.download_metadata, 100_000)?)
}

/// A mod's download metadata as `fetch_download_meta` reads it from the body it got (a recorded body too).
pub fn parse_download_meta(v: Value) -> Result<DownloadMeta, ModError> {
    serde_json::from_value(v).map_err(|_| ModError("the download metadata is not readable".into()))
}

/// The entry to download, or why there is none.
pub fn installable(meta: &DownloadMeta) -> Result<Entry, NotInstallable> {
    let sha = meta.digest.strip_prefix("sha256:").unwrap_or("");
    if !meta.direct || !meta.url.starts_with("https://") || sha.len() != 64 || meta.size == 0 || !download::plain_name(&meta.filename) {
        let why = if meta.reason.is_empty() {
            "no direct download with a checksum".to_string()
        } else {
            meta.reason.clone()
        };
        return Err(NotInstallable::NoDirectFile(why));
    }
    let low = meta.filename.to_lowercase();
    if [".exe", ".msi", ".bat", ".cmd", ".ps1", ".appimage"].iter().any(|x| low.ends_with(x)) {
        return Err(NotInstallable::Program);
    }
    Ok(Entry {
        name: meta.filename.clone(),
        sha256: sha.to_lowercase(),
        size: meta.size,
    })
}

/// Where a mod's files go in the game's folder. -> (relative path, bytes) per file.
pub trait Layout {
    fn place(&self, files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<(String, Vec<u8>)>, String>;
}

/// A downloaded zip -> its files by path (unsafe paths refused).
pub fn zip_files(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, ModError> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|e| ModError(e.to_string()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| ModError("the download is not a zip".into()))?;
    let mut out = BTreeMap::new();
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| ModError(e.to_string()))?;
        let name = e.name().map_err(|x| ModError(x.to_string()))?.replace('\\', "/");
        if e.is_dir() {
            continue;
        }
        if name.starts_with('/') || name.contains(':') || name.split('/').any(|p| p == ".." || p.is_empty()) {
            return Err(ModError("the mod's zip contains an unsafe path".into()));
        }
        total += e.size();
        if total > 1024 * 1024 * 1024 || out.len() >= 20_000 {
            return Err(ModError("the mod's zip is larger than expected".into()));
        }
        // the header's size, which the total above counted, is what is read: an entry that unpacks to more is refused
        let declared = e.size();
        let mut v = Vec::new();
        Read::take(&mut e, declared + 1)
            .read_to_end(&mut v)
            .map_err(|e| ModError(e.to_string()))?;
        if v.len() as u64 > declared {
            return Err(ModError("the mod's zip is larger than expected".into()));
        }
        out.insert(name, v);
    }
    Ok(out)
}

/// One installed mod: every file it wrote, with the hash it had.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Installed {
    pub version: String,
    pub source: String,
    pub sha256: String,
    pub files: BTreeMap<String, String>,
    pub installed_at: i64,
    /// The mod's name and author as the registry gave them when it was installed (shown while the registry is not read).
    pub name: String,
    pub author: String,
}

/// The installs of one game in one Azimuth folder: `<config>/mods/<game>.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub folder: String,
    pub mods: BTreeMap<String, Installed>,
}

impl Record {
    pub fn path(config: &Path, game: &str) -> PathBuf {
        config.join("mods").join(format!("{game}.json"))
    }

    pub fn load(config: &Path, game: &str) -> Record {
        std::fs::read(Record::path(config, game))
            .ok()
            .and_then(|r| serde_json::from_slice(&r).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config: &Path, game: &str) -> std::io::Result<()> {
        let p = Record::path(config, game);
        std::fs::create_dir_all(p.parent().unwrap())?;
        atomic_write(&p, &serde_json::to_vec_pretty(self).expect("json"), 0o644, false)
    }

    fn owner(&self, rel: &str) -> Option<&str> {
        self.mods
            .iter()
            .find(|(_, m)| m.files.keys().any(|f| f.eq_ignore_ascii_case(rel)))
            .map(|(k, _)| k.as_str())
    }
}

/// Installs a downloaded mod into `folder`. A file that is already there and not this mod's is never overwritten: the install stops
/// before writing anything. -> the files written.
pub fn install(folder: &Path, record: &mut Record, slug: &str, version: &str, download: &Path, layout: &dyn Layout) -> Result<Vec<String>, ModError> {
    let sha = sha256_file(download).map_err(|e| ModError(e.to_string()))?;
    let placed = layout.place(&zip_files(download)?).map_err(ModError)?;
    if placed.is_empty() {
        return Err(ModError("the mod has no files this game loads".into()));
    }
    for (rel, data) in &placed {
        let target = folder.join(rel);
        if target.exists() && record.owner(rel) != Some(slug) && std::fs::read(&target).ok().as_deref() != Some(data.as_slice()) {
            let who = record.owner(rel).map(|o| format!(" (from {o})")).unwrap_or_default();
            return Err(ModError(format!("{rel} is already there{who}; nothing was installed")));
        }
    }
    let previous = record.mods.remove(slug);
    let mut files = BTreeMap::new();
    for (rel, data) in &placed {
        let target = folder.join(rel);
        std::fs::create_dir_all(target.parent().unwrap()).map_err(|e| ModError(e.to_string()))?;
        atomic_write(&target, data, 0o644, true).map_err(|e| ModError(format!("could not write {rel}: {e}. Is the game still running?")))?;
        files.insert(rel.clone(), sha256_bytes(data));
    }
    // files of the previous version that the new one no longer has go
    let (mut name, mut author) = (String::new(), String::new());
    if let Some(prev) = previous {
        for (rel, h) in prev.files.iter().filter(|(r, _)| !files.contains_key(*r)) {
            if sha256_file(&folder.join(rel)).ok().as_deref() == Some(h.as_str()) {
                let _ = std::fs::remove_file(folder.join(rel));
            }
        }
        (name, author) = (prev.name, prev.author);
    }
    let written: Vec<String> = files.keys().cloned().collect();
    record.folder = folder.display().to_string();
    record.mods.insert(
        slug.into(),
        Installed {
            version: version.into(),
            source: "registry".into(),
            sha256: sha,
            files,
            installed_at: chrono::Utc::now().timestamp(),
            name,
            author,
        },
    );
    tracing::info!(target: "mods", m = slug, version, files = written.len(), "mods.installed");
    Ok(written)
}

/// Removes the files `slug` wrote. A file the player changed since is kept. -> the files kept.
pub fn uninstall(folder: &Path, record: &mut Record, slug: &str) -> Vec<String> {
    let Some(m) = record.mods.remove(slug) else { return vec![] };
    let mut kept = Vec::new();
    for (rel, h) in &m.files {
        let p = folder.join(rel);
        match sha256_file(&p) {
            Ok(have) if have == *h => {
                let _ = std::fs::remove_file(&p);
                // empty folders the mod made go too
                let mut d = p.parent();
                while let Some(dir) = d {
                    if dir == folder || std::fs::remove_dir(dir).is_err() {
                        break;
                    }
                    d = dir.parent();
                }
            }
            Ok(_) => kept.push(rel.clone()),
            Err(_) => {}
        }
    }
    tracing::info!(target: "mods", m = slug, kept = kept.len(), "mods.uninstalled");
    kept
}

/// The registry's warnings for installing `m` next to what is installed: conflicts with an installed mod, required dependencies missing
/// (`have` = installed slugs, plus what the game always has).
pub fn checks(m: &RegistryMod, have: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for c in &m.conflict_details {
        if have.iter().any(|h| h == &c.slug) {
            out.push(format!("{}: {}", c.slug, c.reason));
        }
    }
    for d in m.dependencies.iter().filter(|d| d.required) {
        if !have.iter().any(|h| h == &d.id) {
            out.push(format!(
                "needs {}{}",
                d.id,
                if d.version.is_empty() {
                    String::new()
                } else {
                    format!(" {}", d.version)
                }
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct ModsDir;
    impl Layout for ModsDir {
        fn place(&self, files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<(String, Vec<u8>)>, String> {
            Ok(files
                .iter()
                .filter_map(|(k, v)| k.strip_prefix("pkg/").map(|r| (format!("mods/{r}"), v.clone())))
                .collect())
        }
    }

    fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, d) in entries {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap();
    }

    /// an entry whose header says less than it unpacks to (a zip bomb counts its total from the headers) is refused, not read
    /// to its end.
    #[test]
    fn an_entry_larger_than_its_header_says_is_refused() {
        let dir = std::env::temp_dir().join(format!("encore-zipcap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("bomb.zip");
        zip_of(&p, &[("pkg/a.dll", &vec![0u8; 64 * 1024])]);
        assert_eq!(zip_files(&p).unwrap()["pkg/a.dll"].len(), 64 * 1024, "an honest zip reads whole");
        // the uncompressed size in the local header (offset 22) and the central directory's (offset 24): 16 bytes
        let mut z = std::fs::read(&p).unwrap();
        for (sig, at) in [(&b"PK\x03\x04"[..], 22), (&b"PK\x01\x02"[..], 24)] {
            let i = z.windows(4).position(|w| w == sig).unwrap();
            z[i + at..i + at + 4].copy_from_slice(&16u32.to_le_bytes());
        }
        std::fs::write(&p, &z).unwrap();
        assert!(zip_files(&p).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn what_can_be_installed_with_one_click() {
        let honk = DownloadMeta {
            url: "https://github.com/suderek22/FH2_HonkHonk/releases/download/v0.4.0-online/HonkHonk_v0.4.0.zip".into(),
            filename: "HonkHonk_v0.4.0.zip".into(),
            size: 5716949,
            digest: "sha256:bb2897d600b1e9f1c27a0d5e6ea51cbd39cf5cefb18bd55aa5f72b368e535338".into(),
            direct: true,
            ..Default::default()
        };
        assert_eq!(
            installable(&honk).unwrap().sha256,
            "bb2897d600b1e9f1c27a0d5e6ea51cbd39cf5cefb18bd55aa5f72b368e535338"
        );
        let gofile = DownloadMeta {
            url: "https://gofile.io/d/x".into(),
            reason: "External source has no resolver".into(),
            ..Default::default()
        };
        assert_eq!(
            installable(&gofile).unwrap_err(),
            NotInstallable::NoDirectFile("External source has no resolver".into())
        );
        let exe = DownloadMeta {
            filename: "AzimuthRPC.exe".into(),
            ..honk.clone()
        };
        assert_eq!(installable(&exe).unwrap_err(), NotInstallable::Program);
    }

    #[test]
    fn install_update_and_uninstall_touch_only_the_mods_own_files() {
        let dir = std::env::temp_dir().join(format!("encore-mods-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("game/mods")).unwrap();
        let game = dir.join("game");
        std::fs::write(game.join("mods/theirs.txt"), b"player's").unwrap();
        let (v1, v2) = (dir.join("v1.zip"), dir.join("v2.zip"));
        zip_of(&v1, &[("pkg/a.dll", b"A1"), ("pkg/old.txt", b"O"), ("readme.md", b"r")]);
        zip_of(&v2, &[("pkg/a.dll", b"A2")]);
        let mut rec = Record::default();
        assert_eq!(
            install(&game, &mut rec, "demo", "1", &v1, &ModsDir).unwrap(),
            vec!["mods/a.dll", "mods/old.txt"]
        );
        install(&game, &mut rec, "demo", "2", &v2, &ModsDir).unwrap();
        assert_eq!(std::fs::read(game.join("mods/a.dll")).unwrap(), b"A2");
        assert!(!game.join("mods/old.txt").exists(), "a file the new version dropped goes");
        // another mod may not overwrite this one's file, nor a player's
        zip_of(&v1, &[("pkg/a.dll", b"X"), ("pkg/theirs.txt", b"Y")]);
        assert!(
            install(&game, &mut rec, "other", "1", &v1, &ModsDir)
                .unwrap_err()
                .0
                .contains("already there (from demo)")
        );
        std::fs::write(game.join("mods/a.dll"), b"edited").unwrap();
        assert_eq!(uninstall(&game, &mut rec, "demo"), vec!["mods/a.dll"]);
        assert_eq!(std::fs::read(game.join("mods/theirs.txt")).unwrap(), b"player's");
        rec.save(&dir, "fh2").unwrap();
        assert_eq!(Record::load(&dir, "fh2"), rec);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn conflicts_and_missing_dependencies() {
        let m = RegistryMod {
            dependencies: vec![Dependency {
                id: "extra-options".into(),
                required: true,
                version: "0.6.0+".into(),
            }],
            conflict_details: vec![ConflictDetail {
                slug: "fh2-wheels".into(),
                severity: "potential".into(),
                reason: "crashes reported".into(),
            }],
            ..Default::default()
        };
        assert_eq!(
            checks(&m, &["fh2-wheels".into()]),
            vec!["fh2-wheels: crashes reported", "needs extra-options 0.6.0+"]
        );
        assert!(checks(&m, &["extra-options".into()]).is_empty());
    }

    /// A mod's own record (`/api/mods/honkhonk`, 2026-11-16, trimmed): its first https screenshot; none when it has none or only others.
    #[test]
    fn the_screenshot_is_the_records_first_https_picture() {
        let honk = serde_json::json!({
            "slug": "honkhonk",
            "screenshots": [
                {"src": "http://example.invalid/plain.png", "alt": "not over https"},
                {"src": "https://media.refil.cc/fh2/3c403658-cda1-4e9c-91f9-1db1e577079e/4b34c8f2-b30b-44a1-95ca-9aa09b47a058.png",
                 "alt": "FH2 screenshot of HonkHonk"}
            ]
        });
        assert_eq!(
            screenshot_url(&honk).as_deref(),
            Some("https://media.refil.cc/fh2/3c403658-cda1-4e9c-91f9-1db1e577079e/4b34c8f2-b30b-44a1-95ca-9aa09b47a058.png")
        );
        assert_eq!(screenshot_url(&serde_json::json!({"screenshots": []})), None);
        assert_eq!(screenshot_url(&serde_json::json!({})), None);
        // the registry's list names each mod's own record
        let m: RegistryMod = serde_json::from_value(serde_json::json!({
            "id": "honkhonk",
            "links": {"api": "https://fh2mods.com/api/mods/honkhonk", "page": "https://fh2mods.com/mods/honkhonk"}
        }))
        .unwrap();
        assert_eq!(m.links.api, "https://fh2mods.com/api/mods/honkhonk");
        assert_eq!(fetch_screenshot_url(&RegistryMod::default()), Ok(None), "no record, no request");
    }

    /// The registry as recorded (the folder ENCORE_REGISTRY_DIR names: v1.json, and HonkHonk's `download?format=json` as
    /// mods_honkhonk_download_format_json.json; no request is made, so it never depends on the live site): it parses, and HonkHonk's
    /// metadata names the file our pin names.
    #[test]
    fn the_live_registry() {
        let Some(dir) = crate::prereq::data("mods::the_live_registry", "ENCORE_REGISTRY_DIR", "the recorded mod registry") else {
            return;
        };
        let read = |name: &str| -> Value {
            serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{}: {e}", dir.join(name).display()))).unwrap()
        };
        let mods = parse_registry(read("v1.json"), "forza-horizon-2-pc").unwrap();
        assert!(mods.len() > 50);
        let honk = mods.iter().find(|m| m.id == "honkhonk").unwrap();
        assert_eq!(honk.links.download_metadata, "https://fh2mods.com/api/mods/honkhonk/download?format=json");
        let meta = parse_download_meta(read("mods_honkhonk_download_format_json.json")).unwrap();
        assert_eq!(
            installable(&meta).unwrap().sha256,
            "bb2897d600b1e9f1c27a0d5e6ea51cbd39cf5cefb18bd55aa5f72b368e535338"
        );
    }
}

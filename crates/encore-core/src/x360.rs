//! The Xbox 360 asset pack: the dashboard's own pictures (icons, legend buttons, blades, tabs, key edges, stock gamer pictures) and UI
//! sounds (sounds/cue: the dash bank's cues and cues.tsv; sounds/dash, sounds/xam, sounds/hud: the loose files), which the dash draws and plays. Microsoft's files never go in this repository or in Encore's download: the pack is built from a
//! 17559 dump with `xurdump pack` and fetched from the FH2MP mirror, pinned by the SHA-256 of its manifest, and every file is checked
//! against the manifest. `ENCORE_X360_DIR` uses a pack folder on this PC instead (development).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::download::{self, Entry, sha256_bytes, sha256_file};

/// SHA-256 of the pack's manifest.json (dashboard 2.0.17559.0, built by `xurdump pack`).
pub const MANIFEST_SHA256: &str = "640429f60bb33147969d35cea3b918b33b886b5e7b33dfbfbc9a0ed583d6c4a8";
/// Its size in bytes.
pub const MANIFEST_SIZE: u64 = 77727;

pub fn mirror_url() -> String {
    format!("{}encore-360/{MANIFEST_SHA256}/", crate::azimuth_install::MIRROR_BASE)
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackError(pub String);

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PackError {}

/// A pack on disk whose files all match its manifest.
#[derive(Debug, Clone)]
pub struct Pack {
    pub dir: PathBuf,
    /// name -> (size, sha256)
    pub files: BTreeMap<String, (u64, String)>,
}

fn parse_manifest(text: &[u8]) -> Result<BTreeMap<String, (u64, String)>, PackError> {
    let v: Value = serde_json::from_slice(text).map_err(|e| PackError(format!("the pack's manifest does not read: {e}")))?;
    let mut out = BTreeMap::new();
    for f in v["files"].as_array().ok_or(PackError("the pack's manifest lists no files".into()))? {
        let name = f["name"].as_str().unwrap_or("");
        // names are "pictures/<module>/<file>" or "sounds/<file>": never absolute, never upward
        if name.is_empty() || name.starts_with('/') || name.contains('\\') || name.split('/').any(|s| s == ".." || s.is_empty()) {
            return Err(PackError(format!("the pack names an unsafe path: {name}")));
        }
        out.insert(
            name.to_string(),
            (f["size"].as_u64().unwrap_or(0), f["sha256"].as_str().unwrap_or("").to_ascii_lowercase()),
        );
    }
    Ok(out)
}

impl Pack {
    /// A pack folder: its manifest.json and every file it lists, each checked (the manifest's own hash too, unless `pinned` is false).
    pub fn open(dir: &Path, pinned: bool) -> Result<Pack, PackError> {
        let text = std::fs::read(dir.join("manifest.json")).map_err(|e| PackError(format!("{}: {e}", dir.join("manifest.json").display())))?;
        if pinned && sha256_bytes(&text) != MANIFEST_SHA256 {
            return Err(PackError("the 360 asset pack is not the one this launcher was built for".into()));
        }
        let files = parse_manifest(&text)?;
        for (name, (size, sha)) in &files {
            let p = dir.join(name);
            let ok = std::fs::metadata(&p).map(|m| m.len() == *size).unwrap_or(false) && sha256_file(&p).is_ok_and(|h| &h == sha);
            if !ok {
                return Err(PackError(format!("{name} in the 360 asset pack is missing or changed")));
            }
        }
        Ok(Pack {
            dir: dir.to_path_buf(),
            files,
        })
    }

    /// `ENCORE_X360_DIR` when set; else `<cache>/x360/<manifest sha>`, filled from the mirror where files are missing.
    pub fn locate(cache: &Path, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Pack, PackError> {
        if let Some(d) = std::env::var_os("ENCORE_X360_DIR") {
            return Pack::open(Path::new(&d), false);
        }
        let dir = cache.join("x360").join(MANIFEST_SHA256);
        if let Ok(p) = Pack::open(&dir, true) {
            return Ok(p);
        }
        let base = mirror_url();
        let m = Entry {
            name: "manifest.json".into(),
            sha256: MANIFEST_SHA256.into(),
            size: MANIFEST_SIZE,
        };
        let mpath = fetch_one(&base, "manifest.json", &m, &dir, progress, cancelled)?;
        let files = parse_manifest(&std::fs::read(&mpath).map_err(|e| PackError(e.to_string()))?)?;
        let total: u64 = files.values().map(|(s, _)| *s).sum();
        let mut done = 0u64;
        for (name, (size, sha)) in &files {
            let (sub, leaf) = name.rsplit_once('/').unwrap_or(("", name));
            let e = Entry {
                name: leaf.to_string(),
                sha256: sha.clone(),
                size: *size,
            };
            fetch_one(&base, name, &e, &dir.join(sub), &mut |_, _| {}, cancelled)?;
            done += size;
            progress(done, total);
        }
        Pack::open(&dir, true)
    }

    pub fn path(&self, name: &str) -> Option<PathBuf> {
        self.files.contains_key(name).then(|| self.dir.join(name))
    }

    pub fn bytes(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(name)?).ok()
    }
}

fn fetch_one(
    base: &str,
    rel: &str,
    e: &Entry,
    dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, PackError> {
    download::fetch(&format!("{base}{rel}"), e, dir, progress, cancelled)
        .map_err(|x| PackError(format!("the 360 asset pack could not be fetched ({rel}): {x}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_with_a_changed_file_is_refused() {
        let d = std::env::temp_dir().join(format!("encore-x360-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sounds")).unwrap();
        std::fs::write(d.join("sounds/a.wav"), b"RIFF").unwrap();
        let m = format!(
            r#"{{"schema":1,"files":[{{"name":"sounds/a.wav","size":4,"sha256":"{}"}}]}}"#,
            sha256_bytes(b"RIFF")
        );
        std::fs::write(d.join("manifest.json"), &m).unwrap();
        let p = Pack::open(&d, false).unwrap();
        assert_eq!(p.bytes("sounds/a.wav").unwrap(), b"RIFF");
        assert!(Pack::open(&d, true).is_err(), "not the pinned manifest");
        std::fs::write(d.join("sounds/a.wav"), b"RIFX").unwrap();
        assert!(Pack::open(&d, false).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unsafe_names_are_refused() {
        for n in ["../x", "/abs", "a\\b", "a//b"] {
            let m = format!(r#"{{"files":[{{"name":"{}","size":1,"sha256":"00"}}]}}"#, n.replace('\\', "\\\\"));
            assert!(parse_manifest(m.as_bytes()).is_err(), "{n}");
        }
    }
}

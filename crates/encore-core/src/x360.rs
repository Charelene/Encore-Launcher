//! The Xbox 360 asset pack: the dashboard's own pictures (icons, legend buttons, blades, tabs, key edges, stock gamer pictures; crisp
//! larger copies of the flat icons in `pictures/hd`, made from them by `xurdump hd` for windows above 720p; pictures made for Encore
//! from other modules' in `pictures/encore`, such as the News tile's) and UI
//! sounds (sounds/cue: the dash bank's cues and cues.tsv; sounds/dash, sounds/xam, sounds/hud: the loose files), which the dash draws and plays. Microsoft's files never go in this repository or in Encore's download: the pack is built from a
//! 17559 dump with `xurdump pack` and fetched from the FH2MP mirror, pinned by the SHA-256 of its manifest, and every file is checked
//! against the manifest. `ENCORE_X360_DIR` uses a pack folder on this PC instead (development).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::download::{self, Entry, sha256_bytes, sha256_file};

/// SHA-256 of the pack's manifest.json (dashboard 2.0.17559.0, built by `xurdump pack`; its flat icons' crisp copies and the pictures
/// made for Encore added by `xurdump hd`, 2026-11-17).
pub const MANIFEST_SHA256: &str = "e98425a81cf9874138c7f57fdc4d4a083fac4589fc016cf823929c91efe85e9d";
/// Its size in bytes.
pub const MANIFEST_SIZE: u64 = 122618;

/// A pack of files on the FH2MP mirror, pinned by its manifest: `<mirror>/<name>/<sha>/` there, `<cache>/<cache dir>/<sha>/` here.
pub struct Pinned {
    pub mirror: &'static str,
    pub cache: &'static str,
    pub sha256: &'static str,
    pub size: u64,
    /// What it is, for messages.
    pub what: &'static str,
    /// Every file of the pack in one zip beside the manifest, fetched instead of the files one by one (the 360 pack is 730 files: one
    /// request each took minutes on a first start). The files still come out checked against the manifest.
    pub archive: Option<Archive>,
}

/// A zip of a pack's files, pinned by its own hash.
pub struct Archive {
    pub name: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// The 360 dashboard's pictures and sounds.
pub const DASH: Pinned = Pinned {
    mirror: "encore-360",
    cache: "x360",
    sha256: MANIFEST_SHA256,
    size: MANIFEST_SIZE,
    what: "the 360 asset pack",
    archive: Some(Archive {
        name: "pack.zip",
        sha256: "2e14c69ebb185fcd23b1d7956a3c7a5226346b1a06e60c8daa8fbbfac34e70a5",
        size: 6_476_242,
    }),
};

/// The games' covers, key art and splash screens the dash shows (`cover-<id>.webp`, `keyart-<id>.webp`, `splash-<id>.webp`), the art
/// the dash reads from `<cache>/art/<sha>` (or `ENCORE_ART_DIR`). Microsoft's pictures: never in this repository, from the mirror only.
pub const ART: Pinned = Pinned {
    mirror: "encore-art",
    cache: "art",
    sha256: "508e1682c5530f395948836677f4533dcdf3ab02a5ce47bbfc4d7aef22557447",
    size: 1672,
    what: "the game art",
    archive: None,
};

impl Pinned {
    pub fn url(&self) -> String {
        format!("{}{}/{}/", crate::azimuth_install::MIRROR_BASE, self.mirror, self.sha256)
    }
    /// Where it is kept on this PC.
    pub fn dir(&self, cache: &Path) -> PathBuf {
        cache.join(self.cache).join(self.sha256)
    }
}

pub fn mirror_url() -> String {
    DASH.url()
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
        Pack::open_as(dir, pinned.then_some(&DASH))
    }

    /// A pack folder checked as `open` does, against `pinned`'s manifest hash when given.
    pub fn open_as(dir: &Path, pinned: Option<&Pinned>) -> Result<Pack, PackError> {
        let text = std::fs::read(dir.join("manifest.json")).map_err(|e| PackError(format!("{}: {e}", dir.join("manifest.json").display())))?;
        if let Some(p) = pinned
            && sha256_bytes(&text) != p.sha256
        {
            return Err(PackError(format!("{} is not the one this launcher was built for", p.what)));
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
        Pack::fetch(&DASH, cache, progress, cancelled)
    }

    /// `pinned` in the cache, its missing or changed files fetched from the mirror and every file checked.
    pub fn fetch(pinned: &Pinned, cache: &Path, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Pack, PackError> {
        let dir = pinned.dir(cache);
        if let Ok(p) = Pack::open_as(&dir, Some(pinned)) {
            return Ok(p);
        }
        let base = pinned.url();
        let m = Entry {
            name: "manifest.json".into(),
            sha256: pinned.sha256.into(),
            size: pinned.size,
        };
        let mpath = fetch_one(pinned.what, &base, "manifest.json", &m, &dir, progress, cancelled)?;
        let files = parse_manifest(&std::fs::read(&mpath).map_err(|e| PackError(e.to_string()))?)?;
        // the zip first; what it lacks (or all of it, when it cannot be had) file by file below
        if let Some(a) = &pinned.archive {
            match unpack(pinned.what, &base, a, &dir, &files, progress, cancelled) {
                Ok(()) => {
                    if let Ok(p) = Pack::open_as(&dir, Some(pinned)) {
                        return Ok(p);
                    }
                }
                Err(e) => tracing::warn!(target: "x360", pack = pinned.what, error = %e, effect = "fetched file by file", "pack.archive_failed"),
            }
        }
        let total: u64 = files.values().map(|(s, _)| *s).sum();
        let mut done = 0u64;
        for (name, (size, sha)) in &files {
            let (sub, leaf) = name.rsplit_once('/').unwrap_or(("", name));
            let e = Entry {
                name: leaf.to_string(),
                sha256: sha.clone(),
                size: *size,
            };
            fetch_one(pinned.what, &base, name, &e, &dir.join(sub), &mut |_, _| {}, cancelled)?;
            done += size;
            progress(done, total);
        }
        Pack::open_as(&dir, Some(pinned))
    }

    pub fn path(&self, name: &str) -> Option<PathBuf> {
        self.files.contains_key(name).then(|| self.dir.join(name))
    }

    pub fn bytes(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(name)?).ok()
    }
}

/// The pack's zip fetched (pinned by its hash) and the files the manifest lists taken out of it into `dir`; nothing else in it is
/// written. The zip is removed afterwards. The caller checks every file against the manifest.
fn unpack(
    what: &str,
    base: &str,
    a: &Archive,
    dir: &Path,
    files: &BTreeMap<String, (u64, String)>,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), PackError> {
    let e = Entry {
        name: a.name.into(),
        sha256: a.sha256.into(),
        size: a.size,
    };
    let zpath = fetch_one(what, base, a.name, &e, dir, progress, cancelled)?;
    let r = extract(what, &zpath, dir, files);
    let _ = std::fs::remove_file(&zpath);
    r
}

/// The files the manifest lists, out of the zip at `zpath` into `dir` (their names were checked safe by parse_manifest); anything else in
/// the zip is left in it.
fn extract(what: &str, zpath: &Path, dir: &Path, files: &BTreeMap<String, (u64, String)>) -> Result<(), PackError> {
    let f = std::fs::File::open(zpath).map_err(|e| PackError(e.to_string()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| PackError(format!("{what}'s zip does not read: {e}")))?;
    for i in 0..z.len() {
        let mut ent = z.by_index(i).map_err(|e| PackError(e.to_string()))?;
        let name = ent.name().map_err(|e| PackError(e.to_string()))?.replace('\\', "/");
        let Some((size, _)) = files.get(&name) else { continue };
        let mut data = Vec::with_capacity(*size as usize);
        std::io::Read::read_to_end(&mut ent, &mut data).map_err(|e| PackError(e.to_string()))?;
        let out = dir.join(&name);
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| PackError(e.to_string()))?;
        }
        std::fs::write(&out, &data).map_err(|e| PackError(format!("{}: {e}", out.display())))?;
    }
    Ok(())
}

fn fetch_one(
    what: &str,
    base: &str,
    rel: &str,
    e: &Entry,
    dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, PackError> {
    download::fetch(&format!("{base}{rel}"), e, dir, progress, cancelled).map_err(|x| PackError(format!("{what} could not be fetched ({rel}): {x}")))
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

    /// The game art is pinned the way the 360 pack is: kept by its manifest's hash, refused when that manifest is another one.
    #[test]
    fn a_pinned_pack_is_kept_under_its_hash_and_another_manifest_is_refused() {
        let cache = std::env::temp_dir().join(format!("encore-pinned-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        let m = format!(
            r#"{{"files":[{{"name":"cover-fh3.webp","size":4,"sha256":"{}"}}]}}"#,
            sha256_bytes(b"RIFF")
        );
        let sha: &'static str = Box::leak(sha256_bytes(m.as_bytes()).into_boxed_str());
        let pin = Pinned {
            mirror: "encore-art",
            cache: "art",
            sha256: sha,
            size: m.len() as u64,
            what: "the game art",
            archive: None,
        };
        let dir = pin.dir(&cache);
        assert_eq!(dir, cache.join("art").join(sha));
        assert!(pin.url().ends_with(&format!("/encore-art/{sha}/")));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("manifest.json"), &m).unwrap();
        std::fs::write(dir.join("cover-fh3.webp"), b"RIFF").unwrap();
        assert!(Pack::open_as(&dir, Some(&pin)).is_ok());
        let err = Pack::open_as(&dir, Some(&ART)).unwrap_err();
        assert!(err.0.starts_with("the game art is not the one"), "{err}");
        assert_eq!((ART.cache, ART.mirror, DASH.sha256), ("art", "encore-art", MANIFEST_SHA256));
        let _ = std::fs::remove_dir_all(&cache);
    }

    /// The 360 pack comes as one zip (one request, not 730): only the files the manifest lists come out of it, and they open as the pack.
    #[test]
    fn a_packs_zip_gives_only_the_files_its_manifest_lists() {
        use std::io::Write;
        let d = std::env::temp_dir().join(format!("encore-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let zpath = d.join("pack.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            z.add_directory("sounds/", o).unwrap();
            z.start_file("sounds/a.wav", o).unwrap();
            z.write_all(b"RIFF").unwrap();
            z.start_file("extra.txt", o).unwrap();
            z.write_all(b"not listed").unwrap();
            z.finish().unwrap();
        }
        let m = format!(r#"{{"files":[{{"name":"sounds/a.wav","size":4,"sha256":"{}"}}]}}"#, sha256_bytes(b"RIFF"));
        std::fs::write(d.join("manifest.json"), &m).unwrap();
        let files = parse_manifest(m.as_bytes()).unwrap();
        extract("the test pack", &zpath, &d, &files).unwrap();
        assert_eq!(std::fs::read(d.join("sounds/a.wav")).unwrap(), b"RIFF");
        assert!(!d.join("extra.txt").exists(), "a file the manifest does not list stays in the zip");
        assert!(Pack::open(&d, false).is_ok());
        assert!(DASH.archive.is_some() && ART.archive.is_none());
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

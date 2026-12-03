//! Installing Azimuth from its official ZIP (launcher/fh2mp_launcher/setup.py): every member is checked before anything is written, the
//! exe and its title helpers must be the pinned build's, every file an update replaces is backed up into the folder, and a failure rolls back.
//! A player's settings, saves, pictures and mods survive an update.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::azimuth::{EXE, EXE_SHA256, TLS_HELPERS, VERSION, version_in_exe};
use crate::download::{Entry, sha256_bytes};
use crate::paths::atomic_write;

/// The pinned Azimuth ZIP on the FH2MP mirror (the authors replace release assets in place; the copy there never changes).
pub const MIRROR_BASE: &str = "https://forza.scuffed.af/media/forza-mirror/";
pub fn archive() -> (String, Entry) {
    (
        format!("{MIRROR_BASE}azimuth-windows-1.0.4.zip"),
        Entry {
            name: "azimuth-windows-1.0.4.zip".into(),
            size: 6_835_590,
            sha256: "f0e603a4548ae7c40c1cef584ce691dbeae0bc178666bed896ab87ab6cd52994".into(),
        },
    )
}

const MAX_TOTAL: u64 = 512 * 1024 * 1024;
const MAX_FILES: usize = 10_000;

/// The ZIP's files relative to the folder that holds azimuth.exe (one enclosing folder is allowed). Refuses unsafe paths, links, duplicates,
/// a ZIP that is too large, and anything but exactly one azimuth.exe for Windows.
pub fn archive_files(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| "This is not an Azimuth ZIP file.".to_string())?;
    let mut names = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut total = 0u64;
    for i in 0..z.len() {
        let e = z.by_index_raw(i).map_err(|e| e.to_string())?;
        let name = e.name().map_err(|x| x.to_string())?.replace('\\', "/");
        let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
        let link = e.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000);
        if parts.is_empty()
            || name.starts_with('/')
            || parts.contains(&"..")
            || name.contains(':')
            || name.contains('\0')
            || link
            || parts.iter().any(|p| p.ends_with(' ') || p.ends_with('.'))
        {
            return Err("The Azimuth ZIP contains an unsafe path.".into());
        }
        if e.is_dir() {
            continue;
        }
        if !seen.insert(name.to_lowercase()) {
            return Err("The Azimuth ZIP contains duplicate paths.".into());
        }
        total += e.size();
        if total > MAX_TOTAL || names.len() >= MAX_FILES {
            return Err("The Azimuth ZIP is larger than expected.".into());
        }
        names.push((name, i));
    }
    let roots: Vec<String> = names
        .iter()
        .filter(|(n, _)| n.to_lowercase().ends_with(EXE))
        .map(|(n, _)| n[..n.len() - EXE.len()].to_string())
        .collect();
    if roots.len() != 1 || !(roots[0].is_empty() || roots[0].ends_with('/')) {
        return Err("Select the official Azimuth ZIP containing one azimuth.exe.".into());
    }
    let root = &roots[0];
    let mut files = BTreeMap::new();
    for (n, i) in names.iter().filter(|(n, _)| n.starts_with(root.as_str())) {
        let mut data = Vec::new();
        let mut e = z.by_index(*i).map_err(|e| e.to_string())?;
        // the header's size, which the total above was counted from, is what is read: an entry that unpacks to more is refused
        let declared = e.size();
        Read::take(&mut e, declared + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
        if data.len() as u64 > declared {
            return Err("The Azimuth ZIP is larger than expected.".into());
        }
        files.insert(n[root.len()..].to_string(), data);
    }
    if !files.get(EXE).is_some_and(|x| x.starts_with(b"MZ")) {
        return Err("The ZIP does not contain Azimuth for Windows.".into());
    }
    Ok(files)
}

/// The exe and the title helpers are the pinned build's.
pub fn validate_files(files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let exe = files.get(EXE).ok_or("The ZIP does not contain Azimuth for Windows.")?;
    if sha256_bytes(exe) != EXE_SHA256 {
        let v = version_in_exe(exe);
        let what = if v.is_empty() {
            "An unrecognized Azimuth build".to_string()
        } else {
            format!("Azimuth {v}")
        };
        return Err(format!("{what} selected. Choose the official Azimuth {VERSION} ZIP."));
    }
    for (name, want) in TLS_HELPERS {
        if files.get(&format!("data/bin/{name}")).map(|d| sha256_bytes(d)).as_deref() != Some(*want) {
            return Err(format!(
                "The Azimuth ZIP is incomplete or contains a mismatched {name}. Choose the complete official Azimuth {VERSION} ZIP."
            ));
        }
    }
    Ok(())
}

/// Checks a ZIP the player picked, right away. -> the version it holds.
pub fn validate_archive(path: &Path) -> Result<&'static str, String> {
    validate_files(&archive_files(path)?)?;
    Ok(VERSION)
}

fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// A player's own file that an update leaves alone: settings, pictures, saves and mods.
fn keeps(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".ini")
        || n.ends_with(".dat")
        || n.ends_with(".png")
        || n.starts_with("data/saves/")
        || n.starts_with("data/titles/")
        || n.starts_with("mods/")
        || n.starts_with("fh2-mods/")
}

/// The Azimuth folder Encore installs into when the player has none, with the player's saves and mods: `Azimuth` in the data folder
/// (`%LOCALAPPDATA%\Encore\Azimuth`, `~/.local/share/encore/Azimuth`, `~/Library/Application Support/Encore/Azimuth`; the dev
/// launcher's its own).
/// An Azimuth that an earlier Encore installed at the former default (former_default_folder) and none at today's: that one, so its saves
/// and mods are played from rather than a fresh install beside them (nothing is moved).
pub fn default_folder(dev: bool) -> PathBuf {
    let now = crate::paths::data_dir(dev).join("Azimuth");
    let before = former_default_folder(dev);
    if before != now && !now.join(EXE).is_file() && before.join(EXE).is_file() {
        return before;
    }
    now
}

/// The default Azimuth folder before 2.1.7: beside the cache folder, which on Linux and macOS is in the system's cache (`~/.cache/Azimuth`,
/// `~/Library/Caches/Azimuth`, the same for the dev launcher). On Windows it is today's.
fn former_default_folder(dev: bool) -> PathBuf {
    let cache = crate::paths::cache_dir(dev);
    cache.parent().map_or_else(|| cache.join("Azimuth"), |p| p.join("Azimuth"))
}

/// Whether `dir` (a setting) is Encore's default Azimuth folder, today's or the former one. A folder already in use stays (the setting
/// names it); only a new install goes to the data folder.
pub fn is_default_folder(dev: bool, dir: &str) -> bool {
    let is = |p: PathBuf| dir == p.display().to_string();
    !dir.is_empty() && (is(crate::paths::data_dir(dev).join("Azimuth")) || is(former_default_folder(dev)))
}

/// Azimuth in `folder` when it has no azimuth.exe yet: the pinned ZIP from the mirror (size and SHA-256 checked) into `cache`, then
/// installed. A folder that already has Azimuth is left as it is, whatever its version. -> whether it installed.
pub fn ensure(folder: &Path, cache: &Path, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<bool, String> {
    if folder.join(EXE).is_file() {
        return Ok(false);
    }
    let (url, entry) = archive();
    let zip = crate::download::fetch(&url, &entry, cache, progress, cancelled).map_err(|e| e.to_string())?;
    install(&zip, folder, cancelled)?;
    tracing::info!(target: "setup", folder = %folder.display(), version = VERSION, "azimuth.installed");
    Ok(true)
}

/// Installs (or updates) Azimuth from `archive` into `destination`, which the player chose. -> the folder.
pub fn install(archive: &Path, destination: &Path, cancelled: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    let files = archive_files(archive)?;
    validate_files(&files)?;
    let dest = std::path::absolute(destination).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    if is_link(&dest) {
        return Err("Choose an installation folder rather than a symbolic link.".into());
    }
    let existing = dest.join(EXE).is_file();
    let backup = dest.join(format!("azimuth-before-setup-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    let mut changed: Vec<(PathBuf, String, bool)> = Vec::new();
    let result = (|| -> Result<(), String> {
        let mut todo: Vec<(&String, &Vec<u8>)> = files.iter().collect();
        let legacy = "data/bin/azimuth-tls.dll".to_string();
        for (name, data) in todo.drain(..) {
            if cancelled() {
                return Err("Setup cancelled.".into());
            }
            let target = name.split('/').fold(dest.clone(), |p, part| p.join(part));
            let mut cur = dest.clone();
            for part in name.split('/') {
                cur = cur.join(part);
                if is_link(&cur) {
                    return Err(format!("The installation contains a symbolic link: {name}"));
                }
            }
            if existing && target.exists() && keeps(name) {
                continue;
            }
            let old = target.exists();
            if old {
                let saved = name.split('/').fold(backup.clone(), |p, part| p.join(part));
                std::fs::create_dir_all(saved.parent().unwrap()).map_err(|e| e.to_string())?;
                std::fs::copy(&target, &saved).map_err(|e| e.to_string())?;
            }
            std::fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
            changed.push((target.clone(), name.clone(), old));
            atomic_write(&target, data, 0o644, false).map_err(|e| e.to_string())?;
        }
        // Modern Azimuth ships per-title helpers; an old single helper left behind makes an otherwise complete upgrade look broken.
        if !files.contains_key(&legacy) && TLS_HELPERS.iter().all(|(n, _)| files.contains_key(&format!("data/bin/{n}"))) {
            let target = dest.join("data").join("bin").join("azimuth-tls.dll");
            if is_link(&target) {
                return Err(format!("The installation contains a symbolic link: {legacy}"));
            }
            if target.is_file() {
                let saved = backup.join("data").join("bin").join("azimuth-tls.dll");
                std::fs::create_dir_all(saved.parent().unwrap()).map_err(|e| e.to_string())?;
                std::fs::copy(&target, &saved).map_err(|e| e.to_string())?;
                changed.push((target.clone(), legacy.clone(), true));
                std::fs::remove_file(&target).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        for (target, name, old) in changed.iter().rev() {
            if *old {
                let _ = std::fs::copy(name.split('/').fold(backup.clone(), |p, part| p.join(part)), target);
            } else {
                let _ = std::fs::remove_file(target);
            }
        }
        tracing::warn!(target: "setup", error = %e, rolled_back = changed.len(), "setup.azimuth_failed");
        return Err(e);
    }
    tracing::info!(target: "setup", folder = %dest.display(), update = existing, files = changed.len(), "setup.azimuth_installed");
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(entries: &[(&str, &[u8])]) -> PathBuf {
        let p = std::env::temp_dir().join(format!("encore-az-zip-{}-{}.zip", std::process::id(), entries.len()));
        let mut w = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        for (n, d) in entries {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap();
        p
    }

    #[test]
    fn unsafe_and_unexpected_zips_are_refused() {
        assert!(archive_files(&zip_of(&[("../azimuth.exe", b"MZ")])).unwrap_err().contains("unsafe"));
        assert!(
            archive_files(&zip_of(&[("a/azimuth.exe", b"MZ"), ("b/azimuth.exe", b"MZ")]))
                .unwrap_err()
                .contains("one azimuth.exe")
        );
        assert!(
            archive_files(&zip_of(&[("x/azimuth.exe", b"not pe")]))
                .unwrap_err()
                .contains("for Windows")
        );
        let files = archive_files(&zip_of(&[
            ("azimuth-windows/azimuth.exe", b"MZ00"),
            ("azimuth-windows/data/bin/a.dll", b"x"),
        ]))
        .unwrap();
        assert_eq!(files.keys().cloned().collect::<Vec<_>>(), vec!["azimuth.exe", "data/bin/a.dll"]);
        assert!(validate_files(&files).unwrap_err().contains("Choose the official Azimuth 1.0.4 ZIP"));
    }

    #[test]
    fn players_files_are_kept_on_an_update() {
        assert!(keeps("data/azimuth.ini") && keeps("Gamerpic.png") && keeps("fh2-mods/HonkHonk.dll") && keeps("data/saves/x"));
        // Azimuth 0.9.10 and later keep each title's saves in data/titles/<TITLE>/saves (saves.rs)
        assert!(keeps("data/titles/1A96545B/saves/player-1/User_900008637393B/revisions/00000000000006cf"));
        assert!(!keeps("azimuth.exe") && !keeps("data/bin/avcodec-62.dll"));
    }

    /// The real pinned ZIP from the mirror (ENCORE_AZIMUTH_ZIP): passes the checks and installs into a new folder.
    #[test]
    fn the_pinned_zip_installs() {
        let Some(p) = crate::prereq::data(
            "azimuth_install::the_pinned_zip_installs",
            "ENCORE_AZIMUTH_ZIP",
            "the pinned azimuth-windows-1.0.4.zip",
        ) else {
            return;
        };
        let dest = std::env::temp_dir().join(format!("encore-az-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dest);
        assert_eq!(validate_archive(Path::new(&p)).unwrap(), VERSION);
        install(Path::new(&p), &dest, &|| false).unwrap();
        let info = crate::azimuth::inspect(&dest);
        assert!(info.supported, "{info:?}");
        std::fs::remove_dir_all(&dest).ok();
    }
}

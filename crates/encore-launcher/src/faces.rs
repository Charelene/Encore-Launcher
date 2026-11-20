//! The dash's typefaces: Segoe UI and its Light, Semibold and Bold, the stand-ins for the 360's Xbox TC and Segoe Xbox Light (art.rs).
//! Windows has them in its Fonts folder. Elsewhere they are used where the player installed them (a copy from Windows in a fonts
//! folder), else Selawik, Microsoft's open Segoe UI stand-in with Segoe UI's metrics (assets/selawik, SIL OFL 1.1), in the same weight.
//! Segoe UI itself is never shipped.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Segoe UI's files and the Selawik face of the same weight.
const SEGOE: [(&str, &str); 4] = [
    ("segoeuil.ttf", "selawkl.ttf"),
    ("segoeui.ttf", "selawk.ttf"),
    ("seguisb.ttf", "selawksb.ttf"),
    ("segoeuib.ttf", "selawkb.ttf"),
];

#[cfg(not(windows))]
const SELAWIK: [(&str, &[u8]); 4] = [
    ("selawkl.ttf", include_bytes!("../../../assets/selawik/selawkl.ttf")),
    ("selawk.ttf", include_bytes!("../../../assets/selawik/selawk.ttf")),
    ("selawksb.ttf", include_bytes!("../../../assets/selawik/selawksb.ttf")),
    ("selawkb.ttf", include_bytes!("../../../assets/selawik/selawkb.ttf")),
];

/// Where a face came from (logged).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Source {
    /// Segoe UI itself: Windows' own, or the player's copy elsewhere.
    Segoe,
    Selawik,
}

/// Segoe UI's `file` (segoeuil.ttf, segoeui.ttf, seguisb.ttf, segoeuib.ttf): Windows' own; elsewhere the player's copy, else Selawik's
/// face of the same weight. None for another file, or on Windows without it.
pub fn face(file: &str) -> Option<(Vec<u8>, Source)> {
    #[cfg(windows)]
    {
        let dir = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
        std::fs::read(dir.join(file)).ok().map(|b| (b, Source::Segoe))
    }
    #[cfg(not(windows))]
    {
        let selawik = SEGOE.iter().find(|(s, _)| *s == file)?.1;
        if let Some(b) = installed().get(file).and_then(|p| std::fs::read(p).ok()) {
            return Some((b, Source::Segoe));
        }
        SELAWIK.iter().find(|(f, _)| *f == selawik).map(|(_, b)| (b.to_vec(), Source::Selawik))
    }
}

/// The Segoe UI files the player installed, found once: name (lowercase) -> path.
#[cfg_attr(windows, allow(dead_code))]
fn installed() -> &'static BTreeMap<String, PathBuf> {
    static FOUND: OnceLock<BTreeMap<String, PathBuf>> = OnceLock::new();
    FOUND.get_or_init(|| find_in(&font_dirs()))
}

/// The folders fonts are installed in: the user's ($XDG_DATA_HOME/fonts, ~/.fonts) before the system's ($XDG_DATA_DIRS/fonts), and
/// macOS's Library/Fonts.
#[cfg_attr(windows, allow(dead_code))]
fn font_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut dirs = vec![data_home.join("fonts"), home.join(".fonts")];
    dirs.extend(data_dirs.split(':').filter(|d| d.starts_with('/')).map(|d| Path::new(d).join("fonts")));
    if cfg!(target_os = "macos") {
        dirs.extend([home.join("Library/Fonts"), PathBuf::from("/Library/Fonts")]);
    }
    dirs
}

/// Segoe UI's files under `dirs` (four folders deep at most), by lowercase name: a copy from Windows can be SEGOEUI.TTF. The first
/// folder that has a file wins.
#[cfg_attr(windows, allow(dead_code))]
fn find_in(dirs: &[PathBuf]) -> BTreeMap<String, PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut BTreeMap<String, PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth > 0 {
                    walk(&p, depth - 1, out);
                }
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            if SEGOE.iter().any(|(s, _)| *s == name) && p.is_file() {
                out.entry(name).or_insert(p);
            }
        }
    }
    let mut out = BTreeMap::new();
    for d in dirs {
        walk(d, 4, &mut out);
    }
    out
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-faces-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A TrueType file starts with version 1.0 (0x00010000) or 'true'.
    fn truetype(b: &[u8]) -> bool {
        b.starts_with(&[0, 1, 0, 0]) || b.starts_with(b"true")
    }

    /// Every Segoe UI weight the dash asks for has a Selawik face, a TrueType font, each a different one.
    #[test]
    fn every_segoe_weight_has_its_selawik_face() {
        let mut seen = Vec::new();
        for (segoe, selawik) in SEGOE {
            let (_, bytes) = SELAWIK.iter().find(|(f, _)| *f == selawik).unwrap();
            assert!(truetype(bytes), "{selawik} for {segoe}");
            assert!(!seen.contains(bytes), "{selawik} is a weight of its own");
            seen.push(*bytes);
        }
    }

    /// A Segoe UI copied from Windows is found in any letter case, in a subfolder, and the user's folder wins over the system's; other
    /// fonts are not taken.
    #[test]
    fn an_installed_segoe_is_found_by_name_in_any_case() {
        let user = dir("user");
        let system = dir("system");
        std::fs::create_dir_all(user.join("windows")).unwrap();
        std::fs::write(user.join("windows").join("SEGOEUI.TTF"), b"user").unwrap();
        std::fs::write(system.join("segoeui.ttf"), b"system").unwrap();
        std::fs::write(system.join("seguisb.ttf"), b"semibold").unwrap();
        std::fs::write(system.join("DejaVuSans.ttf"), b"other").unwrap();
        let found = find_in(&[user.clone(), system.clone(), PathBuf::from("/nonexistent")]);
        assert_eq!(found.get("segoeui.ttf"), Some(&user.join("windows").join("SEGOEUI.TTF")));
        assert_eq!(found.get("seguisb.ttf"), Some(&system.join("seguisb.ttf")));
        assert_eq!(found.len(), 2);
    }

    /// Without the player's Segoe UI each weight is Selawik's; a file that is not Segoe UI's has no face.
    #[test]
    fn a_missing_segoe_is_selawik() {
        if !installed().is_empty() {
            return; // this machine has Segoe UI installed: face() takes it, as it should
        }
        for (segoe, _) in SEGOE {
            let (bytes, source) = face(segoe).unwrap();
            assert_eq!(source, Source::Selawik, "{segoe}");
            assert!(truetype(&bytes));
        }
        assert!(face("arial.ttf").is_none());
    }
}

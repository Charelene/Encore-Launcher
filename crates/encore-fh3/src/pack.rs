//! The FH3MP pack in an Azimuth folder: the shim (`DWrite.dll`, which Azimuth loads into the game) and the cloud save helper
//! (`fh3mp-cloud.exe`, which the shim starts), both beside azimuth.exe, from the signed release's `FH3MP-<version>.zip`.
//!
//! FH2's mod platform is a `DWrite.dll` as well, so one Azimuth folder cannot hold both games' mods: FH3 has an Azimuth folder of its own.

use std::path::{Path, PathBuf};

use encore_core::download::sha256_bytes;
use encore_core::paths::atomic_write;
use regex::bytes::Regex;
use serde_json::Value;

pub const SHIM_DLL: &str = "DWrite.dll";
pub const CLOUD_EXE: &str = "fh3mp-cloud.exe";
/// A `DWrite.dll` that is not ours is kept under this name when ours goes in.
pub const FOREIGN_BACKUP: &str = "DWrite.dll.before-fh3mp";

fn marker() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?-u)FH3MP-SHIM-VERSION:([0-9A-Za-z.+-]{1,32}):END").expect("pattern"))
}

/// The version an FH3MP shim carries ("" for a file that is not one).
pub fn shim_version(data: &[u8]) -> String {
    marker()
        .captures(data)
        .map(|c| String::from_utf8_lossy(&c[1]).into_owned())
        .unwrap_or_default()
}

/// Shim versions are whole numbers (v23); nothing is required of an empty minimum, and a version that is not a number never passes one.
pub fn shim_at_least(have: &str, need: &str) -> bool {
    let need = need.trim();
    need.is_empty() || matches!((have.trim().parse::<u64>(), need.parse::<u64>()), (Ok(h), Ok(n)) if h >= n)
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// What is in the Azimuth folder as `DWrite.dll`.
#[derive(Clone, Debug, PartialEq)]
pub enum Installed {
    /// Our shim, with its version.
    Ours(String),
    /// FH2's mod platform: this Azimuth folder is set up for Forza Horizon 2.
    Fh2Platform,
    /// Some other DWrite.dll.
    Foreign,
    None,
}

pub fn dll_path(folder: &Path) -> PathBuf {
    folder.join(SHIM_DLL)
}

pub fn installed(folder: &Path) -> Installed {
    let Ok(d) = std::fs::read(dll_path(folder)) else {
        return Installed::None;
    };
    let v = shim_version(&d);
    if !v.is_empty() {
        return Installed::Ours(v);
    }
    let fh2 = utf16("FH2 Mod Platform");
    if d.windows(fh2.len()).any(|w| w == fh2) || d.windows(16).any(|w| w == b"FH2 Mod Platform") {
        return Installed::Fh2Platform;
    }
    Installed::Foreign
}

/// The cloud helper is there and is the one the release names (by SHA-256; None = any).
pub fn cloud_ok(folder: &Path, sha256: Option<&str>) -> bool {
    match std::fs::read(folder.join(CLOUD_EXE)) {
        Ok(d) => sha256.is_none_or(|s| sha256_bytes(&d) == s),
        Err(_) => false,
    }
}

/// The mod entry of a signed manifest: {version, name, sha256, size, shimVersion, dllSha256, cloudSha256}.
pub fn wanted(manifest: &Value) -> Option<&Value> {
    let m = manifest.get("mod")?;
    (m["shimVersion"].is_string() && m["dllSha256"].is_string() && m["cloudSha256"].is_string()).then_some(m)
}

/// The two files out of the release's zip, each checked against the signed entry.
pub fn extract(zip: &Path, entry: &Value) -> Result<(Vec<u8>, Vec<u8>), String> {
    let files = encore_core::mods::zip_files(zip).map_err(|e| e.0)?;
    let get = |n: &str| files.iter().find(|(k, _)| k.replace('\\', "/") == n).map(|(_, v)| v.clone());
    let dll = get(SHIM_DLL).ok_or("the FH3MP package has no DWrite.dll")?;
    let cloud = get(CLOUD_EXE).ok_or("the FH3MP package has no fh3mp-cloud.exe")?;
    if Some(sha256_bytes(&dll).as_str()) != entry["dllSha256"].as_str() || shim_version(&dll) != entry["shimVersion"].as_str().unwrap_or("") {
        return Err("the FH3MP shim does not match its signed release".into());
    }
    if Some(sha256_bytes(&cloud).as_str()) != entry["cloudSha256"].as_str() {
        return Err("the FH3MP cloud helper does not match its signed release".into());
    }
    Ok((dll, cloud))
}

/// Puts the shim and the helper beside azimuth.exe. A DWrite.dll that is not ours is kept as DWrite.dll.before-fh3mp (FH2's mod
/// platform is refused before this: Play asks for an Azimuth folder of FH3's own). -> what was done.
pub fn install(folder: &Path, dll: &[u8], cloud: &[u8]) -> Result<Vec<String>, String> {
    let mut did = Vec::new();
    let path = dll_path(folder);
    match installed(folder) {
        Installed::Fh2Platform => return Err("this Azimuth folder is set up for Forza Horizon 2 (its mod platform is DWrite.dll)".into()),
        Installed::Foreign => {
            std::fs::rename(&path, folder.join(FOREIGN_BACKUP)).map_err(|e| format!("could not move the other DWrite.dll away: {e}"))?;
            did.push(format!("kept the DWrite.dll that was there as {FOREIGN_BACKUP}"));
        }
        _ => {}
    }
    atomic_write(&folder.join(CLOUD_EXE), cloud, 0o755, false).map_err(|e| format!("{CLOUD_EXE}: {e}"))?;
    atomic_write(&path, dll, 0o644, false).map_err(|e| format!("{SHIM_DLL}: {e}"))?;
    did.push(format!("installed FH3MP shim {}", shim_version(dll)));
    Ok(did)
}

pub const SESSION_FILE: &str = "fh3mp-session.txt";

/// The hand-over to the cloud helper: who signed in. It reads the file once, removes it, and passes the token on to the shim.
pub fn write_session(folder: &Path, xuid: u64, token: &str, gamertag: &str) -> std::io::Result<()> {
    let mut text = format!("xuid={xuid:x}\ntoken={token}\n");
    if !gamertag.is_empty() && !gamertag.contains(['\r', '\n']) {
        text.push_str(&format!("gamertag={gamertag}\n"));
    }
    atomic_write(&folder.join(SESSION_FILE), text.as_bytes(), 0o600, false)
}

pub fn clear_session(folder: &Path) {
    match std::fs::remove_file(folder.join(SESSION_FILE)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!(target: "play", error = %e, "session.not_removed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shim_minimums() {
        assert!(shim_at_least("23", "") && shim_at_least("23", "23") && shim_at_least("24", "23"));
        assert!(!shim_at_least("22", "23") && !shim_at_least("", "23") && !shim_at_least("x", "23"));
    }

    #[test]
    fn what_dwrite_is() {
        let d = std::env::temp_dir().join(format!("encore-fh3-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(installed(&d), Installed::None);
        std::fs::write(dll_path(&d), b"MZ..FH3MP-SHIM-VERSION:23:END..").unwrap();
        assert_eq!(installed(&d), Installed::Ours("23".into()));
        let mut fh2 = b"MZ..".to_vec();
        fh2.extend(utf16("FH2 Mod Platform"));
        std::fs::write(dll_path(&d), &fh2).unwrap();
        assert_eq!(installed(&d), Installed::Fh2Platform);
        assert!(
            install(&d, b"MZ FH3MP-SHIM-VERSION:24:END", b"MZ").is_err(),
            "FH2's platform is never replaced"
        );
        std::fs::write(dll_path(&d), b"MZ some other dll").unwrap();
        assert_eq!(installed(&d), Installed::Foreign);
        let did = install(&d, b"MZ FH3MP-SHIM-VERSION:24:END", b"MZ cloud").unwrap();
        assert_eq!(installed(&d), Installed::Ours("24".into()));
        assert_eq!(std::fs::read(d.join(FOREIGN_BACKUP)).unwrap(), b"MZ some other dll");
        assert!(did.iter().any(|x| x.contains("installed FH3MP shim 24")));
        assert!(cloud_ok(&d, Some(&sha256_bytes(b"MZ cloud"))) && !cloud_ok(&d, Some("00")));

        write_session(&d, 0x900004a770bbf, "fh2.token", "FH3Rig2").unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join(SESSION_FILE)).unwrap(),
            "xuid=900004a770bbf\ntoken=fh2.token\ngamertag=FH3Rig2\n"
        );
        clear_session(&d);
        assert!(!d.join(SESSION_FILE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}

//! The FH3MP pack in an Azimuth folder: the shim (`bcrypt.dll`, which Azimuth loads at start) and the cloud save helper
//! (`fh3mp-cloud.exe`, which the shim starts), both beside azimuth.exe, from the signed release's `FH3MP-<version>.zip`.
//!
//! One Azimuth folder serves every game. FH2's mod platform is `DWrite.dll` (and `d3dcompiler_47.dll`), Extra Options is `winmm.dll`;
//! the shim takes `bcrypt.dll`, passes every bcrypt call on to Windows' own, and only wakes when Encore starts Forza Horizon 3. Shims
//! before v24 were `DWrite.dll`: one of those is moved aside, so that two copies never run.

use std::path::{Path, PathBuf};

use encore_core::download::sha256_bytes;
use encore_core::paths::atomic_write;
use regex::bytes::Regex;
use serde_json::Value;

pub const SHIM_DLL: &str = "bcrypt.dll";
pub const CLOUD_EXE: &str = "fh3mp-cloud.exe";
/// A `bcrypt.dll` that is not ours is kept under this name when ours goes in.
pub const FOREIGN_BACKUP: &str = "bcrypt.dll.before-fh3mp";
/// Where a shim from before v24 (`DWrite.dll`) goes.
pub const OLD_SHIM: &str = "DWrite.dll";
pub const OLD_SHIM_BACKUP: &str = "DWrite.dll.fh3mp-before-v24";

/// `backup` less `file` and its dot: what move_aside puts after the file's name ("before-fh3mp" of "bcrypt.dll.before-fh3mp").
fn backup_suffix<'a>(file: &str, backup: &'a str) -> &'a str {
    &backup[file.len() + 1..]
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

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

/// Shim versions are whole numbers (v24); nothing is required of an empty minimum, and a version that is not a number never passes one.
pub fn shim_at_least(have: &str, need: &str) -> bool {
    let need = need.trim();
    need.is_empty() || matches!((have.trim().parse::<u64>(), need.parse::<u64>()), (Ok(h), Ok(n)) if h >= n)
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A DLL is some build of the FH3MP shim: the version marker (v23 on) or the name of its ini as the shim opens it (every build).
pub fn is_fh3mp_shim(data: &[u8]) -> bool {
    let ini = utf16("fh3mp-shim.ini");
    !shim_version(data).is_empty() || data.windows(ini.len()).any(|w| w == ini)
}

/// What is in the Azimuth folder as `bcrypt.dll`.
#[derive(Clone, Debug, PartialEq)]
pub enum Installed {
    /// Our shim, with its version.
    Ours(String),
    /// Some other bcrypt.dll.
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
    match shim_version(&d) {
        v if v.is_empty() => Installed::Foreign,
        v => Installed::Ours(v),
    }
}

/// A shim from before v24 still sits in the folder as DWrite.dll (FH2's mod platform there is left alone). It is moved aside: two
/// copies would both wake for FH3. -> what was done, None when there was nothing to do.
pub fn retire_old_shim(folder: &Path) -> Result<Option<String>, String> {
    let p = folder.join(OLD_SHIM);
    let Ok(d) = std::fs::read(&p) else { return Ok(None) };
    if !is_fh3mp_shim(&d) {
        return Ok(None);
    }
    // DWrite.dll.fh3mp-before-v24, or -2, -3 when an earlier one is kept there (a rename onto it fails on Windows, replaces it elsewhere)
    let kept = encore_core::paths::move_aside(&p, backup_suffix(OLD_SHIM, OLD_SHIM_BACKUP))
        .map_err(|e| format!("could not move the old FH3MP DWrite.dll aside: {e}"))?;
    Ok(Some(format!("moved the old FH3MP shim (DWrite.dll) aside as {}", file_name(&kept))))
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
    let dll = get(SHIM_DLL).ok_or("the FH3MP package has no bcrypt.dll")?;
    let cloud = get(CLOUD_EXE).ok_or("the FH3MP package has no fh3mp-cloud.exe")?;
    if Some(sha256_bytes(&dll).as_str()) != entry["dllSha256"].as_str() || shim_version(&dll) != entry["shimVersion"].as_str().unwrap_or("") {
        return Err("the FH3MP shim does not match its signed release".into());
    }
    if Some(sha256_bytes(&cloud).as_str()) != entry["cloudSha256"].as_str() {
        return Err("the FH3MP cloud helper does not match its signed release".into());
    }
    Ok((dll, cloud))
}

/// Puts the shim and the helper beside azimuth.exe. A bcrypt.dll that is not ours is kept as bcrypt.dll.before-fh3mp, an old FH3MP
/// DWrite.dll is moved aside. -> what was done.
pub fn install(folder: &Path, dll: &[u8], cloud: &[u8]) -> Result<Vec<String>, String> {
    let mut did = Vec::new();
    let path = dll_path(folder);
    if installed(folder) == Installed::Foreign {
        let kept = encore_core::paths::move_aside(&path, backup_suffix(SHIM_DLL, FOREIGN_BACKUP))
            .map_err(|e| format!("could not move the other bcrypt.dll away: {e}"))?;
        did.push(format!("kept the bcrypt.dll that was there as {}", file_name(&kept)));
    }
    did.extend(retire_old_shim(folder)?);
    atomic_write(&folder.join(CLOUD_EXE), cloud, 0o755, false).map_err(|e| format!("{CLOUD_EXE}: {e}"))?;
    // busy_ok: a game still running holds the old shim loaded, which Windows lets be renamed but not replaced (as FH2's shim install)
    atomic_write(&path, dll, 0o644, true).map_err(|e| format!("{SHIM_DLL}: {e}"))?;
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
        assert!(shim_at_least("24", "") && shim_at_least("24", "24") && shim_at_least("25", "24"));
        assert!(!shim_at_least("23", "24") && !shim_at_least("", "24") && !shim_at_least("x", "24"));
    }

    #[test]
    fn the_shim_slot_and_the_old_one() {
        let d = std::env::temp_dir().join(format!("encore-fh3-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(installed(&d), Installed::None);

        // FH2's platform as DWrite.dll stays; a v22 FH3MP DWrite.dll (no marker, its ini name in UTF-16) goes aside
        let mut fh2 = b"MZ..".to_vec();
        fh2.extend(utf16("FH2 Mod Platform"));
        std::fs::write(d.join(OLD_SHIM), &fh2).unwrap();
        assert_eq!(retire_old_shim(&d).unwrap(), None);
        assert_eq!(std::fs::read(d.join(OLD_SHIM)).unwrap(), fh2);
        let mut v22 = b"MZ..".to_vec();
        v22.extend(utf16("fh3mp-shim.ini"));
        std::fs::write(d.join(OLD_SHIM), &v22).unwrap();
        std::fs::write(dll_path(&d), b"MZ some other bcrypt").unwrap();
        assert_eq!(installed(&d), Installed::Foreign);

        let did = install(&d, b"MZ FH3MP-SHIM-VERSION:24:END", b"MZ cloud").unwrap();
        assert_eq!(installed(&d), Installed::Ours("24".into()));
        assert_eq!(std::fs::read(d.join(FOREIGN_BACKUP)).unwrap(), b"MZ some other bcrypt");
        assert_eq!(std::fs::read(d.join(OLD_SHIM_BACKUP)).unwrap(), v22);
        assert!(!d.join(OLD_SHIM).exists());
        assert!(did.iter().any(|x| x.contains("installed FH3MP shim 24")), "{did:?}");
        assert!(cloud_ok(&d, Some(&sha256_bytes(b"MZ cloud"))) && !cloud_ok(&d, Some("00")));

        // another bcrypt.dll comes back over ours while the first one's backup is still there: it is kept beside it, the
        // earlier backup untouched (a rename onto it failed on Windows and replaced it elsewhere)
        std::fs::write(dll_path(&d), b"MZ a second other bcrypt").unwrap();
        let did = install(&d, b"MZ FH3MP-SHIM-VERSION:24:END", b"MZ cloud").unwrap();
        assert_eq!(std::fs::read(d.join(FOREIGN_BACKUP)).unwrap(), b"MZ some other bcrypt");
        assert_eq!(std::fs::read(d.join(format!("{FOREIGN_BACKUP}-2"))).unwrap(), b"MZ a second other bcrypt");
        assert!(did.iter().any(|x| x.contains("bcrypt.dll.before-fh3mp-2")), "{did:?}");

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

//! FH2 Extra Options (RokkuDayo, GPL-3.0): winmm.dll next to azimuth.exe with FH2_ExtraOptions.ini, its packages in mods\Forza Horizon 2
//! (launcher/fh2mp_launcher/shim.py). Installing the pinned build, recognising FH2MP's earlier installs, putting a mods folder right that
//! Extra Options would refuse, and the few settings the launcher changes: every change is a byte edit of the player's own file (comments,
//! line endings and the rest stay), with a copy kept first.

use std::path::{Path, PathBuf};

use encore_core::download::{sha256_bytes, sha256_file};
use encore_core::paths::atomic_write;
use regex::bytes::{Captures, Regex};

use crate::pins::{EXTRA_OPTIONS, PREVIOUS_EO_DLL, PREVIOUS_EO_VERSION, RETIRED_EO_DLL, RETIRED_EO_PACKAGES, RETIRED_EO_VERSION};
use crate::shim::{Did, Dll, EXTRA_OPTIONS_DIR, EXTRA_OPTIONS_DLL, ShimError, ci_paths, free_name, inspect_dll, migrate_legacy, with_suffix};
use crate::upstream::Files;

pub const EXTRA_INI: &str = "FH2_ExtraOptions.ini";
pub const EXTRA_MODS_DIR: &str = "mods/Forza Horizon 2";
/// Names Extra Options keeps for itself at the mods root (never a package).
pub const EXTRA_MODS_RESERVED: [&str; 4] = ["Forza Horizon 2", "Forza Motorsport 5", "Forza Horizon 3", "Cache"];
const EO_OLD_ORDER_SUFFIX: &str = ".before-fh2mp-0.6.0";

fn err(what: &str, e: std::io::Error) -> ShimError {
    ShimError(format!("could not {what}: {e}. Is the game still running?"))
}

/// Extra Options' winmm.dll next to azimuth.exe (any letter case), or None when what is there is missing or our old shim.
pub fn dll(folder: &Path) -> Option<PathBuf> {
    ci_paths(folder, EXTRA_OPTIONS_DLL).into_iter().find(|p| inspect_dll(p) == Dll::Foreign)
}

/// -> (installed, its version, the Azimuth version it targets). The pinned build is known by its hash; another build by its ini's header.
pub fn installed(folder: &Path) -> (bool, String, String) {
    let Some(p) = dll(folder) else {
        return (false, String::new(), String::new());
    };
    if sha256_file(&p).ok().as_deref() == Some(EXTRA_OPTIONS.dll_sha256) {
        return (true, EXTRA_OPTIONS.version.into(), encore_core::azimuth::VERSION.into());
    }
    // the DLL names its own version; the ini's header can be an older build's (EO keeps the ini of the first install)
    let text = std::fs::read_to_string(folder.join(EXTRA_INI)).unwrap_or_default();
    let v = std::fs::read(&p)
        .ok()
        .map(|d| dll_version(&d))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            regex::Regex::new(r"(?i)(?:Release|Version) v([0-9][0-9.]*)")
                .unwrap()
                .captures(&text)
                .map(|c| c[1].to_string())
                .unwrap_or_default()
        });
    let a = regex::Regex::new(r"Compatible with Azimuth ([0-9][0-9.]*)")
        .unwrap()
        .captures(&text)
        .map(|c| c[1].to_string())
        .unwrap_or_default();
    (true, v, a)
}

/// The winmm.dll there is the pinned build.
pub fn supported(folder: &Path) -> bool {
    dll(folder).is_some_and(|p| sha256_file(&p).ok().as_deref() == Some(EXTRA_OPTIONS.dll_sha256))
}

/// The pinned build with all its files (and the hashes of those that are pinned).
pub fn complete(folder: &Path) -> bool {
    supported(folder)
        && EXTRA_OPTIONS.files.iter().all(|(_, d)| folder.join(d).is_file())
        && EXTRA_OPTIONS
            .file_sha256
            .iter()
            .all(|(n, h)| sha256_file(&folder.join(n)).ok().as_deref() == Some(*h))
}

/// Installs Extra Options from its pinned release unless that build is there. A package file that differs from the release's is replaced
/// (the old one kept as `.before-fh2mp-setup`, which Extra Options never loads); settings files (.ini) that exist are the player's. The
/// winmm.dll it replaces is kept in fh2extra: as winmm.dll.<version> for a build earlier launchers installed, else winmm.dll.unsupported-N.
pub fn install(folder: &Path, files: &Files) -> Result<Did, ShimError> {
    let new = files
        .get(EXTRA_OPTIONS_DLL)
        .ok_or_else(|| ShimError("the Extra Options release has no winmm.dll".into()))?;
    if !crate::shim::blob_version(new).is_empty() || !new.starts_with(b"MZ") || sha256_bytes(new) != EXTRA_OPTIONS.dll_sha256 {
        return Err(ShimError(format!("that is not FH2 Extra Options {}", EXTRA_OPTIONS.version)));
    }
    let fail = |e| err("install FH2 Extra Options", e);
    let mut did = migrate_legacy(folder).map_err(fail)?;
    for (name, data) in files {
        if name == EXTRA_OPTIONS_DLL || name == EXTRA_INI {
            continue;
        }
        let target = folder.join(name);
        if target.exists() {
            if name.to_lowercase().ends_with(".ini") || std::fs::read(&target).is_ok_and(|d| &d == data) {
                continue;
            }
            std::fs::copy(&target, with_suffix(&target, ".before-fh2mp-setup")).map_err(fail)?;
        }
        std::fs::create_dir_all(target.parent().unwrap()).map_err(fail)?;
        atomic_write(&target, data, 0o644, false).map_err(fail)?;
        did.push(format!("installed {name}"));
    }
    did.extend(retire_old_packages(folder).map_err(fail)?);
    let ini = folder.join(EXTRA_INI);
    let write_ini = |did: &mut Did| -> Result<(), ShimError> {
        if let Some(d) = files.get(EXTRA_INI)
            && !ini.exists()
        {
            atomic_write(&ini, &swap_stick_bindings_bytes(d).0, 0o644, false).map_err(fail)?;
            did.push("restored the FH2 Extra Options settings file".into());
        }
        Ok(())
    };
    if supported(folder) {
        write_ini(&mut did)?;
        did.extend(layout_repair(folder)?.0);
        return Ok(did);
    }
    let mut updated = "";
    if let Some(old) = dll(folder) {
        let earlier = match sha256_file(&old).unwrap_or_default().as_str() {
            RETIRED_EO_DLL => Some(RETIRED_EO_VERSION),
            PREVIOUS_EO_DLL => Some(PREVIOUS_EO_VERSION),
            _ => None,
        };
        let dest = folder.join(EXTRA_OPTIONS_DIR).join(EXTRA_OPTIONS_DLL);
        std::fs::create_dir_all(dest.parent().unwrap()).map_err(fail)?;
        let kept = match earlier {
            Some(v) => {
                updated = v;
                free_name(&with_suffix(&dest, &format!(".{v}")))
            }
            None => {
                let mut n = 1;
                while with_suffix(&dest, &format!(".unsupported-{n}")).exists() {
                    n += 1;
                }
                with_suffix(&dest, &format!(".unsupported-{n}"))
            }
        };
        std::fs::rename(&old, &kept).map_err(fail)?;
        did.push(format!(
            "kept your previous winmm.dll as {EXTRA_OPTIONS_DIR}\\{}",
            kept.file_name().unwrap().to_string_lossy()
        ));
    }
    atomic_write(&folder.join(EXTRA_OPTIONS_DLL), new, 0o755, false).map_err(fail)?;
    write_ini(&mut did)?;
    did.extend(layout_repair(folder)?.0);
    let v = EXTRA_OPTIONS.version;
    did.push(if updated.is_empty() {
        format!("installed FH2 Extra Options {v} (RokkuDayo, GPL-3.0) from its GitHub release")
    } else {
        let moves = if updated == RETIRED_EO_VERSION {
            "; your mods move to mods\\Forza Horizon 2 when the game starts"
        } else {
            ""
        };
        format!("updated FH2 Extra Options {updated} to {v} (RokkuDayo, GPL-3.0) from its GitHub release{moves}")
    });
    Ok(did)
}

/// Extra Options 0.4.4's packages at the mods root that launchers up to 1.3.2 installed: each one that is exactly the 0.4.4 files moves to
/// fh2extra\mods-0.4.4\<name>; one the player changed stays and is logged.
pub fn retire_old_packages(folder: &Path) -> std::io::Result<Did> {
    let mut did = Did::new();
    for (name, digests) in RETIRED_EO_PACKAGES {
        let src = folder.join("mods").join(name);
        if !src.is_dir() || std::fs::symlink_metadata(&src).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        if !digests.iter().all(|(rel, h)| sha256_file(&src.join(rel)).ok().as_deref() == Some(*h)) {
            tracing::warn!(target: "extra", package = name, why = "its files are not the ones Extra Options 0.4.4 shipped",
                effect = "Extra Options loads its own copy from mods\\Forza Horizon 2; this one stays at the mods root, unused", "extra.old_package_kept");
            continue;
        }
        let dest = free_name(&folder.join(EXTRA_OPTIONS_DIR).join(format!("mods-{RETIRED_EO_VERSION}")).join(name));
        std::fs::create_dir_all(dest.parent().unwrap())?;
        std::fs::rename(&src, &dest)?;
        did.push(format!(
            "moved Extra Options {RETIRED_EO_VERSION}'s {name} to {}",
            dest.strip_prefix(folder).unwrap_or(&dest).display()
        ));
    }
    Ok(did)
}

/// Extra Options 0.6.0 and newer stop with "layout failure; loader disabled" when both mods\loadorder.txt and mods\Forza Horizon 2\loadorder.txt
/// exist. When every package folder at the root is already in mods\Forza Horizon 2, the root list is renamed out of the way; otherwise both
/// stay for the player. -> (things done, a note for the player or "").
pub fn layout_repair(folder: &Path) -> Result<(Did, String), ShimError> {
    let root = folder.join("mods");
    let fh2 = folder.join(EXTRA_MODS_DIR);
    let (order, fh2_order) = (root.join("loadorder.txt"), fh2.join("loadorder.txt"));
    if !(order.is_file() && fh2_order.is_file()) {
        return Ok((vec![], String::new()));
    }
    let reserved: Vec<String> = EXTRA_MODS_RESERVED.iter().map(|s| s.to_lowercase()).collect();
    let mut left: Vec<String> = std::fs::read_dir(&root)
        .map_err(|e| ShimError(format!("could not read your mods folder: {e}")))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !reserved.contains(&n.to_lowercase()) && !fh2.join(n).is_dir())
        .collect();
    left.sort();
    if !left.is_empty() {
        tracing::warn!(target: "extra", not_moved = %left.iter().take(8).cloned().collect::<Vec<_>>().join(","), count = left.len(),
            effect = "Extra Options loads no mods until one list goes; both stay, a package would be lost otherwise", "extra.two_load_orders");
        return Ok((
            vec![],
            format!(
                "Extra Options found two mod lists (mods\\loadorder.txt and mods\\Forza Horizon 2\\loadorder.txt) and loads no mods until one goes. {} mod folder(s) are still only in mods, e.g. {}: move them into mods\\Forza Horizon 2, then delete mods\\loadorder.txt",
                left.len(),
                left[0]
            ),
        ));
    }
    let dest = free_name(&with_suffix(&order, EO_OLD_ORDER_SUFFIX));
    std::fs::rename(&order, &dest).map_err(|e| err("rename mods\\loadorder.txt", e))?;
    tracing::info!(target: "extra", kept = %dest.display(), effect = "Extra Options loads mods\\Forza Horizon 2 with its own list", "extra.load_order_renamed");
    Ok((
        vec![format!(
            "renamed the second mod list to mods\\{}: Extra Options uses mods\\Forza Horizon 2\\loadorder.txt",
            dest.file_name().unwrap().to_string_lossy()
        )],
        String::new(),
    ))
}

// ---------------------------------------------------------------- byte edits of FH2_ExtraOptions.ini

fn re(p: &str) -> Regex {
    Regex::new(p).expect("pattern")
}

/// HonkHonk honks on the right stick (R3, as in the Forza games), so Extra Options' headlight and roof toggles go to the left stick
/// wherever they are still the default RightStick. -> (bytes, keys changed).
pub fn swap_stick_bindings_bytes(data: &[u8]) -> (Vec<u8>, usize) {
    let r = re(r"(?im-u)^(HeadlightsXbox|RoofXbox)([ \t]*=[ \t]*)RightStick([ \t]*\r?)$");
    let n = r.find_iter(data).count();
    (r.replace_all(data, &b"${1}${2}LeftStick${3}"[..]).into_owned(), n)
}

/// The reverse: the toggles back on RightStick where they are LeftStick.
pub fn restore_stick_bindings_bytes(data: &[u8]) -> (Vec<u8>, usize) {
    let r = re(r"(?im-u)^(HeadlightsXbox|RoofXbox)([ \t]*=[ \t]*)LeftStick([ \t]*\r?)$");
    let n = r.find_iter(data).count();
    (r.replace_all(data, &b"${1}${2}RightStick${3}"[..]).into_owned(), n)
}

/// ANNA opens on D-pad down and moves up with D-pad up, Extra Options' default autodrive and hazard buttons: those go to None, each only
/// with its own default. -> (bytes, keys changed).
pub fn anna_bindings_bytes(data: &[u8]) -> (Vec<u8>, usize) {
    let r = re(r"(?im-u)^(AutodriveXbox|HazardsXbox)([ \t]*=[ \t]*)(DPadDown|DPadUp)([ \t]*\r?)$");
    let mut n = 0;
    let out = r.replace_all(data, |c: &Captures| {
        let key = String::from_utf8_lossy(&c[1]).to_lowercase();
        let val = String::from_utf8_lossy(&c[3]).to_lowercase();
        let default = if key == "autodrivexbox" { "dpaddown" } else { "dpadup" };
        if val != default {
            return c[0].to_vec();
        }
        n += 1;
        [&c[1], &c[2], &b"None"[..], &c[4]].concat()
    });
    (out.into_owned(), n)
}

/// Every UnlockAeroTuning line set to `value`. -> (bytes, the first line's previous value, None when there is no such line).
pub fn aero_unlock_bytes(data: &[u8], value: &[u8]) -> (Vec<u8>, Option<Vec<u8>>) {
    let r = re(r"(?im-u)^(UnlockAeroTuning[ \t]*=[ \t]*)([^\s;]*)([ \t]*\r?)$");
    let Some(first) = r.captures(data) else { return (data.to_vec(), None) };
    let was = first[2].to_vec();
    (r.replace_all(data, |c: &Captures| [&c[1], value, &c[3]].concat()).into_owned(), Some(was))
}

/// `change` on the folder's FH2_ExtraOptions.ini, written (after a copy to `<ini><backup>`) only when it changed. -> None without an ini.
fn rewrite<T>(folder: &Path, backup: &str, change: impl FnOnce(&[u8]) -> (Vec<u8>, T)) -> Result<Option<T>, ShimError> {
    let path = folder.join(EXTRA_INI);
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ShimError(format!("could not read the FH2 Extra Options settings: {e}"))),
    };
    let (new, result) = change(&data);
    if new != data {
        std::fs::copy(&path, with_suffix(&path, backup))
            .and_then(|_| atomic_write(&path, &new, 0o644, false))
            .map_err(|e| err("update the FH2 Extra Options settings", e))?;
    }
    Ok(Some(result))
}

/// -> (ini found, things done).
pub fn swap_stick_bindings(folder: &Path) -> Result<(bool, Did), ShimError> {
    Ok(match rewrite(folder, ".before-fh2mp-controls", swap_stick_bindings_bytes)? {
        None => (false, vec![]),
        Some(0) => (true, vec![]),
        Some(n) => (
            true,
            vec![format!(
                "moved the Extra Options headlight/roof buttons to the left stick ({n} setting(s)); the right stick is the horn"
            )],
        ),
    })
}

pub fn restore_stick_bindings(folder: &Path) -> Result<(bool, Did), ShimError> {
    Ok(match rewrite(folder, ".before-fh2mp-restore", restore_stick_bindings_bytes)? {
        None => (false, vec![]),
        Some(0) => (true, vec![]),
        Some(n) => (
            true,
            vec![format!(
                "put the Extra Options headlight/roof buttons back on the right stick ({n} setting(s)); the horn stayed on the left stick"
            )],
        ),
    })
}

pub fn anna_bindings(folder: &Path) -> Result<(bool, Did), ShimError> {
    Ok(match rewrite(folder, ".before-fh2mp-anna", anna_bindings_bytes)? {
        None => (false, vec![]),
        Some(0) => (true, vec![]),
        Some(n) => (
            true,
            vec![format!(
                "turned off Extra Options' D-pad autodrive/hazard buttons ({n} setting(s)); the D-pad opens FH2 ANNA"
            )],
        ),
    })
}

/// Extra Options' aero unlock to 0 for an online game (it raises a car's PI; online events refuse such cars). -> the value it had when it
/// was something else, else "".
pub fn aero_unlock_off(folder: &Path) -> Result<String, ShimError> {
    let was = rewrite(folder, ".before-fh2mp-aero", |d| aero_unlock_bytes(d, b"0"))?
        .flatten()
        .unwrap_or_default();
    let was = String::from_utf8_lossy(&was).trim().to_string();
    Ok(if was == "0" { String::new() } else { was })
}

/// UnlockAeroTuning back to `value` where it is still 0 (a value the player set since is kept). -> whether the file changed.
pub fn aero_unlock_restore(folder: &Path, value: &str) -> Result<bool, ShimError> {
    let r = rewrite(folder, ".before-fh2mp-aero-restore", |d| {
        let (new, was) = aero_unlock_bytes(d, value.as_bytes());
        if was.is_some_and(|w| w.trim_ascii() == b"0") {
            (new, true)
        } else {
            (d.to_vec(), false)
        }
    })?;
    Ok(r.unwrap_or(false))
}

/// Where the last game put HonkHonk's horn (the shim writes it once HonkHonk is found): horn RightStick | LeftStick, movable = the shim
/// could put it on the right stick.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlsNote {
    pub horn: String,
    pub movable: bool,
    pub why: String,
}

pub const CONTROLS_NOTE_FILE: &str = "fh2mp-controls.txt";

pub fn read_controls_note(folder: &Path) -> Option<ControlsNote> {
    let text = std::fs::read(crate::shim::bin_dir(folder).join(CONTROLS_NOTE_FILE)).ok()?;
    let text = String::from_utf8_lossy(&text[..text.len().min(4096)]).into_owned();
    let get = |k: &str| {
        text.lines()
            .find_map(|l| l.split_once('=').filter(|(a, _)| *a == k).map(|(_, v)| v.trim().to_string()))
            .unwrap_or_default()
    };
    let horn = get("horn");
    (horn == "RightStick" || horn == "LeftStick").then(|| ControlsNote {
        horn,
        movable: get("movable") == "1",
        why: get("why"),
    })
}

/// "Forza Horizon 2 Extra Options <version>" as the DLL carries it (ASCII, the first line of its log; 0.6.0 at file offset 0x7EA19).
/// -> the version, "" when absent.
pub fn dll_version(dll: &[u8]) -> String {
    let needle = b"Forza Horizon 2 Extra Options ";
    dll.windows(needle.len())
        .enumerate()
        .filter(|(_, w)| w == needle)
        .map(|(at, _)| {
            dll[at + needle.len()..]
                .iter()
                .take_while(|b| b.is_ascii_digit() || **b == b'.')
                .map(|&b| b as char)
                .collect::<String>()
        })
        .find(|v| v.contains('.'))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_toggles_move_and_come_back_byte_for_byte() {
        let ini = b"; comment\r\nHeadlightsXbox = RightStick\r\nroofxbox=RightStick\r\nHornXbox=RightStick\r\nHeadlightsXbox=X\r\n";
        let (moved, n) = swap_stick_bindings_bytes(ini);
        assert_eq!(n, 2);
        assert_eq!(
            moved,
            b"; comment\r\nHeadlightsXbox = LeftStick\r\nroofxbox=LeftStick\r\nHornXbox=RightStick\r\nHeadlightsXbox=X\r\n"
        );
        let (back, n) = restore_stick_bindings_bytes(&moved);
        assert_eq!((back.as_slice(), n), (&ini[..], 2));
    }

    #[test]
    fn anna_bindings_only_with_their_own_defaults() {
        let ini = b"AutodriveXbox=DPadDown\nHazardsXbox=DPadDown\nhazardsxbox = dpadup\n";
        let (out, n) = anna_bindings_bytes(ini);
        assert_eq!(n, 2);
        assert_eq!(out, b"AutodriveXbox=None\nHazardsXbox=DPadDown\nhazardsxbox = None\n");
    }

    #[test]
    fn aero_unlock_off_and_back() {
        let dir = std::env::temp_dir().join(format!("encore-eo-aero-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // a value followed by a comment is not touched (shim.py's pattern needs the value to end the line)
        assert_eq!(aero_unlock_bytes(b"UnlockAeroTuning = 1 ; on\r\n", b"0").1, None);
        std::fs::write(dir.join(EXTRA_INI), b"[Experiments]\r\nUnlockAeroTuning = 1\r\n").unwrap();
        assert_eq!(aero_unlock_off(&dir).unwrap(), "1");
        assert_eq!(std::fs::read(dir.join(EXTRA_INI)).unwrap(), b"[Experiments]\r\nUnlockAeroTuning = 0\r\n");
        assert_eq!(aero_unlock_off(&dir).unwrap(), "");
        assert!(aero_unlock_restore(&dir, "1").unwrap());
        assert_eq!(std::fs::read(dir.join(EXTRA_INI)).unwrap(), b"[Experiments]\r\nUnlockAeroTuning = 1\r\n");
        assert!(!aero_unlock_restore(&dir, "1").unwrap(), "a value the player set is kept");
        assert!(dir.join("FH2_ExtraOptions.ini.before-fh2mp-aero").is_file());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn two_mod_lists() {
        let dir = std::env::temp_dir().join(format!("encore-eo-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(EXTRA_MODS_DIR).join("Pack")).unwrap();
        std::fs::write(dir.join("mods/loadorder.txt"), "Pack\n").unwrap();
        std::fs::write(dir.join(EXTRA_MODS_DIR).join("loadorder.txt"), "Pack\n").unwrap();
        std::fs::create_dir_all(dir.join("mods/Lonely")).unwrap();
        let (did, note) = layout_repair(&dir).unwrap();
        assert!(did.is_empty() && note.contains("Lonely"), "a package only at the root: both lists stay");
        std::fs::remove_dir_all(dir.join("mods/Lonely")).unwrap();
        let (did, note) = layout_repair(&dir).unwrap();
        assert!(note.is_empty() && did[0].contains("loadorder.txt.before-fh2mp-0.6.0"));
        assert!(!dir.join("mods/loadorder.txt").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_shims_controls_note() {
        let dir = std::env::temp_dir().join(format!("encore-eo-note-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(CONTROLS_NOTE_FILE),
            "horn=LeftStick\nmovable=0\nwhy=HonkHonk 0.3 has no setter\n",
        )
        .unwrap();
        assert_eq!(
            read_controls_note(&dir),
            Some(ControlsNote {
                horn: "LeftStick".into(),
                movable: false,
                why: "HonkHonk 0.3 has no setter".into()
            })
        );
        std::fs::write(dir.join(CONTROLS_NOTE_FILE), "horn=Nose\n").unwrap();
        assert_eq!(read_controls_note(&dir), None);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod version_tests {
    #[test]
    fn the_version_from_the_dlls_title() {
        let d = b"..Forza Horizon 2 Extra Options \0..Forza Horizon 2 Extra Options 0.6.0\r\n";
        assert_eq!(super::dll_version(d), "0.6.0");
        assert_eq!(super::dll_version(b"nothing here"), "");
    }
}

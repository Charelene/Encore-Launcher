//! The other pinned mods in fh2-mods (launcher/fh2mp_launcher/shim.py): HonkHonk (required: the horns other players hear), FH2 ANNA
//! (required: the in-car menu whose lights and doors others see), and the optional Achievements, NitroSystem and Underglow. A file the
//! launcher replaces is kept as `<name>.before-fh2mp-setup`; a player's settings file is never overwritten; an optional mod the player
//! already has, whatever build, stays theirs.

use std::path::Path;

use encore_core::download::sha256_file;
use encore_core::paths::atomic_write;

use crate::pins::{ACHIEVEMENTS, ANNA, HONK_HONK, NITRO_SYSTEM, QUICK_CHAT, UNDERGLOW};
use crate::shim::{Did, MODS_DIR, ShimError, keep_copy};
use crate::upstream::Files;

pub const HONK_DLL: &str = "fh2-mods/HonkHonk.dll";
pub const HONK_INI: &str = "fh2-mods/HonkHonk.ini";
/// The SHA-256 a player writes here to keep their own HonkHonk build (a fork).
pub const HONK_LOCAL_MARK: &str = "fh2-mods/HonkHonk.dll.local";
pub const ANNA_DLL: &str = "fh2-mods/FH2ANNA.dll";
pub const ACHIEVEMENTS_DLL: &str = "fh2-mods/Achievements.dll";
pub const ACHIEVEMENTS_INI: &str = "fh2-mods/Achievements.ini";
/// The mod's own settings file as it writes it, with its GitHub update check off: the launcher installs a pinned build, so "a newer
/// version is out" would send players to install what the launcher does not know. Written only when the player has none.
pub const ACHIEVEMENTS_INI_TEXT: &[u8] = b"; Achievements (fh2-mods\\Achievements.ini). Delete this file to get the defaults back.\r\n[Achievements]\r\n; 0 = no pop-up when you unlock an achievement (also under Pause > Settings > MODS)\r\nPopups=1\r\n; 0 = don't check GitHub for a newer version\r\nCheckUpdates=0\r\n";
pub const NITRO_DLL: &str = "FnFNitro.dll";
pub const NITRO_INI: &str = "fh2-mods/FnFNitro.ini";
/// NitroSystem 2.0.0 and newer export this off switch, which the shim pulls outside Free Roam lobbies.
pub const NITRO_SWITCH_EXPORT: &[u8] = b"FnFNitro_SetBlocked\x00";
pub const UNDERGLOW_DLL: &str = "Underglow.dll";
pub const QUICK_CHAT_DLL: &str = "QuickChat.dll";
/// The MODS tab's "Load when playing online": lines of `<dll>\t<value>`, `#` comments.
pub const ONLINE_LIST: &str = "platform-online.txt";
const ONLINE_HEADER: &str =
    "# The mods' \"Load when playing online\" on MODS > Installed mods: 1 loads it when the game is started from the FH2MP launcher, 0 doesn't.";

fn err(what: &str, e: std::io::Error) -> ShimError {
    ShimError(format!("could not install {what}: {e}. Is the game still running?"))
}

fn hash(folder: &Path, rel: &str) -> Option<String> {
    sha256_file(&folder.join(rel)).ok()
}

/// (installed, version): the pinned version for the pinned build, "unknown" for another one, (false, "") when missing.
fn pinned_state(folder: &Path, rel: &str, want: &str, version: &str) -> (bool, String) {
    match hash(folder, rel) {
        None => (false, String::new()),
        Some(h) => (true, if h == want { version.into() } else { "unknown".into() }),
    }
}

// ---- HonkHonk

/// The pinned DLL and horn bank are there (the settings file is the player's and only has to exist). A DLL whose hash is written in
/// HonkHonk.dll.local counts too: a local build the player keeps on purpose.
pub fn honk_complete(folder: &Path) -> bool {
    if !folder.join(HONK_INI).is_file() {
        return false;
    }
    let local = std::fs::read_to_string(folder.join(HONK_LOCAL_MARK))
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_default();
    HONK_HONK.file_sha256.iter().all(|(rel, want)| {
        let have = hash(folder, rel);
        have.as_deref() == Some(*want) || (*rel == HONK_DLL && !local.is_empty() && have.as_deref() == Some(local.as_str()))
    })
}

pub fn honk_installed(folder: &Path) -> (bool, String) {
    pinned_state(folder, HONK_DLL, HONK_HONK.dll_sha256, HONK_HONK.version)
}

/// The DLL and the bank are always the pinned bytes; the player's HonkHonk.ini is kept.
pub fn install_honk(folder: &Path, files: &Files) -> Result<Did, ShimError> {
    let mut did = Did::new();
    let fail = |e| err("HonkHonk", e);
    for (rel, data) in files {
        if !HONK_HONK.files.iter().any(|(_, d)| d == rel) {
            continue;
        }
        let target = folder.join(rel);
        if rel == HONK_INI {
            if target.exists() {
                continue;
            }
        } else if target.exists() {
            if std::fs::read(&target).is_ok_and(|d| &d == data) {
                continue;
            }
            keep_copy(&target, ".before-fh2mp-setup").map_err(fail)?;
        }
        std::fs::create_dir_all(target.parent().unwrap()).map_err(fail)?;
        atomic_write(&target, data, if rel == HONK_DLL { 0o755 } else { 0o644 }, true).map_err(fail)?;
        did.push(format!("installed {rel}"));
    }
    if !did.is_empty() {
        did.push(format!(
            "installed HonkHonk {} (suderek22, GPL-3.0) from its GitHub release",
            HONK_HONK.version
        ));
    }
    Ok(did)
}

// ---- FH2 ANNA

pub fn anna_complete(folder: &Path) -> bool {
    hash(folder, ANNA_DLL).as_deref() == Some(ANNA.dll_sha256)
}

pub fn anna_installed(folder: &Path) -> (bool, String) {
    pinned_state(folder, ANNA_DLL, ANNA.dll_sha256, ANNA.version)
}

pub fn install_anna(folder: &Path, files: &Files) -> Result<Did, ShimError> {
    let data = files
        .get(ANNA_DLL)
        .ok_or_else(|| ShimError("the FH2 ANNA release has no FH2ANNA.dll".into()))?;
    let target = folder.join(ANNA_DLL);
    let fail = |e| err("FH2 ANNA", e);
    if target.exists() {
        if std::fs::read(&target).is_ok_and(|d| &d == data) {
            return Ok(vec![]);
        }
        keep_copy(&target, ".before-fh2mp-setup").map_err(fail)?;
    }
    std::fs::create_dir_all(target.parent().unwrap()).map_err(fail)?;
    atomic_write(&target, data, 0o755, true).map_err(fail)?;
    Ok(vec![format!(
        "installed FH2 ANNA {} (qiangqiang101, MIT) from its GitHub release",
        ANNA.version
    )])
}

// ---- Achievements (optional)

pub fn achievements_installed(folder: &Path) -> (bool, String) {
    pinned_state(folder, ACHIEVEMENTS_DLL, ACHIEVEMENTS.dll_sha256, ACHIEVEMENTS.version)
}

/// Only where there is no Achievements.dll; its settings file is written with the update check off when the player has none.
pub fn install_achievements(folder: &Path, files: &Files) -> Result<Did, ShimError> {
    let data = files
        .get(ACHIEVEMENTS_DLL)
        .ok_or_else(|| ShimError("the Achievements release has no Achievements.dll".into()))?;
    let target = folder.join(ACHIEVEMENTS_DLL);
    if target.exists() {
        return Ok(vec![]);
    }
    let fail = |e| err("Achievements", e);
    std::fs::create_dir_all(target.parent().unwrap()).map_err(fail)?;
    let ini = folder.join(ACHIEVEMENTS_INI);
    if !ini.exists() {
        atomic_write(&ini, ACHIEVEMENTS_INI_TEXT, 0o644, true).map_err(fail)?;
    }
    atomic_write(&target, data, 0o755, true).map_err(fail)?;
    Ok(vec![format!(
        "installed Achievements {} (Trinculo54, GPL-3.0) from its GitHub release",
        ACHIEVEMENTS.version
    )])
}

// ---- NitroSystem and Underglow (optional, off until ticked in Settings)

/// The version the platform's MODS tab last saw for `dll` (fh2-mods\platform-mods.txt: dll, name, version, ...).
fn mods_txt_version(folder: &Path, dll: &str) -> String {
    std::fs::read_to_string(folder.join(MODS_DIR).join("platform-mods.txt"))
        .ok()
        .and_then(|t| {
            t.trim_start_matches('\u{feff}').lines().find_map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                (c.len() >= 3 && c[0].trim().eq_ignore_ascii_case(dll)).then(|| c[2].trim().to_string())
            })
        })
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nitro {
    None,
    /// 2.0.0 and newer: has the off switch.
    Switch,
    /// Older: no off switch, so it stays off online.
    NoSwitch,
}

pub fn nitro_installed(folder: &Path) -> (Nitro, String) {
    let path = folder.join(MODS_DIR).join(NITRO_DLL);
    let kind = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Nitro::None,
        Err(_) => Nitro::NoSwitch,
        Ok(d) if d.windows(NITRO_SWITCH_EXPORT.len()).any(|w| w == NITRO_SWITCH_EXPORT) => Nitro::Switch,
        Ok(_) => Nitro::NoSwitch,
    };
    (
        kind,
        if kind == Nitro::None {
            String::new()
        } else {
            mods_txt_version(folder, NITRO_DLL)
        },
    )
}

pub fn underglow_installed(folder: &Path) -> (bool, String) {
    (
        folder.join(MODS_DIR).join(UNDERGLOW_DLL).is_file(),
        mods_txt_version(folder, UNDERGLOW_DLL),
    )
}

/// Where there is none, or where the one there has no off switch (kept as .before-fh2mp-setup). One with the switch stays.
pub fn install_nitro(folder: &Path, files: &Files) -> Result<Did, ShimError> {
    let data = files
        .get(&format!("{MODS_DIR}/{NITRO_DLL}"))
        .ok_or_else(|| ShimError("the NitroSystem release has no FnFNitro.dll".into()))?;
    let kind = nitro_installed(folder).0;
    if kind == Nitro::Switch {
        return Ok(vec![]);
    }
    let target = folder.join(MODS_DIR).join(NITRO_DLL);
    let fail = |e| err("NitroSystem", e);
    if kind == Nitro::NoSwitch {
        keep_copy(&target, ".before-fh2mp-setup").map_err(fail)?;
    }
    std::fs::create_dir_all(target.parent().unwrap()).map_err(fail)?;
    atomic_write(&target, data, 0o755, true).map_err(fail)?;
    let replaced = if kind == Nitro::None {
        ""
    } else {
        ", replacing a build without the off switch (kept as FnFNitro.dll.before-fh2mp-setup)"
    };
    Ok(vec![format!(
        "installed NitroSystem {} (qiangqiang101, MIT) from its GitHub release{replaced}",
        NITRO_SYSTEM.version
    )])
}

/// Where there is no Underglow.dll; one the player has stays.
pub fn install_underglow(folder: &Path, files: &Files) -> Result<Did, ShimError> {
    let data = files
        .get(&format!("{MODS_DIR}/{UNDERGLOW_DLL}"))
        .ok_or_else(|| ShimError("the Underglow release has no Underglow.dll".into()))?;
    if underglow_installed(folder).0 {
        return Ok(vec![]);
    }
    let target = folder.join(MODS_DIR).join(UNDERGLOW_DLL);
    let fail = |e| err("Underglow", e);
    std::fs::create_dir_all(target.parent().unwrap()).map_err(fail)?;
    atomic_write(&target, data, 0o755, true).map_err(fail)?;
    Ok(vec![format!(
        "installed Underglow {} (qiangqiang101, MIT) from its GitHub release",
        UNDERGLOW.version
    )])
}

pub fn quick_chat_installed(folder: &Path) -> (bool, String) {
    (
        folder.join(MODS_DIR).join(QUICK_CHAT_DLL).is_file(),
        mods_txt_version(folder, QUICK_CHAT_DLL),
    )
}

/// Where there is no QuickChat.dll; one the player has stays. Only the DLL: the zip's DWrite.dll and d3dcompiler_47.dll are its own platform
/// build, and the pinned FH2 Mod Platform stays in place.
pub fn install_quick_chat(folder: &Path, files: &Files) -> Result<Did, ShimError> {
    let data = files
        .get(&format!("{MODS_DIR}/{QUICK_CHAT_DLL}"))
        .ok_or_else(|| ShimError("the QuickChat release has no QuickChat.dll".into()))?;
    if quick_chat_installed(folder).0 {
        return Ok(vec![]);
    }
    let target = folder.join(MODS_DIR).join(QUICK_CHAT_DLL);
    let fail = |e| err("QuickChat", e);
    std::fs::create_dir_all(target.parent().unwrap()).map_err(fail)?;
    atomic_write(&target, data, 0o755, true).map_err(fail)?;
    Ok(vec![format!(
        "installed QuickChat {} (Trinculo54, GPL-3.0) from its GitHub release",
        QUICK_CHAT.version
    )])
}

/// `dll`'s value in platform-online.txt, None when it has no line.
pub fn online_value(folder: &Path, dll: &str) -> Option<String> {
    let t = std::fs::read_to_string(folder.join(MODS_DIR).join(ONLINE_LIST)).ok()?;
    t.trim_start_matches('\u{feff}').lines().find_map(|l| {
        let c: Vec<&str> = l.split('\t').collect();
        (!l.starts_with('#') && c.len() >= 2 && c[0].eq_ignore_ascii_case(dll)).then(|| c[1].to_string())
    })
}

/// Writes `dll`'s line in platform-online.txt; the others stay. UTF-8 with a BOM, as the platform writes it.
pub fn set_online_value(folder: &Path, dll: &str, value: &str) -> Result<(), ShimError> {
    let path = folder.join(MODS_DIR).join(ONLINE_LIST);
    let lines: Vec<String> = match std::fs::read_to_string(&path) {
        Ok(t) => t.trim_start_matches('\u{feff}').lines().map(str::to_string).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![ONLINE_HEADER.into()],
        Err(e) => return Err(ShimError(format!("could not read {ONLINE_LIST}: {e}"))),
    };
    let mut out = Vec::new();
    let mut done = false;
    for l in lines {
        let c: Vec<&str> = l.split('\t').collect();
        if !l.starts_with('#') && c.len() >= 2 && c[0].eq_ignore_ascii_case(dll) {
            if !done {
                out.push(format!("{}\t{value}", c[0]));
                done = true;
            }
            continue;
        }
        out.push(l);
    }
    if !done {
        out.push(format!("{dll}\t{value}"));
    }
    let mut data = vec![0xef, 0xbb, 0xbf];
    data.extend(format!("{}\n", out.join("\n")).bytes());
    std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| atomic_write(&path, &data, 0o644, false))
        .map_err(|e| ShimError(format!("could not write {ONLINE_LIST}: {e}. Is the game still running?")))
}

/// Every online Play: NitroSystem's "Load when playing online" on for a build with the off switch (the shim keeps its NOS to Free Roam
/// lobbies), off for one without it (its NOS would burn in events). A value the player set on the MODS tab is theirs: only the one the
/// launcher wrote last (`written`) is changed again, except that a build without the switch is always kept off. -> (the value written now,
/// or `written` when the line was left alone; a note for the log, "" when nothing changed).
pub fn nitro_online(folder: &Path, written: &str) -> Result<(String, String), ShimError> {
    let (kind, version) = nitro_installed(folder);
    if kind == Nitro::None {
        return Ok((written.into(), String::new()));
    }
    let want = if kind == Nitro::Switch { "1" } else { "0" };
    let have = online_value(folder, NITRO_DLL);
    let name = format!("NitroSystem {version}").trim().to_string();
    if have.as_deref() == Some(want) {
        return Ok((if have.as_deref() == Some(written) { want.into() } else { written.into() }, String::new()));
    }
    if have.is_none() || have.as_deref() == Some(written) || want == "0" {
        set_online_value(folder, NITRO_DLL, want)?;
        let why = if want == "1" {
            "it has the off switch: FH2MP keeps its NOS off online except in Free Roam lobbies"
        } else {
            "it has no off switch (2.0.0 and newer have one), so its NOS would also burn in events"
        };
        return Ok((
            want.into(),
            format!("{name} {} for online play ({why})", if want == "1" { "loads" } else { "stays off" }),
        ));
    }
    Ok((written.into(), String::new()))
}

/// NitroSystem's HUD theme defaults to "Fast & Furious"; FH2MP players get the game's own yellow HUD unless they chose a theme: a FnFNitro.ini
/// without a HudTheme line gets `HudTheme=Original` (user decision 2026-11-12). -> a note for the log, "" when nothing was written.
pub fn nitro_hud_default(folder: &Path) -> Result<String, ShimError> {
    if nitro_installed(folder).0 == Nitro::None {
        return Ok(String::new());
    }
    let path = folder.join(NITRO_INI);
    let text = match std::fs::read(&path) {
        Ok(d) => Some(String::from_utf8_lossy(d.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&d)).into_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(ShimError(format!("could not read FnFNitro.ini: {e}"))),
    };
    let has_theme = regex::Regex::new(r"(?im)^\s*HudTheme\s*=").unwrap();
    if text.as_deref().is_some_and(|t| has_theme.is_match(t)) {
        return Ok(String::new());
    }
    let eol = if text.as_deref().is_none_or(|t| t.contains("\r\n")) {
        "\r\n"
    } else {
        "\n"
    };
    let settings = regex::Regex::new(r"(?im)^(\[Settings\][ \t]*\r?\n)").unwrap();
    let new = match &text {
        None => format!("[Settings]{eol}HudTheme=Original{eol}"),
        Some(t) if settings.is_match(t) => settings.replace(t, format!("${{1}}HudTheme=Original{eol}")).into_owned(),
        Some(t) => format!("[Settings]{eol}HudTheme=Original{eol}{eol}{t}"),
    };
    std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| atomic_write(&path, new.as_bytes(), 0o644, false))
        .map_err(|e| ShimError(format!("could not write FnFNitro.ini: {e}. Is the game still running?")))?;
    Ok("NitroSystem's HUD theme set to Original (the game's own yellow gear numbers); the Mods page changes it".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("encore-addons-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(MODS_DIR)).unwrap();
        d
    }

    #[test]
    fn nitro_online_follows_the_switch_and_respects_the_player() {
        let az = tmp("nitro");
        let dll = az.join(MODS_DIR).join(NITRO_DLL);
        std::fs::write(&dll, b"MZ old build").unwrap();
        let (w, note) = nitro_online(&az, "").unwrap();
        assert_eq!(w, "0");
        assert!(note.contains("stays off"));
        let raw = std::fs::read(az.join(MODS_DIR).join(ONLINE_LIST)).unwrap();
        assert!(raw.starts_with(b"\xef\xbb\xbf# The mods'") && raw.ends_with(b"FnFNitro.dll\t0\n"));
        std::fs::write(&dll, [&b"MZ"[..], NITRO_SWITCH_EXPORT].concat()).unwrap();
        assert_eq!(nitro_online(&az, "0").unwrap().0, "1", "the launcher's own 0 becomes 1");
        set_online_value(&az, NITRO_DLL, "0").unwrap(); // the player turned it off on the MODS tab
        assert_eq!(nitro_online(&az, "1").unwrap(), ("1".to_string(), String::new()), "theirs to change");
        assert_eq!(online_value(&az, "fnfnitro.dll").as_deref(), Some("0"));
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn the_hud_theme_default_is_written_once() {
        let az = tmp("hud");
        std::fs::write(az.join(MODS_DIR).join(NITRO_DLL), b"MZ").unwrap();
        std::fs::write(az.join(NITRO_INI), b"[Settings]\r\nGauge=1\r\n").unwrap();
        assert!(!nitro_hud_default(&az).unwrap().is_empty());
        assert_eq!(
            std::fs::read(az.join(NITRO_INI)).unwrap(),
            b"[Settings]\r\nHudTheme=Original\r\nGauge=1\r\n"
        );
        assert_eq!(nitro_hud_default(&az).unwrap(), "");
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn honk_keeps_the_players_ini_and_a_local_build() {
        let az = tmp("honk");
        let mut files = Files::new();
        files.insert(HONK_DLL.into(), b"MZ honk".to_vec());
        files.insert(HONK_INI.into(), b"[HonkHonk]\r\nSound=1\r\n".to_vec());
        std::fs::write(az.join(HONK_INI), b"mine").unwrap();
        std::fs::write(az.join(HONK_DLL), b"MZ fork").unwrap();
        let did = install_honk(&az, &files).unwrap();
        assert!(did.iter().any(|d| d.contains("HonkHonk.dll")));
        assert_eq!(std::fs::read(az.join(HONK_INI)).unwrap(), b"mine");
        assert_eq!(std::fs::read(az.join("fh2-mods/HonkHonk.dll.before-fh2mp-setup")).unwrap(), b"MZ fork");
        assert!(install_honk(&az, &files).unwrap().is_empty(), "nothing twice");
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn quick_chat_installs_only_its_dll_and_keeps_the_players() {
        let az = tmp("quickchat");
        let mut files = Files::new();
        files.insert(format!("{MODS_DIR}/{QUICK_CHAT_DLL}"), b"MZ quickchat".to_vec());
        let did = install_quick_chat(&az, &files).unwrap();
        assert!(did[0].starts_with("installed QuickChat 0.4.1 (Trinculo54, GPL-3.0)"), "{did:?}");
        assert_eq!(std::fs::read(az.join(MODS_DIR).join(QUICK_CHAT_DLL)).unwrap(), b"MZ quickchat");
        assert!(
            !az.join("DWrite.dll").exists() && !az.join("d3dcompiler_47.dll").exists(),
            "the pinned platform stays"
        );
        assert!(quick_chat_installed(&az).0);
        std::fs::write(az.join(MODS_DIR).join(QUICK_CHAT_DLL), b"MZ mine").unwrap();
        assert!(install_quick_chat(&az, &files).unwrap().is_empty(), "the player's own build stays");
        assert_eq!(std::fs::read(az.join(MODS_DIR).join(QUICK_CHAT_DLL)).unwrap(), b"MZ mine");
        assert!(install_quick_chat(&az, &Files::new()).is_err(), "a release without the DLL");
        std::fs::remove_dir_all(&az).ok();
    }
}

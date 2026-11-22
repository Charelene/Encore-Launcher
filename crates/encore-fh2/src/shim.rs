//! The FH2MP shim in the Azimuth folder (launcher/fh2mp_launcher/shim.py): what is installed, putting a new one in, the FH2 Mod Platform it
//! runs on, the platform's MODS tab list, and the session hand-over files the shim reads.
//!
//! Layout (the same as every FH2 Mod Platform mod):
//!   d3dcompiler_47.dll, DWrite.dll   FH2 Mod Platform (Trinculo54, MIT): loads every DLL in fh2-mods
//!   fh2-mods\FH2MP.dll                the shim; fh2-mods\FH2MPGuide.dll the Guide
//!   winmm.dll                         FH2 Extra Options (RokkuDayo, GPL-3.0), with its ini (extra.rs)
//! Up to 1.0.0-rc5 the shim itself was winmm.dll and chain-loaded Extra Options from fh2extra\; `migrate_legacy` moves that layout over.

use std::path::{Path, PathBuf};

use encore_core::download::{sha256_bytes, sha256_file};
use encore_core::link_wire::Discovery;
use encore_core::paths::atomic_write;
use regex::bytes::Regex;

use crate::pins::PLATFORM;
use crate::upstream::Files;

pub const MODS_DIR: &str = "fh2-mods";
pub const SHIM_DLL: &str = "FH2MP.dll";
pub const GUIDE_DLL: &str = "FH2MPGuide.dll";
pub const LEGACY_SHIM_DLL: &str = "winmm.dll";
pub const PLATFORM_DLL: &str = "d3dcompiler_47.dll";
pub const PLATFORM_LOADERS: [&str; 2] = [PLATFORM_DLL, "DWrite.dll"];
pub const PLATFORM_FILES: [&str; 4] = [PLATFORM_DLL, "DWrite.dll", "LICENSE-FH2ModPlatform.txt", "LICENSE-MinHook.txt"];
/// The platform's MODS tab: DLLs the player turned off.
pub const DISABLED_LIST: &str = "platform-disabled.txt";
pub const SESSION_FILE: &str = "fh2mp-session.txt";
pub const LSP_FILE: &str = "fh2mp-lsp.txt";
/// Where the Guide finds Encore's chat link (chat link v2, encore_core::link_wire::Discovery).
pub const CHAT_FILE: &str = "fh2mp-chat.txt";
pub const IDENTITY_FILE: &str = "fh2mp-identity.txt";
/// Where rc5 and earlier kept FH2 Extra Options; old winmm.dll builds are kept there now.
pub const EXTRA_OPTIONS_DIR: &str = "fh2extra";
pub const EXTRA_OPTIONS_DLL: &str = "winmm.dll";
const EXTRA_FILES_PREFIX: &str = "FH2_ExtraOptions.";
/// Written by the shim when this game run never started its online setup (shim/src/online_setup.inc); and its name before 2026-11-01.
pub const ONLINE_NOTE_FILE: &str = "fh2mp-online-setup.txt";
const OLD_RESTART_FILE: &str = "fh2mp-restart.txt";

#[derive(Debug, PartialEq)]
pub struct ShimError(pub String);

impl std::fmt::Display for ShimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ShimError {}

pub type Did = Vec<String>;

fn marker() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?-u)FH2MP-SHIM-VERSION:([0-9A-Za-z.+-]{1,32}):END").expect("pattern"))
}

pub fn dll_path(folder: &Path) -> PathBuf {
    folder.join(MODS_DIR).join(SHIM_DLL)
}

pub fn guide_path(folder: &Path) -> PathBuf {
    folder.join(MODS_DIR).join(GUIDE_DLL)
}

/// `ENCORE_GUIDE_DLL=<path>`: the Guide to install instead of the one Encore carries (a rig, or a cargo build, which carries none).
pub const GUIDE_DLL_ENV: &str = "ENCORE_GUIDE_DLL";

/// The Guide Encore carries: FH2MPGuide.dll built from guide/ with Encore's release and signed with its exes (release.yml, the Signer),
/// beside the app on Windows (Setup's `versions\<version>\`, a portable folder) and in the AppImage's `usr/lib/encore/` on Linux
/// (packaging/linux/build-appimage.sh); `ENCORE_GUIDE_DLL` names another. None: a build without it (cargo run), which installs the
/// Guide a shim package brings, as before.
pub fn carried_guide() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(GUIDE_DLL_ENV).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let exe = std::env::current_exe().ok()?;
    carried_guide_beside(exe.parent()?)
}

/// The Guide beside an exe in `dir`, or in `dir/../lib/encore` (an AppImage's usr/bin and usr/lib).
pub fn carried_guide_beside(dir: &Path) -> Option<PathBuf> {
    [dir.join(GUIDE_DLL), dir.join("..").join("lib").join("encore").join(GUIDE_DLL)]
        .into_iter()
        .find(|p| p.is_file())
}

/// Puts the Guide Encore carries (`dll`, its bytes) into fh2-mods, over whatever Guide is there (an FH2MP shim package's own, up to
/// FH2MP 1.4), the one before kept as .prev; nothing when it is there already. It follows FH2MP on the MODS tab's list of mods turned
/// off: with FH2MP off (offline play, [`disable`]) the Guide goes on the list too. -> what was done, or None.
pub fn install_guide(folder: &Path, dll: &[u8]) -> Result<Option<String>, ShimError> {
    if !dll.starts_with(b"MZ") {
        return Err(ShimError("the Guide Encore carries is not a DLL".into()));
    }
    let target = guide_path(folder);
    if sha256_file(&target).is_ok_and(|h| h == sha256_bytes(dll)) {
        return Ok(None);
    }
    let r = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(target.parent().unwrap())?;
        if target.is_file() {
            std::fs::copy(&target, with_suffix(&target, ".prev"))?;
        }
        atomic_write(&target, dll, 0o755, true)?;
        if let Ok(lines) = read_lines(&folder.join(MODS_DIR).join(DISABLED_LIST)) {
            let off = |n: &str| lines.iter().any(|l| l.trim().eq_ignore_ascii_case(n));
            if off(SHIM_DLL) && !off(GUIDE_DLL) {
                disable(folder)?;
            }
        }
        Ok(())
    })();
    r.map_err(|e| {
        if in_use(&e) {
            ShimError("could not install the Guide: fh2-mods\\FH2MPGuide.dll is in use. Close the game and all Azimuth windows, then retry.".into())
        } else {
            ShimError(format!("could not install the Guide: {e}"))
        }
    })?;
    Ok(Some(format!("installed the Guide ({} bytes)", dll.len())))
}

/// The version the shim carries ("" for a file that is not ours).
pub fn blob_version(data: &[u8]) -> String {
    marker()
        .captures(data)
        .map(|c| String::from_utf8_lossy(&c[1]).into_owned())
        .unwrap_or_default()
}

/// What a DLL is to us.
#[derive(Clone, Debug, PartialEq)]
pub enum Dll {
    /// Our shim, with its version.
    Ours(String),
    Foreign,
    None,
}

pub fn inspect_dll(path: &Path) -> Dll {
    match std::fs::read(path) {
        Ok(d) => match blob_version(&d) {
            v if v.is_empty() => Dll::Foreign,
            v => Dll::Ours(v),
        },
        Err(_) => Dll::None,
    }
}

/// The installed shim can keep the account's save ID while skipping all online hooks.
pub fn supports_offline(folder: &Path) -> bool {
    let needle: Vec<u8> = "FH2MP_OFFLINE".encode_utf16().flat_map(u16::to_le_bytes).collect();
    std::fs::read(dll_path(folder)).is_ok_and(|d| d.windows(needle.len()).any(|w| w == needle))
}

/// The FH2 Mod Platform version in a d3dcompiler_47.dll's version resource, "" when the DLL is not the platform.
pub fn platform_version_of(data: &[u8]) -> String {
    let u16s = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let name = u16s("FH2 Mod Platform");
    if !data.windows(name.len()).any(|w| w == name) {
        return String::new();
    }
    let pv = u16s("ProductVersion");
    let Some(i) = data.windows(pv.len()).position(|w| w == pv) else {
        return String::new();
    };
    let mut j = i + pv.len();
    let start = j;
    while j + 1 < data.len() && data[j] == 0 && data[j + 1] == 0 {
        j += 2;
    }
    if j == start {
        return String::new();
    }
    let mut v = String::new();
    while j + 1 < data.len() && data[j + 1] == 0 && (data[j].is_ascii_digit() || data[j] == b'.') && v.len() < 32 {
        v.push(data[j] as char);
        j += 2;
    }
    if v.len() >= 3 { v } else { String::new() }
}

/// Every file in `folder` named `name` in any letter case: Linux can hold D3DCompiler_47.dll next to d3dcompiler_47.dll, and Wine then loads
/// whichever it finds first.
pub fn ci_paths(folder: &Path, name: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(folder) else { return vec![] };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// The platform next to azimuth.exe: Some(version) when every case variant is the platform (the lowest version), None when there is none,
/// Some("") when one of them is something else.
pub fn platform_installed(folder: &Path) -> Option<String> {
    let found: Vec<String> = ci_paths(folder, PLATFORM_DLL)
        .iter()
        .map(|p| std::fs::read(p).map(|d| platform_version_of(&d)).unwrap_or_default())
        .collect();
    if found.is_empty() {
        return None;
    }
    if found.iter().any(String::is_empty) {
        return Some(String::new());
    }
    found.into_iter().min_by_key(|v| encore_core::version::vkey(v))
}

/// Both loader names and every case variant are the supplied build.
pub fn platform_ok(folder: &Path) -> bool {
    if platform_installed(folder).as_deref() != Some(PLATFORM.version) {
        return false;
    }
    PLATFORM_LOADERS.iter().all(|l| {
        let c = ci_paths(folder, l);
        !c.is_empty() && c.iter().all(|p| sha256_file(p).ok().as_deref() == Some(PLATFORM.dll_sha256))
    })
}

/// What the Azimuth folder holds of FH2MP.
#[derive(Clone, Debug, PartialEq)]
pub enum Installed {
    /// Our shim in fh2-mods with the platform that loads it.
    Ours(String),
    /// Needs installing again: the winmm.dll layout up to rc5, or the platform missing or another build.
    Old(String),
    /// fh2-mods\FH2MP.dll is not ours.
    Foreign,
    None,
}

pub fn installed(folder: &Path) -> Installed {
    match inspect_dll(&dll_path(folder)) {
        Dll::Ours(v) if platform_ok(folder) => Installed::Ours(v),
        Dll::Ours(v) => Installed::Old(v),
        Dll::Foreign => Installed::Foreign,
        Dll::None => match inspect_dll(&folder.join(LEGACY_SHIM_DLL)) {
            Dll::Ours(v) => Installed::Old(v),
            _ => Installed::None,
        },
    }
}

/// `path` renamed to `path.<suffix>[-n]` (first free name). -> the new name.
pub fn move_aside(path: &Path, suffix: &str) -> std::io::Result<PathBuf> {
    let dest = free_name(&with_suffix(path, &format!(".{suffix}")));
    std::fs::rename(path, &dest)?;
    Ok(dest)
}

pub fn with_suffix(p: &Path, s: &str) -> PathBuf {
    let mut o = p.as_os_str().to_owned();
    o.push(s);
    PathBuf::from(o)
}

/// `path`, or path-2, path-3, ...: the first name nothing is at yet.
pub fn free_name(path: &Path) -> PathBuf {
    let mut n = 1;
    let mut dest = path.to_path_buf();
    while std::fs::symlink_metadata(&dest).is_ok() {
        n += 1;
        dest = with_suffix(path, &format!("-{n}"));
    }
    dest
}

/// A copy of `path` as `path<suffix>` (-2, -3 ... when taken).
pub fn keep_copy(path: &Path, suffix: &str) -> std::io::Result<PathBuf> {
    let dest = free_name(&with_suffix(path, suffix));
    std::fs::copy(path, &dest)?;
    Ok(dest)
}

/// The layout up to 1.0.0-rc5 -> the platform one: our winmm.dll goes, FH2 Extra Options comes back from fh2extra\ next to azimuth.exe.
pub fn migrate_legacy(folder: &Path) -> std::io::Result<Did> {
    let mut did = Did::new();
    let legacy = folder.join(LEGACY_SHIM_DLL);
    if matches!(inspect_dll(&legacy), Dll::Ours(_)) {
        std::fs::remove_file(&legacy)?;
        did.push("removed the old winmm.dll shim".into());
        let _ = std::fs::remove_file(with_suffix(&legacy, ".prev"));
    }
    let extra = folder.join(EXTRA_OPTIONS_DIR);
    if extra.join(EXTRA_OPTIONS_DLL).is_file() && !legacy.exists() {
        let mut names: Vec<String> = std::fs::read_dir(&extra)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for name in std::iter::once(EXTRA_OPTIONS_DLL.to_string()).chain(names.into_iter().filter(|n| n.starts_with(EXTRA_FILES_PREFIX))) {
            let dest = folder.join(&name);
            if !dest.exists() {
                std::fs::rename(extra.join(&name), dest)?;
            }
        }
        let _ = std::fs::remove_file(extra.join("Gamerpic.png")); // Extra Options reads Azimuth's own Gamerpic.png now
        did.push(format!("moved FH2 Extra Options from {EXTRA_OPTIONS_DIR} back next to azimuth.exe"));
    }
    Ok(did)
}

/// Puts the exact supplied platform in place; a loader that is not the platform is moved aside, an older platform is copied first.
pub fn install_platform(folder: &Path, files: &Files) -> std::io::Result<Did> {
    if platform_ok(folder) {
        return Ok(vec![]);
    }
    let was = platform_installed(folder).unwrap_or_default();
    let mut did = Did::new();
    for loader in PLATFORM_LOADERS {
        for path in ci_paths(folder, loader) {
            let ours = std::fs::read(&path).map(|d| !platform_version_of(&d).is_empty())?;
            let saved = if ours && path.file_name().and_then(|n| n.to_str()) == Some(loader) {
                keep_copy(&path, ".before-fh2mp-setup")?
            } else {
                move_aside(&path, "old")?
            };
            did.push(format!(
                "kept the previous {} as {}",
                path.file_name().unwrap().to_string_lossy(),
                saved.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    for name in PLATFORM_FILES {
        let data = files
            .get(name)
            .ok_or_else(|| std::io::Error::other(format!("the platform package has no {name}")))?;
        atomic_write(
            &folder.join(name),
            data,
            if PLATFORM_LOADERS.contains(&name) { 0o755 } else { 0o644 },
            true,
        )?;
    }
    did.push(format!(
        "installed FH2 Mod Platform {}{}",
        PLATFORM.version,
        if was.is_empty() { String::new() } else { format!(" (was {was})") }
    ));
    Ok(did)
}

fn read_lines(path: &Path) -> std::io::Result<Vec<String>> {
    let t = std::fs::read_to_string(path)?;
    Ok(t.trim_start_matches('\u{feff}').lines().map(str::to_string).collect())
}

/// Takes FH2MP (and the Guide) off the MODS tab's list of mods turned off. -> true when FH2MP was on it.
pub fn enable(folder: &Path) -> std::io::Result<bool> {
    let path = folder.join(MODS_DIR).join(DISABLED_LIST);
    let Ok(lines) = read_lines(&path) else { return Ok(false) };
    let ours = [SHIM_DLL.to_lowercase(), GUIDE_DLL.to_lowercase()];
    let was = lines.iter().any(|l| l.trim().eq_ignore_ascii_case(SHIM_DLL));
    let keep: Vec<String> = lines.iter().filter(|l| !ours.contains(&l.trim().to_lowercase())).cloned().collect();
    if keep.len() == lines.len() {
        return Ok(false);
    }
    atomic_write(&path, format!("{}\n", keep.join("\n")).as_bytes(), 0o644, false)?;
    Ok(was)
}

/// Puts FH2MP (and the Guide, when installed) on that list, so the next game start runs without it: offline play. -> true when FH2MP was
/// added.
pub fn disable(folder: &Path) -> std::io::Result<bool> {
    let path = folder.join(MODS_DIR).join(DISABLED_LIST);
    let lines = read_lines(&path).unwrap_or_default();
    let have: Vec<String> = lines.iter().map(|l| l.trim().to_lowercase()).collect();
    let guide = guide_path(folder).is_file();
    let add: Vec<&str> = [SHIM_DLL, GUIDE_DLL]
        .into_iter()
        .filter(|n| !have.contains(&n.to_lowercase()) && (*n == SHIM_DLL || guide))
        .collect();
    if add.is_empty() {
        return Ok(false);
    }
    std::fs::create_dir_all(path.parent().unwrap())?;
    let all: Vec<String> = lines
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .chain(add.iter().map(|s| s.to_string()))
        .collect();
    atomic_write(&path, format!("{}\n", all.join("\n")).as_bytes(), 0o644, false)?;
    Ok(add.contains(&SHIM_DLL))
}

fn in_use(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(32 | 33))
}

/// Puts the shim (and the Guide from the same package) in fh2-mods and, from `platform` (the pinned release's files), the FH2 Mod Platform
/// next to azimuth.exe when it is missing or another build. Without `platform` a good one must be there already. The previous shim and Guide
/// are kept as .prev. Moves the old winmm.dll layout over first. -> the things done.
pub fn install(
    folder: &Path,
    dll: &[u8],
    dll_sha256: Option<&str>,
    platform: Option<&Files>,
    guide: Option<&[u8]>,
    guide_sha256: Option<&str>,
) -> Result<Did, ShimError> {
    if dll_sha256.is_some_and(|h| sha256_bytes(dll) != h.to_lowercase()) {
        return Err(ShimError("the downloaded shim does not match its checksum".into()));
    }
    if let Some(g) = guide {
        if guide_sha256.is_some_and(|h| sha256_bytes(g) != h.to_lowercase()) {
            return Err(ShimError("the downloaded Guide does not match its checksum".into()));
        }
        if !g.starts_with(b"MZ") {
            return Err(ShimError("the Guide in the shim package is not a DLL".into()));
        }
    }
    if blob_version(dll).is_empty() {
        return Err(ShimError("that file is not an FH2MP shim".into()));
    }
    if platform.is_none() && !platform_ok(folder) {
        return Err(ShimError(format!(
            "The FH2 Mod Platform {} (DWrite.dll and d3dcompiler_47.dll) is not installed.",
            PLATFORM.version
        )));
    }
    let r = (|| -> std::io::Result<Did> {
        let mut did = migrate_legacy(folder)?;
        if let Some(p) = platform {
            did.extend(install_platform(folder, p)?);
        }
        let target = dll_path(folder);
        std::fs::create_dir_all(target.parent().unwrap())?;
        if matches!(inspect_dll(&target), Dll::Ours(_)) {
            std::fs::copy(&target, with_suffix(&target, ".prev"))?;
        }
        atomic_write(&target, dll, 0o755, true)?;
        if let Some(g) = guide {
            let gp = guide_path(folder);
            if gp.is_file() {
                std::fs::copy(&gp, with_suffix(&gp, ".prev"))?;
            }
            atomic_write(&gp, g, 0o755, true)?;
        }
        Ok(did)
    })();
    let mut did = r.map_err(|e| {
        if in_use(&e) {
            ShimError("could not install the shim: a mod DLL is still in use by another process. Close the game and all Azimuth windows, then retry. If they are already closed, check Task Manager for a remaining azimuth.exe process, or restart Windows and retry before opening Azimuth.".into())
        } else {
            ShimError(format!("could not install the shim: {e}. Close the game and try again; if it keeps happening the folder may be protected (Program Files, OneDrive, antivirus) and Azimuth should be moved elsewhere."))
        }
    })?;
    if enable(folder).map_err(|e| ShimError(e.to_string()))? {
        did.push("turned FH2MP back on (it was off on the in-game MODS tab)".into());
    }
    did.push(format!("installed shim {}", blob_version(dll)));
    if let Some(g) = guide {
        did.push(format!("installed the Guide ({} bytes)", g.len()));
    }
    Ok(did)
}

/// Removes the shim and the Guide (and an old winmm.dll shim). The platform stays: other mods use it.
pub fn uninstall(folder: &Path) {
    for p in [
        dll_path(folder),
        with_suffix(&dll_path(folder), ".prev"),
        guide_path(folder),
        with_suffix(&guide_path(folder), ".prev"),
    ] {
        let _ = std::fs::remove_file(p);
    }
    let _ = migrate_legacy(folder);
}

/// Where the shim looks for its files and writes its log: data\bin when it exists, else the Azimuth folder itself.
pub fn bin_dir(folder: &Path) -> PathBuf {
    let d = folder.join("data").join("bin");
    if d.is_dir() { d } else { folder.to_path_buf() }
}

/// The hand-over to the shim: who signed in, how to reach the server, (gamedb) the car database put in place, relative to the Azimuth
/// folder, (gamedb_addons) the add-ons whose rows that database has ("lightbars"), (run) the id that ties this game start's logs together
/// and (switches) the hotfix document's NO_ kill switches. Private to the user; removed when the game ends.
#[allow(clippy::too_many_arguments)]
pub fn write_session(
    folder: &Path,
    xuid: u64,
    token: &str,
    lsp_url: &str,
    gamedb: &str,
    gamedb_addons: &str,
    run: &str,
    switches: &[String],
) -> std::io::Result<()> {
    let d = bin_dir(folder);
    let mut text = format!("xuid={xuid:x}\ntoken={token}\n");
    if !gamedb.is_empty() {
        text.push_str(&format!("gamedb={gamedb}\n"));
        if !gamedb_addons.is_empty() {
            text.push_str(&format!("gamedb_addons={gamedb_addons}\n"));
        }
    }
    if !run.is_empty() {
        text.push_str(&format!("run={run}\n"));
    }
    if !switches.is_empty() {
        text.push_str(&format!("switches={}\n", switches.join(",")));
    }
    atomic_write(&d.join(SESSION_FILE), text.as_bytes(), 0o600, false)?;
    atomic_write(&d.join(LSP_FILE), format!("{}\n", lsp_url.trim()).as_bytes(), 0o644, false)
}

/// The shim's id for a game started without the launcher's session (Azimuth's own window, Steam): the account's, so the save profile stays
/// the same. The shim keeps the low 32 bits.
pub fn write_identity(folder: &Path, xuid: u64) -> std::io::Result<()> {
    atomic_write(
        &bin_dir(folder).join(IDENTITY_FILE),
        format!("{:08x}\n", xuid & 0xFFFF_FFFF).as_bytes(),
        0o644,
        false,
    )
}

/// Where the in-game Guide finds Encore's chat link while this game runs (MTProto chat P6): the link's port and secret, private to the
/// user, beside the session file and gone with it (`clear_session`).
pub fn write_chat_link(folder: &Path, link: &Discovery) -> std::io::Result<()> {
    atomic_write(&bin_dir(folder).join(CHAT_FILE), link.text().as_bytes(), 0o600, false)
}

/// The session file goes, and the chat link's with it.
pub fn clear_session(folder: &Path) {
    match std::fs::remove_file(bin_dir(folder).join(SESSION_FILE)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        // the token stays on disk and a later start may go online without Play, until the shim's 30-minute limit
        Err(e) => tracing::warn!(target: "play", error = %e, "session.not_removed"),
    }
    clear_chat_link(folder);
}

/// The chat link's file goes (a Play without the link, the session's end).
pub fn clear_chat_link(folder: &Path) {
    match std::fs::remove_file(bin_dir(folder).join(CHAT_FILE)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        // a file left behind names a port and secret no Encore holds any more: the Guide finds nothing or is refused, and keeps its own chat
        Err(e) => tracing::warn!(target: "play", error = %e, "chat_link.not_removed"),
    }
}

/// The shim's note that this game run never started its online setup, removed on reading -> its text, "" when there is none.
pub fn take_online_setup_note(folder: &Path) -> String {
    let mut text = String::new();
    for name in [ONLINE_NOTE_FILE, OLD_RESTART_FILE] {
        let p = bin_dir(folder).join(name);
        if let Ok(t) = std::fs::read_to_string(&p) {
            if text.is_empty() {
                text = if t.trim().is_empty() {
                    "online setup did not start".into()
                } else {
                    t.trim().to_string()
                };
            }
            let _ = std::fs::remove_file(p);
        }
    }
    text
}

pub fn online_setup_note_present(folder: &Path) -> bool {
    bin_dir(folder).join(ONLINE_NOTE_FILE).is_file()
}

// ---------------------------------------------------------------- Azimuth's title helper

const TLS_HELPER: &str = "data/bin/azimuth-tls.dll";

fn tls_stock(folder: &Path, path: &Path) -> Result<bool, ShimError> {
    let read = || -> std::io::Result<bool> {
        let digest = sha256_file(path)?;
        let exe = std::fs::read(folder.join("azimuth.exe"))?;
        Ok(exe.windows(64).any(|w| w == digest.as_bytes()))
    };
    read().map_err(|_| {
        ShimError(format!(
            "Could not verify Azimuth's helper at {}. Check that azimuth.exe and the helper are readable.",
            path.display()
        ))
    })
}

/// data\bin\azimuth-tls.dll that is not Azimuth's own: FH2 Extra Options up to 0.2.7x replaced it, and left next to a newer build it patches
/// the game twice (GitHub #20). On the pinned Azimuth, which no longer loads the shared helper, a leftover is retired (kept as .replaced).
/// Elsewhere a verified local backup is put back. -> the things done.
pub fn restore_tls_helper(folder: &Path) -> Result<Did, ShimError> {
    let path = folder.join(TLS_HELPER);
    if path.is_file() {
        let modern = sha256_file(&folder.join("azimuth.exe")).ok().as_deref() == Some(encore_core::azimuth::EXE_SHA256);
        if modern {
            for (name, want) in encore_core::azimuth::TLS_HELPERS {
                let helper = path.parent().unwrap().join(name);
                if sha256_file(&helper).ok().as_deref() != Some(*want) {
                    return Err(ShimError(format!(
                        "Azimuth's helper does not match the supported installation: {}. Reinstall Azimuth {} using launcher setup, then press Play again.",
                        helper.display(),
                        encore_core::azimuth::VERSION
                    )));
                }
            }
            let moved = free_name(&with_suffix(&path, ".replaced"));
            std::fs::copy(&path, &moved).and_then(|_| std::fs::remove_file(&path)).map_err(|e| {
                ShimError(format!(
                    "Could not retire Azimuth's obsolete helper: {e}. Reinstall Azimuth {} using launcher setup, then press Play again.",
                    encore_core::azimuth::VERSION
                ))
            })?;
            return Ok(vec![format!(
                "retired Azimuth's obsolete shared helper (kept as {})",
                moved.file_name().unwrap().to_string_lossy()
            )]);
        }
        if tls_stock(folder, &path)? {
            return Ok(vec![]);
        }
    } else {
        return Ok(vec![]);
    }
    let dir = path.parent().unwrap();
    let pat = regex::Regex::new(r"(?i)^azimuth-tls\.dll\.(?:old|bak|backup|replaced)(?:-?\d+)?$").expect("pattern");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    let mut backup = None;
    for n in names.iter().filter(|n| pat.is_match(n)) {
        let p = dir.join(n);
        if p.is_file() && tls_stock(folder, &p)? {
            backup = Some(p);
            break;
        }
    }
    let Some(backup) = backup else {
        return Err(ShimError(format!(
            "Azimuth's helper does not match this azimuth.exe, and no verified local backup was found. File: {} (SHA-256: {}). Copy data\\bin\\azimuth-tls.dll from a fresh download of the same Azimuth version into this folder, then press Play again. A mismatched file can come from an older mod or a mixed/incomplete Azimuth install.",
            path.display(),
            sha256_file(&path).unwrap_or_default()
        )));
    };
    let fail = |e: std::io::Error| ShimError(format!("could not restore Azimuth's azimuth-tls.dll: {e}. Is the game still running?"));
    let replacement = std::fs::read(&backup).map_err(fail)?;
    let exe = std::fs::read(folder.join("azimuth.exe")).map_err(fail)?;
    if !exe.windows(64).any(|w| w == sha256_bytes(&replacement).as_bytes()) {
        return Err(ShimError(format!(
            "Azimuth's helper backup changed during verification: {}. Try again.",
            backup.display()
        )));
    }
    let moved = free_name(&with_suffix(&path, ".replaced"));
    std::fs::copy(&path, &moved).map_err(fail)?;
    atomic_write(&path, &replacement, 0o755, false).map_err(fail)?;
    Ok(vec![format!(
        "put Azimuth's own azimuth-tls.dll back (the previous file is kept as {})",
        moved.file_name().unwrap().to_string_lossy()
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-shim-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("data").join("bin")).unwrap();
        d
    }

    fn shim(v: &str) -> Vec<u8> {
        let mut d = b"MZ....".to_vec();
        d.extend(format!("FH2MP-SHIM-VERSION:{v}:END").bytes());
        d.extend("FH2MP_OFFLINE".encode_utf16().flat_map(u16::to_le_bytes));
        d
    }

    #[test]
    fn versions_from_the_marker_and_the_platform_resource() {
        assert_eq!(blob_version(&shim("1.4.1")), "1.4.1");
        assert_eq!(blob_version(b"MZ nothing"), "");
        let mut p: Vec<u8> = "FH2 Mod Platform".encode_utf16().flat_map(u16::to_le_bytes).collect();
        p.extend("ProductVersion".encode_utf16().flat_map(u16::to_le_bytes));
        p.extend([0, 0]);
        p.extend("2.9.0".encode_utf16().flat_map(u16::to_le_bytes));
        p.extend([0, 0]);
        assert_eq!(platform_version_of(&p), "2.9.0");
        assert_eq!(platform_version_of(b"something else"), "");
    }

    #[test]
    fn install_needs_the_platform_and_keeps_the_previous_shim() {
        let az = tmp("install");
        assert!(
            install(&az, &shim("1.4.1"), None, None, None, None)
                .unwrap_err()
                .0
                .contains(&format!("FH2 Mod Platform {}", crate::pins::PLATFORM.version))
        );
        assert!(
            install(&az, b"MZ not ours", None, Some(&Files::new()), None, None)
                .unwrap_err()
                .0
                .contains("not an FH2MP shim")
        );
        assert!(
            install(&az, &shim("1.4.1"), Some("00"), None, None, None)
                .unwrap_err()
                .0
                .contains("checksum")
        );
        // no real platform here: the shim lands, the platform files are refused for being absent
        let err = install(&az, &shim("1.4.1"), None, Some(&Files::new()), None, None).unwrap_err();
        assert!(err.0.contains("platform package has no"), "{err}");
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn the_mods_tab_list() {
        let az = tmp("list");
        std::fs::create_dir_all(az.join(MODS_DIR)).unwrap();
        std::fs::write(guide_path(&az), b"MZ").unwrap();
        assert!(disable(&az).unwrap());
        assert_eq!(
            std::fs::read_to_string(az.join(MODS_DIR).join(DISABLED_LIST)).unwrap(),
            "FH2MP.dll\nFH2MPGuide.dll\n"
        );
        assert!(!disable(&az).unwrap());
        std::fs::write(az.join(MODS_DIR).join(DISABLED_LIST), "Mine.dll\r\nfh2mp.dll\r\nFH2MPGuide.dll\r\n").unwrap();
        assert!(enable(&az).unwrap());
        assert_eq!(std::fs::read_to_string(az.join(MODS_DIR).join(DISABLED_LIST)).unwrap(), "Mine.dll\n");
        assert!(!enable(&az).unwrap());
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn the_guide_encore_carries_replaces_a_packages_and_follows_fh2mp_on_the_mods_tab() {
        let az = tmp("guide");
        let ours: &[u8] = b"MZ the Guide built with Encore";
        // a shim package's Guide (FH2MP 1.4) is there: Encore's takes its place, the package's kept as .prev
        std::fs::create_dir_all(az.join(MODS_DIR)).unwrap();
        std::fs::write(guide_path(&az), b"MZ the shim package's Guide").unwrap();
        assert_eq!(
            install_guide(&az, ours).unwrap(),
            Some(format!("installed the Guide ({} bytes)", ours.len()))
        );
        assert_eq!(std::fs::read(guide_path(&az)).unwrap(), ours);
        assert_eq!(
            std::fs::read(with_suffix(&guide_path(&az), ".prev")).unwrap(),
            b"MZ the shim package's Guide"
        );
        // the same build again: nothing to do
        assert_eq!(install_guide(&az, ours).unwrap(), None);
        // FH2MP turned off for offline play before the Guide came: the Guide is turned off with it, the player's own entries stay
        let list = az.join(MODS_DIR).join(DISABLED_LIST);
        std::fs::write(&list, "Mine.dll\nFH2MP.dll\n").unwrap();
        assert!(install_guide(&az, b"MZ a newer Guide").unwrap().is_some());
        assert_eq!(std::fs::read_to_string(&list).unwrap(), "Mine.dll\nFH2MP.dll\nFH2MPGuide.dll\n");
        // FH2MP on: the list is not touched
        std::fs::write(&list, "Mine.dll\n").unwrap();
        assert!(install_guide(&az, ours).unwrap().is_some());
        assert_eq!(std::fs::read_to_string(&list).unwrap(), "Mine.dll\n");
        // what is not a DLL is never put there
        assert!(install_guide(&az, b"not a dll").is_err());
        assert_eq!(std::fs::read(guide_path(&az)).unwrap(), ours);
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn the_carried_guide_is_beside_the_app_or_in_the_appimages_lib() {
        let d = tmp("carried");
        // Windows: versions\<version>\ holds Encore.exe and the Guide
        let win = d.join("versions").join("2.1.0");
        std::fs::create_dir_all(&win).unwrap();
        assert_eq!(carried_guide_beside(&win), None);
        std::fs::write(win.join(GUIDE_DLL), b"MZ").unwrap();
        assert_eq!(carried_guide_beside(&win), Some(win.join(GUIDE_DLL)));
        // the AppImage: usr/bin/encore-launcher, usr/lib/encore/FH2MPGuide.dll
        let bin = d.join("usr").join("bin");
        let lib = d.join("usr").join("lib").join("encore");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join(GUIDE_DLL), b"MZ").unwrap();
        assert_eq!(
            carried_guide_beside(&bin).and_then(|p| std::fs::canonicalize(p).ok()),
            std::fs::canonicalize(lib.join(GUIDE_DLL)).ok()
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn session_files_as_the_shim_reads_them() {
        let az = tmp("session");
        write_session(
            &az,
            0x9000_0d75_b980,
            "fh2.tok",
            "http://api:5080 ",
            "fh2mp/gamedb.slt",
            "lightbars",
            "ab12cd34",
            &["NO_HONK".into(), "NO_X".into()],
        )
        .unwrap();
        let bin = az.join("data").join("bin");
        assert_eq!(
            std::fs::read_to_string(bin.join(SESSION_FILE)).unwrap(),
            "xuid=90000d75b980\ntoken=fh2.tok\ngamedb=fh2mp/gamedb.slt\ngamedb_addons=lightbars\nrun=ab12cd34\nswitches=NO_HONK,NO_X\n"
        );
        assert_eq!(std::fs::read_to_string(bin.join(LSP_FILE)).unwrap(), "http://api:5080\n");
        write_identity(&az, 0x9000_0d75_b980).unwrap();
        assert_eq!(std::fs::read_to_string(bin.join(IDENTITY_FILE)).unwrap(), "0d75b980\n");
        clear_session(&az);
        assert!(!bin.join(SESSION_FILE).exists());
        std::fs::write(bin.join(ONLINE_NOTE_FILE), "  no live config  ").unwrap();
        assert!(online_setup_note_present(&az));
        assert_eq!(take_online_setup_note(&az), "no live config");
        assert_eq!(take_online_setup_note(&az), "");
        std::fs::remove_dir_all(&az).ok();
    }

    /// The Guide's way to Encore's chat link (the P6 contract): `port=<decimal>` and `secret=<64 lowercase hex>`, each line ending in
    /// `\n`, private to the user, beside the session file and gone with it.
    #[test]
    fn the_chat_link_file_as_the_guide_reads_it() {
        let az = tmp("chatlink");
        let mut secret = [0u8; 32];
        for (i, b) in secret.iter_mut().enumerate() {
            *b = (i * 7 + 0xa0) as u8;
        }
        write_session(&az, 0x9000_0d75_b980, "fh2.tok", "http://api:5080", "", "", "", &[]).unwrap();
        write_chat_link(&az, &Discovery { port: 51234, secret }).unwrap();
        let bin = az.join("data").join("bin");
        let text = std::fs::read_to_string(bin.join(CHAT_FILE)).unwrap();
        let hex: String = secret.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(text, format!("port=51234\nsecret={hex}\n"));
        assert_eq!(hex.len(), 64);
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0]
                .strip_prefix("port=")
                .and_then(|p| p.strip_suffix('\n'))
                .is_some_and(|p| p.parse::<u16>().is_ok())
        );
        assert!(
            lines[1]
                .strip_prefix("secret=")
                .and_then(|s| s.strip_suffix('\n'))
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')))
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(bin.join(CHAT_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let dir: Vec<_> = std::fs::read_dir(&bin).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert!(!dir.iter().any(|n| n.to_string_lossy().contains(".tmp")), "written in one piece: {dir:?}");
        clear_session(&az);
        assert!(!bin.join(SESSION_FILE).exists());
        assert!(!bin.join(CHAT_FILE).exists(), "gone with the session file");
        clear_chat_link(&az);
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn the_rc5_layout_moves_over() {
        let az = tmp("legacy");
        std::fs::write(az.join(LEGACY_SHIM_DLL), shim("1.0.0-rc5")).unwrap();
        assert_eq!(installed(&az), Installed::Old("1.0.0-rc5".into()));
        std::fs::create_dir_all(az.join(EXTRA_OPTIONS_DIR)).unwrap();
        std::fs::write(az.join(EXTRA_OPTIONS_DIR).join(EXTRA_OPTIONS_DLL), b"MZ eo").unwrap();
        std::fs::write(az.join(EXTRA_OPTIONS_DIR).join("FH2_ExtraOptions.ini"), b"[x]").unwrap();
        let did = migrate_legacy(&az).unwrap();
        assert_eq!(did.len(), 2);
        assert_eq!(std::fs::read(az.join(EXTRA_OPTIONS_DLL)).unwrap(), b"MZ eo");
        assert!(az.join("FH2_ExtraOptions.ini").is_file());
        std::fs::remove_dir_all(&az).ok();
    }
}

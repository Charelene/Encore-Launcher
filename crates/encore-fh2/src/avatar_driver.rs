//! The player's avatar as their Forza Horizon 2 driver, where Encore meets encore-fh2-driver: AvatarDriver.dll as Encore carries it,
//! the guard on Extra Options' options file, and the built package kept for the next Play when the game runs.
//!
//! Save and Exit in the avatar editor builds the package (encore-launcher driver.rs) and hands it to [`put`], which keeps it under the
//! cache (`avatar-driver\kept`) and puts it into the Azimuth folder at once (mods\Forza Horizon 2\Avatar Driver, fh2-mods\AvatarDriver.dll
//! and its lists), unless that folder's game runs or Play has not set Extra Options and the FH2 Mod Platform up there yet. Each folder
//! that has it gets a mark of which build and which DLL (fh2-mods\AvatarDriver.encore). At every Play [`install_kept`] puts the kept
//! build into the folder when the folder's mark is not that build (a driver made while the game ran, another Azimuth folder chosen
//! since: the user, 2026-11-20), and a DLL newer Encore carries in place of an older one. The avatar is chosen as Extra Options'
//! Player Character when a build first goes into a folder, and only when the folder's Extra Options is the pinned 0.6.1 (winmm.dll's
//! SHA-256) and its options file is the version encore-fh2-driver reads (or not written yet); otherwise the driver is in the Player
//! Character list for the player to pick. A folder that already has the build keeps the player's own choice.

use std::path::{Path, PathBuf};

use encore_core::download::{sha256_bytes, sha256_file};
use encore_fh2_driver::install;
use encore_fh2_driver::package::Built;

pub const DLL: &str = "AvatarDriver.dll";
/// `ENCORE_AVATAR_DRIVER_DLL=<path>`: the DLL to install instead of the one Encore carries (a cargo build carries none).
pub const DLL_ENV: &str = "ENCORE_AVATAR_DRIVER_DLL";
/// The kept package, under the cache folder.
const KEPT_ROOT: &str = "avatar-driver";
/// A folder's mark of what of ours it holds (in fh2-mods): the kept build's id and the SHA-256 of the DLL it went in with.
pub const MARK: &str = "AvatarDriver.encore";
/// The kept build's id, beside it: the SHA-256 of its package files' names and SHA-256s.
const BUILD_ID: &str = "build.sha256";

/// AvatarDriver.dll as Encore carries it: built from avatar-driver/ with Encore's release and signed with its exes, beside the app
/// on Windows (Setup's `versions\<version>\`, a portable folder) and in the AppImage's `usr/lib/encore/`; `ENCORE_AVATAR_DRIVER_DLL`
/// names another. None: a build without it.
pub fn carried_dll() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(DLL_ENV).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let exe = std::env::current_exe().ok()?;
    carried_dll_beside(exe.parent()?)
}

/// The DLL beside an exe in `dir`, or in `dir/../lib/encore` (an AppImage's usr/bin and usr/lib).
pub fn carried_dll_beside(dir: &Path) -> Option<PathBuf> {
    [dir.join(DLL), dir.join("..").join("lib").join("encore").join(DLL)]
        .into_iter()
        .find(|p| p.is_file())
}

/// Whether the avatar may be chosen as the Player Character in `folder`: its Extra Options is the pinned build (winmm.dll's SHA-256
/// is `pinned_dll_sha256`) and its options file is the version encore-fh2-driver reads, or is not written yet (that build then starts
/// from the defaults encore-fh2-driver writes).
pub fn may_select(folder: &Path, pinned_dll_sha256: &str) -> bool {
    let pinned = sha256_file(&folder.join("winmm.dll")).is_ok_and(|h| h.eq_ignore_ascii_case(pinned_dll_sha256));
    pinned && install::dat_version(folder).is_none_or(|v| v == install::DAT_VERSION)
}

/// What became of a built driver.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// In, and chosen as Extra Options' Player Character (its DriverModels Id).
    Selected(i64),
    /// In, in the Player Character list; the choice left to the player.
    Listed(i64),
    /// Kept for the next Play.
    Kept,
}

/// The folder the kept driver is in: `package\` as encore-fh2-driver writes a build, the DLL and the build's id beside it.
pub fn kept_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join(KEPT_ROOT).join("kept")
}

/// Where 2.1.0 and 2.1.1 kept a driver made while the game ran (taken over as the kept build).
fn old_pending_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join(KEPT_ROOT).join("pending")
}

/// The id of the build in `package`: every file's path (with /) and SHA-256, in path order, hashed.
fn build_id(package: &Path) -> Result<String, String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
        for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let p = e.map_err(|e| e.to_string())?.path();
            if p.is_dir() {
                walk(&p, root, out)?;
            } else {
                let rel = p.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
                out.push((rel, p));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(package, package, &mut files)?;
    files.sort();
    let mut lines = String::new();
    for (rel, p) in files {
        let h = sha256_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        lines.push_str(&format!("{rel} {h}\n"));
    }
    Ok(sha256_bytes(lines.as_bytes()))
}

/// The kept build's id (made and written when a kept build has none yet, as 2.1.1's had not).
fn kept_id(dir: &Path) -> Result<String, String> {
    if let Ok(id) = std::fs::read_to_string(dir.join(BUILD_ID))
        && !id.trim().is_empty()
    {
        return Ok(id.trim().to_string());
    }
    let id = build_id(&dir.join("package"))?;
    std::fs::write(dir.join(BUILD_ID), &id).map_err(|e| format!("{}: {e}", dir.join(BUILD_ID).display()))?;
    Ok(id)
}

/// A folder's mark: (build id, DLL SHA-256); None when it has none.
fn mark_of(folder: &Path) -> Option<(String, String)> {
    let text = std::fs::read_to_string(folder.join("fh2-mods").join(MARK)).ok()?;
    let mut it = text.split_whitespace();
    Some((it.next()?.to_string(), it.next()?.to_string()))
}

fn set_mark(folder: &Path, id: &str, dll: &[u8]) -> Result<(), String> {
    let p = folder.join("fh2-mods").join(MARK);
    std::fs::write(&p, format!("{id} {}\n", sha256_bytes(dll))).map_err(|e| format!("{}: {e}", p.display()))
}

/// Whether the folder can take the package now: Extra Options (winmm.dll and its mods folder) and the FH2 Mod Platform's fh2-mods.
fn ready(folder: &Path) -> bool {
    folder.join("winmm.dll").is_file() && folder.join("mods").join("Forza Horizon 2").is_dir() && folder.join("fh2-mods").is_dir()
}

/// The build into `folder`; the avatar chosen as the Player Character when `choose` and the folder's Extra Options allows it.
fn put_in(folder: &Path, built: &Built, dll: &[u8], pinned: &str, choose: bool) -> Result<Outcome, String> {
    let select = choose && may_select(folder, pinned);
    let r = install::install(folder, built, dll, select)?;
    let why = if !choose {
        "the folder had this build: the player's choice kept"
    } else if select {
        "Extra Options is the pinned build"
    } else {
        "Extra Options or its options file is not the pinned build's"
    };
    tracing::info!(target: "avatar", folder = %folder.display(), id = r.id, selected = r.selected, dll_sha256 = %sha256_bytes(dll),
        why, "avatar_driver.installed");
    Ok(if r.selected { Outcome::Selected(r.id) } else { Outcome::Listed(r.id) })
}

/// The driver kept: written beside the kept folder and swapped in whole, so a stop half way leaves the older one (or none). -> the
/// kept folder and the build's id.
fn keep(cache_dir: &Path, built: &Built, dll: &[u8]) -> Result<(PathBuf, String), String> {
    let dir = kept_dir(cache_dir);
    let part = dir.with_extension("part");
    let _ = std::fs::remove_dir_all(&part);
    encore_fh2_driver::package::write_dir(built, &part.join("package"))?;
    std::fs::write(part.join(DLL), dll).map_err(|e| format!("{}: {e}", part.join(DLL).display()))?;
    let id = build_id(&part.join("package"))?;
    std::fs::write(part.join(BUILD_ID), &id).map_err(|e| format!("{}: {e}", part.join(BUILD_ID).display()))?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::rename(&part, &dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let _ = std::fs::remove_dir_all(old_pending_dir(cache_dir));
    Ok((dir, id))
}

/// A built driver: kept (it follows the player to another Azimuth folder at Play), and put into the FH2 Azimuth folder now, unless the
/// game runs there (`game_running`, or azimuth.exe from that folder seen now) or the folder is not set up for it yet; then the next Play
/// puts it in. A newer build replaces the kept one. The avatar is chosen in that folder (a new build is a new driver).
pub fn put(folder: &Path, cache_dir: &Path, built: &Built, dll: &[u8], game_running: bool, pinned: &str) -> Result<Outcome, String> {
    let (dir, id) = keep(cache_dir, built, dll)?;
    let running = game_running || install::game_running(folder);
    if !running && ready(folder) {
        match put_in(folder, built, dll, pinned, true) {
            // the game started between the look and the install, which writes nothing then
            Err(_) if install::game_running(folder) => {}
            Ok(o) => {
                set_mark(folder, &id, dll)?;
                return Ok(o);
            }
            Err(e) => return Err(e),
        }
    }
    tracing::info!(target: "avatar", folder = %folder.display(), kept = %dir.display(), game_running = running, ready = ready(folder),
        "avatar_driver.kept");
    Ok(Outcome::Kept)
}

/// At Play, before the game starts: the kept build into the folder when the folder's mark is not that build, or its DLL is not
/// `carried` (the DLL this Encore carries; None: the kept one). A build new to the folder chooses the avatar; a DLL-only change keeps
/// the player's choice and says nothing (None). None also when nothing is kept, the folder is not set up for it yet or has it already.
pub fn install_kept(folder: &Path, cache_dir: &Path, pinned: &str, carried: Option<&[u8]>) -> Result<Option<Outcome>, String> {
    let dir = kept_dir(cache_dir);
    let old = old_pending_dir(cache_dir);
    if !dir.exists() && old.join("package").join("mod.json").is_file() {
        std::fs::rename(&old, &dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    if !dir.join(DLL).is_file() || !dir.join("package").join("mod.json").is_file() || !ready(folder) || install::game_running(folder) {
        return Ok(None);
    }
    let dll = match carried {
        Some(d) => d.to_vec(),
        None => std::fs::read(dir.join(DLL)).map_err(|e| format!("{}: {e}", dir.join(DLL).display()))?,
    };
    let id = kept_id(&dir)?;
    let mark = mark_of(folder);
    let same_build = mark.as_ref().is_some_and(|(b, _)| *b == id);
    if same_build && mark.as_ref().is_some_and(|(_, d)| d.eq_ignore_ascii_case(&sha256_bytes(&dll))) {
        return Ok(None);
    }
    let built = Built::from_dir(&dir.join("package"))?;
    let r = put_in(folder, &built, &dll, pinned, !same_build)?;
    set_mark(folder, &id, &dll)?;
    Ok(if same_build { None } else { Some(r) })
}

/// Whether a driver is kept.
pub fn kept(cache_dir: &Path) -> bool {
    kept_dir(cache_dir).join(DLL).is_file() || old_pending_dir(cache_dir).join(DLL).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn azimuth(dir: &Path, eo: &[u8], dat: Option<&[u8]>) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir.join("mods").join("Forza Horizon 2")).unwrap();
        std::fs::create_dir_all(dir.join("fh2-mods")).unwrap();
        std::fs::write(dir.join("winmm.dll"), eo).unwrap();
        std::fs::write(dir.join("mods").join("Forza Horizon 2").join("loadorder.txt"), "Body Type Two\r\n").unwrap();
        if let Some(d) = dat {
            std::fs::write(dir.join(install::DAT), d).unwrap();
        }
    }

    fn dat(version: u32, player_character: u32) -> Vec<u8> {
        let mut d = b"FHD2".to_vec();
        d.extend_from_slice(&version.to_le_bytes());
        for i in 0..42u32 {
            d.extend_from_slice(&(if i == 37 { player_character } else { i }).to_le_bytes());
        }
        d
    }

    fn built() -> Built {
        let mut files = BTreeMap::new();
        files.insert("mod.json".to_string(), encore_fh2_driver::package::manifest_json().into_bytes());
        files.insert("database.json".to_string(), encore_fh2_driver::package::database_json(13).into_bytes());
        files.insert("media/drivers/Avatar.zip".to_string(), b"PK\x05\x06".to_vec());
        Built {
            files,
            cars: "driver Avatar\n".into(),
            rig: "rig s\nend\n".into(),
            table: encore_fh2_driver::cars::CarTable {
                rows: Vec::new(),
                sets: Default::default(),
            },
            textures: 0,
        }
    }

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("encore-avatar-driver-{name}-{}", std::process::id()))
    }

    #[test]
    fn the_avatar_is_chosen_only_with_the_pinned_extra_options_and_its_options_file() {
        let (az, cache) = (tmp("guard"), tmp("guard-cache"));
        let eo = b"MZ the pinned Extra Options";
        let pin = sha256_bytes(eo);
        // the pinned build, its options file at version 21: chosen, nothing else in the file changes
        azimuth(&az, eo, Some(&dat(21, 12)));
        assert_eq!(put(&az, &cache, &built(), b"MZ dll", false, &pin).unwrap(), Outcome::Selected(13));
        assert_eq!(std::fs::read(az.join(install::DAT)).unwrap(), dat(21, 13));
        // another Extra Options: in the list, the options file as it was
        azimuth(&az, b"MZ another Extra Options", Some(&dat(21, 12)));
        assert_eq!(put(&az, &cache, &built(), b"MZ dll", false, &pin).unwrap(), Outcome::Listed(13));
        assert_eq!(std::fs::read(az.join(install::DAT)).unwrap(), dat(21, 12));
        assert!(az.join("fh2-mods").join(DLL).is_file());
        // the pinned build with an options file of another version: in the list, the file as it was
        azimuth(&az, eo, Some(&dat(20, 12)));
        assert_eq!(put(&az, &cache, &built(), b"MZ dll", false, &pin).unwrap(), Outcome::Listed(13));
        assert_eq!(std::fs::read(az.join(install::DAT)).unwrap(), dat(20, 12));
        // the pinned build that has not written its options yet: chosen, the file made with its defaults
        azimuth(&az, eo, None);
        assert_eq!(put(&az, &cache, &built(), b"MZ dll", false, &pin).unwrap(), Outcome::Selected(13));
        assert_eq!(install::selected(&az).unwrap(), Some(13));
        let _ = std::fs::remove_dir_all(&az);
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn a_driver_made_while_the_game_runs_goes_in_at_the_next_play() {
        let (az, cache) = (tmp("pending"), tmp("pending-cache"));
        let eo = b"MZ the pinned Extra Options";
        let pin = sha256_bytes(eo);
        azimuth(&az, eo, Some(&dat(21, 0)));
        let before = std::fs::read(az.join("mods").join("Forza Horizon 2").join("loadorder.txt")).unwrap();
        assert_eq!(put(&az, &cache, &built(), b"MZ dll", true, &pin).unwrap(), Outcome::Kept);
        // nothing in the folder while the game runs
        assert!(!az.join("mods").join("Forza Horizon 2").join("Avatar Driver").exists());
        assert!(!az.join("fh2-mods").join(DLL).exists());
        assert_eq!(
            std::fs::read(az.join("mods").join("Forza Horizon 2").join("loadorder.txt")).unwrap(),
            before
        );
        assert_eq!(std::fs::read(az.join(install::DAT)).unwrap(), dat(21, 0));
        assert!(kept(&cache));
        // Play: in, chosen, the build kept for other folders; a second Play has nothing to do
        assert_eq!(install_kept(&az, &cache, &pin, None).unwrap(), Some(Outcome::Selected(13)));
        assert_eq!(std::fs::read(az.join("fh2-mods").join(DLL)).unwrap(), b"MZ dll");
        assert_eq!(
            std::fs::read_to_string(az.join("fh2-mods").join("AvatarDriver.rig")).unwrap(),
            "rig s\nend\n"
        );
        assert!(
            az.join("mods")
                .join("Forza Horizon 2")
                .join("Avatar Driver")
                .join("media")
                .join("drivers")
                .join("Avatar.zip")
                .is_file()
        );
        assert!(!az.join("mods").join("Forza Horizon 2").join("Avatar Driver").join(DLL).exists());
        assert!(kept(&cache));
        assert_eq!(install_kept(&az, &cache, &pin, None).unwrap(), None);
        // a folder not set up yet (no Extra Options): kept, and still kept after a Play that could not set it up
        let bare = tmp("pending-bare");
        let _ = std::fs::remove_dir_all(&bare);
        std::fs::create_dir_all(&bare).unwrap();
        assert_eq!(put(&bare, &cache, &built(), b"MZ dll", false, &pin).unwrap(), Outcome::Kept);
        assert_eq!(install_kept(&bare, &cache, &pin, None).unwrap(), None);
        assert!(kept(&cache));
        for d in [&az, &cache, &bare] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// The user (2026-11-20): Encore pointed at another Azimuth folder, the avatar went into the old one only. The kept build goes into
    /// any folder that does not have it at Play, chosen there once; the player's own choice in a folder that has it stays; a newer DLL
    /// replaces an older one quietly.
    #[test]
    fn the_kept_driver_follows_the_player_to_another_azimuth_folder() {
        let (a, b, cache) = (tmp("follow-a"), tmp("follow-b"), tmp("follow-cache"));
        let eo = b"MZ the pinned Extra Options";
        let pin = sha256_bytes(eo);
        azimuth(&a, eo, Some(&dat(21, 12)));
        azimuth(&b, eo, Some(&dat(21, 12)));
        // saved with folder A chosen: in A, chosen there, kept
        assert_eq!(put(&a, &cache, &built(), b"MZ dll 1", false, &pin).unwrap(), Outcome::Selected(13));
        assert!(kept(&cache) && mark_of(&a).is_some());
        assert_eq!(install_kept(&a, &cache, &pin, None).unwrap(), None, "A has this build");
        // folder B chosen since: its first Play puts the driver in and chooses it, the next Play does nothing
        assert!(!b.join("fh2-mods").join(DLL).exists());
        assert_eq!(install_kept(&b, &cache, &pin, None).unwrap(), Some(Outcome::Selected(13)));
        assert_eq!(std::fs::read(b.join("fh2-mods").join(DLL)).unwrap(), b"MZ dll 1");
        assert_eq!(install::selected(&b).unwrap(), Some(13));
        assert_eq!(install_kept(&b, &cache, &pin, None).unwrap(), None);
        // the player picks another driver in Extra Options: Play leaves that choice alone
        std::fs::write(b.join(install::DAT), dat(21, 12)).unwrap();
        assert_eq!(install_kept(&b, &cache, &pin, None).unwrap(), None);
        assert_eq!(std::fs::read(b.join(install::DAT)).unwrap(), dat(21, 12));
        // a newer Encore carries another DLL: it replaces the old one, the choice stays and nothing is said
        assert_eq!(install_kept(&b, &cache, &pin, Some(b"MZ dll 2")).unwrap(), None);
        assert_eq!(std::fs::read(b.join("fh2-mods").join(DLL)).unwrap(), b"MZ dll 2");
        assert_eq!(std::fs::read(b.join(install::DAT)).unwrap(), dat(21, 12));
        assert_eq!(install_kept(&b, &cache, &pin, Some(b"MZ dll 2")).unwrap(), None);
        // a new save (another build): chosen again in a folder that had the old one
        let mut newer = built();
        newer.rig = "rig s\nseat 1\nend\n".into();
        assert_eq!(put(&a, &cache, &newer, b"MZ dll 2", true, &pin).unwrap(), Outcome::Kept);
        assert_eq!(install_kept(&b, &cache, &pin, Some(b"MZ dll 2")).unwrap(), Some(Outcome::Selected(13)));
        assert_eq!(
            std::fs::read_to_string(b.join("fh2-mods").join("AvatarDriver.rig")).unwrap(),
            "rig s\nseat 1\nend\n"
        );
        for d in [&a, &b, &cache] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// 2.1.0 and 2.1.1 kept a driver made while the game ran under `pending`: it is taken over as the kept build.
    #[test]
    fn a_driver_kept_by_2_1_1_is_taken_over() {
        let (az, cache) = (tmp("old-pending"), tmp("old-pending-cache"));
        let eo = b"MZ the pinned Extra Options";
        let pin = sha256_bytes(eo);
        azimuth(&az, eo, Some(&dat(21, 12)));
        let old = old_pending_dir(&cache);
        encore_fh2_driver::package::write_dir(&built(), &old.join("package")).unwrap();
        std::fs::write(old.join(DLL), b"MZ dll").unwrap();
        assert!(kept(&cache));
        assert_eq!(install_kept(&az, &cache, &pin, None).unwrap(), Some(Outcome::Selected(13)));
        assert!(!old.exists() && kept_dir(&cache).join(BUILD_ID).is_file());
        assert_eq!(install_kept(&az, &cache, &pin, None).unwrap(), None);
        for d in [&az, &cache] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn the_carried_dll_is_beside_the_app_or_in_the_appimages_lib() {
        let root = tmp("carried");
        let win = root.join("versions").join("2.1.0");
        std::fs::create_dir_all(&win).unwrap();
        assert_eq!(carried_dll_beside(&win), None);
        std::fs::write(win.join(DLL), b"MZ").unwrap();
        assert_eq!(carried_dll_beside(&win), Some(win.join(DLL)));
        let bin = root.join("usr").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(root.join("usr").join("lib").join("encore")).unwrap();
        std::fs::write(root.join("usr").join("lib").join("encore").join(DLL), b"MZ").unwrap();
        assert!(carried_dll_beside(&bin).is_some());
        let _ = std::fs::remove_dir_all(&root);
    }
}

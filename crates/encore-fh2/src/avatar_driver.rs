//! The player's avatar as their Forza Horizon 2 driver, where Encore meets encore-fh2-driver: AvatarDriver.dll as Encore carries it,
//! the guard on Extra Options' options file, and the built package kept for the next Play when the game runs.
//!
//! Save and Exit in the avatar editor builds the package (encore-launcher driver.rs) and hands it to [`put`]: into the Azimuth folder
//! at once (mods\Forza Horizon 2\Avatar Driver, fh2-mods\AvatarDriver.dll and its lists), or, while that folder's game runs or before
//! Play has set Extra Options and the FH2 Mod Platform up there, kept under the cache (`avatar-driver\pending`) and put in by
//! [`install_pending`] when Play next starts the game. The avatar is chosen as Extra Options' Player Character only when the folder's
//! Extra Options is the pinned 0.6.1 (winmm.dll's SHA-256) and its options file is the version encore-fh2-driver reads (or not written
//! yet); otherwise the driver is in the Player Character list for the player to pick.

use std::path::{Path, PathBuf};

use encore_core::download::{sha256_bytes, sha256_file};
use encore_fh2_driver::install;
use encore_fh2_driver::package::Built;

pub const DLL: &str = "AvatarDriver.dll";
/// `ENCORE_AVATAR_DRIVER_DLL=<path>`: the DLL to install instead of the one Encore carries (a cargo build carries none).
pub const DLL_ENV: &str = "ENCORE_AVATAR_DRIVER_DLL";
/// The kept package, under the cache folder.
const PENDING: &str = "avatar-driver";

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

/// The folder the kept driver waits in: `package\` as encore-fh2-driver writes a build, and the DLL beside it.
pub fn pending_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join(PENDING).join("pending")
}

/// Whether the folder can take the package now: Extra Options (winmm.dll and its mods folder) and the FH2 Mod Platform's fh2-mods.
fn ready(folder: &Path) -> bool {
    folder.join("winmm.dll").is_file() && folder.join("mods").join("Forza Horizon 2").is_dir() && folder.join("fh2-mods").is_dir()
}

fn put_in(folder: &Path, built: &Built, dll: &[u8], pinned: &str) -> Result<Outcome, String> {
    let select = may_select(folder, pinned);
    let r = install::install(folder, built, dll, select)?;
    tracing::info!(target: "avatar", folder = %folder.display(), id = r.id, selected = r.selected, dll_sha256 = %sha256_bytes(dll),
        why = if select { "Extra Options is the pinned build" } else { "Extra Options or its options file is not the pinned build's" },
        "avatar_driver.installed");
    Ok(if r.selected { Outcome::Selected(r.id) } else { Outcome::Listed(r.id) })
}

/// The driver kept: written beside the kept folder and swapped in whole, so a stop half way leaves the older one (or none).
fn keep(cache_dir: &Path, built: &Built, dll: &[u8]) -> Result<PathBuf, String> {
    let dir = pending_dir(cache_dir);
    let part = dir.with_extension("part");
    let _ = std::fs::remove_dir_all(&part);
    encore_fh2_driver::package::write_dir(built, &part.join("package"))?;
    std::fs::write(part.join(DLL), dll).map_err(|e| format!("{}: {e}", part.join(DLL).display()))?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::rename(&part, &dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// A built driver into the FH2 Azimuth folder, or kept for the next Play when the game runs there (`game_running`, or azimuth.exe
/// from that folder seen now) or the folder is not set up for it yet. A newer build replaces a kept one.
pub fn put(folder: &Path, cache_dir: &Path, built: &Built, dll: &[u8], game_running: bool, pinned: &str) -> Result<Outcome, String> {
    let running = game_running || install::game_running(folder);
    if !running && ready(folder) {
        match put_in(folder, built, dll, pinned) {
            // the game started between the look and the install, which writes nothing then
            Err(_) if install::game_running(folder) => {}
            r => {
                let _ = std::fs::remove_dir_all(pending_dir(cache_dir));
                return r;
            }
        }
    }
    let dir = keep(cache_dir, built, dll)?;
    tracing::info!(target: "avatar", folder = %folder.display(), kept = %dir.display(), game_running = running, ready = ready(folder),
        "avatar_driver.kept");
    Ok(Outcome::Kept)
}

/// At Play, before the game starts: the kept driver into the folder and the kept copy removed. None: nothing kept, or the folder is
/// still not set up for it (it stays kept).
pub fn install_pending(folder: &Path, cache_dir: &Path, pinned: &str) -> Result<Option<Outcome>, String> {
    let dir = pending_dir(cache_dir);
    if !dir.join(DLL).is_file() || !dir.join("package").join("mod.json").is_file() || !ready(folder) {
        return Ok(None);
    }
    let built = Built::from_dir(&dir.join("package"))?;
    let dll = std::fs::read(dir.join(DLL)).map_err(|e| format!("{}: {e}", dir.join(DLL).display()))?;
    let r = put_in(folder, &built, &dll, pinned)?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(Some(r))
}

/// Whether a driver is kept for the next Play.
pub fn pending(cache_dir: &Path) -> bool {
    pending_dir(cache_dir).join(DLL).is_file()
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
        assert!(pending(&cache));
        // Play: in, chosen, the kept copy gone; a second Play has nothing to do
        assert_eq!(install_pending(&az, &cache, &pin).unwrap(), Some(Outcome::Selected(13)));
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
        assert!(!pending_dir(&cache).exists());
        assert_eq!(install_pending(&az, &cache, &pin).unwrap(), None);
        // a folder not set up yet (no Extra Options): kept, and still kept after a Play that could not set it up
        let bare = tmp("pending-bare");
        let _ = std::fs::remove_dir_all(&bare);
        std::fs::create_dir_all(&bare).unwrap();
        assert_eq!(put(&bare, &cache, &built(), b"MZ dll", false, &pin).unwrap(), Outcome::Kept);
        assert_eq!(install_pending(&bare, &cache, &pin).unwrap(), None);
        assert!(pending(&cache));
        for d in [&az, &cache, &bare] {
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

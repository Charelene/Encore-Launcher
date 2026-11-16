//! FH3's save profile under the account's id. The shim gives the game the account's Xbox user id, and the game keeps its profile in a
//! container named after it (`saves/player-1/User_<HEX>`). Plain Azimuth plays as 0x0009000000000000, so a player who played FH3 under
//! Azimuth before has their campaign in `User_9000000000000`: the first Play with an account copies that profile to the account's name,
//! once, with encore-core's verified copy. FH3 keeps its progress in `ProfileData` (FH2's file is `BinarySaveState`).
//! After that the FH3MP server holds the saves (fh3mp-cloud): an account whose cloud copy is empty uploads this profile as its first state.

use std::path::{Path, PathBuf};

use encore_core::saves::{self, SaveError};

use crate::TITLE_DIR;

/// Plain Azimuth's own profile.
pub const AZIMUTH_PROFILE: &str = "User_9000000000000";

pub fn saves_dir(folder: &Path) -> PathBuf {
    folder.join("data").join("titles").join(TITLE_DIR).join("saves").join("player-1")
}

pub fn profile_name(xuid: u64) -> String {
    format!("User_{xuid:X}")
}

/// The newest revision of a profile holds the game's profile data.
pub fn has_profile(profile: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(profile.join("revisions")) else {
        return false;
    };
    let newest = rd
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.len() == 16 && n.chars().all(|c| c.is_ascii_hexdigit()))
        })
        .max_by_key(|e| e.file_name());
    newest.is_some_and(|r| r.path().join("data").join("ProfileData").is_file())
}

/// Gives the account its profile when it has none: the one the folder played as before (`previous`, the ini's old xuid=) or plain
/// Azimuth's. -> what was done ("" for nothing). A failed copy is an error: Play stops rather than starting an empty profile.
pub fn adopt(folder: &Path, xuid: u64, previous: Option<u64>) -> Result<String, SaveError> {
    adopt_with(folder, xuid, previous, &saves::copy_profile)
}

pub fn adopt_with(
    folder: &Path,
    xuid: u64,
    previous: Option<u64>,
    copier: &dyn Fn(&Path, &Path) -> Result<PathBuf, SaveError>,
) -> Result<String, SaveError> {
    let dir = saves_dir(folder);
    let target = dir.join(profile_name(xuid));
    if target.exists() {
        return Ok(String::new());
    }
    let sources = previous
        .filter(|p| *p != xuid)
        .map(profile_name)
        .into_iter()
        .chain(std::iter::once(AZIMUTH_PROFILE.to_string()));
    for name in sources {
        let src = dir.join(&name);
        if has_profile(&src) {
            copier(&src, &target)?;
            return Ok(format!("copied your profile {name} to {}", profile_name(xuid)));
        }
    }
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn profile(dir: &Path, name: &str, with_data: bool) {
        let r = dir.join(name).join("revisions").join("00000000000005aa").join("data");
        std::fs::create_dir_all(&r).unwrap();
        if with_data {
            std::fs::write(r.join("ProfileData"), b"x").unwrap();
        }
    }

    #[test]
    fn the_old_profile_is_copied_once() {
        let f = std::env::temp_dir().join(format!("encore-fh3-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        let dir = saves_dir(&f);
        let calls = RefCell::new(Vec::new());
        let copier = |s: &Path, t: &Path| -> Result<PathBuf, SaveError> {
            calls
                .borrow_mut()
                .push((s.file_name().unwrap().to_owned(), t.file_name().unwrap().to_owned()));
            Ok(t.to_path_buf())
        };
        assert_eq!(adopt_with(&f, 0x900004a770bbf, None, &copier).unwrap(), "", "nothing to copy");
        profile(&dir, AZIMUTH_PROFILE, false);
        assert_eq!(
            adopt_with(&f, 0x900004a770bbf, None, &copier).unwrap(),
            "",
            "an empty profile is not copied"
        );
        profile(&dir, AZIMUTH_PROFILE, true);
        profile(&dir, "User_9000000000002", true);
        let did = adopt_with(&f, 0x900004a770bbf, Some(0x9000000000002), &copier).unwrap();
        assert!(did.contains("User_9000000000002"), "{did}");
        assert_eq!(calls.borrow()[0].1, "User_900004A770BBF");
        profile(&dir, "User_900004A770BBF", true);
        assert_eq!(
            adopt_with(&f, 0x900004a770bbf, None, &copier).unwrap(),
            "",
            "the account's own profile is never replaced"
        );
        assert_eq!(calls.borrow().len(), 1);
        let _ = std::fs::remove_dir_all(&f);
    }
}

//! Game saves in an Azimuth folder (launcher/fh2mp_launcher/saves.py and the save half of azimuth.py). Azimuth keeps saves per Xbox user id:
//! `data/titles/<TITLE>/saves/player-N/User_<HEX>` (0.9.7 and older: `data/saves/player-N/User_<HEX>`, moved by 0.9.10, which keeps the old
//! folder as `data/saves-backup-<time>`). Plain Azimuth uses one fixed id and an account has its own, so a new account would open an empty
//! profile and the player's campaign would look lost: `adopt_saves` copies the progress over.
//!
//! Whole-profile copies only, backed up and verified before anything is replaced; a failed copy never falls through to starting an empty
//! profile.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::download::sha256_file;

/// Plain Azimuth's own profile.
pub const LEGACY_SAVE_DIR: &str = "User_9000000000000";
/// BinarySaveState of the newest revision: 4 bytes in a profile that only saw the prologue, ~110 KB with progress.
pub const PROGRESS_MIN_BYTES: u64 = 1024;
/// Where a copy keeps its backups: beside the profile it replaces (`player-N/fh2mp-save-backups/<when>/source`, `/destination`).
pub const BACKUPS_DIR: &str = "fh2mp-save-backups";

/// A save could not be copied or read. `permission`: an administrator could do it (the player is offered that).
#[derive(Debug)]
pub struct SaveError {
    pub source: String,
    pub target: String,
    pub cause: String,
    pub permission: bool,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Could not copy your save. The game has not been started.\n{}\n→ {}\n{}",
            self.source, self.target, self.cause
        )
    }
}

impl std::error::Error for SaveError {}

fn io_err(source: &Path, target: &Path, e: std::io::Error) -> SaveError {
    SaveError {
        source: source.display().to_string(),
        target: target.display().to_string(),
        permission: e.kind() == std::io::ErrorKind::PermissionDenied,
        cause: e.to_string(),
    }
}

fn other(msg: impl Into<String>) -> std::io::Error {
    std::io::Error::other(msg.into())
}

fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            m.file_type().is_symlink() || m.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT: junctions too
        }
        #[cfg(not(windows))]
        {
            m.file_type().is_symlink()
        }
    })
}

/// relative path -> sha256 (files) or None (folders). Links are refused: a save folder never has one.
fn manifest(root: &Path) -> std::io::Result<BTreeMap<String, Option<String>>> {
    fn visit(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<String>>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            if is_link(&p) {
                return Err(other(format!("Save folders cannot contain links: {}", p.display())));
            }
            let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                out.insert(rel, None);
                visit(root, &p, out)?;
            } else if p.is_file() {
                out.insert(rel, Some(sha256_file(&p)?));
            } else {
                return Err(other(format!("Unsupported save entry: {}", p.display())));
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    visit(root, root, &mut out)?;
    Ok(out)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let p = e?.path();
        let dest = to.join(p.file_name().expect("entry name"));
        if p.is_dir() {
            copy_tree(&p, &dest)?;
        } else {
            std::fs::copy(&p, &dest)?;
        }
    }
    Ok(())
}

fn verified_copy(source: &Path, target: &Path) -> std::io::Result<()> {
    let before = manifest(source)?;
    copy_tree(source, target)?;
    if before != manifest(target)? || before != manifest(source)? {
        return Err(other(
            "Save verification failed, or the save changed during copying. Close Azimuth and try again.",
        ));
    }
    Ok(())
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

fn fresh_dir(parent: &Path, prefix: &str) -> std::io::Result<PathBuf> {
    for n in 0..1000 {
        let d = parent.join(format!("{prefix}{}{}", stamp(), if n == 0 { String::new() } else { format!("-{n}") }));
        match std::fs::create_dir(&d) {
            Ok(()) => return Ok(d),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(other("no free backup folder name"))
}

fn is_profile_name(n: &str) -> bool {
    n.strip_prefix("User_")
        .is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Copies the profile `source` to `target` (a `User_<HEX>` folder): both are backed up first into `fh2mp-save-backups` next to the target,
/// the copy is staged and verified, an existing target is kept as `<name>.fresh-<backup>`, and a failed install rolls back. The source
/// stays as it is. -> the backup folder.
pub fn copy_profile(source: &Path, target: &Path) -> Result<PathBuf, SaveError> {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let (source, target) = (abs(source), abs(target));
    let mut stage: Option<PathBuf> = None;
    let result = (|| -> std::io::Result<PathBuf> {
        if !target.file_name().and_then(|n| n.to_str()).is_some_and(is_profile_name) {
            return Err(other("Choose a User_<HEX> destination profile."));
        }
        for path in [&source, &target] {
            for p in path.ancestors() {
                if is_link(p) {
                    return Err(other(format!("Save paths cannot contain links: {}", p.display())));
                }
            }
        }
        if source == target || target.starts_with(&source) || source.starts_with(&target) {
            return Err(other("Choose separate source and destination profiles."));
        }
        let revs = source.join("revisions");
        if !revs.is_dir() || !manifest(&revs)?.values().any(Option::is_some) {
            return Err(other("Choose a profile folder containing save revisions."));
        }
        let parent = target.parent().expect("a profile has a parent");
        std::fs::create_dir_all(parent)?;
        let backups = parent.join(BACKUPS_DIR);
        if is_link(&backups) {
            return Err(other("The save backup directory cannot be a link."));
        }
        std::fs::create_dir_all(&backups)?;
        let backup = fresh_dir(&backups, "")?;
        verified_copy(&source, &backup.join("source"))?;
        let existed = target.exists();
        let original = if existed { Some(manifest(&target)?) } else { None };
        if existed {
            verified_copy(&target, &backup.join("destination"))?;
        }
        let st = fresh_dir(parent, &format!("{}.adopting-", target.file_name().unwrap().to_string_lossy()))?;
        stage = Some(st.clone());
        verified_copy(&source, &st.join("profile"))?;
        if manifest(&backup.join("source"))? != manifest(&st.join("profile"))? {
            return Err(other("The source changed after backup. Close Azimuth and try again."));
        }
        if existed && original.as_ref() != Some(&manifest(&target)?) {
            return Err(other("The destination changed during backup. Close Azimuth and try again."));
        }
        let mut retained = None;
        if existed {
            let r = target.with_file_name(format!(
                "{}.fresh-{}",
                target.file_name().unwrap().to_string_lossy(),
                backup.file_name().unwrap().to_string_lossy()
            ));
            std::fs::rename(&target, &r)?;
            retained = Some(r);
        }
        if let Err(e) = std::fs::rename(st.join("profile"), &target) {
            if let Some(r) = retained {
                let _ = std::fs::rename(r, &target);
            }
            return Err(e);
        }
        Ok(backup)
    })();
    if let Some(st) = stage {
        let _ = std::fs::remove_dir_all(st);
    }
    result.map_err(|e| io_err(&source, &target, e))
}

// ---------------------------------------------------------------- adopting progress

fn listdir(path: &Path) -> std::io::Result<Vec<String>> {
    match std::fs::read_dir(path) {
        Ok(rd) => Ok(rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]), // absent saves are normal; unreadable ones must stop Play
        Err(e) => Err(e),
    }
}

fn newest_revision(profile: &Path) -> std::io::Result<Option<PathBuf>> {
    let revs = listdir(&profile.join("revisions"))?;
    Ok(revs
        .into_iter()
        .filter_map(|r| u64::from_str_radix(&r, 16).ok().map(|n| (n, r)))
        .max_by_key(|(n, _)| *n)
        .map(|(_, r)| profile.join("revisions").join(r)))
}

/// The profile holds a real save (not just the empty one the game makes before the prologue).
pub fn has_progress(profile: &Path) -> std::io::Result<bool> {
    Ok(newest_revision(profile)?
        .is_some_and(|r| std::fs::metadata(r.join("data").join("BinarySaveState")).is_ok_and(|m| m.len() >= PROGRESS_MIN_BYTES)))
}

/// When the profile last saved: its newest revision's save state, else the folder.
pub fn saved_at(profile: &Path) -> std::time::SystemTime {
    let p = newest_revision(profile)
        .ok()
        .flatten()
        .map(|r| r.join("data").join("BinarySaveState"))
        .unwrap_or_else(|| profile.to_path_buf());
    std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH)
}

/// The `player-N` folders of an Azimuth folder in every layout: the title's, 0.9.7's, and the old ones 0.9.10 kept as
/// `saves-backup-<time>`.
fn player_dirs(folder: &Path, title_dir: &str) -> std::io::Result<Vec<PathBuf>> {
    let data = folder.join("data");
    let mut bases = vec![data.join("titles").join(title_dir).join("saves"), data.join("saves")];
    bases.extend(
        listdir(&data)?
            .into_iter()
            .filter(|n| n.starts_with("saves-backup-"))
            .map(|n| data.join(n)),
    );
    let mut out = Vec::new();
    for base in bases {
        let mut players = listdir(&base)?;
        players.sort();
        out.extend(players.into_iter().filter(|p| p.starts_with("player-")).map(|p| base.join(p)));
    }
    Ok(out)
}

/// Every profile folder (User_<HEX>, not our .fresh-* / .adopting copies) in an Azimuth folder, in any of the layouts. `title_dir` is
/// the title id upper case (`1A96545B`).
pub fn save_profiles(folder: &Path, title_dir: &str) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for pdir in player_dirs(folder, title_dir)? {
        for n in listdir(&pdir)? {
            if is_profile_name(&n) && pdir.join(&n).is_dir() {
                out.push(pdir.join(n));
            }
        }
    }
    Ok(out)
}

/// A profile Azimuth 0.9.10 kept when it moved the saves (`data/saves-backup-<time>/player-N/User_<HEX>`), not one the game plays.
pub fn kept_by_azimuth(profile: &Path) -> bool {
    profile
        .ancestors()
        .nth(2)
        .and_then(Path::file_name)
        .is_some_and(|n| n.to_string_lossy().starts_with("saves-backup-"))
}

/// The folder holds what `copy_profile` copies: a file among its revisions.
pub fn holds_save(profile: &Path) -> bool {
    fn any_file(dir: &Path) -> bool {
        std::fs::read_dir(dir).is_ok_and(|rd| {
            rd.flatten().any(|e| {
                let p = e.path();
                if p.is_dir() { any_file(&p) } else { p.is_file() }
            })
        })
    }
    any_file(&profile.join("revisions"))
}

/// One half of a copy's backup (`copy_profile`): the save that was copied (`source`), or the one the copy replaced (`destination`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    /// When the copy was made: the backup's folder name (`20261119-013000`; the FH2MP launcher's has more after it).
    pub when: String,
    /// The half that holds the save the copy replaced.
    pub replaced: bool,
}

/// Every copy's backup in an Azimuth folder, in each `player-N` folder `save_profiles` reads, newest first, the copied save before the
/// one it replaced. A backups folder that is a link is passed over, as `copy_profile` refuses one.
pub fn save_backups(folder: &Path, title_dir: &str) -> std::io::Result<Vec<Backup>> {
    let mut out = Vec::new();
    for pdir in player_dirs(folder, title_dir)? {
        let base = pdir.join(BACKUPS_DIR);
        if is_link(&base) {
            continue;
        }
        let mut copies = listdir(&base)?;
        copies.sort();
        for when in copies {
            for (half, replaced) in [("source", false), ("destination", true)] {
                let p = base.join(&when).join(half);
                if p.is_dir() && !is_link(&p) {
                    out.push(Backup {
                        path: p,
                        when: when.clone(),
                        replaced,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| b.when.cmp(&a.when).then(a.replaced.cmp(&b.replaced)));
    Ok(out)
}

pub fn account_save_path(folder: &Path, title_dir: &str, xuid: u64) -> PathBuf {
    folder
        .join("data")
        .join("titles")
        .join(title_dir)
        .join("saves")
        .join("player-1")
        .join(format!("User_{xuid:X}"))
}

fn needs_adoption(profile: &Path) -> std::io::Result<bool> {
    if has_progress(profile)? {
        return Ok(false);
    }
    // an unknown layout may hold valuable data: only a recognised empty profile is replaced by itself
    let rev = newest_revision(profile)?;
    if !listdir(profile)?.is_empty() && rev.is_none_or(|r| !r.join("data").join("BinarySaveState").is_file()) {
        return Ok(false);
    }
    Ok(true)
}

/// The save to adopt for account `xuid`: this Azimuth folder first, then the player's other ones; in each, the account's own profile wins,
/// then plain Azimuth's, then the most recently saved.
pub fn find_progress(folder: &Path, title_dir: &str, xuid: u64, others: &[PathBuf]) -> std::io::Result<Option<PathBuf>> {
    let mine = format!("User_{xuid:X}");
    for f in std::iter::once(folder.to_path_buf()).chain(others.iter().cloned()) {
        let mut cands = Vec::new();
        for p in save_profiles(&f, title_dir)? {
            if has_progress(&p)? {
                cands.push(p);
            }
        }
        if let Some(best) = cands.into_iter().max_by_key(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            (n == mine, n == LEGACY_SAVE_DIR, saved_at(p))
        }) {
            return Ok(Some(best));
        }
    }
    Ok(None)
}

/// Gives the account's profile the player's existing progress when it has none. A profile with progress is never touched. -> what was done
/// ("" for nothing). An unreadable save folder or a failed copy is an error: Play stops rather than starting an empty profile.
pub fn adopt_saves(
    folder: &Path,
    title_dir: &str,
    xuid: u64,
    others: &[PathBuf],
    copier: &dyn Fn(&Path, &Path) -> Result<PathBuf, SaveError>,
) -> Result<String, SaveError> {
    let scan = |e: std::io::Error| io_err(folder, Path::new(&format!("account {xuid:X}")), e);
    let target_name = format!("User_{xuid:X}");
    let base = folder.join("data").join("titles").join(title_dir).join("saves");
    let mut slots: Vec<PathBuf> = {
        let mut v = listdir(&base).map_err(scan)?;
        v.sort();
        v.into_iter().filter(|n| n.starts_with("player-")).map(|n| base.join(n)).collect()
    };
    if slots.is_empty() {
        slots.push(base.join("player-1"));
    }
    let mut todo = Vec::new();
    for s in slots {
        if needs_adoption(&s.join(&target_name)).map_err(scan)? {
            todo.push(s);
        }
    }
    if todo.is_empty() {
        return Ok(String::new());
    }
    let Some(src) = find_progress(folder, title_dir, xuid, others).map_err(scan)? else {
        return Ok(String::new());
    };
    let mut done = Vec::new();
    for pdir in todo {
        let target = pdir.join(&target_name);
        if std::fs::canonicalize(&src).ok() == std::fs::canonicalize(&target).ok() && target.exists() {
            continue;
        }
        copier(&src, &target)?;
        let inside = std::fs::canonicalize(&src)
            .ok()
            .zip(std::fs::canonicalize(folder).ok())
            .is_some_and(|(s, f)| s.starts_with(f));
        let from = if inside {
            String::new()
        } else {
            format!(" (from {})", src.parent().and_then(Path::parent).unwrap_or(&src).display())
        };
        done.push(format!(
            "{}{from} -> {target_name}",
            src.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    Ok(done.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "1A96545B";

    fn tmp(name: &str) -> PathBuf {
        // the real folder: macOS's is under /var, a link to /private/var, and save paths refuse links
        let base = if cfg!(unix) {
            std::env::temp_dir().canonicalize().unwrap()
        } else {
            std::env::temp_dir()
        };
        let d = base.join(format!("encore-saves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn profile(dir: &Path, bytes: usize) {
        let r = dir.join("revisions").join("1a").join("data");
        std::fs::create_dir_all(&r).unwrap();
        std::fs::write(r.join("BinarySaveState"), vec![7u8; bytes]).unwrap();
    }

    #[test]
    fn progress_is_adopted_from_plain_azimuths_profile_and_the_empty_one_is_kept() {
        let az = tmp("adopt");
        let legacy = az.join("data/titles").join(T).join("saves/player-1").join(LEGACY_SAVE_DIR);
        profile(&legacy, 110_000);
        let mine = account_save_path(&az, T, 0x9000_0d75_b980);
        profile(&mine, 4); // the game made an empty profile before the save was found
        let done = adopt_saves(&az, T, 0x9000_0d75_b980, &[], &copy_profile).unwrap();
        assert_eq!(done, format!("{LEGACY_SAVE_DIR} -> User_90000D75B980"));
        assert!(has_progress(&mine).unwrap());
        assert!(has_progress(&legacy).unwrap(), "the source stays");
        let kept: Vec<String> = listdir(mine.parent().unwrap()).unwrap();
        assert!(kept.iter().any(|n| n.starts_with("User_90000D75B980.fresh-")), "{kept:?}");
        assert!(kept.contains(&"fh2mp-save-backups".to_string()));
        // a profile with progress is never touched again
        assert_eq!(adopt_saves(&az, T, 0x9000_0d75_b980, &[], &copy_profile).unwrap(), "");
        std::fs::remove_dir_all(&az).ok();
    }

    /// Every file under `root` with its bytes (test_saves.py `profile_bytes`: the files themselves, not `manifest`).
    fn bytes(root: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut todo = vec![root.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else {
                    out.insert(p.strip_prefix(root).unwrap().display().to_string(), std::fs::read(&p).unwrap());
                }
            }
        }
        out
    }

    /// The save manager's sources beside the profiles (dialogs.py "Choose profile / backup folder": a backup's source or destination):
    /// each copy's two halves, newest copy first, the copied save before the one it replaced, in every layout's player folders, the
    /// FH2MP launcher's backups among them; another game's are not this game's. A backup's half copies back as any profile does
    /// (test_saves.py test_both_profiles_backed_up_and_can_be_restored).
    #[test]
    fn the_copies_backups_are_found_newest_first() {
        let az = tmp("backups");
        let slot = az.join("data/titles").join(T).join("saves/player-1");
        let (plain, mine) = (slot.join(LEGACY_SAVE_DIR), slot.join("User_123"));
        profile(&plain, 3000);
        profile(&mine, 2000);
        let before = bytes(&mine);
        let first = copy_profile(&plain, &mine).unwrap();
        let second = copy_profile(&plain, &mine).unwrap();
        let old = az.join("data/saves/player-1").join(BACKUPS_DIR).join("20250101-120000-k2j4f9");
        profile(&old.join("source"), 2000);
        profile(
            &az.join("data/titles/OTHER/saves/player-1")
                .join(BACKUPS_DIR)
                .join("29990101-000000/source"),
            2000,
        );
        let found = save_backups(&az, T).unwrap();
        let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
        let want = [
            (second.join("source"), name(&second), false),
            (second.join("destination"), name(&second), true),
            (first.join("source"), name(&first), false),
            (first.join("destination"), name(&first), true),
            (old.join("source"), "20250101-120000-k2j4f9".to_string(), false),
        ];
        let got: Vec<(PathBuf, String, bool)> = found.into_iter().map(|b| (b.path, b.when, b.replaced)).collect();
        assert_eq!(got, want);
        // what the first copy replaced goes back
        copy_profile(&first.join("destination"), &mine).unwrap();
        assert_eq!(bytes(&mine), before);
        assert!(save_profiles(&az, T).unwrap().iter().all(|p| !p.starts_with(slot.join(BACKUPS_DIR))));
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn a_save_is_a_file_among_the_revisions_and_azimuths_moved_profiles_are_its_own() {
        let az = tmp("holds");
        let p = az.join("data/saves-backup-20250301/player-1").join(LEGACY_SAVE_DIR);
        std::fs::create_dir_all(p.join("revisions/1a/data")).unwrap();
        assert!(!holds_save(&p), "folders alone");
        profile(&p, 4);
        assert!(holds_save(&p));
        assert!(kept_by_azimuth(&p));
        assert!(!kept_by_azimuth(&account_save_path(&az, T, 1)));
        assert_eq!(save_profiles(&az, T).unwrap(), [p]);
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn nothing_to_adopt_and_refusals() {
        let az = tmp("none");
        assert_eq!(adopt_saves(&az, T, 1, &[], &copy_profile).unwrap(), "");
        let src = az.join("User_1");
        std::fs::create_dir_all(&src).unwrap();
        assert!(copy_profile(&src, &az.join("User_2")).unwrap_err().cause.contains("save revisions"));
        profile(&src, 2000);
        assert!(copy_profile(&src, &az.join("NotAProfile")).unwrap_err().cause.contains("User_<HEX>"));
        assert!(copy_profile(&src, &src).is_err());
        std::fs::remove_dir_all(&az).ok();
    }
}

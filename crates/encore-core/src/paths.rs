//! Encore's own folders: settings, logs and the chat history in the config folder, downloads in the cache folder. `ENCORE_HOME` puts all of
//! it in one folder (tests, rigs). `dev` is the dev launcher (`--dev`), which never touches a player's own state.
//!
//! The account key is not here: it stays where the FH2MP launcher keeps it (keystore.rs), so every launcher of the account finds it.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The config folder: `%APPDATA%\Encore`, `~/Library/Application Support/Encore`, `$XDG_CONFIG_HOME/encore` (dev: `Encore-Dev`, `encore-dev`).
pub fn config_dir(dev: bool) -> PathBuf {
    if let Some(h) = std::env::var_os("ENCORE_HOME") {
        return PathBuf::from(h);
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home);
        base.join(if dev { "Encore-Dev" } else { "Encore" })
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Application Support").join(if dev { "Encore-Dev" } else { "Encore" })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"));
        base.join(if dev { "encore-dev" } else { "encore" })
    }
}

/// The data folder, for what is the player's to keep and no cache (the Azimuth folder Encore installs, with its saves and mods):
/// `%LOCALAPPDATA%\Encore`, `~/Library/Application Support/Encore`, `$XDG_DATA_HOME/encore` (dev: `Encore-Dev`, `encore-dev`);
/// `ENCORE_HOME` itself.
pub fn data_dir(dev: bool) -> PathBuf {
    if let Some(h) = std::env::var_os("ENCORE_HOME") {
        return PathBuf::from(h);
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(home);
        base.join(if dev { "Encore-Dev" } else { "Encore" })
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Application Support").join(if dev { "Encore-Dev" } else { "Encore" })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"));
        base.join(if dev { "encore-dev" } else { "encore" })
    }
}

/// Encore's own Proton prefix (Linux), with its data: `$XDG_DATA_HOME/encore/prefix` (`encore-dev`) for the config folder
/// `$XDG_CONFIG_HOME/encore`. Any other config folder (`ENCORE_HOME`, a test's) keeps it inside, as `<config>/prefix`.
pub fn own_prefix(config_dir: &Path) -> PathBuf {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"));
        if std::env::var_os("ENCORE_HOME").is_none()
            && config_dir.parent() == Some(config_home.as_path())
            && let Some(name) = config_dir.file_name()
        {
            let data = std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join(".local/share"));
            return data.join(name).join("prefix");
        }
    }
    config_dir.join("prefix")
}

/// The cache folder (downloads): `%LOCALAPPDATA%\Encore\cache`, `$XDG_CACHE_HOME/encore`; `<ENCORE_HOME>/cache`.
pub fn cache_dir(dev: bool) -> PathBuf {
    if let Some(h) = std::env::var_os("ENCORE_HOME") {
        return PathBuf::from(h).join("cache");
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(home);
        base.join(if dev { "Encore-Dev" } else { "Encore" }).join("cache")
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Caches").join(if dev { "Encore-Dev" } else { "Encore" })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".cache"));
        base.join(if dev { "encore-dev" } else { "encore" })
    }
}

/// Writes `data` to `path` through a temporary file and a rename, so a crash never leaves half a file. `mode` is the Unix permission of the
/// new file from its first byte (0o600 for anything private). `busy_ok`: on Windows a DLL that a running process has loaded cannot be replaced
/// ("Access is denied") but can be renamed, so the old file is renamed to `<path>.old<pid>` first and the new one takes its place; the running
/// game keeps its copy until it restarts. As `atomic_write` in launcher/fh2mp_launcher/paths.py.
pub fn atomic_write(path: &Path, data: &[u8], mode: u32, busy_ok: bool) -> io::Result<()> {
    // the process and a number of its own: two threads writing the same file (settings.json, a picture) each have their temporary one
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let pid = std::process::id();
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = suffixed(path, &format!(".tmp{pid}-{n}"));
    let result = (|| {
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(mode);
        }
        #[cfg(not(unix))]
        let _ = mode;
        let mut f = opts.open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        match fs::rename(&tmp, path) {
            Ok(()) => Ok(()),
            Err(e) if busy_ok && cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied && path.exists() => {
                let aside = suffixed(path, &format!(".old{pid}"));
                if aside.exists() {
                    fs::remove_file(&aside)?;
                }
                fs::rename(path, &aside)?;
                if let Err(e) = fs::rename(&tmp, path) {
                    if !path.exists() {
                        let _ = fs::rename(&aside, path);
                    }
                    return Err(e);
                }
                let _ = fs::remove_file(&aside); // still loaded: it goes with the next install
                Ok(())
            }
            Err(e) => Err(e),
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// `path` renamed to `path.<suffix>[-n]`, the first name nothing is at yet (an earlier one kept there stays). -> the new name.
pub fn move_aside(path: &Path, suffix: &str) -> io::Result<PathBuf> {
    let dest = free_name(&suffixed(path, &format!(".{suffix}")));
    fs::rename(path, &dest)?;
    Ok(dest)
}

/// `path`, or path-2, path-3, ...: the first name nothing is at yet.
pub fn free_name(path: &Path) -> PathBuf {
    let mut n = 1;
    let mut dest = path.to_path_buf();
    while fs::symlink_metadata(&dest).is_ok() {
        n += 1;
        dest = suffixed(path, &format!("-{n}"));
    }
    dest
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_writing_one_file_each_write_their_own_temporary_one() {
        // with one temporary name per process, one thread's rename took the file another was still writing (NotFound), or the file
        // ended as a mix of two writes
        let dir = std::env::temp_dir().join(format!("encore-paths-race-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        let payloads: Vec<Vec<u8>> = (0..8u8).map(|i| vec![b'a' + i; 64 * 1024]).collect();
        std::thread::scope(|s| {
            for data in &payloads {
                let p = &p;
                s.spawn(move || {
                    for _ in 0..25 {
                        if let Err(e) = atomic_write(p, data, 0o600, false) {
                            // Windows can refuse a rename onto a file another rename is replacing that moment; a temporary file of
                            // its own never goes missing
                            assert_ne!(e.kind(), io::ErrorKind::NotFound, "{e}");
                        }
                    }
                });
            }
        });
        let got = fs::read(&p).unwrap();
        assert!(payloads.contains(&got), "one write whole");
        let names: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("settings.json")]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("encore-paths-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        atomic_write(&p, b"one", 0o600, false).unwrap();
        atomic_write(&p, b"two", 0o600, false).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
        let names: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("settings.json")]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn encore_home_holds_everything() {
        // SAFETY: tests in this crate that read ENCORE_HOME run in this function only.
        unsafe { std::env::set_var("ENCORE_HOME", "/tmp/encore-home") };
        assert_eq!(config_dir(false), PathBuf::from("/tmp/encore-home"));
        assert_eq!(cache_dir(true), PathBuf::from("/tmp/encore-home").join("cache"));
        assert_eq!(own_prefix(&config_dir(false)), PathBuf::from("/tmp/encore-home").join("prefix"));
        assert_eq!(
            crate::azimuth_install::default_folder(false),
            PathBuf::from("/tmp/encore-home").join("Azimuth")
        );
        unsafe { std::env::remove_var("ENCORE_HOME") };
        assert!(config_dir(true).to_string_lossy().to_lowercase().contains("encore-dev"));
        // the Azimuth folder Encore installs (with the player's saves) is in the data folder, never the system's cache (Linux and macOS
        // had it in ~/.cache and ~/Library/Caches until 2.1.7, the dev launcher's in the same one); a folder at the old place still counts
        // as Encore's own
        let before = cache_dir(false).parent().unwrap().join("Azimuth");
        let live = data_dir(false).join("Azimuth");
        assert_ne!(live, data_dir(true).join("Azimuth"));
        assert!(!live.starts_with(cache_dir(false)), "{}", live.display());
        if cfg!(unix) {
            assert_ne!(live, before, "the cache's parent is the system's cache");
        }
        // an Azimuth an earlier Encore installed at the former place is played from (this PC's own, when it has one)
        let expect = if before.join(crate::azimuth::EXE).is_file() && !live.join(crate::azimuth::EXE).is_file() {
            &before
        } else {
            &live
        };
        assert_eq!(&crate::azimuth_install::default_folder(false), expect);
        let is = crate::azimuth_install::is_default_folder;
        assert!(is(false, &live.display().to_string()) && is(false, &before.display().to_string()));
        assert!(!is(false, "") && !is(false, "D:/Games/Azimuth"));
        // Encore's prefix is with its data, not in its settings folder (Linux); a test's own config folder keeps it inside
        if cfg!(all(unix, not(target_os = "macos"))) {
            for dev in [false, true] {
                let p = own_prefix(&config_dir(dev));
                assert!(
                    p.ends_with(Path::new(if dev { "encore-dev" } else { "encore" }).join("prefix")),
                    "{}",
                    p.display()
                );
                assert!(!p.starts_with(config_dir(dev)), "{}", p.display());
            }
        }
        assert_eq!(own_prefix(Path::new("/tmp/a-test")), PathBuf::from("/tmp/a-test/prefix"));
    }
}

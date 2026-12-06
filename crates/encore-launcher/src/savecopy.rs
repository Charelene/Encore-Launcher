//! The save manager's copies (Game Details > saves): a whole profile copied by encore_core::saves::copy_profile on a thread, both sides
//! backed up first. When the system refuses it (Azimuth's folder under Program Files, a profile another user made), the copy runs again as
//! administrator, as the FH2MP launcher's did (saves.py): Encore starts itself elevated with `--cli save-copy <from> <to>`, which does
//! nothing but the copy, and waits for it. Windows asks through UAC; Linux through pkexec (polkit), and the files the copy made are given
//! back to the player (`PKEXEC_UID`) so the game can still write them.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use crate::details::Game;

#[derive(Debug, PartialEq)]
pub enum Done {
    Copied,
    /// Refused: why, and whether an administrator could do it.
    Refused {
        cause: String,
        admin: bool,
    },
}

/// A copy Copy a Save's lists lead to (the save manager's More options: any profile or backup onto any profile), with the names the
/// lists give the two, for the box that asks about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub game: Game,
    pub from: PathBuf,
    pub to: PathBuf,
    pub from_name: String,
    pub to_name: String,
}

/// The save manager's copy as the dash runs it: the one its box asks about, then that copy on its thread.
#[derive(Default)]
pub struct Copier {
    /// What the box asks about: from, to, and the game whose saves it changes.
    pub asked: Option<(PathBuf, PathBuf, Game)>,
    rx: Option<Receiver<Done>>,
}

impl Copier {
    /// The box was answered: Yes copies what it asked about (as administrator when the box was the retry); No drops it and nothing is
    /// copied. -> whether the copy started.
    pub fn answer(&mut self, yes: bool, elevated: bool, wake: impl Fn() + Send + 'static) -> bool {
        let Some((from, to, _)) = self.asked.clone().filter(|_| yes) else {
            self.asked = None;
            return false;
        };
        let (tx, rx) = channel();
        start(from, to, elevated, tx, wake);
        self.rx = Some(rx);
        true
    }

    /// The copy that came back, once, with its game. A copy that is done, or refused for good, is no longer asked about; one an
    /// administrator could do stays asked, for the retry.
    pub fn done(&mut self) -> Option<(Done, Option<Game>)> {
        let d = self.rx.as_ref()?.try_recv().ok()?;
        self.rx = None;
        let g = self.asked.as_ref().map(|a| a.2);
        if !matches!(d, Done::Refused { admin: true, .. }) {
            self.asked = None;
        }
        Some((d, g))
    }
}

/// Copies `from` to `to` on a thread (as administrator when `elevated`); the result goes to `tx`.
pub fn start(from: PathBuf, to: PathBuf, elevated: bool, tx: Sender<Done>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let done = if elevated {
            match as_admin(&from, &to) {
                Ok(()) => Done::Copied,
                Err(cause) => Done::Refused { cause, admin: false },
            }
        } else {
            match encore_core::saves::copy_profile(&from, &to) {
                Ok(_) => Done::Copied,
                Err(e) => Done::Refused {
                    cause: e.cause.clone(),
                    admin: e.permission,
                },
            }
        };
        match &done {
            Done::Copied => tracing::info!(target: "saves", from = %from.display(), to = %to.display(), elevated, "saves.copied"),
            Done::Refused { cause, admin } => {
                tracing::warn!(target: "saves", from = %from.display(), to = %to.display(), elevated, admin_could = admin, error = %cause, "saves.copy_refused")
            }
        }
        let _ = tx.send(done);
        wake();
    });
}

/// The two words after save-copy, whatever they start with (a folder can be named "--x"); flags elsewhere (--dev) are left alone.
fn copy_args(args: &[String]) -> Option<(&String, &String)> {
    let i = args.iter().position(|a| a == "save-copy")?;
    Some((args.get(i + 1)?, args.get(i + 2)?))
}

/// `--cli save-copy <from> <to>`: the copy alone (what the elevated Encore runs). -> exit code 0 when copied.
pub fn cli(args: &[String]) -> Result<(), String> {
    let Some((from, to)) = copy_args(args) else {
        return Err("save-copy needs <from> <to>".into());
    };
    let to = std::path::absolute(to).unwrap_or_else(|_| PathBuf::from(to));
    // the folder the copy adds to: everything under it that the copy makes goes back to the player after a pkexec copy
    let mut kept = to.parent().unwrap_or(&to).to_path_buf();
    while !kept.exists() && kept.pop() {}
    let backup = encore_core::saves::copy_profile(Path::new(from), &to).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    if let Some(uid) = std::env::var("PKEXEC_UID").ok().and_then(|u| u.parse().ok()) {
        give_back(uid, &kept, &to, &backup).map_err(|e| format!("the copy is done but stays the administrator's: {e}"))?;
    }
    #[cfg(not(unix))]
    let _ = (kept, backup);
    Ok(())
}

/// Hands what a copy as root made to the player `uid` (their group from /etc/passwd, else the group of the folder it was made in): the
/// folders made above `target` up to `kept`, `target`'s and the backup's trees, and the backups folder.
#[cfg(unix)]
fn give_back(uid: u32, kept: &Path, target: &Path, backup: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, lchown};
    let gid = std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|t| passwd_gid(&t, uid))
        .unwrap_or(std::fs::metadata(kept)?.gid());
    // lchown: a link put in the player's folder after the copy is given back itself, never what it points to (this runs as root)
    let own = |p: &Path| lchown(p, Some(uid), Some(gid));
    let mut parent = target.parent();
    while let Some(p) = parent.filter(|p| *p != kept && p.starts_with(kept)) {
        own(p)?;
        parent = p.parent();
    }
    fn tree(p: &Path, own: &dyn Fn(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
        own(p)?;
        if std::fs::symlink_metadata(p)?.is_dir() {
            for e in std::fs::read_dir(p)? {
                tree(&e?.path(), own)?;
            }
        }
        Ok(())
    }
    tree(target, &own)?;
    tree(backup, &own)?;
    match backup.parent() {
        Some(b) if b != kept => own(b),
        _ => Ok(()),
    }
}

/// The group of user `uid` in an /etc/passwd text (`name:x:uid:gid:...`).
#[cfg(unix)]
fn passwd_gid(passwd: &str, uid: u32) -> Option<u32> {
    passwd.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() > 3 && f[2].parse() == Ok(uid)).then(|| f[3].parse().ok()).flatten()
    })
}

/// One argument as CommandLineToArgvW (and the C runtime) reads it back: in quotes, a quote escaped, the backslashes before a quote and
/// before the closing quote doubled (`C:\Saves\` would otherwise end as `C:\Saves"`).
#[cfg_attr(not(windows), allow(dead_code))]
fn win_quote(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        let n = if c == '"' { slashes * 2 + 1 } else { slashes };
        out.extend(std::iter::repeat_n('\\', n));
        out.push(c);
        slashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

/// Runs this Encore elevated (the UAC prompt) with `--cli save-copy` and waits for it.
#[cfg(windows)]
fn as_admin(from: &Path, to: &Path) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (verb, file) = (wide("runas"), wide(&exe.display().to_string()));
    let params = wide(&format!(
        "--cli save-copy {} {}",
        win_quote(&from.display().to_string()),
        win_quote(&to.display().to_string())
    ));
    // SAFETY: the strings outlive the call; the process handle is closed once waited on.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = 0;
        if ShellExecuteExW(&mut info) == 0 {
            // ERROR_CANCELLED (1223): the player said no to the prompt
            return Err(std::io::Error::last_os_error().to_string());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        if code == 0 {
            Ok(())
        } else {
            Err(format!("the copy as administrator ended with code {code}"))
        }
    }
}

/// Runs this Encore through pkexec (polkit asks for the password) with `--cli save-copy` and waits for it. An AppImage runs extracted:
/// root cannot read the player's FUSE mount of it.
#[cfg(not(windows))]
fn as_admin(from: &Path, to: &Path) -> Result<(), String> {
    let pkexec = std::env::var_os("PATH")
        .and_then(|p| std::env::split_paths(&p).map(|d| d.join("pkexec")).find(|c| c.is_file()))
        .ok_or("Copying as administrator needs pkexec (polkit). Correct the save folder's permissions and retry.")?;
    let argv = admin_command(
        &pkexec,
        encore_core::selfupdate::running_appimage(),
        &std::env::current_exe().map_err(|e| e.to_string())?,
        from,
        to,
    );
    let status = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .env_clear()
        .envs(encore_core::launch::host_env())
        .status()
        .map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        // pkexec: 126 the player said no, 127 not authorised
        Some(126 | 127) => Err("the copy as administrator was cancelled".into()),
        c => Err(format!("the copy as administrator ended with code {}", c.unwrap_or(-1))),
    }
}

/// pkexec, then this Encore (its AppImage, run extracted, when it is one), then the copy.
#[cfg(not(windows))]
fn admin_command(pkexec: &Path, appimage: Option<PathBuf>, exe: &Path, from: &Path, to: &Path) -> Vec<std::ffi::OsString> {
    let mut argv: Vec<std::ffi::OsString> = vec![pkexec.into()];
    match appimage {
        Some(a) => argv.extend([a.into_os_string(), "--appimage-extract-and-run".into()]),
        None => argv.push(exe.into()),
    }
    argv.extend(["--cli".into(), "save-copy".into(), from.into(), to.into()]);
    argv
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn tmp(name: &str) -> PathBuf {
        // the real folder: macOS's is under /var, a link to /private/var, and save paths refuse links
        let base = if cfg!(unix) {
            std::env::temp_dir().canonicalize().unwrap()
        } else {
            std::env::temp_dir()
        };
        let d = base.join(format!("encore-savecopy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The elevated copy's two paths come back as they went, also ending in a backslash or holding a quote or spaces; on Windows the
    /// line is read back by Windows' own CommandLineToArgvW.
    #[test]
    fn the_elevated_copys_paths_come_back_whole() {
        let cases = [
            (r"C:\Saves\", r#""C:\Saves\\""#),
            (r"C:\My Saves\x", r#""C:\My Saves\x""#),
            (r#"C:\odd"name"#, r#""C:\odd\"name""#),
            (r#"C:\a\"b"#, r#""C:\a\\\"b""#),
            ("", r#""""#),
        ];
        for (arg, want) in cases {
            assert_eq!(win_quote(arg), want, "{arg}");
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::LocalFree;
            use windows_sys::Win32::UI::Shell::CommandLineToArgvW;
            for (arg, _) in cases {
                let line = format!("encore.exe --cli save-copy {} {}", win_quote(arg), win_quote("D:\\to\\"));
                let wide: Vec<u16> = line.encode_utf16().chain(Some(0)).collect();
                let mut n = 0;
                // SAFETY: `wide` is NUL-terminated; the array Windows returns holds `n` NUL-terminated strings and is freed with LocalFree.
                let got: Vec<String> = unsafe {
                    let v = CommandLineToArgvW(wide.as_ptr(), &mut n);
                    assert!(!v.is_null());
                    let out = (0..n as usize)
                        .map(|i| {
                            let p = *v.add(i);
                            let len = (0..).take_while(|&k| *p.add(k) != 0).count();
                            String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
                        })
                        .collect();
                    LocalFree(v.cast());
                    out
                };
                assert_eq!(got, ["encore.exe", "--cli", "save-copy", arg, "D:\\to\\"], "{line}");
            }
        }
        // and the copy's command reads them by place, a folder named like a flag too
        let args: Vec<String> = ["save-copy", "--odd folder", "to", "--dev"].map(String::from).into();
        let (from, to) = copy_args(&args).unwrap();
        assert_eq!((from.as_str(), to.as_str()), ("--odd folder", "to"));
        assert!(copy_args(&["save-copy".to_string(), "only-one".to_string()]).is_none());
        assert!(cli(&["save-copy".to_string()]).is_err());
    }

    /// A profile as test_saves.py makes one: a revision's BinarySaveState and a log beside it.
    fn profile(dir: &Path, data: &[u8]) {
        let r = dir.join("revisions/A/data");
        std::fs::create_dir_all(&r).unwrap();
        let mut save = data.to_vec();
        save.resize(2048, 0);
        std::fs::write(r.join("BinarySaveState"), save).unwrap();
        std::fs::write(dir.join("pipeline-log.bin"), data).unwrap();
    }

    /// Every file under `root` with its bytes (test_saves.py `profile_bytes`).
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

    fn wait(c: &mut Copier) -> (Done, Option<Game>) {
        for _ in 0..1000 {
            if let Some(d) = c.done() {
                return d;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the copy never came back")
    }

    /// Copy a Save's box (test_saves.py SaveManagerTests: the question answered No does not transfer, Yes transfers the two): No drops the
    /// question, copies nothing and backs nothing up; Yes copies, the source untouched and both sides in a backup, and is then no longer
    /// asked about.
    #[test]
    fn yes_copies_and_no_does_nothing() {
        let slot = tmp("yes-no").join("player-1");
        let (from, to) = (slot.join("User_9000000000000"), slot.join("User_123"));
        profile(&from, b"old career");
        profile(&to, b"new career");
        let (old_from, old_to) = (bytes(&from), bytes(&to));
        let mut c = Copier {
            asked: Some((from.clone(), to.clone(), Game::Fh2)),
            ..Default::default()
        };
        assert!(!c.answer(false, false, || {}));
        assert_eq!(c.asked, None);
        assert!(c.done().is_none());
        assert_eq!(bytes(&to), old_to, "No copies nothing");
        assert!(!slot.join(encore_core::saves::BACKUPS_DIR).exists(), "and backs nothing up");

        c.asked = Some((from.clone(), to.clone(), Game::Fh2));
        assert!(c.answer(true, false, || {}));
        assert_eq!(wait(&mut c), (Done::Copied, Some(Game::Fh2)));
        assert_eq!(c.asked, None);
        assert_eq!((bytes(&from), bytes(&to)), (old_from.clone(), old_from.clone()));
        let made: Vec<PathBuf> = std::fs::read_dir(slot.join(encore_core::saves::BACKUPS_DIR))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert_eq!(made.len(), 1);
        assert_eq!((bytes(&made[0].join("source")), bytes(&made[0].join("destination"))), (old_from, old_to));
        std::fs::remove_dir_all(slot.parent().unwrap()).ok();
    }

    /// What a copy's result leaves asked: nothing once it is done or refused for good; the copy itself when an administrator could do it
    /// (the dash then offers Try as Administrator, whose Yes runs the same copy elevated). Each result comes once.
    #[test]
    fn only_a_refusal_an_administrator_could_get_past_stays_asked() {
        let ask = (PathBuf::from("a/User_1"), PathBuf::from("b/User_2"), Game::Fh2);
        let refused = |admin| Done::Refused {
            cause: "denied".into(),
            admin,
        };
        for (done, kept) in [(Done::Copied, false), (refused(false), false), (refused(true), true)] {
            let (tx, rx) = channel();
            let mut c = Copier {
                asked: Some(ask.clone()),
                rx: Some(rx),
            };
            tx.send(done).unwrap();
            let (_, g) = c.done().unwrap();
            assert_eq!((c.asked.is_some(), g), (kept, Some(Game::Fh2)));
            assert!(c.done().is_none(), "once");
        }
    }

    /// Windows refusing a copy for real (the profile has a file open that may not be moved, as while the game holds it): the refusal is one
    /// an administrator could get past, the profile stays as it was, and the copy stays asked for the retry, which Cancel drops.
    #[cfg(windows)]
    #[test]
    fn a_copy_windows_refuses_stays_asked_for_the_administrator() {
        use std::os::windows::fs::OpenOptionsExt;
        let slot = tmp("refused").join("player-1");
        let (from, to) = (slot.join("User_9000000000000"), slot.join("User_123"));
        profile(&from, b"old career");
        profile(&to, b"new career");
        let old_to = bytes(&to);
        // FILE_SHARE_READ | FILE_SHARE_WRITE without FILE_SHARE_DELETE: the profile's folder cannot be renamed while this is open
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1 | 2)
            .open(to.join("pipeline-log.bin"))
            .unwrap();
        let mut c = Copier {
            asked: Some((from.clone(), to.clone(), Game::Fh2)),
            ..Default::default()
        };
        assert!(c.answer(true, false, || {}));
        let (d, _) = wait(&mut c);
        assert!(matches!(d, Done::Refused { admin: true, .. }), "{d:?}");
        assert_eq!(c.asked, Some((from, to.clone(), Game::Fh2)));
        drop(held);
        assert_eq!(bytes(&to), old_to, "the profile is as it was");
        assert!(!c.answer(false, true, || {}));
        assert_eq!(c.asked, None);
        std::fs::remove_dir_all(slot.parent().unwrap()).ok();
    }

    #[test]
    fn the_cli_copy_takes_exactly_a_source_and_a_target() {
        assert!(cli(&["save-copy".into()]).is_err());
        assert!(cli(&["save-copy".into(), "a".into(), "b".into(), "c".into()]).is_err());
    }

    /// saves.py test_appimage_elevation_avoids_the_user_fuse_mount, and the plain executable's command.
    #[cfg(not(windows))]
    #[test]
    fn pkexec_runs_the_appimage_extracted_and_a_plain_build_itself() {
        let (pk, exe, from, to) = (
            Path::new("/usr/bin/pkexec"),
            Path::new("/tmp/.mount_x/usr/bin/encore"),
            Path::new("/a/User_1"),
            Path::new("/b/User_2"),
        );
        let s = |v: Vec<std::ffi::OsString>| v.into_iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(
            s(admin_command(pk, Some("/home/a/Encore.AppImage".into()), exe, from, to)),
            [
                "/usr/bin/pkexec",
                "/home/a/Encore.AppImage",
                "--appimage-extract-and-run",
                "--cli",
                "save-copy",
                "/a/User_1",
                "/b/User_2"
            ]
        );
        assert_eq!(
            s(admin_command(pk, None, exe, from, to)),
            [
                "/usr/bin/pkexec",
                "/tmp/.mount_x/usr/bin/encore",
                "--cli",
                "save-copy",
                "/a/User_1",
                "/b/User_2"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_players_group_comes_from_passwd() {
        let p = "root:x:0:0:root:/root:/bin/bash\ndeck:x:1000:1001:Deck:/home/deck:/bin/bash\nbroken\n";
        assert_eq!((passwd_gid(p, 1000), passwd_gid(p, 0), passwd_gid(p, 7)), (Some(1001), Some(0), None));
    }
}

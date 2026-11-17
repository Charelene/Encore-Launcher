//! The save manager's copies (Game Details > saves): a whole profile copied by encore_core::saves::copy_profile on a thread, both sides
//! backed up first. When the system refuses it (Azimuth's folder under Program Files, a profile another user made), the copy runs again as
//! administrator, as the FH2MP launcher's did (saves.py): Encore starts itself elevated with `--cli save-copy <from> <to>`, which does
//! nothing but the copy, and waits for it. Windows asks through UAC; Linux through pkexec (polkit), and the files the copy made are given
//! back to the player (`PKEXEC_UID`) so the game can still write them.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

#[derive(Debug, PartialEq)]
pub enum Done {
    Copied,
    /// Refused: why, and whether an administrator could do it.
    Refused {
        cause: String,
        admin: bool,
    },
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

/// `--cli save-copy <from> <to>`: the copy alone (what the elevated Encore runs). -> exit code 0 when copied.
pub fn cli(args: &[String]) -> Result<(), String> {
    let rest: Vec<&String> = args.iter().filter(|a| !a.starts_with("--") && a.as_str() != "save-copy").collect();
    let [from, to] = rest[..] else {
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
    use std::os::unix::fs::{MetadataExt, chown};
    let gid = std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|t| passwd_gid(&t, uid))
        .unwrap_or(std::fs::metadata(kept)?.gid());
    let own = |p: &Path| chown(p, Some(uid), Some(gid));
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

/// Runs this Encore elevated (the UAC prompt) with `--cli save-copy` and waits for it.
#[cfg(windows)]
fn as_admin(from: &Path, to: &Path) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (verb, file) = (wide("runas"), wide(&exe.display().to_string()));
    let params = wide(&format!("--cli save-copy \"{}\" \"{}\"", from.display(), to.display()));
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

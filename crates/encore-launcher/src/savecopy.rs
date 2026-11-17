//! The save manager's copies (Game Details > saves): a whole profile copied by encore_core::saves::copy_profile on a thread, both sides
//! backed up first. When Windows refuses it (Azimuth's folder under Program Files, a profile another user made), the copy runs again as
//! administrator, as the FH2MP launcher's did (saves.py): Encore starts itself elevated with `--cli save-copy <from> <to>`, which does
//! nothing but the copy, and waits for it.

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
    encore_core::saves::copy_profile(Path::new(from), Path::new(to))
        .map(|_| ())
        .map_err(|e| e.to_string())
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

#[cfg(not(windows))]
fn as_admin(_from: &Path, _to: &Path) -> Result<(), String> {
    Err("copying as administrator is for Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cli_copy_takes_exactly_a_source_and_a_target() {
        assert!(cli(&["save-copy".into()]).is_err());
        assert!(cli(&["save-copy".into(), "a".into(), "b".into(), "c".into()]).is_err());
    }
}

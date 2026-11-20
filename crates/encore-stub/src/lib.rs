//! Encore's stub: the `Encore.exe` that the player's shortcuts start, and the one file of Encore that updates never replace (only Setup
//! does). It starts the newest healthy version under `versions\<version>\`, passes the arguments on and returns its exit code; Encore
//! itself puts new versions there (encore-core selfupdate.rs `prepare`), so an update is a restart, not a Setup run.
//!
//! Health, kept as marker files in each version's folder:
//! - `.started`: the version drew its first frame once (the app writes it); it is proven and the stub never doubts it again.
//! - `.tried`: how many starts of an unproven version did not end cleanly. The stub counts one up before such a start and takes it back
//!   when the version exits with 0 (a start that handed over to a running Encore). A count of [`TRIES`] means it never got going: the
//!   stub marks it bad, as the PC may have gone down once in the middle of a start.
//! - `.bad`: never started again; the reason is inside. A version that exits with an error before `.started` is bad at once, and the
//!   stub starts the previous one in its place.
//!
//! Only starts of the dash are watched: `--cli` and `--screenshot` runs never draw a frame, so they neither count nor prove anything.
//! Every decision is one line in `versions\stub.log`.

use std::io::Write;
use std::path::{Path, PathBuf};

use encore_version::vkey;

/// The folder of installed versions, beside the stub.
pub const VERSIONS: &str = "versions";
/// The app inside each version's folder.
pub const APP: &str = if cfg!(windows) { "Encore.exe" } else { "encore" };
pub const STARTED: &str = ".started";
pub const TRIED: &str = ".tried";
pub const BAD: &str = ".bad";
/// The name ending of a version's folder while Encore is still unpacking it.
pub const PARTIAL: &str = ".partial";
/// Unclean starts of an unproven version before it is bad.
pub const TRIES: u32 = 2;
const LOG: &str = "stub.log";
const LOG_MAX: u64 = 64 * 1024;

/// One installed version.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub version: String,
    pub dir: PathBuf,
}

/// The installed versions under `root\versions`, newest first: folders named as a version (not one being unpacked), holding the app,
/// not marked bad.
pub fn installed(root: &Path) -> Vec<Installed> {
    let Ok(rd) = std::fs::read_dir(root.join(VERSIONS)) else {
        return Vec::new();
    };
    let mut v: Vec<Installed> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let dir = e.path();
            let ok = !name.ends_with(PARTIAL) && vkey(&name) != vkey("") && dir.join(APP).is_file() && !dir.join(BAD).exists();
            ok.then_some(Installed { version: name, dir })
        })
        .collect();
    v.sort_by_key(|i| std::cmp::Reverse(vkey(&i.version)));
    v
}

/// The version drew its first frame once.
pub fn proven(dir: &Path) -> bool {
    dir.join(STARTED).is_file()
}

/// Unclean starts of an unproven version so far.
pub fn tries(dir: &Path) -> u32 {
    std::fs::read_to_string(dir.join(TRIED))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn set_tries(dir: &Path, n: u32) {
    let p = dir.join(TRIED);
    let _ = if n == 0 {
        std::fs::remove_file(p)
    } else {
        std::fs::write(p, n.to_string())
    };
}

/// The version is never started again; `why` goes into the marker.
pub fn mark_bad(dir: &Path, why: &str) {
    let _ = std::fs::write(dir.join(BAD), why);
}

/// The app writes this once its first frame is drawn (`dir`: its own version's folder).
pub fn mark_started(dir: &Path) -> std::io::Result<()> {
    std::fs::write(dir.join(STARTED), b"")?;
    let _ = std::fs::remove_file(dir.join(TRIED));
    Ok(())
}

/// A start of the dash, whose health is watched; not a `--cli` or `--screenshot` run.
pub fn watched(args: &[String]) -> bool {
    !args.iter().any(|a| a == "--cli" || a == "--screenshot")
}

/// One line in `root\versions\stub.log` (started over when it passes 64 KB).
pub fn log(root: &Path, line: &str) {
    let p = root.join(VERSIONS).join(LOG);
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::remove_file(&p);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = writeln!(f, "{secs} {line}");
    }
}

/// Starts the newest healthy version with `args` through `start` (the app's path and the arguments -> its exit code; [`start`] is the
/// real one) and returns its exit code. Err when no installed version starts.
pub fn run(root: &Path, args: &[String], start: &mut dyn FnMut(&Path, &[String]) -> std::io::Result<i32>) -> Result<i32, String> {
    let watch = watched(args);
    let all = installed(root);
    if all.is_empty() {
        log(root, "no installed version");
        return Err("Encore's files are missing. Run Encore's Setup again.".into());
    }
    for v in all {
        let unproven = watch && !proven(&v.dir);
        if unproven {
            let n = tries(&v.dir);
            if n >= TRIES {
                mark_bad(&v.dir, &format!("{n} starts never drew a frame"));
                log(root, &format!("{} bad: {n} starts never drew a frame", v.version));
                continue;
            }
            set_tries(&v.dir, n + 1);
        }
        log(root, &format!("starting {}{}", v.version, if unproven { " (unproven)" } else { "" }));
        match start(&v.dir.join(APP), args) {
            Ok(0) => {
                if unproven && !proven(&v.dir) {
                    // a clean exit is no failed start (it handed over to a running Encore, or quit as asked)
                    set_tries(&v.dir, tries(&v.dir).saturating_sub(1));
                }
                log(root, &format!("{} exited with 0", v.version));
                return Ok(0);
            }
            Ok(code) if unproven && !proven(&v.dir) => {
                mark_bad(&v.dir, &format!("exited with {code} before it drew a frame"));
                log(
                    root,
                    &format!(
                        "{} bad: exited with {code} before it drew a frame; the previous version starts",
                        v.version
                    ),
                );
            }
            Ok(code) => {
                log(root, &format!("{} exited with {code}", v.version));
                return Ok(code);
            }
            Err(e) => {
                // a proven version that cannot be started this once (a scanner holding the file) stays; an unproven one is done
                if unproven {
                    mark_bad(&v.dir, &format!("did not start: {e}"));
                }
                log(root, &format!("{} did not start: {e}", v.version));
            }
        }
    }
    Err("No installed version of Encore starts. Run Encore's Setup again.".into())
}

/// The real start: the app with the arguments, this process's console and working folder; waits for it.
pub fn start(app: &Path, args: &[String]) -> std::io::Result<i32> {
    let status = std::process::Command::new(app).args(args).status()?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let r = std::env::temp_dir().join(format!("encore-stub-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(r.join(VERSIONS)).unwrap();
        r
    }

    fn add(root: &Path, v: &str) -> PathBuf {
        let d = root.join(VERSIONS).join(v);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(APP), b"MZ").unwrap();
        d
    }

    fn version_of(app: &Path) -> String {
        app.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn the_newest_healthy_version_starts_with_the_arguments() {
        let r = root("newest");
        add(&r, "2.1.0");
        add(&r, "2.1.10");
        add(&r, "2.1.2");
        mark_bad(&add(&r, "2.2.0"), "test");
        add(&r, "2.3.0.partial");
        std::fs::create_dir_all(r.join(VERSIONS).join("9.9.9")).unwrap(); // no app inside
        std::fs::create_dir_all(r.join(VERSIONS).join("notes")).unwrap();
        let names: Vec<String> = installed(&r).into_iter().map(|i| i.version).collect();
        assert_eq!(names, ["2.1.10", "2.1.2", "2.1.0"]);
        let mut seen = Vec::new();
        let code = run(&r, &["--open".into(), "x".into()], &mut |app, args| {
            seen.push((version_of(app), args.to_vec()));
            mark_started(app.parent().unwrap())?;
            Ok(0)
        });
        assert_eq!(code, Ok(0));
        assert_eq!(seen, [("2.1.10".to_string(), vec!["--open".to_string(), "x".to_string()])]);
        assert!(proven(&r.join(VERSIONS).join("2.1.10")) && !r.join(VERSIONS).join("2.1.10").join(TRIED).exists());
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn a_version_that_fails_before_its_first_frame_is_bad_and_the_previous_one_starts() {
        let r = root("crash");
        let old = add(&r, "2.1.0");
        mark_started(&old).unwrap();
        let new = add(&r, "2.1.1");
        let mut order = Vec::new();
        let code = run(&r, &[], &mut |app, _| {
            let v = version_of(app);
            order.push(v.clone());
            Ok(if v == "2.1.1" { 3 } else { 0 })
        });
        assert_eq!(code, Ok(0));
        assert_eq!(order, ["2.1.1", "2.1.0"]);
        assert!(std::fs::read_to_string(new.join(BAD)).unwrap().contains("exited with 3"));
        // and it is never started again
        order.clear();
        run(&r, &[], &mut |app, _| {
            order.push(version_of(app));
            Ok(0)
        })
        .unwrap();
        assert_eq!(order, ["2.1.0"]);
        assert!(
            std::fs::read_to_string(r.join(VERSIONS).join(LOG))
                .unwrap()
                .contains("2.1.1 bad: exited with 3")
        );
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn a_proven_version_that_exits_with_an_error_keeps_its_code_and_stays() {
        let r = root("proven");
        let d = add(&r, "2.1.0");
        mark_started(&d).unwrap();
        assert_eq!(run(&r, &[], &mut |_, _| Ok(1)), Ok(1));
        assert!(!d.join(BAD).exists());
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn starts_that_never_finish_count_and_clean_exits_do_not() {
        let r = root("tries");
        let old = add(&r, "2.1.0");
        mark_started(&old).unwrap();
        let new = add(&r, "2.1.1");
        // handing over to a running Encore (exit 0, no frame) is no failed start, however often
        for _ in 0..5 {
            run(&r, &[], &mut |_, _| Ok(0)).unwrap();
        }
        assert_eq!(tries(&new), 0);
        // the PC going down mid-start leaves the count the stub raised; at TRIES the version is bad before it is started
        set_tries(&new, TRIES);
        let mut started = Vec::new();
        run(&r, &[], &mut |app, _| {
            started.push(version_of(app));
            Ok(0)
        })
        .unwrap();
        assert_eq!(started, ["2.1.0"]);
        assert!(std::fs::read_to_string(new.join(BAD)).unwrap().contains("never drew a frame"));
        // an unproven version that cannot even be started is bad; a proven one that cannot be started this once stays
        let newer = add(&r, "2.1.2");
        started.clear();
        let r2 = run(&r, &[], &mut |app, _| {
            started.push(version_of(app));
            Err(std::io::Error::other("cannot start"))
        });
        assert!(r2.is_err());
        assert_eq!(started, ["2.1.2", "2.1.0"]);
        assert!(newer.join(BAD).exists() && !old.join(BAD).exists());
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn cli_runs_are_not_watched() {
        let r = root("cli");
        let d = add(&r, "2.1.1");
        assert_eq!(run(&r, &["--cli".into(), "status".into()], &mut |_, _| Ok(2)), Ok(2));
        assert!(!d.join(BAD).exists() && tries(&d) == 0);
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn nothing_installed_says_so() {
        let r = root("empty");
        assert!(run(&r, &[], &mut |_, _| Ok(0)).unwrap_err().contains("Setup"));
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn the_real_start_passes_arguments_and_the_exit_code() {
        // a program every system has, as the app
        let (app, args, want) = if cfg!(windows) {
            (
                PathBuf::from(std::env::var("ComSpec").unwrap_or("C:\\Windows\\System32\\cmd.exe".into())),
                vec!["/c".into(), "exit 7".into()],
                7,
            )
        } else {
            (PathBuf::from("/bin/sh"), vec!["-c".into(), "exit 7".into()], 7)
        };
        assert_eq!(start(&app, &args).unwrap(), want);
    }
}

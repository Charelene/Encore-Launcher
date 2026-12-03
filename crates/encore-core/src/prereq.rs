//! Test data that is not in the repository (the pinned Azimuth ZIP, the pinned mod zips, the 360 and avatar packs, a recorded copy of
//! the mod registry). A test that needs one asks here. With `ENCORE_REQUIRE_DATA` set (release/ci.sh sets it) a missing file fails the
//! test; without it (a development machine) the test says on stderr that it did not run, so a pass that tested nothing is never silent.
//! release/ci.sh sets it unless the caller sets `ENCORE_REQUIRE_DATA=0` (public CI, which must not hold the game-extracted packs). A test that
//! did not run then also appends a line to the file `ENCORE_NOT_RUN_FILE` names, which ci.sh turns into a `NOT RUN` line and a `not run` step.
//! A variable that is set to a path that is not there is an error either way: it is a mistake, not an absent file.
//!
//! release/ci.sh derives every variable from `ENCORE_TEST_DATA`, whose layout is:
//!   `azimuth/azimuth-windows-1.0.4.zip`   ENCORE_AZIMUTH_ZIP
//!   `pins/`                                ENCORE_PIN_CACHE   (the seven pinned mod zips, by the name `pins::Upstream::zip_name` gives)
//!   `x360/`                                ENCORE_X360_DIR    (the 360 asset pack folder: manifest.json, pictures/, sounds/)
//!   `avatar/`                              ENCORE_AVATAR_DIR  (the avatar pack folder: manifest.json, pack.zip and the files)
//!   `registry/`                            ENCORE_REGISTRY_DIR (v1.json and mods_honkhonk_download_format_json.json, recorded)

use std::path::PathBuf;

/// Set (and not `0`) when a missing file must fail its test.
pub const REQUIRE_ENV: &str = "ENCORE_REQUIRE_DATA";

/// The file that gets one line (`test`, the variable and what it holds, tab separated) for each test that did not run for want of data.
pub const NOT_RUN_ENV: &str = "ENCORE_NOT_RUN_FILE";

/// The decision for one variable, apart from the process environment: the path to use, `Ok(None)` to say the test did not run, or why
/// it must fail.
pub fn decide(var: &str, what: &str, value: Option<PathBuf>, exists: bool, require: bool) -> Result<Option<PathBuf>, String> {
    match value {
        Some(p) if exists => Ok(Some(p)),
        Some(p) => Err(format!("{var} is {} but that is not there ({what})", p.display())),
        None if require => Err(format!(
            "{var} is not set, and {REQUIRE_ENV} says this test must run ({what}); see crates/encore-core/src/prereq.rs"
        )),
        None => Ok(None),
    }
}

/// The path `var` names, for the test `test` (`what` says what it holds). None: it is not set on a machine that does not require it, and
/// the test did not run (said on stderr). Panics when the data is required and missing, or the variable names something that is not there.
pub fn data(test: &str, var: &str, what: &str) -> Option<PathBuf> {
    let value = std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from);
    let exists = value.as_ref().is_some_and(|p| p.exists());
    let require = std::env::var_os(REQUIRE_ENV).is_some_and(|v| !v.is_empty() && v != "0");
    match decide(var, what, value, exists, require) {
        Ok(Some(p)) => Some(p),
        Ok(None) => {
            eprintln!("DID NOT RUN {test}: {var} is not set ({what}); set it, or {REQUIRE_ENV}=1 makes this a failure");
            record_not_run(test, var, what);
            None
        }
        Err(e) => panic!("{test}: {e}"),
    }
}

/// Says in `ENCORE_NOT_RUN_FILE` (when set) that `test` did not run: libtest reports such a test as ok, so the caller of cargo test reads this
/// file to list it as not run. A file that cannot be written is said on stderr; the test still did not run.
fn record_not_run(test: &str, var: &str, what: &str) {
    use std::io::Write;
    let Some(file) = std::env::var_os(NOT_RUN_ENV).filter(|v| !v.is_empty()) else {
        return;
    };
    let line = format!("{test}\t{var}\t{what}\n");
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .and_then(|mut f| f.write_all(line.as_bytes()));
    if let Err(e) = written {
        eprintln!("cannot write {NOT_RUN_ENV} ({}): {e}", PathBuf::from(file).display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn present_data_is_used() {
        let p = PathBuf::from("x");
        assert_eq!(decide("V", "w", Some(p.clone()), true, true), Ok(Some(p.clone())));
        assert_eq!(decide("V", "w", Some(p.clone()), true, false), Ok(Some(p)));
    }

    #[test]
    fn absent_data_fails_when_required_and_says_so_otherwise() {
        let e = decide("ENCORE_X", "the pack", None, false, true).unwrap_err();
        assert!(
            e.contains("ENCORE_X is not set") && e.contains("the pack") && e.contains(REQUIRE_ENV),
            "{e}"
        );
        assert_eq!(decide("ENCORE_X", "the pack", None, false, false), Ok(None));
    }

    #[test]
    fn a_variable_that_names_nothing_is_always_an_error() {
        for require in [true, false] {
            let e = decide("ENCORE_X", "the pack", Some(PathBuf::from("gone")), false, require).unwrap_err();
            assert!(e.contains("ENCORE_X is gone but that is not there"), "{e}");
        }
    }
}

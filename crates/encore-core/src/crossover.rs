//! macOS: the games run in CrossOver, CodeWeavers' Wine for macOS (the player installs and licenses it), in a bottle of Encore's own that
//! CrossOver's `cxbottle` makes without starting Azimuth or the game. The bottle claims Windows 10 (64-bit), CrossOver sets its
//! environment for every program in it (cxbottle.conf's [EnvironmentVariables], [`BOTTLE_ENV`]), and like Linux's Proton prefix
//! (linux.rs) it gets Microsoft's native shader compiler. The game starts through CrossOver's `wine --bottle` ([`command`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::download::sha256_file;
use crate::linux::{LinuxError, NATIVE_HASHES};

/// Where CrossOver.app is looked for.
const APPS: [&str; 2] = ["/Applications/CrossOver.app", "Applications/CrossOver.app"];
/// Its command-line tools inside the app: wine, cxbottle, cabextract.
const BIN: &str = "Contents/SharedSupport/CrossOver/bin";

pub const MISSING: &str = "Install CrossOver to play on this Mac.";
const CREATE_FAILED: &str = "CrossOver could not create Encore's bottle. Open CrossOver once to finish its setup, then retry.";

/// What CrossOver sets for every program in the bottle: Apple's D3DMetal for Direct3D 12 (Azimuth's renderer), msync, Rosetta 2 telling
/// x86-64 programs that it has AVX, and Azimuth's DLL overrides (launch.rs).
pub const BOTTLE_ENV: [(&str, &str); 4] = [
    ("CX_GRAPHICS_BACKEND", "d3dmetal"),
    ("WINEMSYNC", "1"),
    ("ROSETTA_ADVERTISE_AVX", "1"),
    ("WINEDLLOVERRIDES", crate::launch::WINE_DLL_OVERRIDES),
];

const ENV_SECTION: &str = "[EnvironmentVariables]";

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// CrossOver's command-line tools, when CrossOver is installed (in /Applications or the player's own Applications).
pub fn find() -> Option<PathBuf> {
    APPS.iter()
        .map(|a| if a.starts_with('/') { PathBuf::from(a) } else { home().join(a) })
        .map(|a| a.join(BIN))
        .find(|b| b.join("wine").is_file() && b.join("cxbottle").is_file())
}

/// The bottle's name: Encore's config folder's (`Encore`, or `Encore-Dev` for the developer build), so each keeps its own.
pub fn bottle_name(config_dir: &Path) -> String {
    config_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Encore".into())
}

/// Where CrossOver keeps a private bottle.
pub fn bottle_dir(name: &str) -> PathBuf {
    home().join("Library/Application Support/CrossOver/Bottles").join(name)
}

pub fn compiler_path(bottle: &Path) -> PathBuf {
    bottle.join("drive_c/windows/system32/d3dcompiler_47.dll")
}

/// The bottle exists with [`BOTTLE_ENV`] and a native compiler.
pub fn ready(bottle: &Path) -> bool {
    bottle.join("system.reg").is_file()
        && std::fs::read_to_string(bottle.join("cxbottle.conf")).is_ok_and(|c| has_env(&c))
        && sha256_file(&compiler_path(bottle)).is_ok_and(|h| NATIVE_HASHES.contains(&h.as_str()))
}

/// A `"KEY" = "VALUE"` line of cxbottle.conf.
fn entry(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix('"')?;
    let (key, rest) = rest.split_once('"')?;
    let value = rest.trim_start().strip_prefix('=')?.trim();
    Some((key, value.strip_prefix('"')?.strip_suffix('"')?))
}

/// The [EnvironmentVariables] section's lines: (first, past the last).
fn env_section(lines: &[&str]) -> Option<(usize, usize)> {
    let head = lines.iter().position(|l| l.trim() == ENV_SECTION)?;
    let end = lines[head + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lines.len(), |i| head + 1 + i);
    Some((head + 1, end))
}

fn has_env(conf: &str) -> bool {
    let lines: Vec<&str> = conf.lines().collect();
    let Some((a, b)) = env_section(&lines) else { return false };
    BOTTLE_ENV
        .iter()
        .all(|(k, v)| lines[a..b].iter().filter_map(|l| entry(l)).any(|e| e == (*k, *v)))
}

/// `conf` with [`BOTTLE_ENV`] in its [EnvironmentVariables]: a key it has gets Encore's value, one it lacks is added after the
/// section's last entry, the section itself is added at the end when there is none, and every other line stays.
pub fn with_env(conf: &str) -> String {
    let mut lines: Vec<String> = conf.lines().map(str::to_string).collect();
    let line = |k: &str, v: &str| format!("\"{k}\" = \"{v}\"");
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let Some((a, b)) = env_section(&refs) else {
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        lines.push(String::new());
        lines.push(ENV_SECTION.into());
        lines.extend(BOTTLE_ENV.iter().map(|(k, v)| line(k, v)));
        return lines.join("\n") + "\n";
    };
    let mut missing = Vec::new();
    for (k, v) in BOTTLE_ENV {
        match (a..b).find(|&i| entry(&lines[i]).is_some_and(|(key, _)| key == k)) {
            Some(i) => lines[i] = line(k, v),
            None => missing.push(line(k, v)),
        }
    }
    let after = (a..b).rev().find(|&i| !lines[i].trim().is_empty()).map_or(a, |i| i + 1);
    lines.splice(after..after, missing);
    lines.join("\n") + "\n"
}

/// The game's command: `wine --bottle <name> --workdir <folder> --cx-app <exe> <args>`. CrossOver turns the folder's Mac path into a
/// Windows path, but `--cx-app` takes the program's Windows path (a Mac path it looks for inside the bottle's drive_c and fails with
/// exit code 2): Z: and the Mac path, as every bottle has `/` as Z:.
pub fn command(bin: &Path, bottle: &str, folder: &Path, exe: &str, args: Vec<String>) -> Vec<String> {
    [
        bin.join("wine").to_string_lossy().into_owned(),
        "--bottle".into(),
        bottle.into(),
        "--workdir".into(),
        folder.to_string_lossy().into_owned(),
        "--cx-app".into(),
        format!("Z:{}", exe.replace('/', "\\")),
    ]
    .into_iter()
    .chain(args)
    .collect()
}

/// Play's runtime step on macOS: Encore's bottle made when there is none, its environment set and Microsoft's shader compiler put in.
/// Nothing to do with the player's own command or when the bottle is ready. -> what was done, for the player's notes.
pub fn ensure_bottle(
    s: &crate::settings::Settings,
    config_dir: &Path,
    cache: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<String>, LinuxError> {
    if crate::launch::custom(s) {
        return Ok(None);
    }
    let bin = find().ok_or_else(|| LinuxError(MISSING.into()))?;
    let name = bottle_name(config_dir);
    let bottle = bottle_dir(&name);
    if ready(&bottle) {
        return Ok(None);
    }
    let t0 = Instant::now();
    tracing::info!(target: "crossover", bottle = %bottle.display(), "crossover.bottle_preparing");
    prepare(&bin, &name, &bottle, cache, progress, cancelled)
        .inspect_err(|e| tracing::warn!(target: "crossover", bottle = %bottle.display(), error = %e, "crossover.bottle_failed"))?;
    tracing::info!(target: "crossover", bottle = %bottle.display(), elapsed_ms = t0.elapsed().as_millis() as u64, "crossover.bottle_ready");
    Ok(Some(format!("Prepared the CrossOver bottle {name} with Microsoft's shader compiler.")))
}

/// Makes the bottle with `cxbottle --create` when there is none, sets [`BOTTLE_ENV`] in its cxbottle.conf and puts the compiler in
/// (linux.rs install_compiler, which keeps the one it replaces).
pub fn prepare(
    bin: &Path,
    name: &str,
    bottle: &Path,
    cache: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), LinuxError> {
    let data = crate::linux::compiler_bytes(cache, progress, cancelled)?;
    if cancelled() {
        return Err(LinuxError("Setup cancelled.".into()));
    }
    if !bottle.join("system.reg").is_file() {
        if bottle.exists() {
            return Err(LinuxError(format!(
                "The CrossOver bottle {name} is incomplete. Delete it in CrossOver, then retry."
            )));
        }
        let cxbottle = bin.join("cxbottle");
        crate::linux::run(
            &[
                cxbottle.as_os_str(),
                "--bottle".as_ref(),
                name.as_ref(),
                "--create".as_ref(),
                "--template".as_ref(),
                "win10_64".as_ref(),
                "--description".as_ref(),
                "Encore".as_ref(),
            ],
            &[],
            cancelled,
            Duration::from_secs(300),
            CREATE_FAILED,
        )?;
    }
    let conf = bottle.join("cxbottle.conf");
    if !bottle.join("system.reg").is_file() || !conf.is_file() {
        return Err(LinuxError(CREATE_FAILED.into()));
    }
    let text = std::fs::read_to_string(&conf).map_err(|e| LinuxError(e.to_string()))?;
    if !has_env(&text) {
        crate::paths::atomic_write(&conf, with_env(&text).as_bytes(), 0o644, false).map_err(|e| LinuxError(e.to_string()))?;
    }
    if cancelled() {
        return Err(LinuxError("Setup cancelled.".into()));
    }
    crate::linux::install_compiler(&compiler_path(bottle), &data, &|| ready(bottle))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "[Bottle]\n\"Template\" = \"win10_64\"\n\n[EnvironmentVariables]\n\"WINEMSYNC\" = \"0\"\n\"DXVK_HUD\" = \"1\"\n\n\
                        [Other]\n\"X\" = \"y\"\n";

    #[test]
    fn the_environment_is_set_in_its_own_section_and_the_rest_stays() {
        assert!(!has_env(CONF));
        let out = with_env(CONF);
        assert!(has_env(&out), "{out}");
        assert!(
            out.contains("\"WINEMSYNC\" = \"1\"") && !out.contains("\"WINEMSYNC\" = \"0\""),
            "a key it had gets Encore's value"
        );
        assert!(out.contains("\"DXVK_HUD\" = \"1\"") && out.contains("[Other]\n\"X\" = \"y\""), "{out}");
        let env = out.find(ENV_SECTION).unwrap();
        let other = out.find("[Other]").unwrap();
        let overrides = out.find("\"WINEDLLOVERRIDES\" = \"winmm,dwrite,d3dcompiler_47,bcrypt=n,b\"").unwrap();
        assert!(env < overrides && overrides < other, "the added keys stay in the section: {out}");
        assert_eq!(with_env(&out), out, "set once");
    }

    #[test]
    fn a_conf_without_the_section_gets_one() {
        let out = with_env("[Bottle]\n\"Template\" = \"win10_64\"\n\n");
        assert!(out.starts_with("[Bottle]\n\"Template\" = \"win10_64\"\n\n[EnvironmentVariables]\n\"CX_GRAPHICS_BACKEND\" = \"d3dmetal\"\n"));
        assert!(has_env(&out));
    }

    #[cfg(unix)]
    #[test]
    fn the_game_starts_in_the_bottle_through_crossovers_wine() {
        let argv = command(
            Path::new("/Applications/CrossOver.app/Contents/SharedSupport/CrossOver/bin"),
            "Encore",
            Path::new("/Users/a/Azimuth"),
            "/Users/a/Azimuth/azimuth.exe",
            vec!["--skip-launcher".into()],
        );
        assert_eq!(
            argv,
            [
                "/Applications/CrossOver.app/Contents/SharedSupport/CrossOver/bin/wine",
                "--bottle",
                "Encore",
                "--workdir",
                "/Users/a/Azimuth",
                "--cx-app",
                r"Z:\Users\a\Azimuth\azimuth.exe",
                "--skip-launcher"
            ]
        );
        assert_eq!(bottle_name(Path::new("/Users/a/Library/Application Support/Encore-Dev")), "Encore-Dev");
    }

    #[test]
    fn a_bottle_is_ready_with_its_environment_and_a_native_compiler_only() {
        let d = std::env::temp_dir().join(format!("encore-crossover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(!ready(&d));
        std::fs::create_dir_all(d.join("drive_c/windows/system32")).unwrap();
        std::fs::write(d.join("system.reg"), b"").unwrap();
        std::fs::write(d.join("cxbottle.conf"), with_env(CONF)).unwrap();
        std::fs::write(compiler_path(&d), b"wine's own").unwrap();
        assert!(!ready(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}

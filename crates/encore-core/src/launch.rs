//! Starting Azimuth (launcher/fh2mp_launcher/launch.py): on Windows azimuth.exe itself; on Linux through Proton (never the system Wine by
//! itself: distro Wine usually fails Azimuth's graphics check), Wine when the player picks it, or the player's own command. The game's
//! output goes to `<cache>/game-launch.log`. Also: finding the game's processes of one Azimuth folder, and ending ones Wine left behind.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::azimuth::{EXE, Ini, Title, title_folder};
use crate::settings::Settings;

/// Wine and Proton use their own winmm.dll (Extra Options) and d3dcompiler_47.dll / DWrite.dll (the platform) unless told otherwise.
pub const WINE_DLL_OVERRIDES: &str = "winmm,dwrite,d3dcompiler_47,bcrypt=n,b";

#[derive(Debug, PartialEq)]
pub struct LaunchError(pub String);

impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LaunchError {}

const BUNDLE_PATH_VARS: [&str; 6] = [
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "PATH",
    "XDG_DATA_DIRS",
    "GIO_EXTRA_MODULES",
    "GDK_PIXBUF_MODULE_FILE",
];
const APPIMAGE_VARS: [&str; 4] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"];

/// The environment for a program that is not part of the launcher (Proton, Wine, pkexec, butler): without the AppImage's own paths in
/// it. A bundle's libstdc++ older than the one a current Mesa needs made Vulkan fail inside Proton and Azimuth say "Your graphics card or
/// driver is not supported" (FH2MP GitHub #10).
pub fn host_env() -> BTreeMap<String, String> {
    host_env_from(std::env::vars().collect())
}

pub fn host_env_from(mut env: BTreeMap<String, String>) -> BTreeMap<String, String> {
    if cfg!(windows) {
        return env;
    }
    if let Some(orig) = env.remove("LD_LIBRARY_PATH_ORIG") {
        env.insert("LD_LIBRARY_PATH".into(), orig);
    }
    let real = |p: &str| {
        std::fs::canonicalize(p)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| p.to_string())
    };
    let bundle: Vec<String> = env.get("APPDIR").filter(|d| !d.is_empty()).map(|d| real(d)).into_iter().collect();
    for k in BUNDLE_PATH_VARS {
        let Some(v) = env.get(k) else { continue };
        let keep: Vec<&str> = v
            .split(':')
            .filter(|e| !e.is_empty() && !bundle.iter().any(|b| real(e) == *b || real(e).starts_with(&format!("{b}/"))))
            .collect();
        if keep.is_empty() {
            env.remove(k);
        } else {
            let joined = keep.join(":");
            env.insert(k.into(), joined);
        }
    }
    for k in APPIMAGE_VARS {
        env.remove(k);
    }
    env
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(p),
    }
}

/// The newest `proton` script in the usual Steam compatibility-tool folders: the highest version number in the folder name wins, a name
/// without a number (Experimental) above all.
pub fn find_proton() -> Option<PathBuf> {
    find_protons().into_iter().next()
}

/// Every `proton` script in the usual Steam compatibility-tool folders, newest first (as [`find_proton`] ranks them), each once
/// (`~/.steam/steam` is usually a link to `~/.local/share/Steam`).
pub fn find_protons() -> Vec<PathBuf> {
    let roots = [
        "~/.steam/steam/compatibilitytools.d",
        "~/.local/share/Steam/compatibilitytools.d",
        "/usr/share/steam/compatibilitytools.d",
        "~/.steam/steam/steamapps/common",
        "~/.local/share/Steam/steamapps/common",
    ];
    let mut found = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for r in roots {
        let Ok(rd) = std::fs::read_dir(expand(r)) else { continue };
        for e in rd.flatten() {
            let script = e.path().join("proton");
            if script.is_file() && seen.insert(std::fs::canonicalize(&script).unwrap_or_else(|_| script.clone())) {
                found.push((e.file_name().to_string_lossy().into_owned(), script));
            }
        }
    }
    newest_first(found)
}

/// (folder name, script) ranked by the numbers in the folder name, highest first; a name without a number (Experimental) above all.
fn newest_first(found: Vec<(String, PathBuf)>) -> Vec<PathBuf> {
    let num = regex::Regex::new(r"\d+").unwrap();
    let mut ranked: Vec<(bool, Vec<u64>, PathBuf)> = found
        .into_iter()
        .map(|(name, script)| {
            let nums: Vec<u64> = num.find_iter(&name).filter_map(|m| m.as_str().parse().ok()).collect();
            (nums.is_empty(), nums, script)
        })
        .collect();
    ranked.sort();
    ranked.into_iter().rev().map(|(_, _, p)| p).collect()
}

/// The `proton` script for what the player typed in Settings: the script itself or the Proton folder. "" -> None.
pub fn resolve_proton(path: &str) -> Result<Option<PathBuf>, LaunchError> {
    let path = path.trim();
    if path.is_empty() {
        return Ok(None);
    }
    let mut p = expand(path);
    if p.is_dir() {
        p = p.join("proton");
    }
    if !p.is_file() {
        return Err(LaunchError(format!(
            "No `proton` script at {}. In Settings, pick the `proton` file inside your Proton or GE-Proton folder.",
            p.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(&p).is_ok_and(|m| m.permissions().mode() & 0o111 == 0) {
            return Err(LaunchError(format!(
                "{} is not executable. Run `chmod +x` on it, or pick the `proton` script of another Proton version.",
                p.display()
            )));
        }
    }
    Ok(Some(p))
}

/// The folder a Windows path such as C:\Games\ForzaHorizon2 refers to inside a Proton prefix (compatdata/<id>).
fn game_dir_in_prefix(prefix: &Path, win: &str) -> Option<PathBuf> {
    let b = win.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' {
        return None;
    }
    let drive = if b[0].eq_ignore_ascii_case(&b'c') { "drive_c" } else { "dosdevices" };
    Some(
        win[2..]
            .split(['\\', '/'])
            .filter(|s| !s.is_empty())
            .fold(prefix.join("pfx").join(drive), |p, s| p.join(s)),
    )
}

/// The Proton prefix (STEAM_COMPAT_DATA_PATH) that can see the game: the one Azimuth sits in, else the one holding `title`'s game folder.
pub fn detect_prefix(folder: &Path, title: &Title) -> Option<PathBuf> {
    let in_prefix = |p: &Path| -> Option<PathBuf> {
        let s = std::fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .replace('\\', "/");
        let i = s.find("/compatdata/")?;
        let rest = &s[i + "/compatdata/".len()..];
        let id = rest.split('/').next()?;
        rest[id.len()..]
            .starts_with("/pfx/")
            .then(|| PathBuf::from(&s[..i + "/compatdata/".len() + id.len()]))
    };
    if let Some(p) = in_prefix(&folder.join("x")) {
        return Some(p);
    }
    let game = Ini::read(folder).map(|i| title_folder(&i, title)).unwrap_or_default();
    if game.len() > 2 && game[..2].eq_ignore_ascii_case("Z:") {
        let host = game[2..].replace('\\', "/");
        if let Some(p) = in_prefix(&Path::new(&host).join("x"))
            && p.join("pfx").is_dir()
        {
            return Some(p);
        }
    }
    for root in crate::azimuth::steam_roots() {
        let Ok(rd) = std::fs::read_dir(root.join("steamapps").join("compatdata")) else {
            continue;
        };
        let mut pres: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        pres.sort();
        for pre in pres {
            if !game.is_empty() && game_dir_in_prefix(&pre, &game).is_some_and(|d| d.is_dir()) {
                return Some(pre);
            }
        }
    }
    None
}

/// Azimuth's caches in data/cache: its D3D12 pipeline library (read whole at start and saved whole: prod crash reports stop there "out of
/// memory", #378) and translated shaders, in MB, for every start's log line and the crash report.
pub fn cache_sizes(folder: &Path) -> Option<(u64, usize, u64)> {
    let rd = std::fs::read_dir(folder.join("data").join("cache")).ok()?;
    let (mut pipe, mut files, mut tr) = (0u64, 0usize, 0u64);
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let Ok(size) = e.metadata().map(|m| m.len()) else { continue };
        if name.starts_with("pipelines-") && name.contains(".bin") {
            pipe += size;
            files += 1;
        } else if name.starts_with("translated-") {
            tr += size;
        }
    }
    Some(((pipe + (1 << 19)) >> 20, files, (tr + (1 << 19)) >> 20))
}

/// The command: (argv, environment added, working folder).
pub type Launch = (Vec<String>, BTreeMap<String, String>, PathBuf);

/// The player's own launch command is used: chosen, or typed in while the mode is automatic.
pub(crate) fn custom(s: &Settings) -> bool {
    s.launch_mode == "custom" || (s.launch_mode == "auto" && !s.custom_command.trim().is_empty())
}

/// The prefix Proton runs the game in when the player chose none: the one that can see the game, else Encore's own `<config>/prefix`.
pub fn default_prefix(folder: &Path, title: &Title, config_dir: &Path) -> PathBuf {
    detect_prefix(folder, title).unwrap_or_else(|| config_dir.join("prefix"))
}

/// Proton and its prefix (STEAM_COMPAT_DATA_PATH) as [`build_command`] starts the game with them: the player's Proton, else the newest
/// one found; the player's prefix, else [`default_prefix`]. None when the game does not start through Proton (Windows, Wine, a custom
/// command, no Proton found).
pub fn proton_target(s: &Settings, folder: &Path, title: &Title, config_dir: &Path) -> Result<Option<(PathBuf, PathBuf)>, LaunchError> {
    if cfg!(windows) || custom(s) || !matches!(s.launch_mode.as_str(), "auto" | "proton") {
        return Ok(None);
    }
    let Some(proton) = resolve_proton(&s.proton)?.or_else(find_proton) else {
        return Ok(None);
    };
    // never the system Wine just because no Steam prefix was found: Proton makes its own prefix on first run
    let prefix = if s.prefix.is_empty() {
        default_prefix(folder, title, config_dir)
    } else {
        expand(&s.prefix)
    };
    Ok(Some((proton, prefix)))
}

/// Builds the command for this platform and the player's settings. `skip_launcher`: straight into the game, not Azimuth's own window.
pub fn build_command(
    s: &Settings,
    folder: &Path,
    title: &Title,
    extra_args: &[String],
    skip_launcher: bool,
    config_dir: &Path,
) -> Result<Launch, LaunchError> {
    let exe = folder.join(EXE).to_string_lossy().into_owned();
    let mut args: Vec<String> = if skip_launcher { vec!["--skip-launcher".into()] } else { vec![] };
    args.extend(shlex::split(&s.extra_args).unwrap_or_default());
    args.extend(extra_args.iter().cloned());
    let mut env = BTreeMap::new();
    if cfg!(windows) {
        return Ok((std::iter::once(exe).chain(args).collect(), env, folder.to_path_buf()));
    }
    let mode = s.launch_mode.as_str();
    if custom(s) {
        let tpl = s.custom_command.trim();
        if tpl.is_empty() {
            return Err(LaunchError("Set the launch command in Settings, or pick Proton/Wine.".into()));
        }
        let dir = folder.to_string_lossy();
        let argv = shlex::split(tpl)
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.replace("{exe}", &exe).replace("{dir}", &dir))
            .collect();
        env.insert("WINEDLLOVERRIDES".into(), WINE_DLL_OVERRIDES.into());
        return Ok((argv, env, folder.to_path_buf()));
    }
    // macOS: CrossOver, in Encore's bottle (crossover.rs), whatever else the mode names
    if cfg!(target_os = "macos") {
        let bin = crate::crossover::find().ok_or_else(|| LaunchError(crate::crossover::MISSING.into()))?;
        env.insert("WINEDLLOVERRIDES".into(), WINE_DLL_OVERRIDES.into());
        let argv = crate::crossover::command(&bin, &crate::crossover::bottle_name(config_dir), folder, &exe, args);
        return Ok((argv, env, folder.to_path_buf()));
    }
    if matches!(mode, "auto" | "proton") {
        if let Some((proton, prefix)) = proton_target(s, folder, title, config_dir)? {
            let _ = std::fs::create_dir_all(&prefix);
            let steam = crate::azimuth::steam_roots()
                .into_iter()
                .next()
                .unwrap_or_else(|| home().join(".local/share/Steam"));
            env.insert("STEAM_COMPAT_DATA_PATH".into(), prefix.to_string_lossy().into_owned());
            env.insert("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), steam.to_string_lossy().into_owned());
            env.insert("WINEDLLOVERRIDES".into(), WINE_DLL_OVERRIDES.into());
            let argv = [proton.to_string_lossy().into_owned(), "run".into(), exe]
                .into_iter()
                .chain(args)
                .collect();
            return Ok((argv, env, folder.to_path_buf()));
        }
        if mode == "proton" {
            return Err(LaunchError(
                "Proton not found. In Settings, set the path to the `proton` script (for example a Proton 11 or GE-Proton folder).".into(),
            ));
        }
    }
    if mode == "wine" {
        let Some(wine) = which("wine") else {
            return Err(LaunchError("Wine not found. In Settings, install Wine, or choose Proton.".into()));
        };
        env.insert("WINEDLLOVERRIDES".into(), WINE_DLL_OVERRIDES.into());
        if !s.prefix.is_empty() {
            env.insert("WINEPREFIX".into(), expand(&s.prefix).to_string_lossy().into_owned());
        }
        return Ok((
            std::iter::once(wine.to_string_lossy().into_owned())
                .chain(std::iter::once(exe))
                .chain(args)
                .collect(),
            env,
            folder.to_path_buf(),
        ));
    }
    Err(LaunchError(
        "No Proton found. Install Proton (Steam's Proton 11, or GE-Proton) and pick its `proton` script in Settings. The system Wine is not used automatically: it usually fails with \"Your graphics card or driver is not supported\". You can also choose Wine yourself or enter a custom launch command in Settings.".into(),
    ))
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|c| c.is_file()))
}

/// Starts the game with `extra_env` (from the server and the game pack) over the player's environment; the developer's own KEY=VALUE
/// lines (Settings, extra_env) win, except the token, which never travels in the environment. Offline mode and its save id are always
/// the launcher's. -> the process.
pub fn start(
    s: &Settings,
    folder: &Path,
    title: &Title,
    skip_launcher: bool,
    extra_env: &BTreeMap<String, String>,
    dirs: (&Path, &Path),
) -> Result<Child, LaunchError> {
    let (config_dir, cache_dir) = dirs;
    let (argv, env_add, cwd) = build_command(s, folder, title, &[], skip_launcher, config_dir)?;
    let mut env = host_env();
    env.extend(env_add.clone());
    env.extend(extra_env.clone());
    for line in s.extra_env.lines() {
        if let Some((k, v)) = line.trim().split_once('=')
            && !k.trim().is_empty()
            && !k.starts_with('#')
            && k.trim() != "FH2MP_TOKEN"
        {
            env.insert(k.trim().into(), v.trim().into());
        }
    }
    env.remove("FH2MP_OFFLINE");
    if extra_env.get("FH2MP_OFFLINE").is_some_and(|v| !v.is_empty()) {
        env.insert("FH2MP_OFFLINE".into(), "1".into());
        if let Some(x) = extra_env.get("FH2MP_XUID") {
            env.insert("FH2MP_XUID".into(), x.clone());
        }
    }
    env.remove("FH2MP_TOKEN");
    if let Some((mb, files, tr)) = cache_sizes(folder) {
        tracing::info!(target: "game", pipelines_mb = mb, pipelines_files = files, translated_mb = tr, "game.caches");
    }
    let _ = std::fs::create_dir_all(cache_dir);
    let log_path = cache_dir.join("game-launch.log");
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| LaunchError(format!("could not start the game: {e}")))?;
    {
        use std::io::Write;
        let _ = writeln!(
            log,
            "\n--- {}",
            argv.iter()
                .map(|a| shlex::try_quote(a).map(|q| q.into_owned()).unwrap_or_else(|_| a.clone()))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    let out = log.try_clone().map_err(|e| LaunchError(e.to_string()))?;
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .current_dir(&cwd)
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(log);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008 | 0x0000_0200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let child = cmd.spawn().map_err(|e| {
        tracing::error!(target: "game", command = %argv[0], cwd = %cwd.display(), error = %e, "game.start_failed");
        LaunchError(format!("could not start the game: {e}"))
    })?;
    // names only: the environment can hold a developer's own lines
    let names: Vec<&String> = env_add.keys().chain(extra_env.keys()).collect();
    tracing::info!(target: "game", pid = child.id(), command = %Path::new(&argv[0]).file_name().unwrap_or_default().to_string_lossy(),
        mode = %s.launch_mode, skip_launcher, cwd = %cwd.display(), env = %names.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(","), "game.started");
    Ok(child)
}

/// The process ids of azimuth.exe processes started from this Azimuth folder: on Windows by their image path, under Wine by the
/// Windows-style path in their command line.
pub fn game_processes(folder: &Path) -> Vec<u32> {
    if !folder.is_dir() {
        return vec![];
    }
    #[cfg(windows)]
    {
        let want = std::path::absolute(folder.join(EXE)).unwrap_or_default().to_string_lossy().to_lowercase();
        win::azimuth_pids(&want)
    }
    #[cfg(unix)]
    {
        proc_pids(&wine_names(&std::path::absolute(folder).unwrap_or_default(), &home()))
    }
}

/// The Windows paths Wine gives `folder`'s azimuth.exe, lowercased: under Z: (the whole file system), and on macOS under Y: too, where
/// CrossOver's bottles have the home folder (crossover.rs) and so name a path inside it.
#[cfg(unix)]
fn wine_names(folder: &Path, home: &Path) -> Vec<String> {
    let win = |drive: &str, rest: &Path| {
        Path::new(drive)
            .join(rest.strip_prefix("/").unwrap_or(rest))
            .join(EXE)
            .to_string_lossy()
            .replace('/', "\\")
            .to_lowercase()
    };
    let mut names = vec![win("z:", folder)];
    if cfg!(target_os = "macos")
        && !home.as_os_str().is_empty()
        && let Ok(rest) = folder.strip_prefix(home)
    {
        names.push(win("y:", rest));
    }
    names
}

/// The processes whose first argument is one of `want` (Wine gives a Windows program its Windows path there).
#[cfg(all(unix, not(target_os = "macos")))]
fn proc_pids(want: &[String]) -> Vec<u32> {
    let me = std::process::id();
    let Ok(rd) = std::fs::read_dir("/proc") else { return vec![] };
    rd.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| *pid != me)
        .filter(|pid| {
            std::fs::read(format!("/proc/{pid}/cmdline"))
                .ok()
                .and_then(|c| c.split(|b| *b == 0).next().map(|a| String::from_utf8_lossy(a).to_lowercase()))
                .is_some_and(|a| want.contains(&a))
        })
        .collect()
}

/// macOS has no /proc: ps's command lines, the first argument followed by the rest after a space.
#[cfg(target_os = "macos")]
fn proc_pids(want: &[String]) -> Vec<u32> {
    let me = std::process::id();
    let Ok(out) = Command::new("/bin/ps").args(["-axww", "-o", "pid=,args="]).output() else {
        return vec![];
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (pid, args) = l.trim_start().split_once(' ')?;
            let pid = pid.parse::<u32>().ok().filter(|p| *p != me)?;
            let args = args.trim_start().to_lowercase();
            want.iter()
                .any(|w| args.strip_prefix(w.as_str()).is_some_and(|r| r.is_empty() || r.starts_with(' ')))
                .then_some(pid)
        })
        .collect()
}

/// Linux: ends azimuth.exe processes of this folder that outlived the launch's process group (Wine detaches them), so a restart does not
/// leave the old game running next to the new one. Only called for the game this launcher started and is stopping. -> how many.
pub fn end_leftover_game(folder: &Path) -> usize {
    #[cfg(unix)]
    {
        let pids = game_processes(folder);
        for pid in &pids {
            let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
        }
        pids.len()
    }
    #[cfg(not(unix))]
    {
        let _ = folder;
        0
    }
}

/// Whether Azimuth's last session in `folder` stopped at its graphics check (CreateDXGIFactory2); `since` = when the game started.
pub fn gpu_check_failure(folder: &Path, since: std::time::SystemTime) -> bool {
    let log = folder.join("data").join("logs").join("azimuth.log");
    if std::fs::metadata(&log).and_then(|m| m.modified()).map_or(true, |t| t < since) {
        return false;
    }
    let Ok(data) = std::fs::read(&log) else { return false };
    let tail = String::from_utf8_lossy(&data[data.len().saturating_sub(256 * 1024)..]).into_owned();
    let lines: Vec<&str> = tail.lines().collect();
    let lines = &lines[lines.len().saturating_sub(200)..];
    let start = lines.iter().rposition(|l| l.contains(" session ") && l.contains(" began ")).unwrap_or(0);
    lines[start..].iter().any(|l| l.contains("STOPPED CreateDXGIFactory2"))
}

/// Under this much free space Azimuth's saves and caches fail with error 112 (#463, #464).
pub const DISK_LOW_BYTES: u64 = 2 << 30;

/// Free bytes on the drive of `p` (a folder that exists), None when it cannot be read.
pub fn disk_free(p: &Path) -> Option<u64> {
    if !p.is_dir() {
        return None;
    }
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        let root: Vec<u16> = format!("{}\\", s.get(..2)?).encode_utf16().chain(std::iter::once(0)).collect();
        let mut free = 0u64;
        // SAFETY: NUL-terminated root, one output.
        (unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(root.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
        } != 0)
            .then_some(free)
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("df").arg("-Pk").arg(p).output().ok()?;
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .nth(1)?
            .split_whitespace()
            .nth(3)?
            .parse::<u64>()
            .ok()
            .map(|k| k * 1024)
    }
}

/// What Play tells the player before the game starts (core.py play's start notes): a drive of the Azimuth folder or the game folder
/// with under 2 GB free (the game may fail to save), and on Windows too little room to commit what the game takes to load. Never blocks.
pub fn start_warnings(folder: &Path, title: &Title) -> Vec<String> {
    let mut out = Vec::new();
    let game = Ini::read(folder).map(|i| title_folder(&i, title)).unwrap_or_default();
    for d in [folder.display().to_string(), game] {
        if let Some(free) = disk_free(Path::new(&d))
            && free < DISK_LOW_BYTES
        {
            let drive = d.get(..2).unwrap_or(&d).to_string();
            tracing::warn!(target: "play", drive = %drive, free_mb = free >> 20, floor_mb = DISK_LOW_BYTES >> 20, "game.disk_low");
            out.push(format!(
                "Drive {drive} has only {:.1} GB free, so the game may fail to save.",
                free as f64 / (1u64 << 30) as f64
            ));
            break;
        }
    }
    use crate::memguard;
    if let Some(r) = memguard::commit_room() {
        let need = memguard::BOOT_NEED / memguard::MB;
        if r.room_mb < need {
            tracing::warn!(target: "play", room_mb = r.room_mb, limit_mb = r.limit_mb, used_mb = r.used_mb, grow_mb = r.grow_mb, need_mb = need, "game.commit_room");
            out.push(format!(
                "Windows can give the game only {:.1} GB more memory and it needs about {} GB to load. Close other programs, or make the page file larger.",
                r.room_mb as f64 / 1024.0,
                memguard::BOOT_NEED / memguard::GB
            ));
        }
    }
    out
}

/// What to tell the player when the game stopped at the graphics check: on some AMD systems the game only starts from Steam (GitHub #10).
pub fn gpu_check_advice() -> &'static str {
    if cfg!(windows) {
        ""
    } else {
        "Azimuth stopped at the graphics check (\"Your graphics card or driver is not supported\"). Your GPU is probably fine: on some AMD systems the game only starts from Steam. Workaround: leave this launcher open, add Azimuth to Steam as a non-Steam game with the launch option WINEDLLOVERRIDES=\"winmm,dwrite,d3dcompiler_47,bcrypt=n,b\" %command% , and start it from Steam."
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};

    /// The ids of azimuth.exe processes whose image is `want` (lower case, absolute).
    pub fn azimuth_pids(want: &str) -> Vec<u32> {
        let mut out = Vec::new();
        // SAFETY: a process snapshot walked with a properly sized entry; every handle opened here is closed here.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return out;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e);
            while ok != 0 {
                let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case("azimuth.exe") {
                    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
                    if !h.is_null() {
                        let mut buf = [0u16; 1024];
                        let mut len = buf.len() as u32;
                        if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0
                            && String::from_utf16_lossy(&buf[..len as usize]).to_lowercase() == want
                        {
                            out.push(e.th32ProcessID);
                        }
                        CloseHandle(h);
                    }
                }
                ok = Process32NextW(snap, &mut e);
            }
            CloseHandle(snap);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Title = Title {
        id: "1a96545b",
        name: "Forza Horizon 2",
        package: "Anthem",
        exe: "forza_durango_release_final.exe",
    };

    #[test]
    fn windows_starts_azimuth_itself() {
        let s = Settings {
            extra_args: "--fps 60 \"--name=a b\"".into(),
            ..Settings::default()
        };
        let (argv, env, cwd) = build_command(&s, Path::new("S:/Az"), &T, &[], true, Path::new("S:/cfg")).unwrap();
        if cfg!(windows) {
            assert_eq!(argv, vec!["S:/Az\\azimuth.exe", "--skip-launcher", "--fps", "60", "--name=a b"]);
            assert!(env.is_empty());
            assert_eq!(cwd, PathBuf::from("S:/Az"));
        }
        let (argv, ..) = build_command(&s, Path::new("S:/Az"), &T, &[], false, Path::new("S:/cfg")).unwrap();
        assert!(!argv.contains(&"--skip-launcher".to_string()));
    }

    #[test]
    fn prefixes_from_windows_paths() {
        assert_eq!(
            game_dir_in_prefix(Path::new("/p"), "C:\\Games\\FH2"),
            Some(PathBuf::from("/p/pfx/drive_c/Games/FH2"))
        );
        assert_eq!(game_dir_in_prefix(Path::new("/p"), "D:/x"), Some(PathBuf::from("/p/pfx/dosdevices/x")));
        assert_eq!(game_dir_in_prefix(Path::new("/p"), "relative"), None);
    }

    #[test]
    fn no_azimuth_process_for_a_folder_without_one() {
        let d = std::env::temp_dir().join(format!("encore-launch-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(game_processes(&d).is_empty());
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn wine_names_azimuth_by_its_windows_path() {
        let names = wine_names(Path::new("/Users/a/Library/Caches/Azimuth"), Path::new("/Users/a"));
        assert_eq!(names[0], r"z:\users\a\library\caches\azimuth\azimuth.exe");
        if cfg!(target_os = "macos") {
            assert_eq!(names[1..], [r"y:\library\caches\azimuth\azimuth.exe"]);
        } else {
            assert_eq!(names.len(), 1);
        }
    }

    #[test]
    fn the_graphics_check_in_azimuths_log() {
        let d = std::env::temp_dir().join(format!("encore-gpu-{}", std::process::id()));
        std::fs::create_dir_all(d.join("data/logs")).unwrap();
        let since = std::time::SystemTime::now() - std::time::Duration::from_secs(5);
        std::fs::write(
            d.join("data/logs/azimuth.log"),
            "x session 1 began at 12:00\nSTOPPED CreateDXGIFactory2 0x80004005\nx session 2 began at 12:05\nok\n",
        )
        .unwrap();
        assert!(!gpu_check_failure(&d, since), "only the last session counts");
        std::fs::write(
            d.join("data/logs/azimuth.log"),
            "x session 2 began at 12:05\nSTOPPED CreateDXGIFactory2 0x80004005\n",
        )
        .unwrap();
        assert!(gpu_check_failure(&d, since));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn protons_rank_by_the_numbers_in_their_names_experimental_first() {
        let found =
            ["Proton 9.0 (Beta)", "GE-Proton10-25", "Proton - Experimental", "Proton 11.0"].map(|n| (n.to_string(), PathBuf::from(n).join("proton")));
        let names: Vec<String> = newest_first(found.to_vec())
            .iter()
            .map(|p| p.parent().unwrap().display().to_string())
            .collect();
        assert_eq!(names, ["Proton - Experimental", "Proton 11.0", "GE-Proton10-25", "Proton 9.0 (Beta)"]);
    }

    #[test]
    fn wine_a_custom_command_and_windows_start_without_proton() {
        let cfg = Path::new("/cfg");
        for s in [
            Settings {
                launch_mode: "wine".into(),
                ..Settings::default()
            },
            Settings {
                launch_mode: "custom".into(),
                ..Settings::default()
            },
            Settings {
                custom_command: "gamescope -- wine {exe}".into(),
                ..Settings::default()
            },
        ] {
            assert_eq!(proton_target(&s, Path::new("/az"), &T, cfg), Ok(None), "{}", s.launch_mode);
        }
        if cfg!(windows) {
            assert_eq!(proton_target(&Settings::default(), Path::new("/az"), &T, cfg), Ok(None));
        }
    }
}

// (macOS starts the games through CrossOver)
#[cfg(all(test, unix, not(target_os = "macos")))]
mod proton_tests {
    use super::*;

    #[test]
    fn the_players_proton_and_prefix_are_the_ones_the_game_starts_with() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("encore-proton-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("GE-Proton10-25")).unwrap();
        let script = d.join("GE-Proton10-25/proton");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = Title {
            id: "1a96545b",
            name: "Forza Horizon 2",
            package: "Anthem",
            exe: "forza_durango_release_final.exe",
        };
        let s = Settings {
            proton: d.join("GE-Proton10-25").display().to_string(),
            prefix: d.join("pfx-own").display().to_string(),
            ..Settings::default()
        };
        let az = d.join("az");
        assert_eq!(proton_target(&s, &az, &t, &d), Ok(Some((script.clone(), d.join("pfx-own")))));
        let (argv, env, _) = build_command(&s, &az, &t, &[], true, &d).unwrap();
        assert_eq!(argv[..2], [script.display().to_string(), "run".to_string()]);
        assert_eq!(env.get("STEAM_COMPAT_DATA_PATH"), Some(&d.join("pfx-own").display().to_string()));
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(proton_target(&s, &az, &t, &d).is_err(), "a script that cannot run is the player's to fix");
        std::fs::remove_dir_all(&d).ok();
    }
}

#[cfg(all(test, unix))]
mod host_env_tests {
    use std::collections::BTreeMap;

    #[test]
    fn the_appimages_paths_leave_the_environment() {
        let env: BTreeMap<String, String> = [
            ("APPDIR", "/tmp/.mount_enc"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_enc/usr/lib:/opt/lib"),
            ("LD_LIBRARY_PATH_ORIG", "/usr/lib32"),
            ("PATH", "/tmp/.mount_enc/usr/bin:/usr/bin"),
            ("XDG_DATA_DIRS", "/tmp/.mount_enc/usr/share"),
            ("APPIMAGE", "/home/a/Encore.AppImage"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let out = super::host_env_from(env);
        assert_eq!(out.get("LD_LIBRARY_PATH").map(String::as_str), Some("/usr/lib32"));
        assert_eq!(out.get("PATH").map(String::as_str), Some("/usr/bin"));
        assert!(!out.contains_key("XDG_DATA_DIRS") && !out.contains_key("APPDIR") && !out.contains_key("APPIMAGE"));
    }
}

//! Crash reports (launcher/fh2mp_launcher/crashreport.py): notice that the game crashed, collect what the player is shown and sends, scrub
//! it. What a game adds (its fields, its logs, its known causes, the other games it must not report) comes from the game pack.
//!
//! What counts as a crash: Azimuth's log says `CRASHED` or `STOPPED` in its last session, or it wrote a minidump since the last report,
//! or the mod platform wrote its own report, or the memory watch ended the game. The graphics-check stop (CreateDXGIFactory2) has its own
//! advice and is not reported, and neither is a crash of another game started by the same Azimuth (#470).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;
use serde_json::{Value, json};

pub const MAX_FILE: usize = 2 << 20;
pub const MAX_TEXT: usize = 8 << 20;
pub const MAX_FILES: usize = 64;
/// Combined Azimuth and matching mod platform dumps.
pub const MAX_DUMP: u64 = 32 << 20;
/// The system's commit charge share the watch saw: its limit was reached.
pub const COMMIT_FULL_PCT: u64 = 95;

fn re(p: &str) -> Regex {
    Regex::new(p).expect("pattern")
}

macro_rules! lazy_re {
    ($name:ident, $p:expr) => {
        fn $name() -> &'static Regex {
            static R: OnceLock<Regex> = OnceLock::new();
            R.get_or_init(|| re($p))
        }
    };
}

lazy_re!(fail_re, r"\b(CRASHED|STOPPED)\b");
lazy_re!(began_re, r"\bsession \S+ began \d{4}-\d\d-\d\d [\d:]+ UTC: (.*)$");
lazy_re!(
    gpu_re,
    r"\bgraphics adapter (.+?) \(vendor 0x[0-9a-fA-F]+, device 0x[0-9a-fA-F]+\), driver ([^;\s]+)"
);
lazy_re!(game_folder_re, r"\bsettings: .*; game folder (.+?), from its title's section\b");
lazy_re!(oom_re, r"(?i)out of memory|0x8007000e|game\+0x125d9e8");

fn scrubs() -> &'static [(Regex, &'static str)] {
    static R: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    R.get_or_init(|| {
        vec![
            // the player's account name is in file paths; a session token never leaves the machine
            (re(r#"(?i)([A-Z]:[\\/]+(?:Users|home)[\\/]+)[^\\/\r\n"'<>|:]+([\\/])"#), "${1}<user>${2}"),
            (re(r#"((?:/home|/Users)/)[^/\s"'<>|:]+"#), "${1}<user>"),
            (re(r"\bfh2\.[A-Za-z0-9_.\-]{16,}"), "<token>"),
            (re(r"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:@]+:[^/\s@]+@"), "${1}<credentials>@"),
            (re(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}"), "<email>"),
            (
                re(r"(?i)\b(authorization|proxy-authorization|x-fh2mp-token|cookie|set-cookie)(\s*[:=]\s*)[^\r\n]+"),
                "${1}${2}<secret>",
            ),
            (re(r#"(?i)\b(bearer|basic|xbl3\.0)\s+[^\s"']{8,}"#), "${1} <secret>"),
            (
                re(r"(?i)\b(recovery[_-]?\w*|mnemonic|seed[ _-]?phrase)(\s*[=:]\s*)[^\r\n]+"),
                "${1}${2}<secret>",
            ),
            (
                re(r#"(?i)\b(password|passwd|pwd|secret|token|api[_-]?key|private[_-]?key|seed)(\s*[=:]\s*)("[^"]*"|'[^']*'|[^\s,;]+)"#),
                "${1}${2}<secret>",
            ),
            (
                re(r"(?i)(?:^|[^\w:])((?:[23][0-9a-f]{3}|f[cd][0-9a-f]{2}|fe80)(?::[0-9a-f]{0,4}){2,7})(?:$|[^\w:])"),
                "",
            ),
        ]
    })
}

/// IPv4 addresses (not loopback, not version numbers such as a driver or game build) and long base64 runs (keys, seeds) are judged one by
/// one; the regex crate has no look-around, so these two are done by hand.
fn scrub_ips_and_keys(text: &str) -> String {
    static IP: OnceLock<Regex> = OnceLock::new();
    let ip = IP.get_or_init(|| re(r"(?:25[0-5]|2[0-4]\d|1?\d?\d)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}"));
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in ip.find_iter(text) {
        let before = text[..m.start()].chars().next_back();
        let after = text[m.end()..].chars().next();
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.');
        if word(before) || word(after) {
            continue;
        }
        let s = m.as_str();
        // up to 12 bytes before, from a character boundary (a gamertag or folder name in another script is several bytes a letter)
        let ctx = text[text.floor_char_boundary(m.start().saturating_sub(12))..m.start()].to_lowercase();
        let ctx = ctx.trim_end_matches([' ', '=', ':']);
        let keep = s.starts_with("127.")
            || s.starts_with("0.")
            || s.ends_with(".0")
            || s == "1.0.0.64"
            || ["version", "driver", "build", "ver", "v"].iter().any(|w| ctx.ends_with(w));
        if !keep {
            out.push_str(&text[last..m.start()]);
            out.push_str("<ip>");
            last = m.end();
        }
    }
    out.push_str(&text[last..]);
    static B64: OnceLock<Regex> = OnceLock::new();
    let b64 = B64.get_or_init(|| re(r"[A-Za-z0-9+/_-]{40,}={0,2}"));
    let text = out;
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in b64.find_iter(&text) {
        let before = text[..m.start()].chars().next_back();
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || "+/_-".contains(c)) {
            continue;
        }
        let s = m.as_str();
        let key = s.matches('/').count() < 2
            && s.chars().any(|c| c.is_ascii_lowercase())
            && s.chars().any(|c| c.is_ascii_uppercase())
            && s.chars().any(|c| c.is_ascii_digit());
        if key {
            out.push_str(&text[last..m.start()]);
            out.push_str("<secret>");
            last = m.end();
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Personal data and secrets out of a log, before anything is shown or sent. Patterns cannot promise to catch everything, which is why a
/// public issue gets only a summary.
pub fn scrub(text: &str) -> String {
    let mut t = text.to_string();
    for (i, (r, rep)) in scrubs().iter().enumerate() {
        t = if i == 9 {
            // IPv6: keep the characters around the address
            r.replace_all(&t, |c: &regex::Captures| c[0].replace(&c[1], "<ip>")).into_owned()
        } else {
            r.replace_all(&t, *rep).into_owned()
        };
    }
    scrub_ips_and_keys(&t)
}

/// The last `limit` bytes of a text file, from a line start; "" when unreadable. Only those bytes are read (a log can be hundreds of MB).
pub fn read_tail(path: &Path, limit: usize) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let Ok(len) = f.metadata().map(|m| m.len()) else { return String::new() };
    let skip = len.saturating_sub(limit as u64);
    let mut data = Vec::new();
    if f.seek(SeekFrom::Start(skip)).is_err() || f.take(limit as u64).read_to_end(&mut data).is_err() {
        return String::new();
    }
    let mut d = &data[..];
    if skip > 0
        && let Some(i) = d.iter().position(|b| *b == b'\n')
    {
        d = &d[i + 1..];
    }
    String::from_utf8_lossy(d).into_owned()
}

/// The end of `text` that fits in `limit` bytes, from a line start.
pub fn cut(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let tail = &text[start..];
    tail.find('\n').map_or(tail, |i| &tail[i + 1..]).to_string()
}

fn last_session(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().rposition(|l| began_re().is_match(l)).unwrap_or(0);
    lines[start..].to_vec()
}

fn session_start(lines: &[&str]) -> Option<f64> {
    let r = re(r"\bbegan (\d{4}-\d\d-\d\d [\d:]+) UTC:");
    lines.iter().filter(|l| began_re().is_match(l)).find_map(|l| {
        let c = r.captures(l)?;
        chrono::NaiveDateTime::parse_from_str(&c[1], "%Y-%m-%d %H:%M:%S")
            .ok()
            .map(|t| t.and_utc().timestamp() as f64)
    })
}

fn mtime(p: &Path) -> f64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64())
}

fn newest(dir: &Path, ext: &str, after: f64) -> Option<(PathBuf, f64)> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)))
        .map(|p| {
            let t = mtime(&p);
            (p, t)
        })
        .filter(|(_, t)| *t > after)
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// What was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Crash {
    pub folder: PathBuf,
    /// The failure line from azimuth.log ("" when there is none).
    pub line: String,
    pub dump: Option<PathBuf>,
    /// When it happened (epoch seconds).
    pub when: f64,
    /// The newest file time of the evidence: once handled, nothing older is offered again.
    pub seen: f64,
    /// The mod platform's own crash report (call stack, hooks).
    pub mod_crash: Option<PathBuf>,
    /// The game folder the crashed session started (Azimuth's settings line).
    pub game: String,
    /// The memory watch's summary of that game.
    pub memory: Option<Value>,
}

pub fn logs_dir(folder: &Path) -> PathBuf {
    folder.join("data").join("logs")
}

/// The newest failure Azimuth recorded after `since`. `mod_crashes`: the mod platform's report folder (relative to the Azimuth folder; "" for a
/// game with none).
pub fn find_crash(folder: &Path, since: f64, mod_crashes: &str) -> Option<Crash> {
    if !folder.is_dir() {
        return None;
    }
    let d = logs_dir(folder);
    let dump = newest(&d, "dmp", since);
    let mut mod_crash = if mod_crashes.is_empty() {
        None
    } else {
        newest(&folder.join(mod_crashes), "txt", since)
    };
    let log = d.join("azimuth.log");
    let mut log_t = mtime(&log);
    let (mut line, mut session_text, mut next_t) = (String::new(), String::new(), None);
    if log_t > since {
        let text = read_tail(&log, MAX_FILE);
        let lines: Vec<&str> = text.lines().collect();
        let fail_of = |s: &[&str]| {
            s.iter()
                .find(|l| fail_re().is_match(l) && !l.contains("CreateDXGIFactory2"))
                .map(|l| l.to_string())
                .unwrap_or_default()
        };
        let mut session = last_session(&text);
        line = fail_of(&session);
        if let Some((dp, _)) = &dump
            && line.is_empty()
        {
            let marker = dp.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let Some(end) = lines.iter().rposition(|l| l.contains("crash dump ") && l.contains(&marker)) {
                let start = lines[..end].iter().rposition(|l| began_re().is_match(l)).unwrap_or(0);
                session = lines[start..end].to_vec();
                next_t = session_start(&lines[end + 1..]);
                line = fail_of(&session);
            }
        }
        session_text = session.join("\n");
    }
    // a crash before the platform starts cannot make a new mod report: a previous session's stack is not attached to a newer crash
    let session: Vec<&str> = session_text.lines().collect();
    let start_t = session_start(&session);
    if let Some((_, mt)) = &mod_crash
        && (start_t.is_some_and(|s| *mt < s) || next_t.is_some_and(|n| *mt >= n))
    {
        mod_crash = None;
    }
    let guard_log = folder.join(crate::memguard::STOP_FILE);
    let guard_t = mtime(&guard_log);
    if guard_t > since && line.is_empty() {
        line = read_tail(&guard_log, 4096)
            .lines()
            .rfind(|l| l.contains("STOPPED"))
            .unwrap_or("")
            .to_string();
        if !line.is_empty() {
            log_t = log_t.max(guard_t);
        }
    }
    if dump.is_none() && line.is_empty() && mod_crash.is_none() {
        return None;
    }
    // #569: a dump with no session in azimuth.log since it, no failure line and no mod report is an old crash whose logs are gone
    if let Some((dp, _)) = &dump
        && line.is_empty()
        && mod_crash.is_none()
        && log_t <= since
    {
        static TOLD: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
        let mut told = TOLD.lock().unwrap_or_else(|p| p.into_inner());
        if !told.contains(dp) {
            tracing::info!(target: "crash", dump = %dp.display(), why = "azimuth.log has no session since the dump, no failure line, no mod report",
                then = "not offered", "crash.no_evidence");
            told.push(dp.clone());
        }
        return None;
    }
    let (dump_t, mod_t) = (dump.as_ref().map_or(0.0, |d| d.1), mod_crash.as_ref().map_or(0.0, |m| m.1));
    let when = [dump_t, log_t, mod_t].into_iter().find(|t| *t > 0.0).unwrap_or(0.0);
    let game = session
        .iter()
        .rev()
        .find_map(|l| game_folder_re().captures(l).map(|c| c[1].trim().to_string()))
        .unwrap_or_default();
    Some(Crash {
        folder: folder.to_path_buf(),
        line,
        dump: dump.map(|d| d.0),
        when,
        // everything read for it: azimuth.log is written after the dump (its "wrote crash dump" line and the session's end), so a crash
        // answered up to the dump only came back from the log at the next look
        seen: dump_t.max(mod_t).max(log_t),
        mod_crash: mod_crash.map(|m| m.0),
        game,
        memory: None,
    })
}

/// The crash to offer a report for (crashreport.py check), or None. The first call only notes the time (crashes from before the launcher
/// knew about reports are not offered); with the question turned off (`crash_report_ask`) nothing is offered and the time moves on, so
/// turning it on later does not bring old ones. Only the last session in azimuth.log counts: a later launch supersedes old dump files.
/// Saves the settings when it moved the time (`dir`, `dev`: Settings::edit).
pub fn check(settings: &mut crate::settings::Settings, dir: &Path, dev: bool, now: f64, mod_crashes: &str) -> Option<Crash> {
    let folder = PathBuf::from(&settings.azimuth_dir);
    check_in(settings, &folder, dir, dev, now, mod_crashes)
}

/// `check` in the Azimuth folder `folder` (a game with its own folder: Forza Horizon 3's `games.fh3.azimuth_dir`). One time
/// (`crash_handled`) serves every folder: it says up to when the player has answered.
pub fn check_in(settings: &mut crate::settings::Settings, folder: &Path, dir: &Path, dev: bool, now: f64, mod_crashes: &str) -> Option<Crash> {
    if settings.crash_handled <= 0.0 || !settings.crash_report_ask {
        settings.crash_handled = now;
        if let Err(e) = crate::settings::Settings::edit(dir, dev, |s| s.crash_handled = now) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
        return None;
    }
    let text = read_tail(&logs_dir(folder).join("azimuth.log"), MAX_FILE);
    let start = session_start(&last_session(&text)).unwrap_or(0.0);
    find_crash(folder, settings.crash_handled.max(start), mod_crashes)
}

/// The player answered the offer for `crash` (sent it or not): nothing up to its evidence is offered again.
pub fn handled(settings: &mut crate::settings::Settings, dir: &Path, dev: bool, crash: &Crash) {
    let t = settings.crash_handled.max(crash.seen);
    settings.crash_handled = t;
    if let Err(e) = crate::settings::Settings::edit(dir, dev, |s| s.crash_handled = s.crash_handled.max(t)) {
        tracing::warn!(target: "settings", error = %e, "settings.not_saved");
    }
}

/// (system, GPU, driver) from the last session in azimuth.log.
pub fn session_info(log_text: &str) -> (String, String, String) {
    let (mut system, mut gpu, mut driver) = Default::default();
    let prefix = re(r"^Azimuth \S+ \([^)]*\) on ");
    for l in last_session(log_text) {
        if let Some(c) = began_re().captures(l) {
            system = prefix.replace(&c[1], "").trim().to_string();
        }
        if let Some(c) = gpu_re().captures(l) {
            gpu = c[1].to_string();
            driver = c[2].to_string();
        }
    }
    (system, gpu, driver)
}

/// (adapter names, driver versions), each joined with " + " for several chips: Windows' display adapter class in the registry; Linux's
/// PCI ids and kernel driver.
pub fn system_gpu() -> (String, String) {
    #[cfg(windows)]
    {
        win_gpu()
    }
    #[cfg(not(windows))]
    {
        let mut names = Vec::new();
        let Ok(rd) = std::fs::read_dir("/sys/bus/pci/devices") else {
            return Default::default();
        };
        let mut devs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        devs.sort();
        for dev in devs {
            let rd = |n: &str| std::fs::read_to_string(dev.join(n)).map(|s| s.trim().to_string()).unwrap_or_default();
            if !rd("class").starts_with("0x03") {
                continue;
            }
            let drv = std::fs::canonicalize(dev.join("driver"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default();
            names.push(format!(
                "PCI {}:{}{}",
                rd("vendor"),
                rd("device"),
                if drv.is_empty() { String::new() } else { format!(" ({drv})") }
            ));
        }
        (names.join(" + "), String::new())
    }
}

#[cfg(windows)]
fn win_gpu() -> (String, String) {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    };
    const NOT_A_GPU: [&str; 7] = [
        "Microsoft Basic",
        "Microsoft Remote",
        "Remote Display",
        "Virtual Display",
        "Parsec",
        "Meta Virtual",
        "IddSample",
    ];
    let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let class = w("SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}");
    let (mut names, mut versions) = (Vec::new(), Vec::new());
    // SAFETY: registry reads into sized buffers; the opened key is closed.
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, class.as_ptr(), 0, KEY_READ, &mut k) != 0 {
            return Default::default();
        }
        let get = |sub: &[u16], v: &str| -> String {
            let mut buf = [0u16; 512];
            let mut size = (buf.len() * 2) as u32;
            let vn = w(v);
            if RegGetValueW(
                k,
                sub.as_ptr(),
                vn.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            ) != 0
            {
                return String::new();
            }
            let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..n]).trim().to_string()
        };
        for i in 0..64u32 {
            let mut name = [0u16; 64];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(
                k,
                i,
                name.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) != 0
            {
                break;
            }
            let sub = String::from_utf16_lossy(&name[..len as usize]);
            if !sub.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let subw = w(&sub);
            let (desc, ver) = (get(&subw, "DriverDesc"), get(&subw, "DriverVersion"));
            if !desc.is_empty() && !NOT_A_GPU.iter().any(|x| desc.starts_with(x)) && !names.contains(&desc) {
                names.push(desc);
                versions.push(ver);
            }
        }
        RegCloseKey(k);
    }
    (
        names.join(" + "),
        versions.into_iter().filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" + "),
    )
}

/// A cause outside the launcher a report can name by itself: where to look ("crash" = the failure line and the mod platform's report,
/// "stack" = only that report's call stack frames, "log" = the last session of azimuth.log), patterns that must all match, the advice.
pub type Cause = (&'static str, &'static [&'static str], &'static str);

/// The causes every game under Azimuth can have.
pub const RTSS: Cause = (
    "crash",
    &[r"RTSSHooks64\.dll"],
    "RivaTuner Statistics Server (the on-screen display of MSI Afterburner) crashed the game. Turn it off for azimuth.exe: in RivaTuner, add azimuth.exe and set its Application detection level to None, then play again.",
);
pub const MIXED_AZIMUTH: Cause = (
    "crash",
    &[r"avcodec-62\.dll is not the one this Azimuth ships"],
    "Azimuth's own files in this folder come from different Azimuth versions. Run the launcher's setup and install Azimuth into this folder again: your settings, saves and mods stay.",
);
pub const BINDING_TIER: Cause = (
    "crash",
    &[r"resource binding tier is below 3"],
    "Your graphics card or its driver doesn't support Direct3D 12 resource binding tier 3, which Azimuth needs. Update the graphics driver. On a laptop with two graphics chips, set azimuth.exe to High performance in Windows Settings > System > Display > Graphics. Older graphics cards can't run the game.",
);
pub const DEVICE_REMOVED: Cause = (
    "crash",
    &[r"\bD3D12 device removed\b"],
    "The graphics driver reset while the game ran. Update the graphics driver, remove any GPU overclock and close overlays and other heavy programs, then play again.",
);
/// #606 (report `d69b4a45c87ba89f`, FH3): Azimuth stopped at startup because CreateSwapChainForHwnd on its D3D12 queue was denied. Medal's
/// capture hook (medal-hook64-v2.dll) was loaded in both stopped sessions and absent from the working ones on that PC, so Medal is the
/// likely trigger (inferred); the advice names the capture tools rather than only the one report's DLL. Detected regardless of the game,
/// and the text is the crash line, which exists on both titles.
pub const SWAP_CHAIN_DENIED: Cause = (
    "crash",
    &[r"CreateSwapChainForHwnd.*0x80070005"],
    "Azimuth could not make its window's swap chain because a capture or overlay tool held it. Medal is the likely one (it was loaded in both sessions that stopped this way, #606), but RTSS and other overlays hook the swap chain too. Close Medal and any other capture or overlay tool, check their tray icons are gone, then play again. If it still fails, update the graphics driver and reinstall Azimuth through the launcher.",
);
/// Windows' ERROR_DISK_FULL, or Azimuth's local save store refusing a write (report aa067ddc0a07481d: "local save update failed: Local save
/// quota or disk space exhausted" every second until the game stopped).
pub const DISK_FULL: Cause = (
    "log",
    &[r"\berror 112\b|Local save quota or disk space exhausted"],
    "The drive with Azimuth or the game is full, so saves and caches could not be written. Free some space on it, then play again.",
);

/// #573 (report 8b4e6fb72c1959bf, Proton): Azimuth's reads of the game's own files failed (error 1 on a car's archive, error 6 on a map chunk)
/// and the game crashed on the car data that never arrived.
pub const FILE_READS: Cause = (
    "log",
    &[r"\bgame file read failed: Mount\\"],
    "Azimuth could not read some of the game's own files from the drive. Check the drive for errors and verify or reinstall the game files. On Linux, keep the game on a Linux file system (ext4, btrfs) rather than an NTFS or exFAT drive.",
);

/// #615/#620 (report 00da944f191a28d1, one PC, 14 starts): a pipeline of Azimuth's D3D12 pipeline library in data/cache could not be
/// loaded back (E_OUTOFMEMORY, 0x8007000e, with plenty of memory: the library was saved by a session at 99% commit) and Azimuth's
/// pipelines thread ended in terminate (0xc0000409). Play sets the library aside before the next start (launch::set_aside_pipeline_cache).
pub const PIPELINE_CACHE: Cause = (
    "log",
    &[
        r"graphics pipeline \S+ not stored .*load HRESULT=0x8007000e",
        r"CRASHED exception 0xc0000409 .*\(Azimuth pipelines\)",
    ],
    "Azimuth's saved graphics pipelines (its shader cache) are damaged, and the game stopped while loading them. The launcher sets that cache aside when you next press Play: the pipelines-*.bin files in Azimuth's data\\cache folder are renamed to .bin.bad, nothing is deleted. Azimuth then builds a new cache, so the first minutes may stutter.",
);

/// #626 (report 3861b6c627eb9a83): the PC had no default playback device, and the game's sound start threw a C++ exception (0xe06d7363)
/// nothing caught, three starts in a row.
pub const NO_AUDIO_OUTPUT: Cause = (
    "log",
    &[r"audio: no default output, HRESULT 0x80070490"],
    "Windows has no default playback device, so the game's sound could not start. Connect speakers or headphones, or set a default playback device in Windows Settings > System > Sound > Output, then play again.",
);

/// Whether the last session in the Azimuth folder's azimuth.log has every pattern of the "log" cause `cause`.
pub fn in_last_session(folder: &Path, cause: &Cause) -> bool {
    let text = last_session(&read_tail(&logs_dir(folder).join("azimuth.log"), MAX_FILE)).join("\n");
    cause.1.iter().all(|p| Regex::new(&format!("(?i){p}")).is_ok_and(|r| r.is_match(&text)))
}

/// The crash is an out-of-memory one and the watch saw the system's commit charge at its limit.
pub fn commit_full(crash: &Crash) -> bool {
    crash
        .memory
        .as_ref()
        .and_then(|m| m["sys_commit_pct"].as_u64())
        .is_some_and(|p| p >= COMMIT_FULL_PCT)
        && oom_re().is_match(&crash.line)
}

/// What to tell the player when the crash names a known cause, else "".
pub fn known_cause(crash: &Crash, causes: &[Cause]) -> String {
    if commit_full(crash) {
        let size = crash
            .memory
            .as_ref()
            .and_then(|m| m["commit_limit_mb"].as_u64())
            .map(|l| format!(" ({:.0} GB: RAM plus the page file)", l as f64 / 1024.0))
            .unwrap_or_default();
        return format!(
            "Windows ran out of memory for programs{size}. Close other programs while you play, and make the page file larger: Windows Settings > System > About > Advanced system settings > Performance Settings > Advanced > Virtual memory: System managed size, on a drive with at least 20 GB free."
        );
    }
    let mod_text = crash.mod_crash.as_deref().map(|p| read_tail(p, 64_000)).unwrap_or_default();
    let frames: Vec<String> = mod_text
        .find("call stack:")
        .map(|i| {
            re(r"(?m)^\s*\d+\s+(\S+)")
                .captures_iter(&mod_text[i..])
                .map(|c| c[1].to_string())
                .collect()
        })
        .unwrap_or_default();
    let crash_text = format!("{}\n{mod_text}", crash.line);
    let stack = frames.join("\n");
    let mut log: Option<String> = None;
    for (where_, patterns, advice) in causes {
        let text = match *where_ {
            "stack" => stack.clone(),
            "log" => log
                .get_or_insert_with(|| last_session(&read_tail(&logs_dir(&crash.folder).join("azimuth.log"), MAX_FILE)).join("\n"))
                .clone(),
            _ => crash_text.clone(),
        };
        let flags = if *where_ == "stack" { "(?im)" } else { "(?i)" };
        if patterns
            .iter()
            .all(|p| Regex::new(&format!("{flags}{p}")).is_ok_and(|r| r.is_match(&text)))
        {
            return advice.to_string();
        }
    }
    String::new()
}

/// The report's Memory field.
pub fn memory_text(mem: Option<&Value>) -> String {
    let Some(m) = mem else { return "not measured".into() };
    let gb = |v: &Value| v.as_u64().map_or("?".to_string(), |mb| format!("{:.1} GB", mb as f64 / 1024.0));
    // no process commits more than the system's limit: a peak above it is a misreading (report 00da944f191a28d1: "192 GB" of an 18 GB limit)
    let peak = m["peak_mb"].as_u64().filter(|p| m["commit_limit_mb"].as_u64().is_none_or(|l| *p <= l));
    let mut out = match peak {
        Some(p) => format!("game peak {} of {} RAM", gb(&p.into()), gb(&m["ram_mb"])),
        None => format!("game peak not measured, {} RAM", gb(&m["ram_mb"])),
    };
    if let Some(p) = m["sys_commit_pct"].as_u64() {
        out += &format!(", system commit peak {p}% of {}", gb(&m["commit_limit_mb"]));
    }
    if !m["min_free_mb"].is_null() {
        out += &format!(", free RAM low {}", gb(&m["min_free_mb"]));
    }
    if let Some(hs) = m["holders"].as_array().filter(|h| !h.is_empty()) {
        let top: Vec<String> = hs
            .iter()
            .map(|h| format!("{} {}", h["name"].as_str().unwrap_or("?"), gb(&h["commit_mb"])))
            .collect();
        out += &format!(", most commit: {}", top.join(", "));
    }
    out
}

/// The memory watch's summary of the crashed game (settings last_game_memory), when that game ended within 2 min before to 30 min after.
pub fn game_memory(last_game_memory: &Value, crash: &Crash) -> Option<Value> {
    let ended = last_game_memory["ended"].as_f64()?;
    (-120.0..=1800.0).contains(&(ended - crash.when)).then(|| last_game_memory.clone())
}

/// One report, exactly as it will be sent.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// (label shown, payload key, value) in the order the player sees them.
    pub fields: Vec<(String, String, String)>,
    /// (name, local path, text sent).
    pub files: Vec<(String, PathBuf, String)>,
    pub dump: Option<Vec<u8>>,
    pub dump_path: Option<PathBuf>,
    pub dump_note: String,
    pub attachments: Vec<(String, PathBuf, Vec<u8>)>,
    pub notes: Vec<String>,
    /// known_cause(): what the player can do about it.
    pub hint: String,
}

impl Report {
    /// The body of POST /v1/crash-reports.
    pub fn payload(&self) -> Value {
        let fields: serde_json::Map<String, Value> = self.fields.iter().map(|(_, k, v)| (k.clone(), json!(v))).collect();
        let files: serde_json::Map<String, Value> = self
            .files
            .iter()
            .filter(|f| !f.2.is_empty())
            .map(|(n, _, t)| (n.clone(), json!(t)))
            .collect();
        let mut body = json!({"v": 1, "fields": fields, "files": files});
        if let Some(d) = &self.dump {
            body["dump"] = json!(STANDARD.encode(d));
        } else if !self.dump_note.is_empty() {
            body["dumpStatus"] = json!(self.dump_note);
        }
        if !self.attachments.is_empty() {
            body["attachments"] = Value::Object(self.attachments.iter().map(|(n, _, d)| (n.clone(), json!(STANDARD.encode(d)))).collect());
        }
        body
    }

    /// (label, path, bytes sent) for the player's list; with `preview` the text files are written there exactly as they will be sent.
    pub fn sizes(&self, preview: Option<&Path>) -> Vec<(String, Option<PathBuf>, usize)> {
        let mut out = Vec::new();
        for (n, p, t) in self.files.iter().filter(|f| !f.2.is_empty()) {
            let shown = match preview {
                Some(dir) => std::fs::create_dir_all(dir)
                    .and_then(|_| std::fs::write(dir.join(n), t))
                    .ok()
                    .map(|_| dir.join(n)),
                None => Some(p.clone()),
            };
            out.push((n.clone(), shown, t.len()));
        }
        if let Some(d) = &self.dump {
            out.insert(1.min(out.len()), ("crashdump".into(), self.dump_path.clone(), d.len()));
        } else if !self.dump_note.is_empty() {
            out.insert(
                1.min(out.len()),
                (format!("Crash dump not attached: {}", self.dump_note), self.dump_path.clone(), 0),
            );
        }
        out.extend(self.attachments.iter().map(|(n, p, d)| (n.clone(), Some(p.clone()), d.len())));
        out.extend(self.notes.iter().map(|n| (n.clone(), None, 0)));
        out
    }
}

/// The .log files directly in `dir` (sorted).
fn logs_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("log")))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The diagnostic logs of known folders only (no saves, session or config files, binaries). `game_dirs` are the game's log folders
/// relative to the Azimuth folder; a `/*` at the end means each subfolder, of which a `platform-logs` keeps only its newest `keep_newest`.
pub fn diagnostic_logs(folder: &Path, used: &mut Vec<PathBuf>, game_dirs: &[&str], keep_newest: usize) -> Vec<(String, PathBuf)> {
    let mut found: Vec<PathBuf> = Vec::new();
    for d in [".", "data/logs", "data/bin"].iter().chain(game_dirs) {
        if let Some(parent) = d.strip_suffix("/*") {
            let Ok(rd) = std::fs::read_dir(folder.join(parent)) else { continue };
            let mut subs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            subs.sort();
            for s in subs {
                let mut l = logs_in(&s);
                if s.file_name().is_some_and(|n| n.eq_ignore_ascii_case("platform-logs")) {
                    l.sort_by(|a, b| mtime(b).total_cmp(&mtime(a)));
                    l.truncate(keep_newest);
                    l.sort();
                }
                found.extend(l);
            }
        } else {
            found.extend(logs_in(&folder.join(d)));
        }
    }
    let skip = re(r"(?i)^infinity(?:[.-].*)?\.log$");
    let mut names: Vec<String> = ["azimuth.log", "fh2mp.log", "platform.log", "mod-crash.txt", "launcher.log"]
        .map(String::from)
        .to_vec();
    let mut out = Vec::new();
    let root = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    for p in found {
        let base = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Ok(real) = std::fs::canonicalize(&p) else { continue };
        if skip.is_match(&base) || used.contains(&real) || !real.starts_with(&root) {
            continue;
        }
        used.push(real);
        let mut safe: String = base
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '_' })
            .collect();
        safe = safe.replace("..", "_");
        let safe: String = safe.chars().rev().take(70).collect::<Vec<_>>().into_iter().rev().collect();
        let safe = if safe.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            safe
        } else {
            format!("log-{safe}")
        };
        let (stem, ext) = match safe.rfind('.') {
            Some(i) => (safe[..i].to_string(), safe[i..].to_string()),
            None => (safe.clone(), String::new()),
        };
        let mut name = safe.clone();
        let mut n = 2;
        while names.contains(&name.to_lowercase()) {
            name = format!("{stem}-{n}{ext}");
            n += 1;
        }
        names.push(name.to_lowercase());
        out.push((name, p));
    }
    out
}

pub fn human_size(n: u64) -> String {
    if n >= 1024 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

/// What a game adds to a report.
pub struct GameParts<'a> {
    /// (label, payload key, value) after the common ones.
    pub fields: Vec<(String, String, String)>,
    /// (name, path) of its own logs, attached first.
    pub logs: Vec<(String, PathBuf)>,
    /// Its log folders for diagnostic_logs.
    pub log_dirs: &'a [&'a str],
    /// Its known causes, in the order they are checked.
    pub causes: &'a [Cause],
}

/// The report for `crash`: the fields and files exactly as they will be sent (paths scrubbed, big logs cut to their end).
pub fn build(crash: &mut Crash, launcher_log: &Path, last_game_memory: &Value, launcher: &str, player: &str, game: GameParts) -> Report {
    let folder = crash.folder.clone();
    let az_path = logs_dir(&folder).join("azimuth.log");
    let full = scrub(&read_tail(&az_path, 4_000_000));
    crash.memory = game_memory(last_game_memory, crash);
    let (system, mut gpu, mut driver) = session_info(&full);
    if gpu.is_empty() {
        let (g, d) = system_gpu();
        gpu = g;
        if driver.is_empty() {
            driver = d;
        }
    }
    let info = crate::azimuth::inspect(&folder);
    let when = chrono::DateTime::from_timestamp(crash.when as i64, 0)
        .map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_default();
    let f = |l: &str, k: &str, v: String| (l.to_string(), k.to_string(), v);
    let or_unknown = |s: String| if s.is_empty() { "unknown".to_string() } else { s };
    let mut fields = vec![
        f("Date", "date", when),
        f(
            "System",
            "system",
            if system.is_empty() {
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
            } else {
                system
            },
        ),
        f("GPU", "gpu", or_unknown(gpu)),
        f("Driver's version", "driver", or_unknown(driver)),
        f("Memory", "memory", memory_text(crash.memory.as_ref())),
        f("Launcher version", "launcher", launcher.to_string()),
        f("Azimuth version", "azimuth", or_unknown(info.version)),
    ];
    fields.extend(game.fields);
    fields.push(f("Your FH2MP name", "name", or_unknown(player.to_string())));
    let mut candidates: Vec<(String, PathBuf)> = vec![("azimuth.log".into(), az_path.clone())];
    candidates.extend(game.logs);
    if let Some(m) = &crash.mod_crash {
        candidates.push(("mod-crash.txt".into(), m.clone()));
    }
    candidates.push(("launcher.log".into(), launcher_log.to_path_buf()));
    let mut used: Vec<PathBuf> = candidates.iter().filter_map(|(_, p)| std::fs::canonicalize(p).ok()).collect();
    candidates.extend(diagnostic_logs(&folder, &mut used, game.log_dirs, 3));
    candidates.retain(|(_, p)| p.is_file());
    let skipped = candidates.len().saturating_sub(MAX_FILES - 2);
    candidates.truncate(MAX_FILES - 2);
    let per_file = MAX_FILE.min(MAX_TEXT / candidates.len().max(1));
    let files = candidates
        .into_iter()
        .map(|(n, p)| {
            let t = if n == "azimuth.log" {
                cut(&full, per_file)
            } else {
                cut(&scrub(&read_tail(&p, per_file)), per_file)
            };
            (n, p, t)
        })
        .collect();
    let mut report = Report {
        fields,
        files,
        dump_path: crash.dump.clone(),
        dump_note: "No dump file found".into(),
        ..Default::default()
    };
    if let Some(d) = &crash.dump {
        match std::fs::metadata(d) {
            Ok(m) if m.len() <= MAX_DUMP => match std::fs::read(d) {
                Ok(data) => {
                    report.dump = Some(data);
                    report.dump_note.clear();
                }
                Err(e) => report.dump_note = format!("Dump file could not be read: {e}"),
            },
            Ok(m) => report.dump_note = format!("Dump is {}; exceeds {} MB limit", human_size(m.len()), MAX_DUMP >> 20),
            Err(e) => report.dump_note = format!("Dump file could not be read: {e}"),
        }
    }
    if skipped > 0 {
        report.notes.push(format!("{skipped} additional logs exceed the 64-file report limit"));
    }
    if let Some(m) = &crash.mod_crash {
        let path = m.with_extension("dmp");
        if path.is_file() && std::fs::canonicalize(&path).ok() != crash.dump.as_ref().and_then(|d| std::fs::canonicalize(d).ok()) {
            let remaining = MAX_DUMP - report.dump.as_ref().map_or(0, |d| d.len() as u64);
            match std::fs::metadata(&path) {
                Ok(md) if md.len() > remaining => report.notes.push("Mod Platform dump exceeds the combined 32 MiB dump limit".into()),
                Ok(_) => match std::fs::read(&path) {
                    Ok(data) if data.starts_with(b"MDMP") => report.attachments.push(("mod-crash.dmp".into(), path, data)),
                    Ok(_) => {}
                    Err(_) => report.notes.push("Mod Platform dump could not be read".into()),
                },
                Err(_) => report.notes.push("Mod Platform dump could not be read".into()),
            }
        }
    }
    report.hint = known_cause(crash, game.causes);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An address a few bytes after text in another script (a gamertag, a chat line, a folder name): the 12 bytes looked back at for
    /// "version" start inside a character, which once panicked the crash report.
    #[test]
    fn an_address_after_text_in_another_script_is_scrubbed_without_a_panic() {
        for before in ["Привет ", "日本語のフォルダ ", "ééé ", "Ωmega: "] {
            let s = scrub(&format!("{before}10.1.2.3 end"));
            assert!(s.contains("<ip>") && !s.contains("10.1.2.3"), "{before:?} -> {s:?}");
        }
        assert!(scrub("версия version 31.0.15.1").contains("31.0.15.1"), "a version number stays");
    }

    /// Only the tail is read, from a line start, however large the log.
    #[test]
    fn read_tail_reads_the_last_bytes_from_a_line_start() {
        let p = std::env::temp_dir().join(format!("encore-read-tail-{}.log", std::process::id()));
        std::fs::write(&p, "first line\nsecond line\nthird\n").unwrap();
        assert_eq!(read_tail(&p, 1 << 20), "first line\nsecond line\nthird\n");
        assert_eq!(read_tail(&p, 14), "third\n", "the cut-off line is left out");
        assert_eq!(read_tail(&p.with_extension("missing"), 10), "");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn scrub_takes_out_what_is_personal_and_keeps_versions() {
        let s = scrub(
            "C:\\Users\\Andrii\\AppData\\x Z:\\home\\maple\\Games\\y /home/maple/.steam token=abc123 Bearer abcdefghijkl me@mail.com \
             10.1.2.3 driver 32.0.15.6094 1.0.0.64 127.0.0.1 https://u:p@host/x fh2.AAAAAAAAAAAAAAAAAAAA \
             2a01:4f8:c0c:1::1 aB3dE6fG9hI2jK5lM8nO1pQ4rS7tU0vW3xY6zA9b",
        );
        for gone in [
            "Andrii",
            "maple",
            "abc123",
            "abcdefghijkl",
            "me@mail.com",
            "10.1.2.3",
            "u:p@",
            "fh2.AAAA",
            "2a01:4f8",
            "aB3dE6fG9",
        ] {
            assert!(!s.contains(gone), "{gone} left in: {s}");
        }
        for kept in [
            "32.0.15.6094",
            "1.0.0.64",
            "127.0.0.1",
            "C:\\Users\\<user>\\AppData",
            "/home/<user>/.steam",
        ] {
            assert!(s.contains(kept), "{kept} lost: {s}");
        }
    }

    fn az(dir: &Path, log: &str) {
        std::fs::create_dir_all(logs_dir(dir)).unwrap();
        std::fs::write(logs_dir(dir).join("azimuth.log"), log).unwrap();
    }

    /// #569 (report dd34958964534f44): a dump newer than the last answer, but azimuth.log has no session since it, no failure line and
    /// there is no mod report: an old crash whose logs are gone is not offered. The same dump with its session is.
    #[test]
    fn a_dump_without_its_session_is_not_offered() {
        let d = std::env::temp_dir().join(format!("encore-crash-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        az(&d, "");
        let log_t = mtime(&logs_dir(&d).join("azimuth.log"));
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(logs_dir(&d).join("azimuth-20261124.dmp"), b"MDMP").unwrap();
        assert!(newest(&logs_dir(&d), "dmp", log_t).is_some(), "the dump is newer than the answer");
        assert!(find_crash(&d, log_t, "fh2-mods/crashes").is_none(), "no session since the dump");
        az(
            &d,
            "session 3 began 2026-11-24 18:51:00 UTC: Azimuth 1.0.4 (x) on Windows 11\nwrote crash dump azimuth-20261124.dmp\n",
        );
        let c = find_crash(&d, 0.0, "fh2-mods/crashes").expect("the dump of the session in the log is offered");
        assert!(c.dump.is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A crash with a dump is answered up to its log too: azimuth.log is written after the dump, and a crash handled up to the dump's time
    /// only was offered again from the log's failure line.
    #[test]
    fn a_dump_crash_answered_is_not_offered_again_from_its_log() {
        let d = std::env::temp_dir().join(format!("encore-crash-seen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(logs_dir(&d)).unwrap();
        std::fs::write(logs_dir(&d).join("azimuth-20261203.dmp"), b"MDMP").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        az(
            &d,
            "session 4 began 2026-12-03 18:51:00 UTC: Azimuth 1.0.4 (x) on Windows 11\n[+30.1] CRASHED 0xc0000409 in azimuth+0x4a1f2\nwrote crash dump azimuth-20261203.dmp\n",
        );
        let c = find_crash(&d, 0.0, "fh2-mods/crashes").expect("offered");
        assert!(c.dump.is_some() && c.line.contains("CRASHED"));
        assert!(c.seen >= mtime(&logs_dir(&d).join("azimuth.log")), "the log is part of what was seen");
        assert!(find_crash(&d, c.seen, "fh2-mods/crashes").is_none(), "answered: not offered again");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn crashes_in_the_last_session_only_and_not_the_graphics_check() {
        let d = std::env::temp_dir().join(format!("encore-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        az(
            &d,
            "session 1 began 2026-11-15 10:00:00 UTC: Azimuth 1.0.4 (x) on Windows 11\nCRASHED old\nsession 2 began 2026-11-15 11:00:00 UTC: Azimuth 1.0.4 (x) on Windows 11\nsettings: a; game folder S:\\Games\\FH2, from its title's section in data\\azimuth.ini\nfine\n",
        );
        assert!(find_crash(&d, 0.0, "fh2-mods/crashes").is_none());
        az(
            &d,
            "session 2 began 2026-11-15 11:00:00 UTC: Azimuth 1.0.4 (x) on Windows 11\nSTOPPED CreateDXGIFactory2 0x80004005\n",
        );
        assert!(find_crash(&d, 0.0, "fh2-mods/crashes").is_none(), "the graphics check has its own advice");
        az(
            &d,
            "session 2 began 2026-11-15 11:00:00 UTC: Azimuth 1.0.4 (x) on Windows 11\nsettings: a; game folder S:\\Games\\FH2, from its title's section in x\nmodule FH2MP.dll\n[+12.3] CRASHED access violation at game+0x125d9e8 (out of memory)\n",
        );
        let mut c = find_crash(&d, 0.0, "fh2-mods/crashes").unwrap();
        assert!(c.line.contains("CRASHED access violation"));
        assert_eq!(c.game, "S:\\Games\\FH2");
        assert!(find_crash(&d, c.seen + 1.0, "fh2-mods/crashes").is_none(), "handled once");
        // the memory watch saw the commit limit reached: the advice is about the page file
        let mem =
            json!({"ended": c.when + 5.0, "sys_commit_pct": 99, "commit_limit_mb": 46000, "peak_mb": 9000, "ram_mb": 32000, "min_free_mb": 300});
        let r = build(
            &mut c,
            Path::new("no.log"),
            &mem,
            "2.0.0",
            "DebugFox",
            GameParts {
                fields: vec![],
                logs: vec![],
                log_dirs: &[],
                causes: &[RTSS],
            },
        );
        assert!(r.hint.starts_with("Windows ran out of memory for programs (45 GB"), "{}", r.hint);
        assert_eq!(
            r.fields.iter().find(|f| f.1 == "memory").unwrap().2,
            "game peak 8.8 GB of 31.2 GB RAM, system commit peak 99% of 44.9 GB, free RAM low 0.3 GB"
        );
        let p = r.payload();
        assert_eq!(p["fields"]["name"], "DebugFox");
        assert_eq!(p["dumpStatus"], "No dump file found");
        assert!(p["files"]["azimuth.log"].as_str().unwrap().contains("CRASHED"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn known_causes_in_order() {
        let c = Crash {
            folder: PathBuf::from("."),
            line: "CRASHED in RTSSHooks64.dll".into(),
            dump: None,
            when: 0.0,
            seen: 0.0,
            mod_crash: None,
            game: String::new(),
            memory: None,
        };
        assert!(known_cause(&c, &[RTSS, DEVICE_REMOVED]).starts_with("RivaTuner"));
        assert_eq!(known_cause(&c, &[DEVICE_REMOVED]), "");
    }

    /// #606: the swap-chain stop names the capture tools (Medal first) and does not fire for another CreateSwapChainForHwnd result.
    #[test]
    fn a_denied_swap_chain_names_the_capture_tools() {
        let mut c = Crash {
            folder: PathBuf::from("."),
            line: "410844125 tid=16164 STOPPED CreateSwapChainForHwnd on the D3D12 queue HRESULT=0x80070005 at azimuth+0x4c619 (modified: DWrite.dll; WINMM.dll; the game's code in 45 places)".into(),
            dump: None,
            when: 0.0,
            seen: 0.0,
            mod_crash: None,
            game: "Forza Horizon 3".into(),
            memory: None,
        };
        let hint = known_cause(&c, &[RTSS, SWAP_CHAIN_DENIED]);
        assert!(
            hint.starts_with("Azimuth could not make its window's swap chain") && hint.contains("Medal"),
            "{hint}"
        );
        c.line = "STOPPED CreateSwapChainForHwnd on the D3D12 queue HRESULT=0x8000000a at azimuth+0x4c619".to_string();
        assert_eq!(known_cause(&c, &[SWAP_CHAIN_DENIED]), "");
    }

    /// #573: the reads of a car's archive failed in the crashed session; one in an older session does not name the cause.
    #[test]
    fn failed_game_file_reads_are_named() {
        let d = std::env::temp_dir().join(format!("encore-crash-reads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let c = Crash {
            folder: d.clone(),
            line: "CRASHED exception 0xc0000005 at game+0x10ccd7a reading 0x34".into(),
            dump: None,
            when: 0.0,
            seen: 0.0,
            mod_crash: None,
            game: String::new(),
            memory: None,
        };
        az(
            &d,
            "session 4 began 2026-11-26 21:02:54 UTC: Azimuth 1.0.4 (x) on Proton\n6363065 tid=712 game file read failed: Mount\\media\\cars\\TOY_SupraFF_95.zip: error 1 (516096 bytes at offset 0, the buffer aligned to 4096)\n6363066 tid=2928 CRASHED exception 0xc0000005 at game+0x10ccd7a reading 0x34 on thread 2928\n",
        );
        assert!(known_cause(&c, &[DISK_FULL, FILE_READS]).starts_with("Azimuth could not read"));
        az(
            &d,
            "session 3 began 2026-11-26 20:43:46 UTC: x\ngame file read failed: Mount\\media\\cars\\A.zip: error 1\nsession 4 began 2026-11-26 21:02:54 UTC: x\nCRASHED at game+0x10ccd7a\n",
        );
        assert_eq!(known_cause(&c, &[FILE_READS]), "");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The causes of December 2026's reports, from their azimuth.log lines: the pipeline cache that would not load (#615/#620), no default
    /// playback device (#626) and the local save store out of space (report aa067ddc0a07481d).
    #[test]
    fn pipeline_cache_no_audio_output_and_save_quota_are_named() {
        let d = std::env::temp_dir().join(format!("encore-crash-dec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let began =
            "18152515 tid=6680 session 20261203T020507-771-14560 began 2026-12-03 02:05:07 UTC: Azimuth 1.0.4 (azimuth.exe) on Windows 10.0.26200\n";
        let causes = &[DISK_FULL, FILE_READS, PIPELINE_CACHE, NO_AUDIO_OUTPUT];
        let pipeline =
            "9213421 tid=18896 graphics pipeline 8fa4b116038d999ff2fb3079525932e4 not stored HRESULT=0x80070057, load HRESULT=0x8007000e\n";
        let terminate = "9213437 tid=7412 CRASHED exception 0xc0000409 at 0x7ffaffe92139 on thread 7412 (Azimuth pipelines): the C++ runtime's abort, where terminate ends (an exception nothing caught); called from 0x7ffaffe75261, 0x7ffaffe9218e\n";
        let mut c = Crash {
            folder: d.clone(),
            line: terminate.trim().into(),
            dump: None,
            when: 0.0,
            seen: 0.0,
            mod_crash: None,
            game: String::new(),
            memory: None,
        };
        az(&d, &format!("{began}{pipeline}{terminate}"));
        assert!(known_cause(&c, causes).starts_with("Azimuth's saved graphics pipelines"));
        assert!(in_last_session(&d, &PIPELINE_CACHE));
        // the pipeline line alone (a session that went on), or the terminate alone, is not this cause
        az(&d, &format!("{began}{pipeline}"));
        assert!(!in_last_session(&d, &PIPELINE_CACHE));
        az(
            &d,
            &format!(
                "{pipeline}{terminate}{began}9213437 tid=7412 CRASHED exception 0xc0000409 at 0x7ffaffe92139 on thread 7412 (Azimuth pipelines)\n"
            ),
        );
        assert_eq!(known_cause(&c, &[PIPELINE_CACHE]), "", "the failed load was a session before");

        c.line = "1229828 tid=16788 CRASHED exception 0xe06d7363 at 0x7ffea45e5369 on thread 16788 (modified: DWrite.dll; WINMM.dll; FH2MP.dll; FH2MPGuide.dll; azimuth.exe's code in 3 places; the game's code in 149 places)".into();
        az(
            &d,
            &format!(
                "{began}1225921 tid=16076 audio: no default output, HRESULT 0x80070490, returned to the game's channel count query\n{}\n",
                c.line
            ),
        );
        assert!(known_cause(&c, causes).starts_with("Windows has no default playback device"));
        // an output that went away during play and came back is not it
        az(
            &d,
            &format!(
                "{began}1685640 tid=6780 audio output lost, HRESULT 0x80070490: the game's sound waits for an output\n{}\n",
                c.line
            ),
        );
        assert_eq!(known_cause(&c, causes), "");

        c.line = "19761359 tid=16108 CRASHED exception 0xc0000005 at 0x13ffe0400 reading 0x6020dd60ac8 on thread 16108".into();
        az(
            &d,
            &format!(
                "{began}17675406 tid=10344 local save update failed: Local save quota or disk space exhausted\n17677703 tid=10344 local save update failed: Local save quota or disk space exhausted\n{}\n",
                c.line
            ),
        );
        assert!(known_cause(&c, causes).starts_with("The drive with Azimuth or the game is full"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Report 00da944f191a28d1's memory field as an older launcher saved it: a game peak above the system's commit limit is not reported.
    #[test]
    fn a_game_peak_above_the_commit_limit_is_not_measured() {
        let m = json!({"peak_mb": 197_529, "ram_mb": 15_872, "sys_commit_pct": 53, "commit_limit_mb": 18_841, "min_free_mb": 8_704});
        assert_eq!(
            memory_text(Some(&m)),
            "game peak not measured, 15.5 GB RAM, system commit peak 53% of 18.4 GB, free RAM low 8.5 GB"
        );
        let m = json!({"peak_mb": 9_000, "ram_mb": 15_872, "sys_commit_pct": 53, "commit_limit_mb": 18_841});
        assert_eq!(
            memory_text(Some(&m)),
            "game peak 8.8 GB of 15.5 GB RAM, system commit peak 53% of 18.4 GB"
        );
        let m = json!({"peak_mb": 9_000, "ram_mb": 15_872});
        assert_eq!(memory_text(Some(&m)), "game peak 8.8 GB of 15.5 GB RAM", "no limit known: kept");
    }

    #[test]
    fn cut_keeps_whole_lines_at_the_end() {
        assert_eq!(cut("one\ntwo\nthree\n", 9), "three\n");
        assert_eq!(cut("short", 10), "short");
    }

    /// crashreport.py check/handled: the first look only notes the time, a crash of the last session is offered once, and with the
    /// question off nothing is offered and the time moves on.
    #[test]
    fn a_crash_is_offered_once_and_never_from_before_the_first_look() {
        let root = std::env::temp_dir().join(format!("encore-crashcheck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (az_dir, config) = (root.join("az"), root.join("config"));
        az(
            &az_dir,
            "session 2 began 2026-11-15 11:00:00 UTC: Azimuth 1.0.4 (x) on Windows 11\n[+12.3] CRASHED access violation\n",
        );
        let mut s = crate::settings::Settings {
            azimuth_dir: az_dir.display().to_string(),
            ..Default::default()
        };
        let now = 2_000_000_000.0;
        // the first look: the crash already in the log is from before the launcher knew about reports
        assert!(check(&mut s, &config, false, now, "fh2-mods/crashes").is_none());
        assert_eq!(s.crash_handled, now);
        assert_eq!(crate::settings::Settings::load(&config, None, false).crash_handled, now, "saved");
        // a crash after that time is offered, once
        s.crash_handled = 1.0;
        let c = check(&mut s, &config, false, now, "fh2-mods/crashes").expect("the last session crashed");
        assert!(c.line.contains("CRASHED"));
        handled(&mut s, &config, false, &c);
        assert_eq!(s.crash_handled, c.seen);
        assert!(check(&mut s, &config, false, now, "fh2-mods/crashes").is_none(), "answered");
        // with the question off nothing is offered and the time moves on
        s.crash_handled = 1.0;
        s.crash_report_ask = false;
        assert!(check(&mut s, &config, false, now + 5.0, "fh2-mods/crashes").is_none());
        assert_eq!(s.crash_handled, now + 5.0);
        let _ = std::fs::remove_dir_all(&root);
    }
}

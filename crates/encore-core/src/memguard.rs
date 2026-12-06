//! Memory watch for the game on Windows (launcher/fh2mp_launcher/memguard.py). By default it only measures: nothing here caps or ends the
//! game. 1.3.1's cap and watchdog ended healthy games (#437/#439/#440): normal play commits 11-16 GB on 32 GB PCs and loading grows 3-8 GB
//! within seconds, so what a runaway looks like is not known yet; this collects what will show it.
//!
//! - watch (default): once a second the game's commit, free RAM and the system's commit charge. While free RAM is under the floor it writes
//!   game.memory_low (at most every 10 s, 30 per game) and puts the log on disk. At exit game.memory_peak. Query rights only.
//! - FH2MP_MEMGUARD=kill (opt-in, our own tests): the 1.3.1 watchdog, ending the game with exit code STATUS_NO_MEMORY.
//! - FH2MP_MEMORY_CAP_MB=N (opt-in): a Job Object limit of N MB on the game's commit.
//! - FH2MP_MEMGUARD=0: nothing at all.
//!
//! Nothing here may stop Play: any failure logs game.memguard_unavailable and the game runs unwatched.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const GB: u64 = 1 << 30;
pub const MB: u64 = 1 << 20;
/// Kill mode: growth within WINDOW_S.
pub const GROW: u64 = 3 * GB;
pub const WINDOW_S: f64 = 10.0;
pub const LOW_EVERY_S: f64 = 10.0;
pub const LOW_LINES: u32 = 30;
/// STATUS_NO_MEMORY, the game's exit code after a stop (kill mode).
pub const STOP_CODE: u32 = 0xC000_0017;
/// In the Azimuth folder: the crash report finds it and attaches it (kill mode).
pub const STOP_FILE: &str = "data/logs/fh2mp-memguard.log";
/// What a game takes in its first minute: 7.5-8.5 GB at 720p, 12.2 GB at 37 s on a 16 GB laptop (#437). An "out of memory" stop 20-35 s into
/// a boot (#477) is Windows' commit limit reached while the game loads.
pub const BOOT_NEED: u64 = 8 * GB;
/// Free space Windows leaves on a drive when it grows a managed page file (our margin, not Windows').
pub const PAGE_FILE_RESERVE: u64 = 2 * GB;

/// Free RAM below which memory counts as low.
pub fn floor_bytes(total_ram: u64) -> u64 {
    (3 * GB / 2).max(total_ram / 20)
}

/// Kill mode's rule. samples: (t, free RAM, game commit), oldest first. -> (grew, seconds) when free RAM is below `floor` now and the
/// game's commit grew by `grow` or more within the last `window` seconds.
pub fn runaway(samples: &[(f64, u64, Option<u64>)], floor: u64, grow: u64, window: f64) -> Option<(u64, f64)> {
    let &(t, free, commit) = samples.last()?;
    let commit = commit?;
    if free >= floor {
        return None;
    }
    // the largest growth from any reading in the window (the lowest commit in it), not only from its first: 10 GB, then 6, then 11 grew
    // 5 GB in the last seconds
    samples
        .iter()
        .filter(|(t0, ..)| t - t0 <= window)
        .filter_map(|&(t0, _, c0)| Some((commit.checked_sub(c0?)?, t - t0)))
        .max_by_key(|&(grew, _)| grew)
        .filter(|&(grew, _)| grew >= grow)
}

/// How many more bytes the page files can still grow to. `entries`: the registry's PagingFiles lines ("C:\pagefile.sys 0 0" managed,
/// "C:\pagefile.sys 4096 8192" a set size in MB, "?:\pagefile.sys" every drive managed); a managed one grows to 3 x RAM at most and never
/// past its drive's free space less PAGE_FILE_RESERVE.
pub fn page_file_growth(
    entries: &[String],
    automatic: bool,
    ram: u64,
    size_of: &dyn Fn(&str) -> Option<u64>,
    free_of: &dyn Fn(&str) -> Option<u64>,
) -> u64 {
    let mut grow = 0u64;
    for line in entries {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let Some(first) = parts.first() else { continue };
        let managed = automatic || first.starts_with("?:") || parts.len() < 3 || parts[1..3] == ["0", "0"];
        let path = if let Some(rest) = first.strip_prefix("?:") {
            format!("C:{rest}")
        } else {
            first.to_string()
        };
        let size = size_of(&path).unwrap_or(0);
        if managed {
            if let Some(free) = free_of(&path) {
                grow += (3 * ram).saturating_sub(size).min(free.saturating_sub(PAGE_FILE_RESERVE));
            }
        } else if let Ok(max_mb) = parts[2].parse::<u64>() {
            grow += (max_mb * MB).saturating_sub(size);
        }
    }
    grow
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Watch,
    Kill,
    Off,
}

/// (mode, cap in MB) from the game's environment. Anything but the exact values is "watch": a typo never turns the old behaviour on.
pub fn options(env: &BTreeMap<String, String>) -> (Mode, Option<u64>) {
    let v = env.get("FH2MP_MEMGUARD").map(|s| s.trim().to_lowercase()).unwrap_or_default();
    let mode = match v.as_str() {
        "0" | "off" | "no" | "false" => Mode::Off,
        "kill" => Mode::Kill,
        _ => Mode::Watch,
    };
    let cap = env
        .get("FH2MP_MEMORY_CAP_MB")
        .and_then(|c| c.trim().parse::<u64>().ok())
        .filter(|c| *c > 0);
    (mode, cap)
}

/// What the watch keeps of a game. No Windows calls: tested everywhere.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    pub total: u64,
    pub floor: u64,
    pub peak: Option<u64>,
    pub min_free: Option<u64>,
    pub sys_pct: Option<u64>,
    pub sys_limit: Option<u64>,
    pub samples: u64,
    /// The processes that held the most commit at the last reading with the system's commit at HOLDERS_PCT or more (#566, #567: the
    /// limit was reached while the game held a tenth of it).
    pub holders: Vec<Holder>,
    holders_at: Option<f64>,
    recent: Vec<(f64, u64)>,
    low_at: Option<f64>,
    low_lines: u32,
    /// The largest system commit limit seen: no process commits more, so a peak above it is a misreading (report 00da944f191a28d1: "192 GB"
    /// with an 18 GB limit) and not kept.
    limit_max: Option<u64>,
    misread_told: bool,
}

/// System commit share from which the biggest holders are noted, and how often.
pub const HOLDERS_PCT: u64 = 90;
const HOLDERS_EVERY_S: f64 = 30.0;

/// A process and its commit (private bytes).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Holder {
    pub name: String,
    pub commit_mb: u64,
}

/// The fields of a game.memory_low line.
#[derive(Clone, Debug, PartialEq)]
pub struct Low {
    pub commit_mb: Option<u64>,
    pub free_mb: u64,
    pub ram_mb: u64,
    pub sys_commit_pct: Option<u64>,
    pub grew_mb_10s: Option<i64>,
    pub line: u32,
}

/// The fields of game.memory_peak.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Summary {
    pub peak_mb: Option<u64>,
    pub min_free_mb: Option<u64>,
    pub ram_mb: u64,
    pub sys_commit_pct: Option<u64>,
    pub commit_limit_mb: Option<u64>,
    pub cap_mb: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holders: Vec<Holder>,
}

impl Watch {
    pub fn new(total: u64) -> Watch {
        Watch {
            total,
            floor: floor_bytes(total),
            ..Default::default()
        }
    }

    /// One reading. -> a game.memory_low line when one is due.
    pub fn sample(
        &mut self,
        now: f64,
        free: u64,
        commit: Option<u64>,
        peak_commit: Option<u64>,
        sys_used: Option<u64>,
        sys_limit: Option<u64>,
    ) -> Option<Low> {
        self.samples += 1;
        if let Some(l) = sys_limit.filter(|l| *l > 0) {
            self.limit_max = Some(self.limit_max.map_or(l, |m| m.max(l)));
        }
        for v in [commit, peak_commit].into_iter().flatten() {
            self.keep_peak(v);
        }
        self.min_free = Some(self.min_free.map_or(free, |m| m.min(free)));
        let pct = match (sys_used, sys_limit) {
            (Some(u), Some(l)) if l > 0 => Some(((100 * u) as f64 / l as f64).round() as u64),
            _ => None,
        };
        if let Some(p) = pct
            && self.sys_pct.is_none_or(|s| p >= s)
        {
            self.sys_pct = Some(p);
            self.sys_limit = sys_limit;
        }
        if let Some(c) = commit {
            self.recent.push((now, c));
        }
        self.recent.retain(|(t, _)| now - t <= WINDOW_S);
        if free >= self.floor || self.low_lines >= LOW_LINES || self.low_at.is_some_and(|t| now - t < LOW_EVERY_S) {
            return None;
        }
        self.low_at = Some(now);
        self.low_lines += 1;
        let grew = commit
            .zip(self.recent.first().map(|r| r.1))
            .map(|(c, first)| (c as i64 - first as i64) / MB as i64);
        Some(Low {
            commit_mb: commit.map(|c| c / MB),
            free_mb: free / MB,
            ram_mb: self.total / MB,
            sys_commit_pct: pct,
            grew_mb_10s: grew,
            line: self.low_lines,
        })
    }

    /// A reading of the biggest commit holders is due: the system's commit is at HOLDERS_PCT or more and none was taken in 30 s.
    pub fn holders_due(&self, now: f64, sys_used: u64, sys_limit: u64) -> bool {
        sys_limit > 0 && sys_used * 100 >= sys_limit * HOLDERS_PCT && self.holders_at.is_none_or(|t| now - t >= HOLDERS_EVERY_S)
    }

    /// Keeps the `top` biggest of `procs` (name, commit bytes).
    pub fn note_holders(&mut self, now: f64, mut procs: Vec<(String, u64)>, top: usize) {
        procs.sort_by_key(|p| std::cmp::Reverse(p.1));
        self.holders = procs.into_iter().take(top).map(|(name, c)| Holder { name, commit_mb: c / MB }).collect();
        self.holders_at = Some(now);
    }

    /// The process's own peak commit, read once more after it ended.
    pub fn life_peak(&mut self, peak_commit: Option<u64>) {
        if let Some(p) = peak_commit.filter(|p| *p > 0) {
            self.keep_peak(p);
            self.samples += 1;
        }
    }

    /// A commit reading of the game into its peak, unless it is above every commit limit the system had (`limit_max`): impossible.
    fn keep_peak(&mut self, v: u64) {
        if self.limit_max.is_some_and(|l| v > l) {
            if !self.misread_told {
                tracing::warn!(target: "game", commit_mb = v / MB, commit_limit_mb = self.limit_max.unwrap_or(0) / MB, then = "not kept", "game.peak_misread");
                self.misread_told = true;
            }
            return;
        }
        self.peak = Some(self.peak.map_or(v, |p| p.max(v)));
    }

    pub fn summary(&self) -> Option<Summary> {
        (self.samples > 0).then(|| Summary {
            peak_mb: self.peak.map(|p| p / MB),
            min_free_mb: self.min_free.map(|f| f / MB),
            ram_mb: self.total / MB,
            sys_commit_pct: self.sys_pct,
            commit_limit_mb: self.sys_limit.map(|l| l / MB),
            cap_mb: None,
            holders: self.holders.clone(),
        })
    }
}

/// What the system can still commit: its limit less its charge now, plus what the page files can still grow.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Room {
    pub room_mb: u64,
    pub limit_mb: u64,
    pub used_mb: u64,
    pub grow_mb: u64,
    pub ram_mb: u64,
    pub free_mb: u64,
}

/// Windows: what the system can still commit; None elsewhere or when it cannot be read.
pub fn commit_room() -> Option<Room> {
    #[cfg(windows)]
    {
        let (free, total, used, limit) = win::system()?;
        let (entries, auto) = win::page_files();
        let size_of = |p: &str| std::fs::metadata(p).ok().map(|m| m.len());
        let free_of = |p: &str| win::disk_free(&p[..2.min(p.len())]);
        let grow = page_file_growth(&entries, auto, total, &size_of, &free_of);
        Some(Room {
            room_mb: (limit.saturating_sub(used) + grow) / MB,
            limit_mb: limit / MB,
            used_mb: used / MB,
            grow_mb: grow / MB,
            ram_mb: total / MB,
            free_mb: free / MB,
        })
    }
    #[cfg(not(windows))]
    None
}

/// A running game being watched. `stopped` is set only when kill mode ended the game.
pub struct Guard {
    pub watch: Arc<Mutex<Watch>>,
    pub stopped: Arc<Mutex<Option<serde_json::Value>>>,
    pub cap_mb: Option<u64>,
    closing: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Guard {
    /// Starts watching the just-started game `pid`. None when there is nothing to watch (not Windows, switched off, or the calls failed;
    /// that is logged and the game runs unwatched).
    pub fn start(pid: u32, folder: &std::path::Path, env: &BTreeMap<String, String>) -> Option<Guard> {
        let (mode, cap) = options(env);
        if mode == Mode::Off {
            if cfg!(windows) {
                tracing::info!(target: "game", reason = "FH2MP_MEMGUARD=0", "game.memguard_off");
            }
            return None;
        }
        #[cfg(windows)]
        {
            match win::start(pid, folder, mode, cap) {
                Ok(g) => Some(g),
                Err(e) => {
                    tracing::warn!(target: "game", pid, error = %e, then = "game runs without the memory watch", "game.memguard_unavailable");
                    None
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (pid, folder, cap);
            None
        }
    }

    /// Ends the watch (the game has normally ended: the thread takes its last reading). -> game.memory_peak's fields.
    pub fn close(&mut self) -> Option<Summary> {
        self.closing.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let mut s = self.watch.lock().unwrap_or_else(|e| e.into_inner()).summary()?;
        s.cap_mb = self.cap_mb;
        Some(s)
    }
}

impl Drop for Guard {
    /// A watch dropped without close (a Play that ended another way) still stops its thread.
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.close();
        }
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows_sys::Win32::System::ProcessStatus::{K32EnumProcesses, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_MULTI_SZ, RegGetValueW};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE,
        PROCESS_TERMINATE, QueryFullProcessImageNameW, SetThreadPriority, TerminateProcess, WaitForSingleObject,
    };

    /// (free RAM, total RAM, commit charge, commit limit).
    pub fn system() -> Option<(u64, u64, u64, u64)> {
        // SAFETY: a sized struct for the call to fill.
        unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            (GlobalMemoryStatusEx(&mut m) != 0).then(|| {
                (
                    m.ullAvailPhys,
                    m.ullTotalPhys,
                    m.ullTotalPageFile - m.ullAvailPageFile,
                    m.ullTotalPageFile,
                )
            })
        }
    }

    pub fn disk_free(drive: &str) -> Option<u64> {
        let root: Vec<u16> = format!("{drive}\\").encode_utf16().chain(std::iter::once(0)).collect();
        let mut free = 0u64;
        // SAFETY: NUL-terminated root, one output.
        (unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(free)
    }

    /// (PagingFiles lines, AutomaticManagedPagefile) from the registry.
    pub fn page_files() -> (Vec<String>, bool) {
        let key: Vec<u16> = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Memory Management\0"
            .encode_utf16()
            .collect();
        let pf: Vec<u16> = "PagingFiles\0".encode_utf16().collect();
        let am: Vec<u16> = "AutomaticManagedPagefile\0".encode_utf16().collect();
        // SAFETY: buffers sized as passed.
        unsafe {
            let mut buf = vec![0u16; 4096];
            let mut size = (buf.len() * 2) as u32;
            let lines = if RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                pf.as_ptr(),
                RRF_RT_REG_MULTI_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            ) == 0
            {
                buf.truncate(size as usize / 2);
                String::from_utf16_lossy(&buf)
                    .split('\0')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            } else {
                vec![]
            };
            let mut auto: u32 = 0;
            let mut size = 4u32;
            let ok = RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                am.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut auto as *mut u32).cast(),
                &mut size,
            ) == 0;
            (lines, ok && auto != 0)
        }
    }

    /// (commit now, peak commit of the process's life).
    fn commit(h: HANDLE) -> (Option<u64>, Option<u64>) {
        // SAFETY: a sized struct for the call to fill.
        unsafe {
            let mut p: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            p.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            if K32GetProcessMemoryInfo(h, (&mut p as *mut PROCESS_MEMORY_COUNTERS_EX).cast(), p.cb) == 0 {
                return (None, None);
            }
            (Some(p.PrivateUsage as u64), Some(p.PeakPagefileUsage as u64))
        }
    }

    /// (image name, commit) of every process this user may query.
    fn processes() -> Vec<(String, u64)> {
        let mut pids = vec![0u32; 4096];
        let mut got = 0u32;
        // SAFETY: the buffer's size in bytes is passed; got is filled.
        if unsafe { K32EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut got) } == 0 {
            return vec![];
        }
        pids.truncate(got as usize / 4);
        let mut out = Vec::new();
        for pid in pids.into_iter().filter(|p| *p != 0) {
            // SAFETY: a query-only handle, closed below.
            let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            if h.is_null() {
                continue;
            }
            let mut buf = [0u16; 512];
            let mut n = buf.len() as u32;
            // SAFETY: buffer and its length in characters.
            let name = if unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) } != 0 {
                let full = String::from_utf16_lossy(&buf[..n as usize]);
                full.rsplit(['\\', '/']).next().unwrap_or_default().to_string()
            } else {
                format!("pid {pid}")
            };
            if let (Some(c), _) = commit(h) {
                out.push((name, c));
            }
            // SAFETY: opened above.
            unsafe { CloseHandle(h) };
        }
        out
    }

    struct Handle(HANDLE);
    unsafe impl Send for Handle {}

    pub fn start(pid: u32, folder: &std::path::Path, mode: Mode, cap: Option<u64>) -> Result<Guard, String> {
        let (free, total, _, _) = system().ok_or("GlobalMemoryStatusEx failed")?;
        let watch = Arc::new(Mutex::new(Watch::new(total)));
        let floor = floor_bytes(total);
        let mut access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        if mode == Mode::Kill {
            access |= PROCESS_TERMINATE;
        }
        if cap.is_some() {
            access |= PROCESS_TERMINATE | PROCESS_SET_QUOTA;
        }
        // SAFETY: OpenProcess with an id; the handle is owned by the watch thread and closed there.
        let h = unsafe { OpenProcess(access, 0, pid) };
        if h.is_null() {
            return Err(format!("OpenProcess: {}", std::io::Error::last_os_error()));
        }
        let mut cap_mb = None;
        if let Some(c) = cap {
            // SAFETY: a job object with a process memory limit, assigned to the game, and our handle to it closed: a job without
            // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE lives on (with its limit) while a process in it runs, so nothing of it is kept here.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
                info.ProcessMemoryLimit = (c * MB) as usize;
                if !job.is_null()
                    && SetInformationJobObject(
                        job,
                        JobObjectExtendedLimitInformation,
                        (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                        std::mem::size_of_val(&info) as u32,
                    ) != 0
                    && AssignProcessToJobObject(job, h) != 0
                {
                    cap_mb = Some(c);
                } else {
                    tracing::warn!(target: "game", pid, cap_mb = c, error = %std::io::Error::last_os_error(), then = "no cap", "game.memguard_cap_unavailable");
                }
                if !job.is_null() {
                    CloseHandle(job);
                }
            }
        }
        tracing::info!(target: "game", pid, mode = ?mode, cap_mb, floor_mb = floor / MB, ram_mb = total / MB, free_mb = free / MB, "game.memguard");
        let closing = Arc::new(AtomicBool::new(false));
        let stopped = Arc::new(Mutex::new(None));
        let (w2, c2, s2, folder, hh) = (watch.clone(), closing.clone(), stopped.clone(), folder.to_path_buf(), Handle(h));
        let thread = std::thread::Builder::new()
            .name("memguard".into())
            .spawn(move || {
                let h = hh;
                let kill = mode == Mode::Kill;
                if kill {
                    // SAFETY: the current thread's pseudo handle.
                    unsafe { SetThreadPriority(GetCurrentThread(), 2) };
                }
                let t0 = std::time::Instant::now();
                let mut samples: Vec<(f64, u64, Option<u64>)> = Vec::new();
                let period = if kill { 250 } else { 1000 };
                // SAFETY: the handle is valid until closed below.
                while !c2.load(Ordering::Relaxed) && unsafe { WaitForSingleObject(h.0, period) } == WAIT_TIMEOUT {
                    let now = t0.elapsed().as_secs_f64();
                    let Some((free, _, used, limit)) = system() else { continue };
                    let (c, peak) = commit(h.0);
                    let low = w2.lock().unwrap_or_else(|e| e.into_inner()).sample(now, free, c, peak, Some(used), Some(limit));
                    if w2.lock().unwrap_or_else(|e| e.into_inner()).holders_due(now, used, limit) {
                        let procs = processes();
                        let mut w = w2.lock().unwrap_or_else(|e| e.into_inner());
                        w.note_holders(now, procs, 3);
                        let top: Vec<String> = w.holders.iter().map(|x| format!("{} {} MB", x.name, x.commit_mb)).collect();
                        tracing::info!(target: "game", pid, sys_commit_pct = (used * 100 / limit.max(1)), top = %top.join(", "), "game.commit_holders");
                    }
                    if let Some(l) = low {
                        tracing::warn!(target: "game", pid, commit_mb = l.commit_mb, free_mb = l.free_mb, ram_mb = l.ram_mb, sys_commit_pct = l.sys_commit_pct,
                            grew_mb_10s = l.grew_mb_10s, line = l.line, "game.memory_low");
                        crate::logs::sync(); // a PC that freezes next is reset by hand: these lines are why we looked
                    }
                    if kill {
                        samples.push((now, free, c));
                        samples.retain(|s| now - s.0 <= WINDOW_S);
                        if let Some((grew, secs)) = runaway(&samples, floor, GROW, WINDOW_S) {
                            // SAFETY: opened with PROCESS_TERMINATE in kill mode.
                            unsafe { TerminateProcess(h.0, STOP_CODE) };
                            let info = serde_json::json!({"grew_mb": grew / MB, "seconds": (secs * 10.0).round() / 10.0, "free_mb": free / MB,
                                "total_mb": total / MB, "commit_mb": c.unwrap_or(0) / MB});
                            tracing::warn!(target: "game", pid, then = "ended the game (FH2MP_MEMGUARD=kill)", info = %info, "game.memory_runaway");
                            let note = format!(
                                "{} STOPPED by the FH2MP launcher: the game's memory grew {:.1} GB in {secs:.1} s and the PC had {:.1} GB of {:.0} GB RAM left (game commit {:.1} GB)\n",
                                chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC"),
                                grew as f64 / GB as f64,
                                free as f64 / GB as f64,
                                total as f64 / GB as f64,
                                c.unwrap_or(0) as f64 / GB as f64
                            );
                            let p = folder.join(STOP_FILE);
                            let _ = std::fs::create_dir_all(p.parent().unwrap());
                            use std::io::Write;
                            let _ = std::fs::OpenOptions::new().create(true).append(true).open(&p).and_then(|mut f| f.write_all(note.as_bytes()));
                            *s2.lock().unwrap_or_else(|e| e.into_inner()) = Some(info);
                            break;
                        }
                    }
                }
                w2.lock().unwrap_or_else(|e| e.into_inner()).life_peak(commit(h.0).1);
                // SAFETY: the watch's own handle, closed once.
                unsafe { CloseHandle(h.0) };
            })
            .map_err(|e| e.to_string())?;
        Ok(Guard {
            watch,
            stopped,
            cap_mb,
            closing,
            thread: Some(thread),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_and_runaway() {
        assert_eq!(floor_bytes(16 * GB), 3 * GB / 2);
        assert_eq!(floor_bytes(64 * GB), 64 * GB / 20);
        let s = [(0.0, 8 * GB, Some(5 * GB)), (5.0, GB, Some(9 * GB))];
        assert_eq!(runaway(&s, 3 * GB / 2, GROW, WINDOW_S), Some((4 * GB, 5.0)));
        let s = [(0.0, 8 * GB, Some(5 * GB)), (5.0, 4 * GB, Some(9 * GB))];
        assert_eq!(runaway(&s, 3 * GB / 2, GROW, WINDOW_S), None, "plenty of free RAM");
        let s = [(0.0, 8 * GB, Some(5 * GB)), (5.0, GB, Some(6 * GB))];
        assert_eq!(runaway(&s, 3 * GB / 2, GROW, WINDOW_S), None, "it did not grow enough");
        // 10 GB, down to 6, then 11: it grew 5 GB in the last 5 s, though only 1 GB since the window's first reading
        let s = [(0.0, 8 * GB, Some(10 * GB)), (5.0, 4 * GB, Some(6 * GB)), (10.0, GB, Some(11 * GB))];
        assert_eq!(runaway(&s, 3 * GB / 2, GROW, WINDOW_S), Some((5 * GB, 5.0)));
        // a reading older than the window does not count
        let s = [(0.0, 8 * GB, Some(2 * GB)), (11.0, GB, Some(6 * GB))];
        assert_eq!(runaway(&s, 3 * GB / 2, GROW, WINDOW_S), None);
    }

    #[test]
    fn page_files_can_grow_as_windows_lets_them() {
        let size = |_: &str| Some(4 * GB);
        let free = |p: &str| if p.starts_with("C:") { Some(GB / 4) } else { Some(80 * GB) };
        // the case on this PC: C: managed and nearly full
        assert_eq!(page_file_growth(&["C:\\pagefile.sys 0 0".into()], false, 32 * GB, &size, &free), 0);
        assert_eq!(page_file_growth(&["S:\\pagefile.sys 0 0".into()], false, 32 * GB, &size, &free), 78 * GB);
        assert_eq!(
            page_file_growth(&["S:\\pagefile.sys 4096 8192".into()], false, 32 * GB, &size, &free),
            4 * GB
        );
        assert_eq!(page_file_growth(&["?:\\pagefile.sys".into()], false, 32 * GB, &size, &free), 0);
    }

    #[test]
    fn options_never_turn_the_old_behaviour_on_by_a_typo() {
        let e = |k: &str, v: &str| BTreeMap::from([(k.to_string(), v.to_string())]);
        assert_eq!(options(&BTreeMap::new()), (Mode::Watch, None));
        assert_eq!(options(&e("FH2MP_MEMGUARD", "kill")).0, Mode::Kill);
        assert_eq!(options(&e("FH2MP_MEMGUARD", "kil")).0, Mode::Watch);
        assert_eq!(options(&e("FH2MP_MEMGUARD", "0")).0, Mode::Off);
        assert_eq!(options(&e("FH2MP_MEMORY_CAP_MB", "12000")).1, Some(12000));
    }

    #[test]
    fn low_lines_are_spaced_and_counted() {
        let mut w = Watch::new(16 * GB);
        assert!(w.sample(0.0, 4 * GB, Some(8 * GB), None, Some(30 * GB), Some(40 * GB)).is_none());
        let l = w.sample(1.0, GB, Some(10 * GB), None, Some(38 * GB), Some(40 * GB)).unwrap();
        assert_eq!((l.grew_mb_10s, l.sys_commit_pct, l.line), (Some(2048), Some(95), 1));
        assert!(w.sample(2.0, GB, Some(10 * GB), None, None, None).is_none(), "at most every 10 s");
        assert!(w.sample(12.0, GB, Some(10 * GB), None, None, None).is_some());
        w.life_peak(Some(11 * GB));
        let s = w.summary().unwrap();
        assert_eq!((s.peak_mb, s.min_free_mb, s.sys_commit_pct), (Some(11 * 1024), Some(1024), Some(95)));
    }

    /// Report 00da944f191a28d1: "game peak 192.9 GB of 15.5 GB RAM, system commit peak 53% of 18.4 GB". No process commits more than the
    /// system's limit, so a reading above every limit seen is not kept, in the samples or at the end; the report says it was not measured.
    #[test]
    fn a_peak_above_the_commit_limit_is_not_kept() {
        let limit = 18_841 * MB;
        let mut w = Watch::new(15_872 * MB);
        w.sample(0.0, 9 * GB, Some(6 * GB), Some(197_529 * MB), Some(9 * GB), Some(limit));
        w.sample(1.0, 9 * GB, Some(7 * GB), Some(7 * GB), Some(10 * GB), Some(limit));
        w.life_peak(Some(197_529 * MB));
        assert_eq!(w.summary().unwrap().peak_mb, Some(7 * 1024), "the readings that can be true");
        w.life_peak(Some(8 * GB));
        assert_eq!(w.summary().unwrap().peak_mb, Some(8 * 1024));
        // only misreadings: no peak at all
        let mut w = Watch::new(15_872 * MB);
        w.sample(0.0, 9 * GB, None, Some(197_529 * MB), Some(9 * GB), Some(limit));
        w.life_peak(Some(197_529 * MB));
        let s = serde_json::to_value(w.summary().unwrap()).unwrap();
        assert_eq!(
            crate::crashreport::memory_text(Some(&s)),
            "game peak not measured, 15.5 GB RAM, system commit peak 49% of 18.4 GB, free RAM low 9.0 GB"
        );
    }

    /// #566, #567: the system's commit reached 100% of 43.6 GB while the game held 4.4 GB. Near the limit the watch notes who held it.
    #[test]
    fn the_biggest_commit_holders_are_noted_near_the_limit() {
        let mut w = Watch::new(32 * GB);
        assert!(!w.holders_due(0.0, 30 * GB, 40 * GB), "75%: not yet");
        assert!(w.holders_due(0.0, 36 * GB, 40 * GB));
        let procs = vec![
            ("azimuth.exe".to_string(), 4 * GB),
            ("chrome.exe".to_string(), 20 * GB),
            ("a.exe".to_string(), MB),
            ("b.exe".to_string(), 2 * GB),
        ];
        w.note_holders(0.0, procs, 3);
        assert!(!w.holders_due(10.0, 40 * GB, 40 * GB), "at most every 30 s");
        assert!(w.holders_due(30.0, 40 * GB, 40 * GB));
        w.sample(1.0, GB, Some(4 * GB), None, Some(40 * GB), Some(40 * GB));
        let s = serde_json::to_value(w.summary().unwrap()).unwrap();
        assert_eq!(
            crate::crashreport::memory_text(Some(&s)),
            "game peak 4.0 GB of 32.0 GB RAM, system commit peak 100% of 40.0 GB, free RAM low 1.0 GB, most commit: chrome.exe 20.0 GB, azimuth.exe 4.0 GB, b.exe 2.0 GB"
        );
        assert!(serde_json::to_value(Watch::new(GB).summary()).unwrap().get("holders").is_none());
    }

    #[test]
    fn this_pcs_commit_room_reads() {
        if cfg!(windows) {
            let r = commit_room().unwrap();
            assert!(r.limit_mb > 0 && r.ram_mb > 0, "{r:?}");
        }
    }
}

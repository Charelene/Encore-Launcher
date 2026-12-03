//! The pad and keys that drive the Guide (plan phase 3, Guide v0). On Windows a thread reads the first connected pad through XInput every
//! 33 ms; holding Start (the Menu button) for a second and a half opens or closes the Guide while the dash is in front, and a ring
//! fills in the window's top right corner while it is held ([`held`]; the user, 2026-11-27: the Guide button is no longer used, it caused
//! too many issues). Home also toggles it while the game or the Guide has the focus. While the Guide is open the thread turns the pad into navigation events
//! (a held direction repeats after 400 ms, then every 80 ms). On Linux the thread reads the first gamepad's evdev node instead
//! (pad/evdev.rs) into the same XInput reading, so all of that is shared; there Home is not read (no system-wide key state without the
//! keyboard's node), and whether the dash is in front is egui's window focus (`window_focused`). Other systems get no events yet.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // the mapping is tested everywhere, read only on Linux
mod evdev;

/// Whether the dash's window has the focus, as egui saw it on the last frame (`window_focused`). On Linux `in_front` answers from it:
/// Wayland has no query for the window in front, and without it the pad would drive the dash behind the game.
static FOCUSED: AtomicBool = AtomicBool::new(true);

/// The dash's window focus, from egui each frame.
pub fn window_focused(focused: bool) {
    FOCUSED.store(focused, Ordering::Relaxed);
}

/// The pad as it was last read: buttons as [`bits`], sticks -32768..32767, triggers 0..255.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Raw {
    pub buttons: u16,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub lt: u8,
    pub rt: u8,
}

/// The reader's last reading while the window is in front (None without a pad, or with the window behind another), for a screen that
/// reads the sticks and triggers itself (the avatar editor, avatar.rs) rather than the events.
static RAW: std::sync::Mutex<Option<Raw>> = std::sync::Mutex::new(None);

pub fn raw() -> Option<Raw> {
    *RAW.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_raw(r: Option<Raw>) {
    *RAW.lock().unwrap_or_else(|e| e.into_inner()) = r;
}

/// What the Guide gets from the pad and the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadEvent {
    /// Start was held for [`GUIDE_HOLD_MS`], or Home was pressed: open or close.
    Toggle,
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Start,
    /// The left and right triggers pulled past XInput's threshold, and the left stick clicked (the on-screen keyboard's shortcuts).
    Lt,
    Rt,
    Ls,
    /// The right stick pushed left or right (a carousel turns).
    RsLeft,
    RsRight,
}

/// How long Start is held to open or close the Guide, everywhere (the game's Guide has the same: guide/src/guide.h PadReader::HOLD_MS).
/// A short Start is still Start, given when it is let go rather than when pressed, so that a hold is never also a press. In the dash it
/// starts nothing (no game: the user, 2026-12-01); the screens that take it (the on-screen keyboard's Done) are not a launch either.
/// 1500: it was 2500, which the user found too long ("shorten the start hold time by like 1.5-2 times", 2026-12-01), 1.67 times shorter.
/// It is the same number in guide/src/guide.h (PadReader::HOLD_MS) and guide/src/hold_ring.h (HOLD_S, in seconds: the ring fills over it).
pub const GUIDE_HOLD_MS: u64 = 1500;

/// Since when Start has been held toward the Guide's hold while the dash is in front (None: it is not), as the reader last saw it.
static HOLD: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// How long Start has been held toward the Guide's hold, in seconds (None: it is not, or the dash is not in front): the hold ring.
pub fn held() -> Option<f32> {
    if let Some(s) = *SHOT_HOLD.lock().unwrap_or_else(|e| e.into_inner()) {
        return Some(s);
    }
    HOLD.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.elapsed().as_secs_f32())
}

/// `--hold <seconds>` (screenshots): [`held`] answers this, as if Start had been held that long.
static SHOT_HOLD: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);

pub fn hold_for_screenshot(secs: f32) {
    *SHOT_HOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(secs);
}

/// The reader's hold after a reading: -> whether it started or ended (the dash is woken to draw or clear the ring).
fn set_hold(held_ms: Option<u64>) -> bool {
    let mut h = HOLD.lock().unwrap_or_else(|e| e.into_inner());
    let was = h.is_some();
    match held_ms {
        Some(ms) if !was => *h = std::time::Instant::now().checked_sub(std::time::Duration::from_millis(ms)),
        None => *h = None,
        _ => {}
    }
    was != h.is_some()
}
const REPEAT_DELAY_MS: u64 = 400;
const REPEAT_EVERY_MS: u64 = 80;
/// XInput.h XINPUT_GAMEPAD_TRIGGER_THRESHOLD.
const TRIGGER_THRESHOLD: u8 = 30;

/// XInput button bits.
pub mod bits {
    pub const UP: u16 = 0x0001;
    pub const DOWN: u16 = 0x0002;
    pub const LEFT: u16 = 0x0004;
    pub const RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const LEFT_THUMB: u16 = 0x0040;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    pub const GUIDE: u16 = 0x0400;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

/// Turns readings (buttons, left stick, time) into events; pure, so it is tested without a pad.
#[derive(Default)]
pub struct Reader {
    prev: u16,
    /// When Start went down, and whether its hold has toggled the Guide.
    start_since: Option<u64>,
    start_fired: bool,
    dir: Option<PadEvent>,
    next_at: u64,
    rs: Option<PadEvent>,
    rs_next: u64,
    lt_held: bool,
    rt_held: bool,
}

fn direction(buttons: u16, lx: i16, ly: i16) -> Option<PadEvent> {
    use bits::*;
    for (b, e) in [
        (UP, PadEvent::Up),
        (DOWN, PadEvent::Down),
        (LEFT, PadEvent::Left),
        (RIGHT, PadEvent::Right),
    ] {
        if buttons & b != 0 {
            return Some(e);
        }
    }
    let (x, y) = (lx as i32, ly as i32);
    if x.abs().max(y.abs()) < 18000 {
        return None;
    }
    Some(if x.abs() >= y.abs() {
        if x > 0 { PadEvent::Right } else { PadEvent::Left }
    } else if y > 0 {
        PadEvent::Up
    } else {
        PadEvent::Down
    })
}

impl Reader {
    /// One reading at `now_ms`; `open` says whether the dash is in front (the Guide's hold and navigation events only then: with the
    /// game in front, Start held is the game's own Guide's).
    pub fn feed(&mut self, buttons: u16, lx: i16, ly: i16, now_ms: u64, open: bool) -> Vec<PadEvent> {
        use bits::*;
        let mut out = Vec::new();
        // Start held: the Guide; let go before that: Start. Held with the dash behind, it is the game's until it is let go.
        let mut start_tap = false;
        if buttons & START != 0 {
            let since = *self.start_since.get_or_insert(now_ms);
            if !open {
                self.start_fired = true;
            } else if !self.start_fired && now_ms - since >= GUIDE_HOLD_MS {
                self.start_fired = true;
                out.push(PadEvent::Toggle);
            }
        } else {
            start_tap = self.start_since.is_some() && !self.start_fired;
            self.start_since = None;
            self.start_fired = false;
        }
        if open {
            if start_tap {
                out.push(PadEvent::Start);
            }
            let pressed = buttons & !self.prev & !START;
            for (b, e) in [
                (A, PadEvent::A),
                (B, PadEvent::B),
                (X, PadEvent::X),
                (Y, PadEvent::Y),
                (LB, PadEvent::Lb),
                (RB, PadEvent::Rb),
                (LEFT_THUMB, PadEvent::Ls),
            ] {
                if pressed & b != 0 {
                    out.push(e);
                }
            }
            let d = direction(buttons, lx, ly);
            if d != self.dir {
                self.dir = d;
                if let Some(d) = d {
                    out.push(d);
                    self.next_at = now_ms + REPEAT_DELAY_MS;
                }
            } else if let Some(d) = d
                && now_ms >= self.next_at
            {
                out.push(d);
                self.next_at = now_ms + REPEAT_EVERY_MS;
            }
        } else {
            self.dir = None;
        }
        self.prev = buttons;
        out
    }

    /// How long Start has been held toward the Guide's hold at `now_ms` (for the hold ring), or None when it is not.
    pub fn held(&self, now_ms: u64) -> Option<u64> {
        self.start_since.filter(|_| !self.start_fired).map(|s| now_ms.saturating_sub(s))
    }

    /// The triggers: one event as a trigger passes XINPUT_GAMEPAD_TRIGGER_THRESHOLD (30 of 255), none while it is held.
    pub fn triggers(&mut self, lt: u8, rt: u8) -> Vec<PadEvent> {
        let mut out = Vec::new();
        for (v, held, e) in [(lt, &mut self.lt_held, PadEvent::Lt), (rt, &mut self.rt_held, PadEvent::Rt)] {
            let on = v > TRIGGER_THRESHOLD;
            if on && !*held {
                out.push(e);
            }
            *held = on;
        }
        out
    }

    /// The right stick's left and right, as the d-pad repeats (a first push at once, held: after 400 ms, then every 80 ms).
    pub fn right_stick(&mut self, rx: i16, now_ms: u64) -> Option<PadEvent> {
        let d = match rx {
            x if x <= -18000 => Some(PadEvent::RsLeft),
            x if x >= 18000 => Some(PadEvent::RsRight),
            _ => None,
        };
        if d != self.rs {
            self.rs = d;
            self.rs_next = now_ms + REPEAT_DELAY_MS;
            return d;
        }
        if d.is_some() && now_ms >= self.rs_next {
            self.rs_next = now_ms + REPEAT_EVERY_MS;
            return d;
        }
        None
    }
}

/// Whether the player turned the pad off: `ENCORE_NO_GAMEPAD=1`, or the FH2MP launcher's own `FH2MP_NO_GAMEPAD=1` (gamepad.py), so the
/// switch players already set keeps working. `var` reads an environment variable.
fn switched_off(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    ["ENCORE_NO_GAMEPAD", "FH2MP_NO_GAMEPAD"].iter().any(|k| var(k).is_some_and(|v| v == "1"))
}

/// Starts the reader thread; events go to `tx`, and `wake` is called after each batch (egui's request_repaint). `open` reads whether the
/// Guide is showing.
pub fn start(tx: Sender<PadEvent>, wake: impl Fn() + Send + 'static, open: impl Fn() -> bool + Send + 'static) {
    if switched_off(|k| std::env::var_os(k)) {
        tracing::info!(target: "pad", "pad.off");
        return;
    }
    #[cfg(windows)]
    win::start(tx, wake, open);
    #[cfg(target_os = "linux")]
    evdev::start(tx, wake, open);
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (tx, wake, open);
        tracing::info!("guide: no pad reader on this system yet");
    }
}

/// Puts this program's top-level window titled `title` at (x, y) with size (w, h) in screen pixels and on top, when it is not there already.
/// Screen pixels, not egui points: with the game on a monitor whose scaling differs from the one the window waits on, egui's points were
/// scaled twice and the Guide came out too big and shifted (2026-11-11, a 4K monitor left of the primary one).
pub fn place_window(title: &str, x: i32, y: i32, w: i32, h: i32) -> bool {
    #[cfg(windows)]
    {
        win::place_window(title, x, y, w, h)
    }
    #[cfg(not(windows))]
    {
        let _ = (title, x, y, w, h);
        false
    }
}

/// This program's window titled `title`: (x, y, w, h) in screen pixels (for the Guide's size log).
pub fn own_window_rect(title: &str) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    {
        win::own_window_rect(title)
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        None
    }
}

/// Whether a pad is connected.
pub fn connected() -> bool {
    #[cfg(windows)]
    {
        win::connected()
    }
    #[cfg(target_os = "linux")]
    {
        evdev::connected()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        false
    }
}

/// Whether the window in front is this program's window titled `title` (the dash takes the pad only then); elsewhere than on Windows,
/// whether egui last saw the dash's window focused.
pub fn in_front(title: &str) -> bool {
    #[cfg(windows)]
    {
        win::in_front(title)
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        FOCUSED.load(Ordering::Relaxed)
    }
}

/// The game window's client area in screen pixels (x, y, w, h): the largest visible top-level window of azimuth.exe.
pub fn game_window() -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    {
        win::game_window()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_HOME};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible,
        SWP_NOACTIVATE, SWP_NOOWNERZORDER, SetWindowPos,
    };

    #[repr(C)]
    #[derive(Default)]
    struct XState {
        packet: u32,
        buttons: u16,
        lt: u8,
        rt: u8,
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
    }
    type GetState = unsafe extern "system" fn(u32, *mut XState) -> u32;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn load() -> Option<(GetState, bool)> {
        for dll in ["xinput1_4.dll", "xinput1_3.dll"] {
            let name = wide(dll);
            let m = unsafe { LoadLibraryW(name.as_ptr()) };
            if m.is_null() {
                continue;
            }
            // ordinal 100: XInputGetStateEx, which also reports the Guide button
            if let Some(f) = unsafe { GetProcAddress(m, 100usize as *const u8) } {
                return Some((unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(f) }, true));
            }
            if let Some(f) = unsafe { GetProcAddress(m, c"XInputGetState".as_ptr() as *const u8) } {
                return Some((unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(f) }, false));
            }
        }
        None
    }

    fn process_is_azimuth(pid: u32) -> bool {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() {
            return false;
        }
        let mut buf = [0u16; 520];
        let mut n = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) } != 0;
        unsafe { CloseHandle(h) };
        ok && String::from_utf16_lossy(&buf[..n as usize])
            .to_ascii_lowercase()
            .ends_with("\\azimuth.exe")
    }

    struct Found {
        best: Option<(i32, i32, i32, i32)>,
    }

    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> i32 {
        let found = unsafe { &mut *(lp as *mut Found) };
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == 0 || !process_is_azimuth(pid) {
            return 1;
        }
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetClientRect(hwnd, &mut r) } == 0 {
            return 1;
        }
        let mut p = POINT { x: 0, y: 0 };
        unsafe { ClientToScreen(hwnd, &mut p) };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w * h > found.best.map(|b| b.2 * b.3).unwrap_or(0) {
            found.best = Some((p.x, p.y, w, h));
        }
        1
    }

    struct Own {
        title: Vec<u16>,
        hwnd: HWND,
    }

    unsafe extern "system" fn own(hwnd: HWND, lp: LPARAM) -> i32 {
        let o = unsafe { &mut *(lp as *mut Own) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid != std::process::id() {
            return 1;
        }
        let mut buf = [0u16; 128];
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if n > 0 && buf[..n as usize] == o.title[..] {
            o.hwnd = hwnd;
            return 0;
        }
        1
    }

    pub fn connected() -> bool {
        let Some((get, _)) = load() else { return false };
        (0..4).any(|i| {
            let mut s = XState::default();
            let r = unsafe { get(i, &mut s) };
            r == 0
        })
    }

    pub fn in_front(title: &str) -> bool {
        let h = unsafe { GetForegroundWindow() };
        if h.is_null() {
            return false;
        }
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
        n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == title
    }

    pub fn own_window_rect(title: &str) -> Option<(i32, i32, i32, i32)> {
        let mut o = Own {
            title: title.encode_utf16().collect(),
            hwnd: std::ptr::null_mut(),
        };
        unsafe { EnumWindows(Some(own), &mut o as *mut Own as LPARAM) };
        if o.hwnd.is_null() {
            return None;
        }
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetWindowRect(o.hwnd, &mut r) };
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }

    pub fn place_window(title: &str, x: i32, y: i32, w: i32, h: i32) -> bool {
        let mut o = Own {
            title: title.encode_utf16().collect(),
            hwnd: std::ptr::null_mut(),
        };
        unsafe { EnumWindows(Some(own), &mut o as *mut Own as LPARAM) };
        if o.hwnd.is_null() {
            return false;
        }
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe { GetWindowRect(o.hwnd, &mut r) };
        if (r.left, r.top, r.right - r.left, r.bottom - r.top) == (x, y, w, h) {
            return true;
        }
        unsafe { SetWindowPos(o.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER) != 0 }
    }

    pub fn game_window() -> Option<(i32, i32, i32, i32)> {
        let mut found = Found { best: None };
        unsafe { EnumWindows(Some(each), &mut found as *mut Found as LPARAM) };
        found.best
    }

    /// Whether the game or this program has the focus, and the name of what has it (for the log).
    fn game_or_guide_in_front() -> (bool, String) {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return (false, "nothing".into());
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == std::process::id() {
            return (true, "the Guide".into());
        }
        let name = image_name(pid);
        (name.to_ascii_lowercase().ends_with(r"\azimuth.exe"), name)
    }

    fn image_name(pid: u32) -> String {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() {
            return format!("pid {pid}");
        }
        let mut buf = [0u16; 520];
        let mut n = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) } != 0;
        unsafe { CloseHandle(h) };
        if ok {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            format!("pid {pid}")
        }
    }

    pub fn start(tx: Sender<PadEvent>, wake: impl Fn() + Send + 'static, open: impl Fn() -> bool + Send + 'static) {
        let Some((get, ex)) = load() else {
            tracing::warn!("guide: no XInput DLL: the pad cannot open the Guide (Home still does)");
            return;
        };
        tracing::info!(ex, "guide: pad reader started (hold Start 1.5 s, or press Home in the game)");
        std::thread::Builder::new()
            .name("guide-pad".into())
            .spawn(move || {
                let t0 = Instant::now();
                let mut reader = Reader::default();
                let (mut slot, mut next_scan, mut home_was) = (None::<u32>, Duration::ZERO, false);
                let mut home_logged = 0u32;
                loop {
                    std::thread::sleep(Duration::from_millis(33));
                    let now = t0.elapsed();
                    let mut events = Vec::new();
                    let home = unsafe { GetAsyncKeyState(VK_HOME as i32) } as u16 & 0x8000 != 0;
                    if home && !home_was {
                        let (ok, front) = game_or_guide_in_front();
                        if ok {
                            events.push(PadEvent::Toggle);
                        } else if home_logged < 5 {
                            home_logged += 1;
                            tracing::info!(front = %front, "guide: Home pressed, but neither the game nor the Guide is in front: ignored");
                        }
                    }
                    home_was = home;
                    let mut st = XState::default();
                    if let Some(s) = slot
                        && unsafe { get(s, &mut st) } != 0
                    {
                        slot = None;
                    }
                    if slot.is_none() && now >= next_scan {
                        next_scan = now + Duration::from_secs(2);
                        slot = (0..4).find(|&i| unsafe { get(i, &mut st) } == 0);
                        if let Some(s) = slot {
                            tracing::info!(slot = s, "guide: pad found in XInput slot");
                        }
                    }
                    super::set_raw(slot.and(open().then_some(super::Raw {
                        buttons: st.buttons,
                        lx: st.lx,
                        ly: st.ly,
                        rx: st.rx,
                        ry: st.ry,
                        lt: st.lt,
                        rt: st.rt,
                    })));
                    let ring = if slot.is_some() {
                        let ms = now.as_millis() as u64;
                        events.extend(reader.feed(st.buttons, st.lx, st.ly, ms, open()));
                        if open() {
                            events.extend(reader.right_stick(st.rx, ms));
                            events.extend(reader.triggers(st.lt, st.rt));
                        }
                        super::set_hold(reader.held(ms))
                    } else {
                        super::set_hold(None)
                    };
                    if ring && events.is_empty() {
                        wake();
                    }
                    if !events.is_empty() {
                        for e in events {
                            if tx.send(e).is_err() {
                                return;
                            }
                        }
                        wake();
                    }
                }
            })
            .expect("guide pad thread");
    }
}

#[cfg(test)]
mod tests {
    use super::bits::*;
    use super::*;

    /// gamepad.py: `FH2MP_NO_GAMEPAD=1` turns pad control off; Encore takes that and its own name, and only the value 1.
    #[test]
    fn the_pad_is_off_with_either_switch_at_1() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.into());
        assert!(switched_off(env(&[("ENCORE_NO_GAMEPAD", "1")])));
        assert!(switched_off(env(&[("FH2MP_NO_GAMEPAD", "1")])));
        assert!(!switched_off(env(&[("ENCORE_NO_GAMEPAD", "0")])));
        assert!(!switched_off(env(&[("FH2MP_NO_GAMEPAD", "yes")])));
        assert!(!switched_off(env(&[])));
    }

    #[test]
    fn the_right_stick_turns_once_then_repeats_while_held() {
        let mut r = Reader::default();
        assert_eq!(r.right_stick(0, 0), None, "at rest");
        assert_eq!(r.right_stick(30000, 10), Some(PadEvent::RsRight), "a push turns at once");
        assert_eq!(r.right_stick(30000, 300), None, "held, before the repeat delay");
        assert_eq!(r.right_stick(30000, 420), Some(PadEvent::RsRight), "held past 400 ms");
        assert_eq!(r.right_stick(-30000, 430), Some(PadEvent::RsLeft), "the other way at once");
        assert_eq!(r.right_stick(-10000, 440), None, "inside the dead zone");
    }

    #[test]
    fn a_trigger_fires_once_as_it_passes_the_threshold_and_the_stick_click_is_a_button() {
        let mut r = Reader::default();
        assert!(r.triggers(30, 0).is_empty(), "30 is XInput's threshold itself: not past it");
        assert_eq!(r.triggers(31, 0), vec![PadEvent::Lt]);
        assert!(r.triggers(255, 0).is_empty(), "held");
        assert_eq!(r.triggers(0, 200), vec![PadEvent::Rt], "released left, pulled right");
        assert_eq!(r.triggers(200, 0), vec![PadEvent::Lt]);
        assert_eq!(r.feed(LEFT_THUMB, 0, 0, 0, true), vec![PadEvent::Ls]);
        assert!(r.feed(LEFT_THUMB, 0, 0, 40, true).is_empty(), "held");
    }

    /// The Guide button opens nothing any more (the user, 2026-11-27), held or tapped, open or not.
    #[test]
    fn the_guide_button_opens_nothing() {
        let mut r = Reader::default();
        for open in [false, true] {
            let mut got = Vec::new();
            for t in (0..GUIDE_HOLD_MS + 1000).step_by(33) {
                got.extend(r.feed(GUIDE, 0, 0, t, open));
            }
            got.extend(r.feed(0, 0, 0, GUIDE_HOLD_MS + 1100, open));
            assert!(got.is_empty(), "{got:?}");
        }
    }

    #[test]
    fn navigation_only_while_open_with_repeat() {
        let mut r = Reader::default();
        assert!(r.feed(A | DOWN, 0, 0, 0, false).is_empty());
        let mut r = Reader::default();
        let mut got = Vec::new();
        for t in (0..=1000).step_by(16) {
            got.extend(r.feed(DOWN, 0, 0, t, true));
        }
        assert_eq!(got.first(), Some(&PadEvent::Down));
        assert!(got.len() >= 7 && got.len() <= 10, "{} repeats", got.len());
        assert_eq!(r.feed(A, 0, 0, 1100, true), vec![PadEvent::A]);
        assert!(r.feed(A, 0, 0, 1120, true).is_empty());
        assert_eq!(r.feed(0, 30000, 0, 1200, true), vec![PadEvent::Right]);
    }

    /// Start held for a second and a half toggles the Guide and gives no Start; a short Start is Start, when it is let go; the hold
    /// ring's time counts up while it is held and stops as the hold fires.
    #[test]
    fn start_held_toggles_the_guide_and_a_short_start_is_start_on_release() {
        assert_eq!(GUIDE_HOLD_MS, 1500);
        let mut r = Reader::default();
        let mut got = Vec::new();
        for t in (0..GUIDE_HOLD_MS + 300).step_by(33) {
            if t < GUIDE_HOLD_MS {
                assert!(got.is_empty(), "nothing before 1.5 s ({t} ms): {got:?}");
            }
            got.extend(r.feed(START, 0, 0, t, true));
            if t == 1254 {
                assert_eq!(r.held(t), Some(1254), "the ring's time while held");
            }
        }
        assert_eq!(r.held(GUIDE_HOLD_MS + 300), None, "the ring stops once the hold fired");
        got.extend(r.feed(0, 0, 0, GUIDE_HOLD_MS + 400, true));
        assert_eq!(got, vec![PadEvent::Toggle], "the hold, and no Start after it");
        let mut tap = r.feed(START, 0, 0, 10_000, true);
        assert!(tap.is_empty(), "nothing while it is down: {tap:?}");
        tap.extend(r.feed(START, 0, 0, 10_300, true));
        tap.extend(r.feed(0, 0, 0, 10_400, true));
        assert_eq!(tap, vec![PadEvent::Start]);
        assert_eq!(r.held(10_400), None);
    }

    /// With the game in front Start is the game's (its own Guide opens on the hold): the dash neither toggles nor draws a ring, and a
    /// hold that began in the game does not count once the dash comes in front, until Start is let go.
    #[test]
    fn start_held_with_the_dash_behind_is_the_games() {
        let mut r = Reader::default();
        let mut away = Vec::new();
        for t in (0..GUIDE_HOLD_MS + 100).step_by(33) {
            away.extend(r.feed(START, 0, 0, t, false));
            assert_eq!(r.held(t), None);
        }
        assert!(away.is_empty(), "{away:?}");
        let mut came = Vec::new();
        for t in (GUIDE_HOLD_MS + 100..2 * GUIDE_HOLD_MS + 600).step_by(33) {
            came.extend(r.feed(START, 0, 0, t, true));
        }
        came.extend(r.feed(0, 0, 0, 2 * GUIDE_HOLD_MS + 700, true));
        assert!(came.is_empty(), "the game's hold, let go in front of the dash: {came:?}");
        // and a short Start with the dash behind is nothing
        assert!(r.feed(START, 0, 0, 20_000, false).is_empty());
        assert!(r.feed(0, 0, 0, 20_100, false).is_empty());
    }
}

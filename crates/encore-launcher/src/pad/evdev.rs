//! The Linux pad reader. Gamepads come from the kernel's evdev nodes, `/dev/input/event*`, read with plain ioctls and reads (no C
//! library): a pad is a node with the gamepad button (BTN_SOUTH, also named BTN_GAMEPAD) and a left stick (ABS_X, ABS_Y). The seat's user
//! can read those nodes through systemd's uaccess rule for joysticks. The thread keeps the first pad it can open, rescans every two
//! seconds while it has none, and turns that pad's state into the XInput reading `Reader` takes, so the Guide hold and the repeats are the
//! same code as on Windows.
//!
//! The mapping from a node's capabilities and state to that reading is pure and tested on every system; only reading the nodes is Linux's.
//! The codes, ioctls and record layout are the Linux kernel's uapi (`linux/input.h`, `linux/input-event-codes.h`) and its
//! Documentation/input/gamepad.rst. The layouts of xpad, hid-playstation and hid-steam are read from those drivers' sources (hid-steam:
//! Rodrigo Rivas Costa and Valve Software); the Bluetooth Xbox layout is hid-input's generic mapping of that pad's report, not yet checked
//! on a pad.

use super::bits;

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const SYN_DROPPED: u16 = 3;

const BTN_SOUTH: u16 = 0x130;
const BTN_EAST: u16 = 0x131;
/// The kernel's older name for it is BTN_X: xpad's left button, the spec's top one.
const BTN_NORTH: u16 = 0x133;
/// The older name is BTN_Y: xpad's top button, the spec's left one.
const BTN_WEST: u16 = 0x134;
const BTN_TL: u16 = 0x136;
const BTN_TR: u16 = 0x137;
const BTN_TL2: u16 = 0x138;
const BTN_TR2: u16 = 0x139;
const BTN_START: u16 = 0x13b;
const BTN_MODE: u16 = 0x13c;
const BTN_THUMBL: u16 = 0x13d;
const BTN_DPAD_UP: u16 = 0x220;
const BTN_DPAD_DOWN: u16 = 0x221;
const BTN_DPAD_LEFT: u16 = 0x222;
const BTN_DPAD_RIGHT: u16 = 0x223;
/// xpad's d-pad as buttons (its dance pads): BTN_TRIGGER_HAPPY1..4 are left, right, up, down.
const BTN_TRIGGER_HAPPY1: u16 = 0x2c0;
/// KEY_CNT: the size of the key codes' bitmap.
const KEY_CNT: usize = 0x300;

const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RX: u16 = 0x03;
const ABS_RY: u16 = 0x04;
const ABS_RZ: u16 = 0x05;
const ABS_GAS: u16 = 0x09;
const ABS_BRAKE: u16 = 0x0a;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;
const ABS_HAT2X: u16 = 0x14;
const ABS_HAT2Y: u16 = 0x15;
/// ABS_CNT: the number of axis codes.
const ABS_CNT: usize = 0x40;

/// A bitmap of key codes as EVIOCGBIT(EV_KEY) and EVIOCGKEY fill it: bit n of the kernel's unsigned longs (u64 words are those longs on
/// 64-bit systems, and two of them on little-endian 32-bit ones).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys([u64; KEY_CNT / 64]);

impl Keys {
    pub fn has(&self, code: u16) -> bool {
        let c = code as usize;
        c < KEY_CNT && (self.0[c / 64] >> (c % 64)) & 1 != 0
    }

    pub fn set(&mut self, code: u16, on: bool) {
        let c = code as usize;
        if c < KEY_CNT {
            let bit = 1u64 << (c % 64);
            if on {
                self.0[c / 64] |= bit;
            } else {
                self.0[c / 64] &= !bit;
            }
        }
    }
}

/// What a node says about itself: EVIOCGID, EVIOCGBIT, EVIOCGABS, and its driver in sysfs.
#[derive(Clone, Debug)]
pub struct Device {
    pub vendor: u16,
    pub product: u16,
    /// The driver of the node's parent device ("xpad", "playstation", "hid-steam"…); empty for a uinput pad such as Steam Input's.
    pub driver: String,
    pub keys: Keys,
    /// Each axis' (minimum, maximum) by ABS code, for the axes it has.
    pub axes: [Option<(i32, i32)>; ABS_CNT],
}

impl Default for Device {
    fn default() -> Device {
        Device {
            vendor: 0,
            product: 0,
            driver: String::new(),
            keys: Keys::default(),
            axes: [None; ABS_CNT],
        }
    }
}

impl Device {
    /// A gamepad: the gamepad button and a left stick (a DualSense's touchpad and motion nodes, and keyboards, are not).
    pub fn is_pad(&self) -> bool {
        self.keys.has(BTN_SOUTH) && self.has(ABS_X) && self.has(ABS_Y)
    }

    fn has(&self, axis: u16) -> bool {
        self.axes[axis as usize].is_some()
    }
}

/// Which codes a pad's left (X) and top (Y) face buttons come as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Left 0x133, top 0x134 (the codes' older names BTN_X and BTN_Y): xpad (Xbox 360, One and Series pads over USB, and the other
    /// makers' pads it drives), hid-steam (the Steam Deck, Steam Controllers), and by vendor (Microsoft 0x045e, Valve 0x28de) Steam
    /// Input's virtual pad and Microsoft's pads under hid-microsoft or hid-generic over Bluetooth, xone and xpadneo.
    Xpad,
    /// Left BTN_WEST 0x134, top BTN_NORTH 0x133, as gamepad.rst has them: hid-playstation (DualSense, and DualShock 4 on newer kernels),
    /// hid-sony (DualShock 3 and 4), and every other driver.
    Spec,
}

pub fn face(vendor: u16, driver: &str) -> Face {
    if matches!(driver, "xpad" | "hid-steam") || matches!(vendor, 0x045e | 0x28de) {
        Face::Xpad
    } else {
        Face::Spec
    }
}

/// Where a pad keeps what the dash reads, from its capabilities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub face: Face,
    /// The d-pad's buttons (up, down, left, right), or None for the hat (ABS_HAT0X, ABS_HAT0Y).
    pub dpad: Option<[u16; 4]>,
    /// The right stick's (x, y) axes.
    pub right: Option<(u16, u16)>,
    /// The (left, right) triggers' axes; None: only the buttons BTN_TL2 and BTN_TR2.
    pub triggers: Option<(u16, u16)>,
    ranges: [Option<(i32, i32)>; ABS_CNT],
}

/// A pad's buttons and axes now.
#[derive(Clone, Debug)]
pub struct State {
    pub keys: Keys,
    pub abs: [i32; ABS_CNT],
}

impl Default for State {
    fn default() -> State {
        State {
            keys: Keys::default(),
            abs: [0; ABS_CNT],
        }
    }
}

impl State {
    /// One event; true when the kernel dropped events (SYN_DROPPED) and the state has to be read again.
    pub fn apply(&mut self, kind: u16, code: u16, value: i32) -> bool {
        match kind {
            EV_KEY => self.keys.set(code, value != 0), // 2 is a key's autorepeat: still held
            EV_ABS if (code as usize) < ABS_CNT => self.abs[code as usize] = value,
            EV_SYN => return code == SYN_DROPPED,
            _ => {}
        }
        false
    }
}

/// The (type, code, value) of each `struct input_event` of `size` bytes in `buf`: the time first (two longs, or two 64-bit values on a
/// 32-bit system with a 64-bit time), then type and code (u16) and value (i32), in the machine's byte order.
pub fn records(buf: &[u8], size: usize) -> impl Iterator<Item = (u16, u16, i32)> + '_ {
    buf.chunks_exact(size).map(move |r| {
        let t = &r[size - 8..];
        (
            u16::from_ne_bytes([t[0], t[1]]),
            u16::from_ne_bytes([t[2], t[3]]),
            i32::from_ne_bytes([t[4], t[5], t[6], t[7]]),
        )
    })
}

/// A pad's state as XInput gives it: the `bits` buttons, sticks from -32768 to 32767 with Y up, triggers from 0 to 255.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub buttons: u16,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub lt: u8,
    pub rt: u8,
}

impl Layout {
    pub fn new(d: &Device) -> Layout {
        let has = |a| d.has(a);
        // the right stick: ABS_RX, ABS_RY (xpad, hid-playstation, hid-steam, Steam Input), else ABS_Z, ABS_RZ (hid-input's generic
        // mapping: Microsoft's pads over Bluetooth)
        let right = if has(ABS_RX) && has(ABS_RY) {
            Some((ABS_RX, ABS_RY))
        } else if has(ABS_Z) && has(ABS_RZ) {
            Some((ABS_Z, ABS_RZ))
        } else {
            None
        };
        // the triggers: ABS_BRAKE, ABS_GAS (Microsoft's pads over Bluetooth); ABS_Z, ABS_RZ beside a right stick on ABS_RX, ABS_RY (xpad,
        // hid-playstation, Steam Input); ABS_HAT2Y, ABS_HAT2X (hid-steam's left and right)
        let triggers = if has(ABS_BRAKE) && has(ABS_GAS) {
            Some((ABS_BRAKE, ABS_GAS))
        } else if has(ABS_Z) && has(ABS_RZ) && right == Some((ABS_RX, ABS_RY)) {
            Some((ABS_Z, ABS_RZ))
        } else if has(ABS_HAT2Y) && has(ABS_HAT2X) {
            Some((ABS_HAT2Y, ABS_HAT2X))
        } else {
            None
        };
        let all = |codes: [u16; 4]| codes.iter().all(|&c| d.keys.has(c));
        let buttons = [BTN_DPAD_UP, BTN_DPAD_DOWN, BTN_DPAD_LEFT, BTN_DPAD_RIGHT];
        let happy = [BTN_TRIGGER_HAPPY1 + 2, BTN_TRIGGER_HAPPY1 + 3, BTN_TRIGGER_HAPPY1, BTN_TRIGGER_HAPPY1 + 1];
        // d-pad buttons go before the hat: hid-steam's ABS_HAT0X, ABS_HAT0Y are the left trackpad
        let dpad = if all(buttons) {
            Some(buttons)
        } else if d.driver == "xpad" && !has(ABS_HAT0X) && all(happy) {
            Some(happy)
        } else {
            None
        };
        Layout {
            face: face(d.vendor, &d.driver),
            dpad,
            right,
            triggers,
            ranges: d.axes,
        }
    }

    pub fn read(&self, s: &State) -> Reading {
        let key = |c| s.keys.has(c);
        let (x, y) = match self.face {
            Face::Xpad => (BTN_NORTH, BTN_WEST),
            Face::Spec => (BTN_WEST, BTN_NORTH),
        };
        let mut buttons = 0;
        for (code, bit) in [
            (BTN_SOUTH, bits::A),
            (BTN_EAST, bits::B),
            (x, bits::X),
            (y, bits::Y),
            (BTN_TL, bits::LB),
            (BTN_TR, bits::RB),
            (BTN_START, bits::START),
            (BTN_MODE, bits::GUIDE),
            (BTN_THUMBL, bits::LEFT_THUMB),
        ] {
            if key(code) {
                buttons |= bit;
            }
        }
        let [up, down, left, right] = match self.dpad {
            Some(codes) => codes.map(key),
            None => {
                let (hx, hy) = (self.hat(s, ABS_HAT0X), self.hat(s, ABS_HAT0Y));
                [hy < 0, hy > 0, hx < 0, hx > 0]
            }
        };
        for (on, bit) in [(up, bits::UP), (down, bits::DOWN), (left, bits::LEFT), (right, bits::RIGHT)] {
            if on {
                buttons |= bit;
            }
        }
        let stick = |a: Option<u16>| a.map_or(0, |a| self.stick(s, a));
        let trigger = |a: Option<u16>, button: u16| match a {
            Some(a) => self.trigger(s, a),
            None if key(button) => 255,
            None => 0,
        };
        Reading {
            buttons,
            lx: stick(Some(ABS_X)),
            // evdev's Y grows downward, XInput's upward
            ly: stick(Some(ABS_Y)).saturating_neg(),
            rx: stick(self.right.map(|r| r.0)),
            ry: stick(self.right.map(|r| r.1)).saturating_neg(),
            lt: trigger(self.triggers.map(|t| t.0), BTN_TL2),
            rt: trigger(self.triggers.map(|t| t.1), BTN_TR2),
        }
    }

    /// Axis `a`'s (value, minimum, maximum), when the pad has it with a range.
    fn axis(&self, s: &State, a: u16) -> Option<(i64, i64, i64)> {
        let (lo, hi) = self.ranges[a as usize].filter(|(lo, hi)| hi > lo)?;
        Some((s.abs[a as usize].clamp(lo, hi) as i64, lo as i64, hi as i64))
    }

    /// A stick axis from its range to XInput's -32768..32767.
    fn stick(&self, s: &State, a: u16) -> i16 {
        self.axis(s, a).map_or(0, |(v, lo, hi)| ((v - lo) * 65535 / (hi - lo) - 32768) as i16)
    }

    /// A trigger axis from its range to 0..255.
    fn trigger(&self, s: &State, a: u16) -> u8 {
        self.axis(s, a).map_or(0, |(v, lo, hi)| ((v - lo) * 255 / (hi - lo)) as u8)
    }

    /// A hat axis as -1, 0 or 1: pushed past half its way from the middle.
    fn hat(&self, s: &State, a: u16) -> i32 {
        let Some((v, lo, hi)) = self.axis(s, a) else { return 0 };
        let (off, span) = (2 * v - lo - hi, hi - lo);
        if 2 * off <= -span {
            -1
        } else if 2 * off >= span {
            1
        } else {
            0
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{connected, start};

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::pad::{PadEvent, Reader};
    use std::fs::{File, OpenOptions};
    use std::io::{self, Read};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::time::{Duration, Instant};

    /// Whether the reader thread runs, and whether it has a pad open.
    static STARTED: AtomicBool = AtomicBool::new(false);
    static OPEN: AtomicBool = AtomicBool::new(false);

    // the evdev ioctls' numbers (linux/input.h)
    const EVIOCGID: u32 = 0x02;
    const EVIOCGNAME: u32 = 0x06;
    const EVIOCGKEY: u32 = 0x18;
    const EVIOCGBIT: u32 = 0x20;
    const EVIOCGABS: u32 = 0x40;

    /// An evdev ioctl that reads into `out`: _IOC(_IOC_READ, 'E', nr, size), as x86 and Arm encode it.
    fn get<T>(file: &File, nr: u32, out: &mut T) -> bool {
        let req = (2u32 << 30) | ((size_of::<T>() as u32) << 16) | ((b'E' as u32) << 8) | nr;
        // SAFETY: the request carries `out`'s size, so the kernel writes at most that many bytes into it
        unsafe { libc::ioctl(file.as_raw_fd(), req as _, out as *mut T) >= 0 }
    }

    /// The driver of the node's parent device: /sys/class/input/eventN/device is the input device, and its `device` the USB interface or
    /// HID device a driver holds (a uinput pad has none).
    fn driver(node: &Path) -> String {
        let Some(name) = node.file_name() else { return String::new() };
        std::fs::read_link(Path::new("/sys/class/input").join(name).join("device/device/driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default()
    }

    struct Pad {
        file: File,
        node: PathBuf,
        name: String,
        dev: Device,
        layout: Layout,
        state: State,
    }

    impl Pad {
        /// The node at `path` when it is a gamepad.
        fn open(path: &Path) -> io::Result<Option<Pad>> {
            let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path)?;
            let mut types = 0u64;
            if !get(&file, EVIOCGBIT, &mut types) || types & (1 << EV_KEY) == 0 || types & (1 << EV_ABS) == 0 {
                return Ok(None);
            }
            let mut dev = Device::default();
            get(&file, EVIOCGBIT + EV_KEY as u32, &mut dev.keys.0);
            let mut axes = 0u64;
            get(&file, EVIOCGBIT + EV_ABS as u32, &mut axes);
            let mut state = State::default();
            for (a, range) in dev.axes.iter_mut().enumerate() {
                let mut info = [0i32; 6]; // struct input_absinfo: value, minimum, maximum, fuzz, flat, resolution
                if (axes >> a) & 1 != 0 && get(&file, EVIOCGABS + a as u32, &mut info) {
                    *range = Some((info[1], info[2]));
                    state.abs[a] = info[0];
                }
            }
            if !dev.is_pad() {
                return Ok(None);
            }
            let mut id = [0u16; 4]; // struct input_id: bustype, vendor, product, version
            get(&file, EVIOCGID, &mut id);
            (dev.vendor, dev.product) = (id[1], id[2]);
            dev.driver = driver(path);
            get(&file, EVIOCGKEY, &mut state.keys.0);
            let mut name = [0u8; 128];
            get(&file, EVIOCGNAME, &mut name);
            let name = String::from_utf8_lossy(name.split(|&b| b == 0).next().unwrap_or_default()).into_owned();
            Ok(Some(Pad {
                file,
                node: path.to_path_buf(),
                name,
                layout: Layout::new(&dev),
                dev,
                state,
            }))
        }

        /// Reads the pad's state again (after the kernel dropped events).
        fn resync(&mut self) {
            get(&self.file, EVIOCGKEY, &mut self.state.keys.0);
            for (a, range) in self.dev.axes.iter().enumerate() {
                let mut info = [0i32; 6];
                if range.is_some() && get(&self.file, EVIOCGABS + a as u32, &mut info) {
                    self.state.abs[a] = info[0];
                }
            }
        }

        /// Applies the events waiting on the node; an error when the pad is gone.
        fn drain(&mut self) -> io::Result<()> {
            const SIZE: usize = size_of::<libc::input_event>();
            let mut buf = [0u8; 64 * SIZE];
            let mut dropped = false;
            loop {
                match self.file.read(&mut buf) {
                    Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                    Ok(n) => {
                        for (kind, code, value) in records(&buf[..n], SIZE) {
                            dropped |= self.state.apply(kind, code, value);
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            }
            if dropped {
                self.resync();
            }
            Ok(())
        }
    }

    /// The first gamepad among /dev/input/event* by number, with how many nodes could be read and how many could not.
    fn scan() -> (Option<Pad>, usize, usize) {
        let mut nodes: Vec<(u32, PathBuf)> = std::fs::read_dir("/dev/input")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.file_name().to_str()?.strip_prefix("event")?.parse().ok()?, e.path())))
            .collect();
        nodes.sort();
        let (mut readable, mut denied) = (0, 0);
        for (_, path) in nodes {
            match Pad::open(&path) {
                Ok(Some(pad)) => return (Some(pad), readable + 1, denied),
                Ok(None) => readable += 1,
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => denied += 1,
                Err(_) => {}
            }
        }
        (None, readable, denied)
    }

    /// Whether a pad is open (with no reader running: whether one could be).
    pub fn connected() -> bool {
        if STARTED.load(Ordering::Relaxed) {
            OPEN.load(Ordering::Relaxed)
        } else {
            scan().0.is_some()
        }
    }

    pub fn start(tx: Sender<PadEvent>, wake: impl Fn() + Send + 'static, open: impl Fn() -> bool + Send + 'static) {
        STARTED.store(true, Ordering::Relaxed);
        tracing::info!("guide: pad reader started (evdev, /dev/input)");
        std::thread::Builder::new()
            .name("guide-pad".into())
            .spawn(move || {
                let t0 = Instant::now();
                let mut reader = Reader::default();
                let (mut pad, mut next_scan) = (None::<Pad>, Duration::ZERO);
                let (mut guide_seen, mut told_none) = (false, false);
                loop {
                    std::thread::sleep(Duration::from_millis(33));
                    let now = t0.elapsed();
                    if pad.is_none() && now >= next_scan {
                        next_scan = now + Duration::from_secs(2);
                        let (found, readable, denied) = scan();
                        if let Some(p) = &found {
                            told_none = false;
                            tracing::info!(
                                name = %p.name,
                                node = %p.node.display(),
                                id = %format!("{:04x}:{:04x}", p.dev.vendor, p.dev.product),
                                driver = %p.dev.driver,
                                face = ?p.layout.face,
                                dpad = if p.layout.dpad.is_some() { "buttons" } else { "hat" },
                                right = ?p.layout.right,
                                triggers = ?p.layout.triggers,
                                "guide: pad found"
                            );
                        } else if !told_none {
                            told_none = true;
                            tracing::info!(readable, denied, "guide: no gamepad among the input nodes (looking again every 2 s)");
                        }
                        OPEN.store(found.is_some(), Ordering::Relaxed);
                        pad = found;
                    }
                    let Some(p) = pad.as_mut() else { continue };
                    if let Err(e) = p.drain() {
                        tracing::info!(name = %p.name, error = %e, "guide: pad gone");
                        OPEN.store(false, Ordering::Relaxed);
                        crate::pad::set_raw(None);
                        (pad, reader, next_scan) = (None, Reader::default(), now);
                        continue;
                    }
                    let r = p.layout.read(&p.state);
                    if r.buttons & bits::GUIDE != 0 && !guide_seen {
                        guide_seen = true;
                        tracing::info!("guide: the pad's Guide button is seen (hold it for {})", crate::pad::GUIDE_HOLD_WORDS);
                    }
                    let (ms, showing) = (now.as_millis() as u64, open());
                    crate::pad::set_raw(showing.then_some(crate::pad::Raw {
                        buttons: r.buttons,
                        lx: r.lx,
                        ly: r.ly,
                        rx: r.rx,
                        ry: r.ry,
                        lt: r.lt,
                        rt: r.rt,
                    }));
                    let mut events = reader.feed(r.buttons, r.lx, r.ly, ms, showing);
                    if showing {
                        events.extend(reader.right_stick(r.rx, ms));
                        events.extend(reader.triggers(r.lt, r.rt));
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
    use super::*;
    use crate::pad::bits::{A, B, DOWN, LB, RIGHT, UP, X, Y};

    /// A recorded node: its vendor, driver and keys, and each axis' range and value; then the keys held.
    fn node(vendor: u16, driver: &str, keys: &[u16], axes: &[(u16, i32, i32, i32)], held: &[u16]) -> (Layout, State) {
        let mut d = Device {
            vendor,
            driver: driver.into(),
            ..Device::default()
        };
        let mut s = State::default();
        for &k in keys {
            d.keys.set(k, true);
        }
        for &(a, lo, hi, v) in axes {
            d.axes[a as usize] = Some((lo, hi));
            s.abs[a as usize] = v;
        }
        for &k in held {
            s.keys.set(k, true);
        }
        (Layout::new(&d), s)
    }

    const XPAD_KEYS: &[u16] = &[
        BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL, BTN_TR, 0x13a, BTN_START, BTN_MODE, BTN_THUMBL, 0x13e,
    ];
    const DS_KEYS: &[u16] = &[
        BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL, BTN_TR, BTN_TL2, BTN_TR2, 0x13a, BTN_START, BTN_MODE, BTN_THUMBL, 0x13e,
    ];

    /// An Xbox 360 pad on xpad (045e:028e), and Steam Input's virtual pad, which copies it.
    fn xbox360(vendor: u16, driver: &str, axes: [i32; 8], held: &[u16]) -> (Layout, State) {
        let [x, y, z, rx, ry, rz, hx, hy] = axes;
        let s16 = (-32768, 32767);
        node(
            vendor,
            driver,
            XPAD_KEYS,
            &[
                (ABS_X, s16.0, s16.1, x),
                (ABS_Y, s16.0, s16.1, y),
                (ABS_Z, 0, 255, z),
                (ABS_RX, s16.0, s16.1, rx),
                (ABS_RY, s16.0, s16.1, ry),
                (ABS_RZ, 0, 255, rz),
                (ABS_HAT0X, -1, 1, hx),
                (ABS_HAT0Y, -1, 1, hy),
            ],
            held,
        )
    }

    /// A DualSense on hid-playstation (054c:0ce6): sticks and triggers 0..255, the hat.
    fn dualsense(axes: [i32; 8], held: &[u16]) -> (Layout, State) {
        let [x, y, z, rx, ry, rz, hx, hy] = axes;
        node(
            0x054c,
            "playstation",
            DS_KEYS,
            &[
                (ABS_X, 0, 255, x),
                (ABS_Y, 0, 255, y),
                (ABS_Z, 0, 255, z),
                (ABS_RX, 0, 255, rx),
                (ABS_RY, 0, 255, ry),
                (ABS_RZ, 0, 255, rz),
                (ABS_HAT0X, -1, 1, hx),
                (ABS_HAT0Y, -1, 1, hy),
            ],
            held,
        )
    }

    #[test]
    fn an_xpad_pad_reads_as_xinput_with_y_up() {
        // left stick and d-pad up, left trigger pulled, right stick right, the left face button (0x133) and A held
        let (l, s) = xbox360(0x045e, "xpad", [0, -32768, 255, 32767, 0, 0, 0, -1], &[BTN_NORTH, BTN_SOUTH]);
        assert_eq!(l.face, Face::Xpad);
        assert_eq!((l.right, l.triggers, l.dpad), (Some((ABS_RX, ABS_RY)), Some((ABS_Z, ABS_RZ)), None));
        assert_eq!(
            l.read(&s),
            Reading {
                buttons: A | X | UP,
                lx: 0,
                ly: 32767,
                rx: 32767,
                ry: 0,
                lt: 255,
                rt: 0,
            }
        );
        let (l, _) = xbox360(0x28de, "", [0; 8], &[]);
        assert_eq!(l.face, Face::Xpad, "Steam Input's virtual pad: uinput, no driver, Valve's vendor");
    }

    #[test]
    fn a_dualsense_reads_as_xinput_with_its_left_button_as_x() {
        // the left stick up, the right one right, the right trigger pulled, the d-pad right; Square (left, BTN_WEST) and Circle held
        let (l, s) = dualsense([128, 0, 0, 255, 128, 255, 1, 0], &[BTN_WEST, BTN_EAST]);
        assert_eq!(l.face, Face::Spec);
        assert_eq!(
            l.read(&s),
            Reading {
                buttons: X | B | RIGHT,
                lx: 128, // 128 of 0..255 is just past the middle
                ly: 32767,
                rx: 32767,
                ry: -128,
                lt: 0,
                rt: 255,
            }
        );
    }

    #[test]
    fn the_same_codes_are_swapped_x_and_y_between_the_two_families() {
        for (code, xpad, spec) in [(BTN_NORTH, X, Y), (BTN_WEST, Y, X)] {
            let (l, s) = xbox360(0x045e, "xpad", [0; 8], &[code]);
            assert_eq!(l.read(&s).buttons, xpad, "{code:#x} on xpad");
            let (l, s) = dualsense([128, 128, 0, 128, 128, 0, 0, 0], &[code]);
            assert_eq!(l.read(&s).buttons, spec, "{code:#x} on hid-playstation");
        }
        assert_eq!(face(0x057e, "nintendo"), Face::Spec);
        assert_eq!(face(0x1234, "xpad"), Face::Xpad, "another maker's pad on xpad");
    }

    #[test]
    fn a_steam_deck_takes_its_d_pad_buttons_not_the_trackpad_and_its_hat2_triggers() {
        // hid-steam (28de:1205): sticks ±32767, the trackpads on ABS_HAT0 and ABS_HAT1, the triggers ABS_HAT2Y (left) and ABS_HAT2X (right)
        let pad = (-32767, 32767);
        let (l, s) = node(
            0x28de,
            "hid-steam",
            &[
                BTN_TR2,
                BTN_TL2,
                BTN_TR,
                BTN_TL,
                BTN_WEST,
                BTN_EAST,
                BTN_NORTH,
                BTN_SOUTH,
                BTN_DPAD_UP,
                BTN_DPAD_RIGHT,
                BTN_DPAD_LEFT,
                BTN_DPAD_DOWN,
                0x13a,
                BTN_MODE,
                BTN_START,
                0x13e,
                BTN_THUMBL,
            ],
            &[
                (ABS_X, pad.0, pad.1, 0),
                (ABS_Y, pad.0, pad.1, 0),
                (ABS_RX, pad.0, pad.1, -32767),
                (ABS_RY, pad.0, pad.1, 32767),
                (ABS_HAT0X, pad.0, pad.1, -32767), // a thumb on the left trackpad's left edge
                (ABS_HAT0Y, pad.0, pad.1, 0),
                (0x12, pad.0, pad.1, 0),
                (0x13, pad.0, pad.1, 0),
                (ABS_HAT2Y, 0, 32767, 32767),
                (ABS_HAT2X, 0, 32767, 0),
            ],
            &[BTN_DPAD_DOWN, BTN_NORTH, BTN_TL2],
        );
        assert_eq!((l.face, l.triggers), (Face::Xpad, Some((ABS_HAT2Y, ABS_HAT2X))));
        assert_eq!(
            l.read(&s),
            Reading {
                buttons: X | DOWN,
                lx: -1, // ±32767 has no exact middle in -32768..32767
                ly: 1,
                rx: -32768,
                ry: -32767,
                lt: 255,
                rt: 0,
            }
        );
    }

    #[test]
    fn an_xbox_pad_over_bluetooth_has_its_right_stick_on_z_and_triggers_on_brake_and_gas() {
        // hid-microsoft (045e:0b13): hid-input's mapping of the pad's report; sticks 0..65535, triggers 0..1023
        let (l, s) = node(
            0x045e,
            "microsoft",
            XPAD_KEYS,
            &[
                (ABS_X, 0, 65535, 32768),
                (ABS_Y, 0, 65535, 32768),
                (ABS_Z, 0, 65535, 65535),
                (ABS_RZ, 0, 65535, 0),
                (ABS_BRAKE, 0, 1023, 0),
                (ABS_GAS, 0, 1023, 1023),
                (ABS_HAT0X, -1, 1, 0),
                (ABS_HAT0Y, -1, 1, 1),
            ],
            &[BTN_NORTH, BTN_TL],
        );
        assert_eq!((l.right, l.triggers), (Some((ABS_Z, ABS_RZ)), Some((ABS_BRAKE, ABS_GAS))));
        assert_eq!(
            l.read(&s),
            Reading {
                buttons: X | LB | DOWN,
                lx: 0,
                ly: 0,
                rx: 32767,
                ry: 32767,
                lt: 0,
                rt: 255,
            }
        );
    }

    #[test]
    fn digital_triggers_and_an_xpad_dance_pad() {
        // no analog triggers: BTN_TL2 is a full pull
        let (l, s) = node(
            0x0f0d,
            "hid-generic",
            &[BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL2, BTN_TR2],
            &[
                (ABS_X, -128, 127, 0),
                (ABS_Y, -128, 127, 0),
                (ABS_Z, -128, 127, 0),
                (ABS_RZ, -128, 127, 0),
            ],
            &[BTN_TL2],
        );
        assert_eq!((l.right, l.triggers), (Some((ABS_Z, ABS_RZ)), None));
        assert_eq!((l.read(&s).lt, l.read(&s).rt), (255, 0));
        // xpad's d-pad as buttons: BTN_TRIGGER_HAPPY3 is up
        let happy: Vec<u16> = XPAD_KEYS.iter().copied().chain(BTN_TRIGGER_HAPPY1..BTN_TRIGGER_HAPPY1 + 4).collect();
        let (l, s) = node(
            0x0079,
            "xpad",
            &happy,
            &[(ABS_X, -32768, 32767, 0), (ABS_Y, -32768, 32767, 0)],
            &[BTN_TRIGGER_HAPPY1 + 2],
        );
        assert_eq!(l.read(&s).buttons, UP);
    }

    #[test]
    fn only_a_node_with_the_gamepad_button_and_a_left_stick_is_a_pad() {
        let mut d = Device::default();
        d.axes[ABS_X as usize] = Some((0, 1919));
        d.axes[ABS_Y as usize] = Some((0, 1079));
        d.keys.set(0x14a, true); // a DualSense's touchpad node: BTN_TOUCH and BTN_LEFT
        d.keys.set(0x110, true);
        assert!(!d.is_pad());
        d.keys.set(BTN_SOUTH, true);
        assert!(d.is_pad());
        d.axes[ABS_Y as usize] = None;
        assert!(!d.is_pad());
    }

    #[test]
    fn records_are_read_from_the_end_of_each_event_and_a_drop_asks_for_a_resync() {
        let event = |size: usize, kind: u16, code: u16, value: i32| {
            let mut r = vec![0xee; size - 8]; // the time
            r.extend(kind.to_ne_bytes());
            r.extend(code.to_ne_bytes());
            r.extend(value.to_ne_bytes());
            r
        };
        let mut buf = event(24, EV_KEY, BTN_SOUTH, 1);
        buf.extend(event(24, EV_ABS, ABS_Y, -5));
        buf.extend(event(24, EV_KEY, BTN_EAST, 2));
        buf.extend(event(24, EV_SYN, SYN_DROPPED, 0));
        let got: Vec<_> = records(&buf, 24).collect();
        assert_eq!(
            got,
            vec![
                (EV_KEY, BTN_SOUTH, 1),
                (EV_ABS, ABS_Y, -5),
                (EV_KEY, BTN_EAST, 2),
                (EV_SYN, SYN_DROPPED, 0)
            ]
        );
        let mut s = State::default();
        let dropped: Vec<bool> = got.into_iter().map(|(k, c, v)| s.apply(k, c, v)).collect();
        assert_eq!(dropped, vec![false, false, false, true]);
        assert!(s.keys.has(BTN_SOUTH) && s.keys.has(BTN_EAST), "1 is a press, 2 a key's autorepeat");
        assert_eq!(s.abs[ABS_Y as usize], -5);
        s.apply(EV_KEY, BTN_SOUTH, 0);
        assert!(!s.keys.has(BTN_SOUTH));
        assert_eq!(
            records(&event(16, EV_ABS, ABS_X, 7), 16).collect::<Vec<_>>(),
            vec![(EV_ABS, ABS_X, 7)],
            "32-bit"
        );
    }
}

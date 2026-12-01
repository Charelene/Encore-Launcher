//! The player's own avatar, live, in the Social tab's Me slot: the dash's XuiAvatar (dash.xex 17559, read with Ghidra) on a thread.
//!
//! - The camera is the one the Me slot's XuiAvatar builds (FUN_9276d698): a look-at from (-1.435, 0.89, 3.4645) to (0, 0.89, 0), 45 degrees,
//!   filling the control's 668 box; only the part of the box the figure fills is drawn (REGION).
//! - Its animation is the avatar library's default one: Generic Stand 0 (toc record 3) loops, and after 3 to 9 s of that a weighted random
//!   idle (Generic Idle 1-12, FUN_9274f8e8) plays once, blended in and out over 0.3 s.
//! - XuiAvatar's user control (EnableUserControl, on only for the player's own avatar in the Me slot and the profile view): the right
//!   stick, smoothed by min(1, 8 dt) per frame, blends the nine Creator Look clips (records 28-36) while it is held past 10000 of 32768 on
//!   either axis and for 1 s after, with the editor's look_pose weights; R3 plays Generic Wave (record 7) once. The pointer over the
//!   avatar stands in for the stick where there is no pad.
//!
//! The pack is never fetched for this: with no avatar pack in the cache, or no saved avatar, the Me slot keeps its picture.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use encore_avatar::editor::data::{Clip, LOOKS, Pose, blend};
use encore_avatar::editor::{edit, work};
use encore_avatar::{avatar, random, shade};
use encore_core::x360::{AVATAR, AVATAR_DIR_ENV};

/// The part of the dash's 668 x 668 box a figure ever fills (x, y, width, height in the box's pixels, measured over the stand, idle,
/// wave and look poses of avatars with hats).
pub const REGION: [usize; 4] = [170, 110, 330, 480];
/// The control's box, in the pixels the camera renders it at.
pub const BOX: usize = 668;
/// The texture's name in the dash's art (Art::put).
pub const NAME: &str = "live-avatar";
/// Pictures a second while the page is shown.
const FPS: f32 = 20.0;
/// Generic Idle 1-12 (toc records) and the weights the library picks them by, which sum to 100 (FUN_9274fbe0).
const IDLES: [(usize, u32); 12] = [
    (165, 9),
    (270, 9),
    (385, 9),
    (830, 9),
    (974, 8),
    (976, 8),
    (981, 8),
    (986, 8),
    (987, 8),
    (1088, 8),
    (1089, 8),
    (1090, 8),
];

pub struct Frame {
    pub seq: u64,
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

/// What the page tells the avatar: the right stick (x right, y up, -1 to 1) and R3.
#[derive(Default)]
struct Control {
    stick: [f32; 2],
    wave: bool,
}

struct Shared {
    control: Mutex<Control>,
    frame: Mutex<Option<Frame>>,
    /// The Social page is on screen: drawn only then.
    active: AtomicBool,
    stop: AtomicBool,
}

pub struct Live {
    shared: Arc<Shared>,
    seen: u64,
}

impl Live {
    /// Starts the thread for the avatar of `xuid`; `wake` asks for a repaint when a picture is ready.
    pub fn start(dev: bool, xuid: u64, wake: impl Fn() + Send + 'static) -> Live {
        let shared = Arc::new(Shared {
            control: Mutex::new(Control::default()),
            frame: Mutex::new(None),
            active: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let s = shared.clone();
        std::thread::Builder::new()
            .name("live-avatar".into())
            .spawn(move || {
                if let Err(why) = run(dev, xuid, &s, &wake) {
                    tracing::info!(target: "avatar", why, "live.off");
                }
            })
            .ok();
        Live { shared, seen: 0 }
    }

    /// Whether the page shows the avatar now (the thread rests otherwise).
    pub fn set_active(&self, on: bool) {
        self.shared.active.store(on, Ordering::Relaxed);
    }

    pub fn set_stick(&self, stick: [f32; 2]) {
        self.shared.control.lock().unwrap_or_else(|e| e.into_inner()).stick = stick;
    }

    /// R3: the wave.
    pub fn wave(&self) {
        self.shared.control.lock().unwrap_or_else(|e| e.into_inner()).wave = true;
    }

    /// The newest picture, once.
    pub fn take(&mut self) -> Option<Frame> {
        let mut g = self.shared.frame.lock().unwrap_or_else(|e| e.into_inner());
        let f = g.take()?;
        if f.seq == self.seen {
            return None;
        }
        self.seen = f.seq;
        Some(f)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// A uniform number in 0..1.
fn unit() -> f32 {
    random::os_random() as f32 / u32::MAX as f32
}

/// The right stick's Look blend (FUN_92771978; the editor's look_pose): the stick scaled down to length 1 when longer, up or down by y and
/// the avatar's left or right by x, the clips blended at one time `t` (they loop).
fn look(looks: &[Arc<Clip>], t: f32, x: f32, y: f32) -> Pose {
    let (mut x, mut y) = (x, y);
    let mag = (x * x + y * y).sqrt();
    if mag > 1.0 {
        x /= mag;
        y /= mag;
    }
    let at = |k: usize| {
        let d = looks[k].duration().max(0.1);
        looks[k].pose(t % d)
    };
    let (v, h, corner) = match (x >= 0.0, y >= 0.0) {
        (true, true) => (1, 3, 5),
        (false, true) => (1, 4, 6),
        (true, false) => (2, 3, 7),
        (false, false) => (2, 4, 8),
    };
    let centre = blend(&at(0), &at(v), y.abs());
    let side = blend(&at(h), &at(corner), y.abs());
    blend(&centre, &side, x.abs())
}

/// A clip played once at `t`, blended in and out over 0.3 s against `base`.
fn once(base: &Pose, clip: &Clip, t: f32) -> Pose {
    let d = clip.duration();
    let w = (t / 0.3).min((d - t) / 0.3).clamp(0.0, 1.0);
    blend(base, &clip.pose(t), w)
}

fn run(dev: bool, xuid: u64, sh: &Shared, wake: &dyn Fn()) -> Result<(), String> {
    // wait until the page is shown once: the pack is some memory
    while !sh.active.load(Ordering::Relaxed) {
        if sh.stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if std::env::var("ENCORE_LIVE_AVATAR").is_ok_and(|v| v == "0") {
        return Err("ENCORE_LIVE_AVATAR=0".into());
    }
    if std::env::var_os(AVATAR_DIR_ENV).is_none() && !AVATAR.dir(&encore_core::paths::cache_dir(dev)).join("manifest.json").is_file() {
        return Err("no avatar pack in the cache".into());
    }
    let (m, colours) = crate::avatar::saved_avatar(dev, xuid)?;
    let loaded = crate::avatar::load(dev, xuid)?;
    let data = loaded.data();
    let (size, female) = (edit::size(&m), edit::female(&m));
    let mut cache = avatar::Cache::default();
    let built = work::build(data, &mut cache, 0, &m, &colours);
    let sz = work::Size::new(size.0, size.1, female);
    let stand = data.record_clip(3).ok_or("no Generic Stand 0")?;
    let wave = data.record_clip(7).ok_or("no Generic Wave")?;
    let looks: Vec<Arc<Clip>> = LOOKS.iter().filter_map(|&r| data.record_clip(r)).collect();
    if looks.len() != 9 {
        return Err("the nine Creator Look clips are not all in the pack".into());
    }
    let idles: Vec<(Arc<Clip>, u32)> = IDLES.iter().filter_map(|&(r, w)| Some((data.record_clip(r)?, w))).collect();
    let cam = shade::Camera::custom([-1.435, 0.89, 3.4645], [0.0, 0.89, 0.0], [0.0, 1.0, 0.0], BOX, BOX);
    let threads = std::thread::available_parallelism().map(|n| (n.get() / 2).clamp(1, 4)).unwrap_or(2);
    tracing::info!(target: "avatar", idles = idles.len(), threads, "live.on");

    // the animation state, in seconds
    let (mut now, mut in_stand, mut next_idle) = (0.0f32, 0.0f32, unit() * 3.0);
    let mut idle: Option<(usize, f32)> = None;
    let mut waving: Option<f32> = None;
    let (mut gaze, mut live_until, mut look_w, mut look_t) = ([0.0f32; 2], f32::MIN, 0.0f32, 0.0f32);
    let mut seq = 0u64;
    let mut last = Instant::now();
    loop {
        if sh.stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if !sh.active.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            last = Instant::now();
            continue;
        }
        let tick = Instant::now();
        let dt = tick.duration_since(last).as_secs_f32().min(0.25);
        last = tick;
        now += dt;
        let (stick, wave_now) = {
            let mut c = sh.control.lock().unwrap_or_else(|e| e.into_inner());
            (c.stick, std::mem::take(&mut c.wave))
        };
        // the default animation: Stand loops, and after its threshold a random idle plays once
        in_stand += dt;
        let stand_pose = stand.pose(in_stand % stand.duration().max(0.1));
        let mut pose = stand_pose.clone();
        match idle {
            Some((k, t)) => {
                let t = t + dt;
                if t >= idles[k].0.duration() {
                    idle = None;
                    in_stand = 0.0;
                    next_idle = 3.0 + unit() * 6.0;
                } else {
                    idle = Some((k, t));
                    pose = once(&stand_pose, &idles[k].0, t);
                }
            }
            None if in_stand > next_idle && !idles.is_empty() => {
                let total: u32 = idles.iter().map(|i| i.1).sum();
                let mut r = (unit() * total as f32) as u32;
                let mut k = 0;
                while k + 1 < idles.len() && r >= idles[k].1 {
                    r -= idles[k].1;
                    k += 1;
                }
                idle = Some((k, 0.0));
            }
            None => {}
        }
        // R3: the wave, once; the stick is ignored while it plays
        if wave_now && waving.is_none() {
            waving = Some(0.0);
        }
        if let Some(t) = waving {
            let t = t + dt;
            if t >= wave.duration() {
                waving = None;
                in_stand = 0.0;
                next_idle = 3.0 + unit() * 6.0;
            } else {
                waving = Some(t);
                pose = once(&stand_pose, &wave, t);
            }
        } else {
            // the stick: active past 10000 / 32768 on either axis, and for 1 s after; the look blend takes 0.3 s to come in and out
            if stick[0].abs() > 0.305 || stick[1].abs() > 0.305 {
                live_until = now + 1.0;
            }
            let on = now < live_until;
            look_w = (look_w + if on { dt / 0.3 } else { -dt / 0.3 }).clamp(0.0, 1.0);
            if on {
                let a = (8.0 * dt).min(1.0);
                gaze = [gaze[0] + (stick[0] - gaze[0]) * a, gaze[1] + (stick[1] - gaze[1]) * a];
            } else if look_w <= 0.0 {
                gaze = [0.0, 0.0];
                look_t = 0.0;
            }
            if look_w > 0.0 {
                look_t += dt;
                pose = blend(&pose, &look(&looks, look_t, gaze[0], gaze[1]), look_w);
            }
        }
        let parts = work::pose_parts(data, &built.parts, Some(&pose), &sz);
        let rgba = shade::render_camera_region(&parts, &cam, REGION, 2, threads);
        seq += 1;
        *sh.frame.lock().unwrap_or_else(|e| e.into_inner()) = Some(Frame {
            seq,
            size: [REGION[2], REGION[3]],
            rgba,
        });
        wake();
        let spent = tick.elapsed();
        let frame = Duration::from_secs_f32(1.0 / FPS);
        if spent < frame {
            std::thread::sleep(frame - spent);
        }
    }
}

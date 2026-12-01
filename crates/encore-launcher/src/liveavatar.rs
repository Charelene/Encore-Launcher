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
//!
//! Every picture is drawn in software (encore_avatar::shade: the pose, the skinning and the render across a few threads), so the rate is
//! what that costs: the loop aims at [`FPS`] and rests for what a picture leaves of its period, but never works for more than [`MAX_DUTY`]
//! of it (a picture that costs more stretches the period: the rate is then what the machine makes at that share of its render threads,
//! not the render running flat out), and says in the log (`live.rate`, every 30 s the page is shown and when it is left) how many
//! pictures it made and what they cost, how many the page took, how busy the loop was, and how many cost more than their share.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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
/// Pictures a second the loop aims at while the page is shown: what the dash draws at on a 60 Hz screen.
const FPS: f32 = 60.0;
/// The most of its time the loop works: the render's threads rest the rest, so that the picture costs the dash's other threads and the
/// other programs no more than this share of them. A picture that costs more than this share of 1/[`FPS`] second stretches the period to
/// what it costs over this: 15 ms of work is made every 25 ms, not every 16.7 ms with 1.7 ms of rest.
const MAX_DUTY: f32 = 0.6;
/// How long the page is shown between two lines in the log about the rate, and the least a stretch ends on one (leaving the page).
const REPORT_EVERY: Duration = Duration::from_secs(30);
const REPORT_MIN: Duration = Duration::from_secs(3);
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
    /// Pictures the page has taken (`Live::take`), for the log's account of how many of those made were shown.
    taken: AtomicU64,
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
            taken: AtomicU64::new(0),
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
        self.shared.taken.fetch_add(1, Ordering::Relaxed);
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

/// When the next picture is due: one `frame` after the one before was, but never before `now`: a picture that ran over its period
/// starts the next at once, and the schedule begins again from there (it does not hurry to catch up).
fn next_due(due: Instant, now: Instant, frame: Duration) -> Instant {
    (due + frame).max(now)
}

/// The period of the pictures, for what they cost on average: `share` (1/[`FPS`] second), or the cost over [`MAX_DUTY`] when that is longer.
fn period(cost: Duration, share: Duration) -> Duration {
    share.max(cost.div_f32(MAX_DUTY))
}

/// What the pictures cost on average with one more of cost `new` taken in (a tenth of it, so that one slow picture does not change the
/// pace of the next ones: the period is steady while the cost is).
fn smoothed(average: Option<Duration>, new: Duration) -> Duration {
    average.map_or(new, |a| a.mul_f32(0.9) + new.mul_f32(0.1))
}

/// What the pictures of a stretch of the loop cost, for the one line the log gets about how it is doing.
#[derive(Default, Debug, PartialEq)]
struct Window {
    pictures: u32,
    /// Pictures that cost more than their share of a second.
    over: u32,
    /// The animation's pose, the figure skinned to it, the picture drawn: summed over the pictures.
    pose: Duration,
    skin: Duration,
    render: Duration,
    /// Everything a picture cost, summed, and the dearest one.
    cost: Duration,
    worst: Duration,
}

/// A stretch of the loop in the numbers the log gives.
#[derive(Debug, PartialEq)]
struct Rate {
    /// Pictures made and pictures the page took, a second.
    made: f32,
    shown: f32,
    /// What a picture cost on average, in milliseconds: all of it, then its parts; and the dearest.
    cost: f32,
    pose: f32,
    skin: f32,
    render: f32,
    worst: f32,
    over: u32,
    /// The share of the stretch the loop was at work (its pictures' cost over the time they took): the render threads rest the rest.
    busy: f32,
}

impl Window {
    fn add(&mut self, pose: Duration, skin: Duration, render: Duration, cost: Duration, share: Duration) {
        self.pictures += 1;
        self.over += u32::from(cost > share);
        self.pose += pose;
        self.skin += skin;
        self.render += render;
        self.cost += cost;
        self.worst = self.worst.max(cost);
    }

    /// The numbers for a stretch of `wall` seconds in which the page took `shown` pictures.
    fn rate(&self, wall: Duration, shown: u64) -> Rate {
        let n = self.pictures.max(1) as f32;
        let ms = |d: Duration| d.as_secs_f32() * 1000.0 / n;
        let per_second = |c: f32| c / wall.as_secs_f32().max(0.001);
        Rate {
            made: per_second(self.pictures as f32),
            shown: per_second(shown as f32),
            cost: ms(self.cost),
            pose: ms(self.pose),
            skin: ms(self.skin),
            render: ms(self.render),
            worst: self.worst.as_secs_f32() * 1000.0,
            over: self.over,
            busy: self.cost.as_secs_f32() / wall.as_secs_f32().max(0.001),
        }
    }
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
    // the pace: each picture's share of a second, when the next is due, and the stretch the log's next line is about
    let share = Duration::from_secs_f32(1.0 / FPS);
    let mut due = last;
    let mut average: Option<Duration> = None;
    let mut win = Window::default();
    let (mut win_start, mut win_taken) = (last, sh.taken.load(Ordering::Relaxed));
    // the figure skinned to each pose, kept from one picture to the next: without the layers that blend nothing in (an intensity or a decal
    // texture with no alpha: most garments have one or two), each of which is a texture tap in every sample
    let mut posing = work::Posing::new(&shade::without_empty_layers(&built.parts));
    loop {
        if sh.stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if !sh.active.load(Ordering::Relaxed) {
            // the page was left: how that stretch went (when it was long enough to say), and the next begins afresh
            if win.pictures > 0 && win_start.elapsed() >= REPORT_MIN {
                say(&win, win_start.elapsed(), sh.taken.load(Ordering::Relaxed) - win_taken, share, threads);
            }
            std::thread::sleep(Duration::from_millis(100));
            last = Instant::now();
            due = last;
            (win, win_start, win_taken) = (Window::default(), last, sh.taken.load(Ordering::Relaxed));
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
        let posed = Instant::now();
        let parts = posing.pose(data, Some(&pose), &sz);
        let skinned = Instant::now();
        let rgba = shade::render_camera_region(parts, &cam, REGION, 2, threads);
        let drawn = Instant::now();
        seq += 1;
        *sh.frame.lock().unwrap_or_else(|e| e.into_inner()) = Some(Frame {
            seq,
            size: [REGION[2], REGION[3]],
            rgba,
        });
        wake();
        let done = Instant::now();
        win.add(posed - tick, skinned - posed, drawn - skinned, done - tick, share);
        if done - win_start >= REPORT_EVERY {
            say(&win, done - win_start, sh.taken.load(Ordering::Relaxed) - win_taken, share, threads);
            (win, win_start, win_taken) = (Window::default(), done, sh.taken.load(Ordering::Relaxed));
        }
        // rest for what the picture left of its period (nothing when it used it all)
        let cost = smoothed(average, done - tick);
        average = Some(cost);
        due = next_due(due, done, period(cost, share));
        let rest = due.saturating_duration_since(done);
        if !rest.is_zero() {
            std::thread::sleep(rest);
        }
    }
}

/// One line in the log about a stretch of the loop (`live.rate`): pictures made and taken by the page a second, what a picture cost
/// (in milliseconds, with the parts of it), the dearest, how many cost more than `share`, and the threads the render has.
fn say(win: &Window, wall: Duration, shown: u64, share: Duration, threads: usize) {
    let r = win.rate(wall, shown);
    tracing::info!(
        target: "avatar",
        secs = %format!("{:.0}", wall.as_secs_f32()),
        pictures = win.pictures,
        made_per_s = %format!("{:.1}", r.made),
        shown_per_s = %format!("{:.1}", r.shown),
        cost_ms = %format!("{:.1}", r.cost),
        pose_ms = %format!("{:.1}", r.pose),
        skin_ms = %format!("{:.1}", r.skin),
        render_ms = %format!("{:.1}", r.render),
        worst_ms = %format!("{:.1}", r.worst),
        share_ms = %format!("{:.1}", share.as_secs_f32() * 1000.0),
        busy_pct = %format!("{:.0}", r.busy * 100.0),
        over = r.over,
        threads,
        "live.rate"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// The pace: the next picture is due one share after the last was, however early or late the last one finished, and after a picture
    /// that ran over its share it is due at once, once (the schedule starts again from there, it does not make the pictures up).
    #[test]
    fn a_picture_is_due_one_share_after_the_last_and_never_in_the_past() {
        let share = Duration::from_secs_f32(1.0 / FPS);
        let t = Instant::now();
        assert_eq!(next_due(t, t + ms(5), share), t + share, "done early: the next waits for its time");
        assert_eq!(next_due(t, t + share, share), t + share, "done exactly on time: no rest");
        assert_eq!(next_due(t, t + ms(40), share), t + ms(40), "done late: the next starts at once");
        // and from there the pictures are on time again: a slow one does not owe the ones after it a faster pace
        let late = next_due(t, t + ms(40), share);
        assert_eq!(next_due(late, t + ms(45), share), late + share);
        // a thousand early pictures are due a thousand shares on, not a thousand rests of the time each had left
        let mut due = t;
        for k in 1..=1000u32 {
            due = next_due(due, due + ms(2), share);
            assert_eq!(due, t + share * k);
        }
    }

    /// 60 pictures a second is 16.7 ms each: what a picture of the live avatar has to cost to be made at the rate of the screen.
    #[test]
    fn the_aim_is_a_picture_every_sixtieth_of_a_second() {
        let share = Duration::from_secs_f32(1.0 / FPS);
        assert!((share.as_secs_f32() * 1000.0 - 16.67).abs() < 0.01, "{share:?}");
    }

    /// The period is the aim while the pictures are cheap enough to be made at it with the render's threads resting for the rest of the
    /// time, and the cost over the share of the time they may work when they are not: 15 ms of work every 25 ms.
    #[test]
    fn the_pictures_never_keep_the_loop_busy_for_more_than_its_duty() {
        let share = Duration::from_secs_f32(1.0 / FPS);
        let near = |a: Duration, b: Duration| (a.as_secs_f64() - b.as_secs_f64()).abs() < 1e-6;
        assert_eq!(period(ms(3), share), share, "cheap pictures are made at the aim");
        assert_eq!(period(Duration::ZERO, share), share);
        assert!(
            near(period(ms(10), share), share),
            "10 ms of 16.7 is 60 %: the aim, to the last bit of it"
        );
        assert!(
            near(period(ms(15), share), ms(25)),
            "15 ms of work is made every 25 ms: {:?}",
            period(ms(15), share)
        );
        assert!(near(period(ms(60), share), ms(100)), "60 ms every 100 ms: ten a second");
        // whatever they cost, the loop works for no more than its duty of the time it takes
        for cost in 1..200 {
            let c = ms(cost);
            assert!(c.as_secs_f32() / period(c, share).as_secs_f32() <= MAX_DUTY + 1e-4, "{cost} ms");
        }
    }

    /// The average cost takes a tenth of each new picture, so one slow picture moves the period a little and a steady cost not at all.
    #[test]
    fn the_average_cost_moves_a_tenth_of_the_way_to_each_picture() {
        let in_ms = |d: Duration| d.as_secs_f64() * 1000.0;
        assert_eq!(smoothed(None, ms(12)), ms(12), "the first picture is the average");
        assert!((in_ms(smoothed(Some(ms(10)), ms(10))) - 10.0).abs() < 1e-3, "a steady cost is steady");
        let slow = smoothed(Some(ms(10)), ms(60));
        assert!((in_ms(slow) - 15.0).abs() < 1e-3, "{slow:?}");
    }

    #[test]
    fn a_window_says_what_its_pictures_cost() {
        let share = ms(17);
        let mut w = Window::default();
        // two pictures within their share, one over it
        w.add(ms(1), ms(2), ms(8), ms(11), share);
        w.add(ms(1), ms(2), ms(12), ms(15), share);
        w.add(ms(2), ms(4), ms(30), ms(36), share);
        assert_eq!((w.pictures, w.over, w.worst), (3, 1, ms(36)));
        let r = w.rate(Duration::from_secs(2), 5);
        assert_eq!((r.made, r.shown, r.over), (1.5, 2.5, 1), "made and shown a second");
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(r.cost, (11.0 + 15.0 + 36.0) / 3.0), "{r:?}");
        assert!(near(r.pose, 4.0 / 3.0) && near(r.skin, 8.0 / 3.0) && near(r.render, 50.0 / 3.0), "{r:?}");
        assert!(near(r.worst, 36.0), "{r:?}");
        assert!(near(r.busy, 0.062 / 2.0), "62 ms of work in 2 s is {} of it", r.busy);
        // an empty stretch is all zeros, not a division by nothing
        let none = Window::default().rate(Duration::ZERO, 0);
        assert_eq!((none.made, none.shown, none.cost, none.over, none.busy), (0.0, 0.0, 0.0, 0, 0.0));
    }
}

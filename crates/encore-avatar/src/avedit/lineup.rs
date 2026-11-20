//! EditorStart's lineup avatars: live models that run on, stand, idle, float when focused, run off on a page turn
//! and celebrate when picked (the AvatarSelectButtonOverride / AvatarDummyScrollButtonOverride state machines,
//! 0x920b0660 and 0x920b15b8). This file holds the animation side; ui.rs places and draws them.

use crate::data::{blend, Clip, Data, Pose};
use std::collections::VecDeque;
use std::sync::Arc;

/// The lineup's animations, by the library ids 0x920f7500 gives them (slot numbers of the editor's table).
pub const INTO_FLOAT: &str = "creator_pick_me_intofloat";
pub const FLOAT: &str = "creator_pick_me_float";
pub const OUT_OF_FLOAT: &str = "creator_pick_me_outoffloat";
pub const CELEBRATE: &str = "creator_floating_celebrate";
pub const PICK_ME: &str = "creator_pick_me";
pub const RUN_ON: [&str; 2] = ["run_on_turn_left", "run_on_turn_right"];
pub const RUN_OFF: [&str; 2] = ["turn_left_run_off", "turn_right_run_off"];
pub const CROSS_TO_FRONT: [&str; 2] = ["turn_left_cross_to_front", "turn_right_cross_to_front"];
pub const CROSS_TO_BACK: [&str; 2] = ["turn_left_cross_to_back", "turn_right_cross_to_back"];

/// The avatar library's blend between animations: 0.3 s (0x921401f0).
pub const BLEND: f32 = 0.3;

/// One track of the library's mixer (0x9214e678): a clip, its time, whether it loops, its blend-in time and the
/// time since it was added.
struct Track {
    clip: Arc<Clip>,
    t: f32,
    looping: bool,
    blend: f32,
    age: f32,
    /// A cross clip's travel (renderer model space), taken off its root from halfway on (FUN_920ac518), and
    /// whether that point has been passed.
    handover: Option<([f32; 3], bool)>,
}

impl Track {
    /// The clip's time as it plays: wrapped when looping, held at the end otherwise (0x92143260).
    fn time(&self) -> f32 {
        let d = self.clip.duration().max(1e-3);
        if self.looping {
            self.t % d
        } else {
            self.t.min(d)
        }
    }
    fn pose(&self) -> Pose {
        let mut p = self.clip.pose(self.time());
        if let (Some((off, true)), Some(root)) = (self.handover, p.first_mut()) {
            for k in 0..3 {
                root.0[k] -= off[k];
            }
        }
        p
    }
    fn face(&self) -> [u8; 5] {
        self.clip.face(self.time())
    }
    /// Its weight over the tracks under it: (1 - cos(pi * min(age / blend, 1))) / 2 (0x9214e920).
    fn weight(&self) -> f32 {
        if self.blend <= 0.0 {
            return 1.0;
        }
        let x = (self.age / self.blend).min(1.0);
        ((1.0 - (x * std::f32::consts::PI).cos()) * 0.5).clamp(0.0, 1.0)
    }
}

/// One avatar's animation as the library plays it: a sequence of clips, each next one added 0.3 s before the
/// current one ends and blended in over those 0.3 s while the one before keeps playing; up to four tracks mixed,
/// the oldest at full weight and each newer one over it.
pub struct Player {
    tracks: VecDeque<Track>,
    list: VecDeque<(Arc<Clip>, bool)>,
    /// The library's default animation (L+700, Generic Stand 0): track 0 of a new renderer (0x9214e4b0), added
    /// again, looping, when a list runs out on a clip that does not loop (0x921401f0).
    default: Option<Arc<Clip>>,
    /// Play flag 1: the next entry waits until 0.3 s before the newest track ends, or before its next loop
    /// boundary when it loops. The scheduler sets it after a list's first entry; the random restart passes it.
    wait: bool,
    /// P+0x340: the newest track's time when the list was given; the first entry starts once past it.
    anchor: f32,
    /// P+0xc: the default animation's time past which the library plays a random idle (§6 of its notes).
    restart_at: f32,
}

impl Player {
    pub fn new(start: Arc<Clip>, looping: bool) -> Player {
        let mut tracks = VecDeque::new();
        tracks.push_back(Track {
            clip: start,
            t: 0.0,
            looping,
            blend: 0.0,
            age: 0.0,
            handover: None,
        });
        Player {
            tracks,
            list: VecDeque::new(),
            default: None,
            wait: false,
            anchor: 0.0,
            restart_at: f32::INFINITY,
        }
    }

    /// A new renderer as the library makes one (0x92140b60): the default animation looping as track 0 and the
    /// first random restart at `restart_at` seconds of it ((rand32 % 3000) x 0.001, 0x921412d4).
    pub fn library(default: Arc<Clip>, restart_at: f32) -> Player {
        let mut p = Player::new(default.clone(), true);
        p.default = Some(default);
        p.restart_at = restart_at;
        p
    }

    /// The library's random restart is due (0x921405d8): no list left, the newest track is the default
    /// animation and its time is past the threshold.
    pub fn restart_due(&self) -> bool {
        let (Some(d), Some(top)) = (&self.default, self.tracks.back()) else {
            return false;
        };
        self.list.is_empty() && Arc::ptr_eq(d, &top.clip) && top.t > self.restart_at
    }

    /// PlayAnimations(1, {null}, flags 1) for the restart: the idle, played once, waits for 0.3 s before the
    /// default's next loop boundary; the default follows it again. `next_at` is the next threshold,
    /// 3.0 + (rand32 % 6000) x 0.001 s of the default's new track.
    pub fn restart(&mut self, idle: Arc<Clip>, next_at: f32) {
        self.anchor = self.tracks.back().map(|t| t.t).unwrap_or(0.0);
        self.list = VecDeque::from([(idle, false)]);
        self.wait = true;
        self.restart_at = next_at;
    }

    /// The face: every track with weight above 0 overwrites all five channels, oldest first, so the newest such
    /// track's own face shows (0x9214e920 over 0x921486c0).
    pub fn face(&self) -> [u8; 5] {
        self.face_by(&|_, _| None)
    }

    /// `face`, with `special` giving a track's face itself where it returns one (the editor's look animation).
    pub fn face_by(&self, special: &dyn Fn(&Arc<Clip>, f32) -> Option<[u8; 5]>) -> [u8; 5] {
        let first = self.tracks.front();
        self.tracks
            .iter()
            .filter(|t| t.weight() > 0.0 || first.map(|f| std::ptr::eq(*t, f)).unwrap_or(false))
            .last()
            .map(|t| special(&t.clip, t.time()).unwrap_or_else(|| t.face()))
            .unwrap_or([0; 5])
    }

    pub fn pose(&self) -> Pose {
        self.pose_by(&|_, _| None)
    }

    /// `pose`, with `special` evaluating a track itself where it returns a pose (the editor's look animation),
    /// given the track's time as the clip plays it (wrapped when looping, held at the end otherwise).
    pub fn pose_by(&self, special: &dyn Fn(&Arc<Clip>, f32) -> Option<Pose>) -> Pose {
        let eval = |t: &Track| special(&t.clip, t.time()).unwrap_or_else(|| t.pose());
        let mut it = self.tracks.iter();
        let Some(first) = it.next() else { return Vec::new() };
        let mut p = eval(first);
        for t in it {
            p = blend(&p, &eval(t), t.weight());
        }
        p
    }

    fn add(&mut self, clip: Arc<Clip>, looping: bool, blend: f32) {
        if self.tracks.len() == 4 {
            self.tracks.pop_front();
        }
        self.tracks.push_back(Track {
            clip,
            t: 0.0,
            looping,
            blend,
            age: 0.0,
            handover: None,
        });
    }

    /// A new sequence as the editor submits it (PlayAnimations flags 2, 0x9213d118): the first clip blends in now
    /// over 0.3 s, the rest follow it, and the last one loops. The tracks already playing carry on under it.
    pub fn play(&mut self, seq: &[(Arc<Clip>, bool)]) {
        self.list = seq.iter().cloned().collect();
        if let Some(last) = self.list.back_mut() {
            last.1 = true;
        }
        if let Some((c, l)) = self.list.pop_front() {
            self.add(c, l, BLEND);
        }
        self.anchor = 0.0;
        self.wait = true;
    }

    /// `play` for a list queued with the cut flag (0x920f82a8's fourth argument, PlayAnimations flags 6): the first
    /// clip starts at once with blend 0, which releases every track already playing (0x9214e678).
    pub fn play_cut(&mut self, seq: &[(Arc<Clip>, bool)]) {
        self.tracks.clear();
        self.list = seq.iter().cloned().collect();
        if let Some(last) = self.list.back_mut() {
            last.1 = true;
        }
        if let Some((c, l)) = self.list.pop_front() {
            self.add(c, l, 0.0);
        }
        self.anchor = 0.0;
        self.wait = true;
    }

    /// `play` for a cross clip: past half its length its root travel is taken off (FUN_920ac518's callback),
    /// which `take_handover` reports once.
    pub fn play_handover(&mut self, seq: &[(Arc<Clip>, bool)]) {
        self.play(seq);
        if let Some(t) = self.tracks.back_mut() {
            let (Some(a), Some(b)) = (t.clip.frames.first(), t.clip.frames.last()) else {
                return;
            };
            let (a, b) = (a[0].0, b[0].0);
            t.handover = Some(([b[0] - a[0], 0.0, b[2] - a[2]], false));
        }
    }

    /// True once, the frame a cross clip passes half its length.
    pub fn take_handover(&mut self) -> bool {
        let mut fired = false;
        for t in self.tracks.iter_mut() {
            if let Some((off, false)) = t.handover {
                if t.t >= t.clip.duration() * 0.5 {
                    t.handover = Some((off, true));
                    fired = true;
                }
            }
        }
        fired
    }

    /// Seconds left of the sequence's non-looping part (the model's +0x434): 0 once only a looping clip or
    /// nothing is left.
    pub fn remaining(&self) -> f32 {
        let Some(top) = self.tracks.back() else { return 0.0 };
        if top.looping {
            return 0.0;
        }
        let mut r = (top.clip.duration() - top.t).max(0.0);
        for (c, l) in &self.list {
            if *l {
                break;
            }
            r += c.duration() - BLEND;
        }
        r
    }

    pub fn advance(&mut self, dt: f32) {
        for t in self.tracks.iter_mut() {
            t.t += dt;
            t.age += dt;
        }
        // Tracks fully covered by a newer one at full weight no longer show.
        while self.tracks.len() > 1 && self.tracks.iter().skip(1).any(|t| t.weight() >= 1.0) {
            let k = self.tracks.iter().rposition(|t| t.weight() >= 1.0).unwrap_or(0);
            if k == 0 {
                break;
            }
            self.tracks.drain(..k);
        }
        // The scheduler (0x921401f0): the next entry starts 0.3 s before the one on top ends (or, on top of a
        // looping one, before its next loop boundary), already as far in as the top one overshot that point. A
        // list that runs out on a clip that does not loop is followed by the default animation, looping.
        loop {
            let Some(top) = self.tracks.back() else { break };
            if self.list.is_empty() && top.looping {
                break;
            }
            let dur = top.clip.duration().max(1e-3);
            let t = top.t;
            let mut thr = self.anchor;
            if self.wait {
                if !top.looping {
                    thr = thr.max(dur - BLEND);
                } else {
                    thr = ((t / dur).floor() + 1.0) * dur - BLEND;
                    while thr < self.anchor {
                        thr += dur;
                    }
                }
            }
            if t < thr {
                break;
            }
            self.anchor = 0.0;
            self.wait = true;
            let over = t - thr;
            let (c, l, last) = match self.list.pop_front() {
                Some((c, l)) => (c, l, false),
                None => match self.default.clone() {
                    Some(d) => (d, true, true),
                    None => break,
                },
            };
            self.add(c, l, BLEND);
            if let Some(n) = self.tracks.back_mut() {
                n.t = over;
                n.age = over;
            }
            if last {
                break;
            }
        }
    }
}

/// The library's random idle for a restart (0x9214a208, the normal set the editor's XAvatarInitialize flags pick):
/// rand32 % 100 against the cumulative weights 14 28 42 51 57 66 71 82 88 94 100 at 0x9214b1a8, the first seven
/// Generic Stand 1..7 (records 4, 5, 39, 40, 41, 42, 43), the last four by body: male records 21, 19, 20, 38,
/// female records 11, 10, 12, 9 (Shifts Weight, Looks Around, Stretch / Fixes Shoe, Checks Hand / Check Nails).
pub fn library_idle(data: &Data, female: bool, r: u32) -> Option<Arc<Clip>> {
    const CUM: [u32; 11] = [14, 28, 42, 51, 57, 66, 71, 82, 88, 94, 100];
    const NEUTRAL: [usize; 7] = [4, 5, 39, 40, 41, 42, 43];
    const MALE: [usize; 4] = [21, 19, 20, 38];
    const FEMALE: [usize; 4] = [11, 10, 12, 9];
    let r = r % 100;
    let i = CUM.iter().position(|&c| r < c).unwrap_or(10);
    let rec = if i < 7 {
        NEUTRAL[i]
    } else if female {
        FEMALE[i - 7]
    } else {
        MALE[i - 7]
    };
    data.record_clip(rec)
}

/// A named clip of the editor's media.
pub fn clip(data: &Data, name: &str) -> Option<Arc<Clip>> {
    data.clips.get(name).cloned()
}

/// Where things stand on the start screen's floor, in the console's world (FUN_920b1fb8 / FUN_920ae950): the
/// homes of AvatarButton0..6 and the two exits.
#[derive(Clone, Copy)]
pub struct Points {
    pub home: [[f32; 3]; 7],
    pub exit_left: [f32; 3],
    pub exit_right: [f32; 3],
}

/// A clip's root travel from its first frame to its last, in the console's world (the renderer's z negated),
/// height dropped (FUN_920ae7a8).
pub fn root_delta(c: &Clip) -> [f32; 3] {
    let (Some(a), Some(b)) = (c.frames.first(), c.frames.last()) else {
        return [0.0; 3];
    };
    let (a, b) = (a[0].0, b[0].0);
    [b[0] - a[0], 0.0, -(b[2] - a[2])]
}

/// One of the seven buttons' avatars (AvatarSelectButtonOverride 0x920b0660, AvatarDummyScrollButtonOverride
/// 0x920b15b8).
pub struct Actor {
    /// The button's number minus one: -1 (AvatarButton0) .. 5 (AvatarButton6).
    pub idx: i32,
    pub dummy: bool,
    /// The lineup avatar shown (+0x14).
    pub k: Option<usize>,
    pub state: u8,
    /// The idle countdown (+0x1c) and the page-turn delay (+0x20).
    pub idle: f32,
    pub delay: f32,
    /// Takes over a model that crossed into its place instead of running on (+0x70).
    pub reenter: bool,
    /// 0 still, 1 a travelling clip queued, 2 travelling (+0x78).
    pub moving: u8,
    pub pos: [f32; 3],
    pub target: [f32; 3],
    pub home: [f32; 3],
    pub yaw: f32,
    pub yaw_to: f32,
    /// Turning speed (+0x80).
    pub spin: f32,
    /// A cross clip has handed over (+0x8c).
    pub handed: bool,
    pub player: Option<Player>,
}

impl Actor {
    fn new(idx: i32, home: [f32; 3], idle: f32) -> Actor {
        Actor {
            idx,
            dummy: idx == -1 || idx == 5,
            k: None,
            state: 0,
            idle,
            delay: 0.0,
            reenter: false,
            moving: 0,
            pos: home,
            target: home,
            home,
            yaw: 0.0,
            yaw_to: 0.0,
            spin: 0.0,
            handed: false,
            player: None,
        }
    }

    /// The root's offset from `pos` in the console's world: bone 0 of the pose, z negated, turned by the yaw.
    pub fn root(&self) -> [f32; 3] {
        let Some(p) = &self.player else { return [0.0; 3] };
        let pose = p.pose();
        let Some(r) = pose.first().map(|b| b.0) else { return [0.0; 3] };
        let (x, z) = (r[0], -r[2]);
        let (s, c) = self.yaw.sin_cos();
        // v * RotY(yaw), row vectors: x' = x c + z s, z' = -x s + z c.
        [x * c + z * s, 0.0, -x * s + z * c]
    }

    /// The root's offset unturned (FUN_920ae340's R0, as the lights use it in 16:9).
    pub fn root_raw(&self) -> [f32; 3] {
        let Some(p) = &self.player else { return [0.0; 3] };
        let pose = p.pose();
        let Some(r) = pose.first().map(|b| b.0) else { return [0.0; 3] };
        [r[0], 0.0, -r[2]]
    }

    /// FUN_920b0290: the yaw that faces the camera from the target, at once or eased.
    fn face(&mut self, instant: bool) {
        self.yaw_to = crate::stage::face_camera(self.target);
        if instant {
            self.yaw = self.yaw_to;
        }
    }

    /// Ready for a page turn: a select button standing or floating, a dummy standing (vtable +0xc).
    pub fn ready(&self) -> bool {
        if self.dummy {
            self.state == 2
        } else {
            self.state == 2 || self.state == 3
        }
    }
}

/// The start screen's lineup and the globals its buttons share (DAT_92312760.., DAT_92326c70..).
pub struct Lineup {
    pub actors: Vec<Actor>,
    /// The page shown (the scene's +0xc) and the one asked for (DAT_92326c74).
    pub page: usize,
    pub want: usize,
    /// The last turn went to the next page (DAT_92312770).
    pub next: bool,
    /// Buttons still turning (DAT_92326c78) and the frame it reached zero (DAT_92326c73).
    pub busy: u32,
    pub done: bool,
    /// Every button ready (DAT_92326c70), the pressed button (DAT_9231276c), the idle performer and the last one
    /// (DAT_92312760 / 64).
    pub all_ready: bool,
    pub pressed: Option<i32>,
    performer: Option<i32>,
    last_performer: Option<i32>,
    pub points: Points,
    /// The first avatar has stood (timer 0x458 starts then), and sounds for the screen to play.
    pub arrived: bool,
    pub sounds: Vec<&'static str>,
}

/// What the lineup needs from the app each frame.
pub struct Ctx<'a> {
    pub data: &'a Data,
    /// Whether a lineup avatar's model is built.
    pub has_model: &'a dyn Fn(usize) -> bool,
    pub rand: &'a mut dyn FnMut(u32) -> u32,
    /// The focused select button (0..4), if any.
    pub focus: Option<i32>,
    /// How the library ends a sequence that does not end in a loop (0x920f84e8, 0x921401f0).
    pub tail: &'a dyn Fn(&Data) -> Vec<(Arc<Clip>, bool)>,
}

fn seq(ctx: &Ctx, items: &[(Option<Arc<Clip>>, bool)]) -> Vec<(Arc<Clip>, bool)> {
    let mut v: Vec<(Arc<Clip>, bool)> = items.iter().filter_map(|(c, l)| c.clone().map(|c| (c, *l))).collect();
    if !v.last().map(|x| x.1).unwrap_or(false) {
        v.extend((ctx.tail)(ctx.data));
    }
    v
}

impl Lineup {
    pub fn new(points: Points, rand: &mut dyn FnMut(u32) -> u32) -> Lineup {
        let actors = (0..7)
            .map(|b| {
                let idx = b as i32 - 1;
                // Select buttons start their idle countdown at rand(200) x 0.1 s (0x920b2bc8), dummies at 0.
                let idle = if idx == -1 || idx == 5 { 0.0 } else { rand(200) as f32 * 0.1 };
                Actor::new(idx, points.home[b], idle)
            })
            .collect();
        Lineup {
            actors,
            page: 0,
            want: 0,
            next: true,
            busy: 0,
            done: false,
            all_ready: false,
            pressed: None,
            performer: None,
            last_performer: None,
            points,
            arrived: false,
            sounds: Vec::new(),
        }
    }

    /// The lineup avatar for a button on a page (0x920b0498).
    fn index(page: usize, idx: i32) -> usize {
        (page as i32 * 5 + idx).rem_euclid(100) as usize
    }

    /// One frame: the scene's (FUN_920b3280), then each button's state machine and travel (FUN_920b0ea8).
    pub fn update(&mut self, ctx: &mut Ctx, dt: f32) {
        self.all_ready = self.actors.iter().all(|a| a.ready());
        if self.want != self.page && self.all_ready && self.pressed.is_none() {
            self.busy = 7;
            self.page = self.want;
            let next = self.next;
            for a in self.actors.iter_mut() {
                Self::start_turn(a, next, ctx);
            }
        }
        for b in 0..7 {
            self.step(b, ctx, dt);
            self.travel(b, dt);
        }
        self.done = false;
    }

    /// A page turn reaches a button (0x920b0180 / 0x920b14e8): a floating avatar comes down; the leading edge
    /// crosses (select: the right-most going forward, the left-most going back; dummy: the trailing one), the
    /// rest run off, each after 0.05 .. 1.04 s.
    fn start_turn(a: &mut Actor, next: bool, ctx: &mut Ctx) {
        if matches!(a.state, 4 | 6 | 7) {
            return;
        }
        if a.state == 3 {
            if let Some(p) = a.player.as_mut() {
                p.play(&seq(ctx, &[(clip(ctx.data, OUT_OF_FLOAT), false)]));
            }
        }
        let cross = if a.dummy {
            (next && a.idx == 5) || (!next && a.idx == -1)
        } else {
            (next && a.idx == 4) || (!next && a.idx == 0)
        };
        a.state = if cross { 6 } else { 4 };
        a.delay = (ctx.rand)(100) as f32 * 0.01 + 0.05;
    }

    fn step(&mut self, b: usize, ctx: &mut Ctx, dt: f32) {
        let next = self.next;
        let want = self.want;
        let points = self.points;
        let a = &mut self.actors[b];
        match a.state {
            0 => {
                if a.k.is_none() {
                    a.k = Some(Self::index(want, a.idx));
                }
                let k = a.k.unwrap_or(0);
                if !(ctx.has_model)(k) {
                    return;
                }
                if a.player.is_none() {
                    // A new model's renderer starts on the library's default, Generic Stand 0 (slot 1).
                    let Some(base) = ctx.data.slot(1) else { return };
                    let at = (ctx.rand)(3000) as f32 * 0.001;
                    a.player = Some(Player::library(base, at));
                }
                if a.reenter {
                    // A model that crossed into this place: no run on.
                    a.reenter = false;
                    a.state = 1;
                } else {
                    // Home, as the run on leaves it. The run on is queued with the cut flag (r6 = 1 at 0x920b0d60 /
                    // 0x920b1aa8), so it starts at once with nothing blended under it. The far side of the middle
                    // faces the camera at once, the rest turn to it when they arrive; every one of them is busy
                    // (+0x78 = 1 at 0x920b0df8 / 0x920b1b40) until its root is home, and only then stands.
                    a.pos = a.home;
                    a.target = a.home;
                    a.yaw = 0.0;
                    a.yaw_to = 0.0;
                    let run = clip(ctx.data, RUN_ON[if next { 0 } else { 1 }]);
                    if let Some(p) = a.player.as_mut() {
                        p.play_cut(&seq(ctx, &[(run, false)]));
                    }
                    let far = if a.dummy {
                        (next && a.idx == 5) || (!next && a.idx == -1)
                    } else if next {
                        a.idx > 2
                    } else {
                        a.idx < 2
                    };
                    if far {
                        a.face(true);
                    }
                    a.moving = 1;
                    a.state = 1;
                }
                self.arrived = true;
            }
            1 => {
                if a.moving == 0 {
                    a.state = 2;
                }
            }
            2 => {
                if a.dummy {
                    if self.pressed.is_none() {
                        Self::idle(a, ctx, dt, &mut self.performer, &mut self.last_performer);
                    } else {
                        a.state = 5;
                    }
                    return;
                }
                if ctx.focus == Some(a.idx) {
                    if self.pressed.is_none() {
                        if let Some(p) = a.player.as_mut() {
                            p.play(&seq(ctx, &[(clip(ctx.data, INTO_FLOAT), false), (clip(ctx.data, FLOAT), true)]));
                        }
                        a.state = 3;
                        self.sounds.push("beam_select");
                        return;
                    }
                } else if self.pressed.is_none() {
                    Self::idle(a, ctx, dt, &mut self.performer, &mut self.last_performer);
                    return;
                }
                a.state = 5;
            }
            3 => {
                if ctx.focus != Some(a.idx) {
                    if let Some(p) = a.player.as_mut() {
                        p.play(&seq(ctx, &[(clip(ctx.data, OUT_OF_FLOAT), false)]));
                    }
                    a.state = 2;
                }
            }
            4 => {
                if a.delay > 0.0 {
                    a.delay -= dt;
                    if a.delay <= 0.0 {
                        let off = clip(ctx.data, RUN_OFF[if next { 1 } else { 0 }]);
                        if let Some(p) = a.player.as_mut() {
                            p.play(&seq(ctx, &[(off, false)]));
                        }
                        a.moving = 1;
                        a.spin = 0.0;
                    }
                    return;
                }
                if a.moving != 0 {
                    return;
                }
                self.busy = self.busy.saturating_sub(1);
                if self.busy == 0 {
                    self.done = true;
                }
                a.k = None;
                a.player = None;
                a.reenter = if a.dummy {
                    (next && a.idx == -1) || (!next && a.idx == 5)
                } else {
                    (next && a.idx == 0) || (!next && a.idx == 4)
                };
                a.state = 7;
            }
            6 => {
                if a.delay <= 0.0 {
                    if a.moving != 0 {
                        return;
                    }
                    self.busy = self.busy.saturating_sub(1);
                    if self.busy == 0 {
                        self.done = true;
                    }
                    a.reenter = false;
                    a.state = 7;
                    return;
                }
                a.delay -= dt;
                if a.delay > 0.0 {
                    return;
                }
                // Select buttons cross back to the dummy's place (d50 forward, d60 back); dummies to the front
                // (AvatarButton1's place forward, AvatarButton5's back).
                let (name, target) = if a.dummy {
                    if next {
                        (CROSS_TO_FRONT[1], points.home[1])
                    } else {
                        (CROSS_TO_FRONT[0], points.home[5])
                    }
                } else if next {
                    (CROSS_TO_BACK[1], points.home[0])
                } else {
                    (CROSS_TO_BACK[0], points.home[6])
                };
                if let Some(p) = a.player.as_mut() {
                    p.play_handover(&seq(ctx, &[(clip(ctx.data, name), false)]));
                }
                a.target = target;
                a.yaw_to = 0.0;
                a.moving = 1;
                a.spin = 0.0;
            }
            7 => {
                let go = if a.dummy {
                    self.busy == 0 && !self.done
                } else {
                    (a.idx != 0 && a.idx != 4) || (self.busy == 0 && !self.done)
                };
                if !go {
                    return;
                }
                if a.reenter {
                    // The next page's avatar here is the one that crossed in: its model, at home, facing the camera.
                    let home = a.home;
                    a.k = Some(Self::index(want, a.idx));
                    a.pos = home;
                    a.target = home;
                    a.face(true);
                    let from = (0..self.actors.len()).find(|&i| {
                        i != b
                            && self.actors[i].state == 7
                            && !self.actors[i].reenter
                            && self.actors[i].target == home
                            && self.actors[i].player.is_some()
                    });
                    let handed = from.and_then(|i| self.actors[i].player.take());
                    let a = &mut self.actors[b];
                    a.player = handed;
                    a.state = 0;
                    return;
                }
                a.k = None;
                a.player = None;
                a.state = 0;
                a.delay = 0.0;
                a.idle = (ctx.rand)(200) as f32 * 0.1;
            }
            _ => {}
        }
    }

    /// The idle performer (0x920b0390): one avatar at a time, never the same twice running, plays
    /// creator_pick_me after its own countdown, which then restarts at rand(200) x 0.1 s.
    fn idle(a: &mut Actor, ctx: &mut Ctx, dt: f32, performer: &mut Option<i32>, last: &mut Option<i32>) {
        let still = a.player.as_ref().map(|p| p.remaining() <= 0.0).unwrap_or(false);
        if *performer == Some(a.idx) {
            if still {
                *performer = None;
            }
        } else if performer.is_none() && *last != Some(a.idx) {
            a.idle -= dt;
            if a.idle < 0.0 {
                if still {
                    if let Some(p) = a.player.as_mut() {
                        p.play(&seq(ctx, &[(clip(ctx.data, PICK_ME), false)]));
                    }
                    *performer = Some(a.idx);
                    *last = Some(a.idx);
                }
                a.idle = (ctx.rand)(200) as f32 * 0.1;
            }
        }
    }

    /// FUN_920b0ea8: arrival of travelling clips, then the turning.
    fn travel(&mut self, b: usize, dt: f32) {
        let next = self.next;
        let (exl, exr) = (self.points.exit_left, self.points.exit_right);
        let a = &mut self.actors[b];
        if let Some(p) = a.player.as_mut() {
            p.advance(dt);
            if p.take_handover() {
                // A cross clip's halfway hand-over (FUN_920ac518 -> FUN_920afb10): it stands on the target from
                // now, the clip carrying on with its travel taken off.
                a.pos = a.target;
                a.handed = true;
            }
        }
        if a.moving == 2 {
            let r = a.root();
            let r2 = r[0] * r[0] + r[2] * r[2];
            match a.state {
                // Arrival also stops the turn's speed (+0x80 = 0) so the turn to the camera ramps up afresh.
                1 => {
                    if r2 < 0.0625 {
                        a.moving = 0;
                        a.face(false);
                        a.spin = 0.0;
                    }
                }
                4 => {
                    let x = a.home[0] + r[0];
                    if (next && x < exl[0]) || (!next && x > exr[0]) {
                        a.pos = if next { exl } else { exr };
                        a.moving = 0;
                    }
                }
                6 if a.handed => {
                    if r2 < 0.0625 {
                        a.moving = 0;
                        a.face(false);
                        a.spin = 0.0;
                        a.handed = false;
                    }
                }
                _ => {}
            }
        } else if a.moving == 1 {
            a.moving = 2;
            if a.state == 6 {
                a.handed = false;
            }
        }
        // Turning: the speed ramps at 5 pi / 0.5 rad/s/s up to 5 pi rad/s (0x9231270c, 0x92312710).
        let diff = a.yaw_to - a.yaw;
        if diff * diff < 1e-6 {
            a.yaw = a.yaw_to;
        } else {
            let top = 5.0 * std::f32::consts::PI;
            a.spin = (a.spin + top / 0.5 * dt).clamp(0.0, top);
            a.yaw += diff.signum() * (a.spin * dt).min(diff.abs());
        }
    }
}

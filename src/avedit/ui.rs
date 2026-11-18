//! The editor's screens, laid out from its own scenes on their 1280 x 720 canvas (AvatarEditor.xex MEDIA:
//! EditorMain, GridMain, Grid2x3, HeightAndWidth, EditorStart, EditorSkin), drawn with its own art and strings.
//!
//! The menu tree follows the node list the editor builds at 0x920edea8 (string ids, item slots and the
//! colour each item page offers); which node sits under which is my reconstruction, since the editor wires
//! them in its node classes. Item previews and the avatar are rendered by `shade`, with lights of my choosing.

use crate::data::{blend, Clip, Data, Pose};
use crate::edit;
use crate::pad;
use crate::work::{self, Builder, Framing, Renderer, Shot, Shots, Size};
use avatar_re::{avatar, shade};
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Key, Pos2, Rect, Stroke, TextureHandle, TextureId, TextureOptions, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const W: f32 = 1280.0;
const H: f32 = 720.0;
const NONE: u16 = u16::MAX;

// ---------------------------------------------------------------------------------------------------------
// Menu tree

#[derive(Clone, Copy)]
pub enum Go {
    Menu(&'static Menu),
    Items(&'static Cat),
    Colour(usize, u16),
    BodySize,
    NewAvatar,
    SaveExit,
}

pub struct Tile {
    pub label: u16,
    pub icon: &'static str,
    /// The female avatar's picture, when it has its own.
    pub icon_f: &'static str,
    pub male_only: bool,
    pub go: Go,
}

pub struct Menu {
    pub title: u16,
    pub tiles: &'static [Tile],
}

#[derive(Clone, Copy, PartialEq)]
pub enum What {
    /// Head shape slot: 0 chin, 1 nose, 2 ears.
    Shape(usize),
    /// Face texture slot: 0 mouth, 1 eyes, 2 eyebrows, 3 facial hair, 4 eye shadow, 5 facial features.
    Face(usize),
    Worn,
}

pub struct Cat {
    pub title: u16,
    pub what: What,
    pub pred: fn(u32) -> bool,
    /// The tone this page also offers colours for, and that colour's name.
    pub tone: Option<(usize, u16)>,
    /// "Remove ..." string and its pictures (male, female).
    pub remove: Option<(u16, &'static str, &'static str)>,
    pub zoom: bool,
    /// The editor's own animation to play when something here is put on.
    pub clip: Option<&'static str>,
    pub framing: Framing,
    /// Previews show the head too.
    pub with_head: bool,
}

fn is_hair(f: u32) -> bool {
    f == 0x4
}
fn is_eyes(f: u32) -> bool {
    f == 0x2000
}
fn is_eyebrows(f: u32) -> bool {
    f == 0x4000
}
fn is_mouth(f: u32) -> bool {
    f == 0x8000
}
fn is_facial_hair(f: u32) -> bool {
    f == 0x1_0000
}
fn is_features(f: u32) -> bool {
    f == 0x2_0000
}
fn is_eye_shadow(f: u32) -> bool {
    f == 0x4_0000
}
fn is_nose(f: u32) -> bool {
    f == 0x8_0000
}
fn is_chin(f: u32) -> bool {
    f == 0x10_0000
}
fn is_ears(f: u32) -> bool {
    f == 0x20_0000
}
fn is_top(f: u32) -> bool {
    f & 0x80_0000 == 0 && f & 0x8 != 0 && f & 0xff00_0000 == 0
}
fn is_bottoms(f: u32) -> bool {
    f == 0x10
}
fn is_shoes(f: u32) -> bool {
    f == 0x20
}
fn is_headwear(f: u32) -> bool {
    f == 0x40
}
fn is_glasses(f: u32) -> bool {
    f == 0x100
}
fn is_gloves(f: u32) -> bool {
    f == 0x880
}
fn is_wrist(f: u32) -> bool {
    f == 0x200
}
fn is_earrings(f: u32) -> bool {
    f == 0x400
}
fn is_rings(f: u32) -> bool {
    f == 0x800
}
fn is_outfit(f: u32) -> bool {
    f & 0x80_0000 != 0 && f & 0xff00_0000 == 0
}
fn is_emote(f: u32) -> bool {
    f == 0x40_0000
}

const FACE_EYES: Framing = Framing::Head { yaw: 0.0, y0: 0.27, y1: 0.6, dx: 0.0, dz: 0.0 };
const FACE_MOUTH: Framing = Framing::Head { yaw: 0.0, y0: 0.0, y1: 0.36, dx: 0.0, dz: 0.0 };
const FACE_BEARD: Framing = Framing::Head { yaw: 20.0, y0: -0.06, y1: 0.5, dx: 0.0, dz: 0.0 };
const FACE_ALL: Framing = Framing::Head { yaw: 15.0, y0: 0.12, y1: 1.02, dx: 0.0, dz: 0.0 };
const ITEM: Framing = Framing::Fit { yaw: 20.0 };
/// Pairs (shoes, gloves, earrings) from the side, so the two overlap.
const SIDE: Framing = Framing::Fit { yaw: 75.0 };

macro_rules! cat {
    ($title:expr, $what:expr, $pred:expr, $tone:expr, $remove:expr, $zoom:expr, $clip:expr, $framing:expr, $head:expr) => {
        Cat { title: $title, what: $what, pred: $pred, tone: $tone, remove: $remove, zoom: $zoom, clip: $clip, framing: $framing, with_head: $head }
    };
}

static HAIR: Cat = cat!(165, What::Worn, is_hair, Some((1, 136)), None, true, None, Framing::Head { yaw: 30.0, y0: 0.05, y1: 1.3, dx: 0.0, dz: 0.0 }, true);
static EYES: Cat = cat!(148, What::Face(1), is_eyes, Some((3, 134)), None, true, None, FACE_EYES, true);
static EYEBROWS: Cat = cat!(146, What::Face(2), is_eyebrows, Some((4, 130)), None, true, None, FACE_EYES, true);
static MAKEUP: Cat = cat!(171, What::Face(4), is_eye_shadow, Some((5, 132)), Some((207, "remove_eyeshadow_selected.png", "")), true, None, FACE_EYES, true);
static MOUTH: Cat = cat!(169, What::Face(0), is_mouth, Some((2, 138)), None, true, None, FACE_MOUTH, true);
static CHIN: Cat = cat!(152, What::Shape(0), is_chin, None, None, true, None, FACE_ALL, true);
static NOSE: Cat = cat!(172, What::Shape(1), is_nose, None, None, true, None, Framing::Head { yaw: 40.0, y0: 0.12, y1: 0.55, dx: 0.0, dz: 0.3 }, true);
static EARS: Cat = cat!(144, What::Shape(2), is_ears, None, None, true, None, Framing::Head { yaw: 80.0, y0: 0.15, y1: 0.6, dx: -0.5, dz: -0.05 }, true);
static FACIAL_HAIR: Cat =
    cat!(157, What::Face(3), is_facial_hair, Some((6, 125)), Some((204, "remove_facial_hair_selected.png", "")), true, None, FACE_BEARD, true);
static FEATURES_CAT: Cat = cat!(
    160,
    What::Face(5),
    is_features,
    Some((7, 128)),
    Some((208, "remove_facial_male_selected.png", "remove_facial_selected.png")),
    true,
    None,
    FACE_ALL,
    true
);
static TOPS: Cat = cat!(188, What::Worn, is_top, None, None, false, Some("closet_examine_upper_body"), ITEM, false);
static BOTTOMS: Cat = cat!(119, What::Worn, is_bottoms, None, None, false, Some("closet_examine_lower_body"), ITEM, false);
static SHOES: Cat = cat!(185, What::Worn, is_shoes, None, None, false, Some("closet_examine_shoes"), SIDE, false);
static HEADWEAR: Cat = cat!(
    167,
    What::Worn,
    is_headwear,
    None,
    Some((211, "remove_hat_selected.png", "remove_hat_female_selected.png")),
    false,
    Some("closet_examine_headgear"),
    Framing::Head { yaw: 25.0, y0: 0.1, y1: 1.4, dx: 0.0, dz: 0.0 },
    true
);
static GLASSES: Cat = cat!(109, What::Worn, is_glasses, None, Some((209, "remove_glasses_selected.png", "")), false, None, Framing::Head { yaw: 25.0, y0: 0.12, y1: 0.85, dx: 0.0, dz: 0.0 }, true);
static GLOVES: Cat = cat!(111, What::Worn, is_gloves, None, Some((210, "remove_gloves_selected.png", "")), false, None, SIDE, false);
static WRIST: Cat = cat!(114, What::Worn, is_wrist, None, Some((213, "remove_watch_selected.png", "")), false, None, ITEM, false);
static EARRINGS: Cat = cat!(107, What::Worn, is_earrings, None, Some((206, "remove_earring_selected.png", "")), false, None, Framing::Head { yaw: 0.0, y0: -0.15, y1: 0.75, dx: 0.0, dz: 0.0 }, true);
static RINGS: Cat = cat!(113, What::Worn, is_rings, None, Some((212, "remove_ring_selected.png", "")), false, None, ITEM, false);
static DRESS_UP: Cat = cat!(141, What::Worn, is_outfit, None, None, false, None, ITEM, false);

macro_rules! tile {
    ($label:expr, $icon:expr, $icon_f:expr, $male:expr, $go:expr) => {
        Tile { label: $label, icon: $icon, icon_f: $icon_f, male_only: $male, go: $go }
    };
}

static EYES_MENU: Menu = Menu {
    title: 149,
    tiles: &[
        tile!(148, "eyes_selected.png", "", false, Go::Items(&EYES)),
        tile!(146, "eyebrows_selected.png", "", false, Go::Items(&EYEBROWS)),
        tile!(171, "colour_eye_shadow_selected.png", "", false, Go::Items(&MAKEUP)),
    ],
};
static MOUTH_MENU: Menu = Menu {
    title: 153,
    tiles: &[
        tile!(169, "mouth_male_selected.png", "mouth_selected.png", false, Go::Items(&MOUTH)),
        tile!(152, "faceshape_selected.png", "", false, Go::Items(&CHIN)),
    ],
};
static FACE_MENU: Menu = Menu {
    title: 156,
    tiles: &[tile!(172, "nose_selected.png", "", false, Go::Items(&NOSE)), tile!(144, "ears_selected.png", "", false, Go::Items(&EARS))],
};
static COLOUR_MENU: Menu = Menu {
    title: 124,
    tiles: &[
        tile!(140, "colour_palette_skin_selected.png", "", false, Go::Colour(0, 140)),
        tile!(136, "hair_selected.png", "", false, Go::Colour(1, 136)),
        tile!(134, "eyes_selected.png", "", false, Go::Colour(3, 134)),
        tile!(130, "eyebrows_selected.png", "", false, Go::Colour(4, 130)),
        tile!(138, "mouth_male_selected.png", "mouth_selected.png", false, Go::Colour(2, 138)),
        tile!(125, "facial_hair_male_selected.png", "", true, Go::Colour(6, 125)),
        tile!(132, "colour_eye_shadow_selected.png", "", false, Go::Colour(5, 132)),
        tile!(128, "colour_facial_selected.png", "", false, Go::Colour(7, 128)),
    ],
};
static FEATURES: Menu = Menu {
    title: 143,
    tiles: &[
        tile!(117, "body_selected.png", "body_female_selected.png", false, Go::BodySize),
        tile!(165, "hair_selected.png", "", false, Go::Items(&HAIR)),
        tile!(149, "eye_and_eyebrow_selected.png", "", false, Go::Menu(&EYES_MENU)),
        tile!(153, "mouth_and_chin_selected.png", "", false, Go::Menu(&MOUTH_MENU)),
        tile!(156, "faceshape_selected.png", "", false, Go::Menu(&FACE_MENU)),
        tile!(157, "facial_hair_male_selected.png", "", true, Go::Items(&FACIAL_HAIR)),
        tile!(160, "facial_skin_male_selected.png", "facial_female_selected.png", false, Go::Items(&FEATURES_CAT)),
        tile!(124, "colour_male_selected.png", "colour_female_selected.png", false, Go::Menu(&COLOUR_MENU)),
    ],
};
static ACCESSORIES: Menu = Menu {
    title: 105,
    tiles: &[
        tile!(109, "glasses_selected.png", "", false, Go::Items(&GLASSES)),
        tile!(111, "gloves_selected.png", "gloves_female_selected.png", false, Go::Items(&GLOVES)),
        tile!(114, "watch_selected.png", "", false, Go::Items(&WRIST)),
        tile!(107, "earring_selected.png", "", false, Go::Items(&EARRINGS)),
        tile!(113, "ring_selected.png", "", false, Go::Items(&RINGS)),
    ],
};
static STYLE: Menu = Menu {
    title: 123,
    tiles: &[
        tile!(188, "tops_selected.png", "tops_female_selected.png", false, Go::Items(&TOPS)),
        tile!(119, "bottoms_selected.png", "bottoms_female_selected.png", false, Go::Items(&BOTTOMS)),
        tile!(185, "shoes_selected.png", "", false, Go::Items(&SHOES)),
        tile!(167, "hat_selected.png", "hat_female_selected.png", false, Go::Items(&HEADWEAR)),
        tile!(105, "access_selected.png", "", false, Go::Menu(&ACCESSORIES)),
        tile!(141, "malecostume_selected.png", "femalecostume_selected.png", false, Go::Items(&DRESS_UP)),
    ],
};
static ROOT: Menu = Menu {
    title: NONE,
    tiles: &[
        tile!(164, "goto_creator_male_selected.png", "goto_creator_selected.png", false, Go::Menu(&FEATURES)),
        tile!(162, "goto_closet_male_selected.png", "goto_closet_selected.png", false, Go::Menu(&STYLE)),
        tile!(12, "goto_startover_selected.png", "", false, Go::NewAvatar),
        tile!(23, "goto_saveandexit_selected.png", "", false, Go::SaveExit),
    ],
};

/// Every item category, for the self test.
pub static CATS: &[&Cat] = &[
    &HAIR, &EYES, &EYEBROWS, &MAKEUP, &MOUTH, &CHIN, &NOSE, &EARS, &FACIAL_HAIR, &FEATURES_CAT, &TOPS, &BOTTOMS, &SHOES, &HEADWEAR,
    &GLASSES, &GLOVES, &WRIST, &EARRINGS, &RINGS, &DRESS_UP,
];

/// The editor's idle animations (MEDIA), played one after another.
const IDLES: &[&str] = &["idle_n_look_up", "idle_n_look_left", "idle_n_look_right", "idle_n_look_right_02", "idle_n_wave", "idle_n_look_up_and_behind"];

// ---------------------------------------------------------------------------------------------------------
// Layout helpers

/// Canvas (1280 x 720) to window.
#[derive(Clone, Copy)]
struct Canvas {
    o: Pos2,
    k: f32,
}

impl Canvas {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.o.x + x * self.k, self.o.y + y * self.k)
    }
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), Vec2::new(w * self.k, h * self.k))
    }
    fn rr(&self, r: [f32; 4]) -> Rect {
        self.r(r[0], r[1], r[2], r[3])
    }
    fn back(&self, p: Pos2) -> Pos2 {
        Pos2::new((p.x - self.o.x) / self.k, (p.y - self.o.y) / self.k)
    }
}

/// The grid scenes sit in EditorMain's scnMain: at (192.76, 67), scaled 0.88.
fn main_r(x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    [192.76 + 0.88 * x, 67.0 + 0.88 * y, 0.88 * w, 0.88 * h]
}

const GRID_MAIN: [(f32, f32); 8] = [(280.0, 66.77), (455.0, 66.77), (630.0, 66.77), (805.0, 66.77), (280.0, 323.97), (455.0, 323.97), (630.0, 323.97), (805.0, 323.97)];
const GRID_2X3: [(f32, f32); 6] = [(0.0, 0.0), (0.0, 120.0), (0.0, 240.0), (631.0, 0.0), (631.0, 120.0), (631.0, 240.0)];
/// Grid.xur's eight item buttons, slot 1 to 8: left and right in turn, four rows.
const GRID8: [(f32, f32); 8] = [(0.0, 0.0), (631.0, 0.0), (0.0, 120.0), (631.0, 120.0), (0.0, 240.0), (631.0, 240.0), (0.0, 360.0), (631.0, 360.0)];
/// EditorStart's avatar positions, left to right (the outer two are the half-hidden neighbours).
const START: [(f32, f32); 7] = [(25.0, 166.97), (203.48, 220.37), (369.99, 229.97), (536.5, 238.37), (703.01, 229.97), (869.52, 220.37), (1048.0, 166.97)];

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cell {
    Remove,
    Item(usize),
    Tone(usize, u32),
    Variant(usize, usize),
    Empty,
}

#[derive(Clone)]
enum Screen {
    Menu { menu: &'static Menu },
    Items { cat: &'static Cat, page: usize },
    Variants { index: usize, page: usize },
    Colours { tone: usize, title: u16, page: usize },
    BodySize { was: (f32, f32) },
    NewAvatar { first: usize },
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Open(usize),
    Cell(Cell),
    Page(i32),
    Step(usize, usize),
    Accept,
    Preset(usize),
    Scroll(i32),
    Back,
    Emote,
    Yes,
    No,
}

enum Dialog {
    NewAvatar(usize),
    Message(String),
}

#[derive(Clone, Copy)]
struct Cam {
    x: f32,
    y: f32,
    ppm: f32,
    look: [f32; 3],
}

pub struct App {
    data: Arc<Data>,
    m: Vec<u8>,
    look: avatar::Look,
    have_avatar: bool,
    seq: u64,
    built: Option<work::Built>,
    builder: Builder,
    renderer: Renderer,
    shots: Shots,
    rendering: bool,
    frame: Option<(TextureHandle, [f32; 4])>,
    images: HashMap<String, Option<TextureHandle>>,
    thumbs: HashMap<u64, TextureHandle>,
    asked: HashSet<u64>,
    stack: Vec<Screen>,
    focus: usize,
    hits: Vec<([f32; 4], Act, bool)>,
    exit: bool,
    dialog: Option<Dialog>,
    clip: Arc<Clip>,
    clip_t: f32,
    from: Option<(Pose, f32)>,
    idle_pose: Arc<Pose>,
    rng: u64,
    yaw: f32,
    cam: Option<Cam>,
    last: HashMap<u32, usize>,
    time: f64,
    ptr_last: Option<Pos2>,
    press_at: Option<Pos2>,
    wheel: f32,
    pad: pad::Pad,
    pad_prev: u16,
    pad_dir: Option<(u8, f64)>,
    beam: (usize, f64),
    /// Events and controller states the tour feeds in, one batch per frame.
    inject: std::collections::VecDeque<Vec<egui::Event>>,
    pad_fake: std::collections::VecDeque<pad::State>,
    cv_last: Canvas,
    tour: Option<Tour>,
    gpu: Option<crate::gpu::Gpu>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, data: Arc<Data>, tour: Option<std::path::PathBuf>) -> App {
        let ctx = cc.egui_ctx.clone();
        for (name, file) in [("segoe", r"C:\Windows\Fonts\seguisb.ttf"), ("segoe-b", r"C:\Windows\Fonts\segoeuib.ttf")] {
            if let Ok(b) = std::fs::read(file) {
                let family = if name == "segoe" { FontFamily::Proportional } else { FontFamily::Name("bold".into()) };
                ctx.add_font(egui::epaint::text::FontInsert::new(
                    name,
                    egui::FontData::from_owned(b),
                    vec![egui::epaint::text::InsertFontFamily { family, priority: egui::epaint::text::FontPriority::Highest }],
                ));
            }
        }
        let (m, have) = match std::fs::read(&data.paths.avatar) {
            Ok(m) if m.len() == avatar_re::manifest::SIZE => (m, true),
            _ => (data.presets.first().cloned().unwrap_or_else(|| vec![0; avatar_re::manifest::SIZE]), false),
        };
        let mut look = avatar::Look::default();
        if have {
            if let Ok(s) = std::fs::read_to_string(colours_path(&data)) {
                for l in s.lines() {
                    let mut it = l.split_whitespace().filter_map(|v| v.parse::<usize>().ok());
                    if let (Some(a), Some(b)) = (it.next(), it.next()) {
                        look.palettes.insert(a, b);
                    }
                }
            }
        }
        let idle = data.clips.get(IDLES[0]).cloned().or_else(|| data.clips.values().next().cloned()).unwrap_or_else(|| {
            Arc::new(Clip { name: String::new(), fps: 30.0, frames: vec![vec![([0.0; 3], [0.0, 0.0, 0.0, 1.0]); data.bones.len()]] })
        });
        let idle_pose = Arc::new(idle.pose(0.0));
        let builder = Builder::new(data.clone(), ctx.clone());
        let renderer = Renderer::new(data.clone(), ctx.clone());
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).saturating_sub(2).clamp(1, 4);
        let shots = Shots::new(data.clone(), ctx.clone(), workers);
        let mut app = App {
            data,
            m,
            look,
            have_avatar: have,
            seq: 0,
            built: None,
            builder,
            renderer,
            shots,
            rendering: false,
            frame: None,
            images: HashMap::new(),
            thumbs: HashMap::new(),
            asked: HashSet::new(),
            stack: vec![if have { Screen::Menu { menu: &ROOT } } else { Screen::NewAvatar { first: 0 } }],
            focus: if have { 0 } else { 2 },
            hits: Vec::new(),
            exit: false,
            dialog: None,
            clip: idle,
            clip_t: 0.0,
            from: None,
            idle_pose,
            rng: 0x2545_f491_4f6c_dd1d,
            yaw: 0.0,
            cam: None,
            last: HashMap::new(),
            time: 0.0,
            ptr_last: None,
            press_at: None,
            wheel: 0.0,
            pad: pad::Pad::new(),
            pad_prev: 0,
            pad_dir: None,
            beam: (usize::MAX, 0.0),
            inject: Default::default(),
            pad_fake: Default::default(),
            cv_last: Canvas { o: Pos2::ZERO, k: 1.0 },
            gpu: cc.wgpu_render_state.as_ref().map(crate::gpu::Gpu::new),
            tour: tour.map(|dir| Tour { dir, step: 0, since: -1.0, shot: Arc::new(std::sync::Mutex::new(None)), asked: false, frames: 0 }),
        };
        app.changed();
        app
    }

    fn female(&self) -> bool {
        edit::female(&self.m)
    }

    fn changed(&mut self) {
        self.seq += 1;
        self.builder.request(self.seq, self.m.clone(), self.look.clone());
    }

    fn rand(&mut self, n: usize) -> usize {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % n.max(1) as u64) as usize
    }

    // ----- animation ----------------------------------------------------------------------------------

    fn pose(&self) -> Pose {
        let p = self.clip.pose(self.clip_t);
        match &self.from {
            Some((a, f)) => blend(a, &p, *f),
            None => p,
        }
    }

    fn play(&mut self, c: Arc<Clip>) {
        let cur = self.pose();
        self.from = Some((cur, 0.0));
        self.clip = c;
        self.clip_t = 0.0;
    }

    fn play_named(&mut self, name: &str) {
        if let Some(c) = self.data.clips.get(name).cloned() {
            self.play(c);
        }
    }

    fn animate(&mut self, dt: f32) {
        self.clip_t += dt;
        if let Some((_, f)) = &mut self.from {
            *f += dt / 0.35;
            if *f >= 1.0 {
                self.from = None;
            }
        }
        if self.clip_t >= self.clip.duration() {
            let names: Vec<&str> = IDLES.iter().copied().filter(|n| self.data.clips.contains_key(*n)).collect();
            if !names.is_empty() {
                let k = self.rand(names.len());
                self.play_named(names[k]);
            } else {
                self.clip_t = 0.0;
            }
        }
    }

    fn emote(&mut self) {
        let list = self.data.items(is_emote, edit::body(&self.m));
        if list.is_empty() {
            return;
        }
        let i = list[self.rand(list.len())];
        if let Some(c) = self.data.record_clip(i) {
            self.play(c);
        }
    }

    // ----- results from the workers -------------------------------------------------------------------

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(b) = self.builder.rx.try_recv() {
            if b.seq == self.seq {
                self.built = Some(b);
            }
        }
        let mut newest = None;
        while let Ok(f) = self.renderer.rx.try_recv() {
            newest = Some(f);
            self.rendering = false;
        }
        if let Some(f) = newest {
            let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
            match &mut self.frame {
                Some((t, r)) => {
                    t.set(img, TextureOptions::LINEAR);
                    *r = f.rect;
                }
                None => self.frame = Some((ctx.load_texture("avatar", img, TextureOptions::LINEAR), f.rect)),
            }
        }
        while let Ok((key, w, h, rgba)) = self.shots.rx.try_recv() {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            self.thumbs.insert(key, ctx.load_texture(format!("t{key:x}"), img, TextureOptions::LINEAR));
        }
    }

    fn image(&mut self, ctx: &egui::Context, name: &str) -> Option<TextureId> {
        if name.is_empty() {
            return None;
        }
        if !self.images.contains_key(name) {
            let p = self.data.media.join(name);
            let t = image::open(&p).ok().map(|i| {
                let i = i.to_rgba8();
                let img = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
                ctx.load_texture(name, img, TextureOptions::LINEAR)
            });
            self.images.insert(name.to_string(), t);
        }
        self.images.get(name).and_then(|t| t.as_ref().map(|t| t.id()))
    }

    // ----- camera -------------------------------------------------------------------------------------

    fn cam_target(&self) -> Option<Cam> {
        let b = self.built.as_ref()?;
        if b.parts.is_empty() {
            return None;
        }
        let (lo, hi) = b.full;
        let full = |x: f32, feet: f32, px: f32| Cam { x, y: feet, ppm: px / (hi[1] - lo[1]).max(0.1), look: [(lo[0] + hi[0]) / 2.0, lo[1], (lo[2] + hi[2]) / 2.0] };
        let head = |x: f32, y: f32, px: f32| match b.head {
            Some((hl, hh)) => {
                let (w, h) = edit::size(&self.m);
                let size = Size::new(w, h, self.female());
                let rest = work::rest_bone(&self.data, &size, 19);
                let bind = self.data.bind.get(19).copied().unwrap_or([0.0; 3]);
                // On the face: the avatar head is mostly cranium, the eyes sit about 0.4 up from the chin.
                let f = [0.5, 0.42, 0.5];
                let c = [0, 1, 2].map(|k| hl[k] + (hh[k] - hl[k]) * f[k] - bind[k] + rest[k]);
                Cam { x, y, ppm: px / (hh[1] - hl[1]).max(0.05), look: c }
            }
            None => full(x, 612.0, 470.0),
        };
        Some(match self.stack.last()? {
            Screen::NewAvatar { .. } => return None,
            Screen::Menu { .. } => full(300.0, 612.0, 470.0),
            Screen::Items { cat, .. } if cat.zoom => head(640.0, 320.0, 280.0),
            Screen::Colours { tone, .. } if *tone != 0 => head(640.0, 320.0, 280.0),
            Screen::BodySize { .. } => full(640.0, 525.0, 400.0),
            _ => full(640.0, 612.0, 470.0),
        })
    }

    fn update_cam(&mut self, dt: f32) {
        let Some(t) = self.cam_target() else { return };
        let c = match self.cam {
            None => t,
            Some(c) => {
                let a = 1.0 - (-dt * 7.0).exp();
                let l = |x: f32, y: f32| x + (y - x) * a;
                Cam { x: l(c.x, t.x), y: l(c.y, t.y), ppm: l(c.ppm, t.ppm), look: [0, 1, 2].map(|k| l(c.look[k], t.look[k])) }
            }
        };
        self.cam = Some(c);
    }

    fn request_frame(&mut self, ppp: f32) {
        if self.rendering {
            return;
        }
        let (Some(b), Some(c)) = (self.built.as_ref(), self.cam) else { return };
        if b.parts.is_empty() {
            return;
        }
        let s = ppp.clamp(0.75, 1.5);
        let rect = [c.x - 300.0, 0.0, 600.0, H];
        let (w, h) = ((rect[2] * s) as usize, (rect[3] * s) as usize);
        let view = shade::View { yaw: self.yaw, look: c.look, ppm: c.ppm * s, at_x: (c.x - rect[0]) * s, at_y: (c.y - rect[1]) * s, w, h };
        let (sw, sh) = edit::size(&self.m);
        let job = work::RenderJob { parts: b.parts.clone(), pose: self.pose(), size: Size::new(sw, sh, self.female()), view, rect };
        self.renderer.request(job);
        self.rendering = true;
    }

    // ----- previews -----------------------------------------------------------------------------------

    fn shot_for(&self, cat: &'static Cat, index: usize) -> Shot {
        shot_for(&self.data, &self.m, &self.look, &self.idle_pose, cat, index)
    }

    fn want_thumb(&mut self, s: Shot) -> Option<TextureId> {
        if let Some(t) = self.thumbs.get(&s.key) {
            return Some(t.id());
        }
        if self.asked.insert(s.key) {
            self.shots.request(s);
        }
        None
    }

    fn preset_shot(&self, k: usize) -> Shot {
        let m = self.data.presets[k].clone();
        let (w, h) = edit::size(&m);
        let female = edit::female(&m);
        let key = work::key_of(&m, &avatar::Look::default(), 0x5157);
        Shot { key, m, look: avatar::Look::default(), pose: Some(self.idle_pose.clone()), size: (w, h, female), framing: Framing::Stand { yaw: 0.0, metres: 2.0 }, w: 260, h: 400 }
    }

    // ----- cells of item pages ------------------------------------------------------------------------

    fn cells(&self, s: &Screen) -> Vec<Cell> {
        let body = edit::body(&self.m);
        match s {
            Screen::Items { cat, .. } => {
                let mut v = Vec::new();
                if cat.remove.is_some() {
                    v.push(Cell::Remove);
                }
                if cat.what == What::Face(4) {
                    // Eye shadow: each eye shape names the shadow drawn for it (its companion), so the page
                    // offers the worn eyes' own.
                    v.extend(edit::face(&self.m, &self.data.toc, 1).and_then(|e| self.data.companion(e)).map(Cell::Item));
                } else if let Some(placed) = self.placed(cat) {
                    // Each item at its own page and slot (record +0x98: page * 10000 + slot), the remove
                    // button in the first free slot.
                    let remove = v.pop();
                    v = placed;
                    if let Some(r) = remove {
                        match v.iter().position(|c| *c == Cell::Empty) {
                            Some(k) => v[k] = r,
                            None => v.push(r),
                        }
                    }
                } else {
                    v.extend(self.data.items(cat.pred, body).into_iter().map(Cell::Item));
                }
                let per = self.per_page(s);
                if let Some((k, _)) = cat.tone {
                    while v.len() % per != 0 {
                        v.push(Cell::Empty);
                    }
                    v.extend(self.data.palettes.get(k).into_iter().flatten().map(|&c| Cell::Tone(k, c)));
                }
                v
            }
            Screen::Variants { index, .. } => (0..avatar::palettes(&self.data.toc, *index).len()).map(|p| Cell::Variant(*index, p)).collect(),
            Screen::Colours { tone, .. } => self.data.palettes.get(*tone).into_iter().flatten().map(|&c| Cell::Tone(*tone, c)).collect(),
            _ => Vec::new(),
        }
    }

    /// A category's items laid out by their own page and slot, when every one has them (face parts and
    /// hairstyles: record +0x98 is page * 10000 + slot 1..8, the editor's 8-item Grid scene).
    fn placed(&self, cat: &Cat) -> Option<Vec<Cell>> {
        let items = self.data.items(cat.pred, edit::body(&self.m));
        let at = |i: usize| {
            let w = self.data.toc.rec(i).u32(0x98) as usize;
            (w / 10000, w % 10000)
        };
        if items.is_empty() || items.iter().any(|&i| at(i).0 == 0 || !(1..=8).contains(&at(i).1)) {
            return None;
        }
        let pages = items.iter().map(|&i| at(i).0).max().unwrap_or(1);
        let mut v = vec![Cell::Empty; pages * 8];
        for &i in &items {
            let (pg, sl) = at(i);
            let k = (pg - 1) * 8 + sl - 1;
            if v[k] != Cell::Empty {
                return None;
            }
            v[k] = Cell::Item(i);
        }
        Some(v)
    }

    /// Items per page: the 8-item Grid for placed categories, Grid2x3 otherwise.
    fn per_page(&self, s: &Screen) -> usize {
        match s {
            Screen::Items { cat, .. } if cat.what != What::Face(4) && self.placed(cat).is_some() => 8,
            _ => 6,
        }
    }

    fn chosen(&self, s: &Screen, c: Cell) -> bool {
        let t = &self.data.toc;
        match (s, c) {
            (Screen::Items { cat, .. }, Cell::Item(i)) => match cat.what {
                What::Worn => edit::worn_records(&self.m, t).contains(&i),
                What::Face(slot) => edit::face(&self.m, t, slot) == Some(i),
                What::Shape(k) => edit::shape(&self.m, t, k) == Some(i),
            },
            (Screen::Items { cat, .. }, Cell::Remove) => match cat.what {
                What::Worn => !edit::worn_records(&self.m, t).iter().any(|&i| (cat.pred)(t.rec(i).flags())),
                What::Face(slot) => edit::face(&self.m, t, slot).is_none(),
                What::Shape(_) => false,
            },
            (_, Cell::Tone(k, c)) => edit::tone(&self.m, k) & 0xff_ffff == c & 0xff_ffff,
            (_, Cell::Variant(i, p)) => self.look.palettes.get(&i).copied().unwrap_or(0) == p,
            _ => false,
        }
    }

    fn page_of(s: &Screen) -> usize {
        match s {
            Screen::Items { page, .. } | Screen::Variants { page, .. } | Screen::Colours { page, .. } => *page,
            _ => 0,
        }
    }

    fn set_page(&mut self, p: usize) {
        if let Some(Screen::Items { page, .. } | Screen::Variants { page, .. } | Screen::Colours { page, .. }) = self.stack.last_mut() {
            *page = p;
        }
        self.shots.clear();
        self.asked.clear();
    }

    // ----- actions ------------------------------------------------------------------------------------

    fn push(&mut self, s: Screen) {
        self.stack.push(s);
        self.focus = 0;
        self.shots.clear();
        self.asked.clear();
    }

    fn back(&mut self) {
        if self.tour.is_some() {
            eprintln!("back at {:.2}s", self.time);
        }
        if self.dialog.take().is_some() {
            return;
        }
        match self.stack.last().cloned() {
            Some(Screen::BodySize { was }) => {
                edit::set_size(&mut self.m, was.0, was.1);
            }
            Some(Screen::NewAvatar { .. }) if !self.have_avatar => return,
            _ => {}
        }
        if self.stack.len() > 1 {
            self.stack.pop();
            self.focus = 0;
            self.shots.clear();
            self.asked.clear();
        }
    }

    fn open(&mut self, go: Go) {
        match go {
            Go::Menu(menu) => self.push(Screen::Menu { menu }),
            Go::Items(cat) => {
                let s = Screen::Items { cat, page: 0 };
                // Start on the page of what is worn.
                let cells = self.cells(&s);
                let at = cells.iter().position(|&c| matches!(c, Cell::Item(_)) && self.chosen(&s, c)).unwrap_or(0);
                let per = self.per_page(&s);
                let page = at / per;
                // Focus follows the order the page registers its buttons: the drawn cells first.
                let focus = cells[page * per..at].iter().filter(|c| **c != Cell::Empty).count();
                self.push(Screen::Items { cat, page });
                self.focus = focus;
            }
            Go::Colour(tone, title) => self.push(Screen::Colours { tone, title, page: 0 }),
            Go::BodySize => {
                let was = edit::size(&self.m);
                self.push(Screen::BodySize { was });
            }
            Go::NewAvatar => {
                self.push(Screen::NewAvatar { first: 0 });
                // EditorStart's default focus: the middle avatar (AvatarButton3).
                self.focus = 2;
            }
            Go::SaveExit => self.save_exit(),
        }
    }

    fn save_exit(&mut self) {
        let p = &self.data.paths.avatar;
        let colours: String = {
            let mut v: Vec<_> = self.look.palettes.iter().collect();
            v.sort();
            v.iter().map(|(a, b)| format!("{a} {b}\n")).collect()
        };
        let r = std::fs::write(p, &self.m).and_then(|_| std::fs::write(colours_path(&self.data), colours));
        match r {
            Ok(()) => self.exit = true,
            Err(_) => self.dialog = Some(Dialog::Message(self.data.s(26).to_string())),
        }
    }

    /// Tops, bottoms and shoes stay covered: what an outfit change uncovers goes back to the last one worn.
    fn keep_dressed(&mut self) {
        let t = &self.data.toc;
        for (comp, pred) in [(0x8u32, is_top as fn(u32) -> bool), (0x10, is_bottoms), (0x20, is_shoes)] {
            if edit::covered(&self.m, t) & comp != 0 {
                continue;
            }
            let pick = self.last.get(&comp).copied().filter(|&i| t.rec(i).raw[4] & edit::body(&self.m) != 0);
            let pick = pick.or_else(|| self.data.items(pred, edit::body(&self.m)).first().copied());
            if let Some(i) = pick {
                edit::wear(&mut self.m, t, i);
            }
        }
    }

    fn remember(&mut self) {
        let t = &self.data.toc;
        for i in edit::worn_records(&self.m, t) {
            let f = t.rec(i).flags();
            for (comp, pred) in [(0x8u32, is_top as fn(u32) -> bool), (0x10, is_bottoms), (0x20, is_shoes)] {
                if pred(f) {
                    self.last.insert(comp, i);
                }
            }
        }
    }

    fn cell(&mut self, c: Cell) {
        let Some(s) = self.stack.last().cloned() else { return };
        let data = self.data.clone();
        let t = &data.toc;
        match (s, c) {
            (Screen::Items { cat, .. }, Cell::Item(i)) => match cat.what {
                What::Worn => {
                    if self.chosen(&Screen::Items { cat, page: 0 }, c) {
                        if avatar::palettes(t, i).len() > 1 {
                            self.push(Screen::Variants { index: i, page: 0 });
                            self.focus = self.look.palettes.get(&i).copied().unwrap_or(0) % 6;
                            self.set_page(self.look.palettes.get(&i).copied().unwrap_or(0) / 6);
                        }
                        return;
                    }
                    self.remember();
                    edit::wear(&mut self.m, t, i);
                    self.keep_dressed();
                    self.remember();
                    if let Some(n) = cat.clip {
                        self.play_named(n);
                    }
                }
                What::Face(slot) => {
                    edit::set_face(&mut self.m, t, slot, Some(i));
                    // New eyes bring their own eye shadow when one is on.
                    if slot == 1 && edit::face(&self.m, t, 4).is_some() {
                        if let Some(s) = data.companion(i) {
                            edit::set_face(&mut self.m, t, 4, Some(s));
                        }
                    }
                }
                What::Shape(k) => edit::set_shape(&mut self.m, t, k, i),
            },
            (Screen::Items { cat, .. }, Cell::Remove) => match cat.what {
                What::Worn => edit::take_off(&mut self.m, t, cat.pred),
                What::Face(slot) => edit::set_face(&mut self.m, t, slot, None),
                What::Shape(_) => {}
            },
            (_, Cell::Tone(k, c)) => {
                edit::set_tone(&mut self.m, k, c);
                // The presets keep both facial feature tones equal.
                if k == 7 {
                    edit::set_tone(&mut self.m, 8, c);
                }
            }
            (_, Cell::Variant(i, p)) => {
                self.look.palettes.insert(i, p);
            }
            _ => return,
        }
        self.changed();
    }

    fn act(&mut self, a: Act) {
        if self.tour.is_some() {
            eprintln!("act {:?} at {:.2}s, focus {}", a, self.time, self.focus);
        }
        match a {
            Act::Back => self.back(),
            Act::Emote => self.emote(),
            Act::Open(k) => {
                if let Some(Screen::Menu { menu }) = self.stack.last() {
                    let tiles = visible_tiles(menu, self.female());
                    if let Some(t) = tiles.get(k) {
                        self.open(t.go);
                    }
                }
            }
            Act::Cell(c) => self.cell(c),
            Act::Page(d) => {
                if let Some(s) = self.stack.last().cloned() {
                    let n = self.cells(&s).len().div_ceil(self.per_page(&s)).max(1);
                    let p = (App::page_of(&s) as i32 + d).rem_euclid(n as i32) as usize;
                    self.set_page(p);
                }
            }
            Act::Step(axis, i) => {
                let (mut w, mut h) = edit::size(&self.m);
                let v = self.data.steps[axis].get(i).copied().unwrap_or(0.0);
                if axis == 0 {
                    w = v;
                } else {
                    h = v;
                }
                edit::set_size(&mut self.m, w, h);
            }
            Act::Accept => {
                if let Some(Screen::BodySize { .. }) = self.stack.last() {
                    self.stack.pop();
                    self.focus = 0;
                }
            }
            Act::Preset(k) => {
                if self.have_avatar {
                    self.dialog = Some(Dialog::NewAvatar(k));
                } else {
                    self.take_preset(k);
                }
            }
            Act::Scroll(d) => {
                if let Some(Screen::NewAvatar { first }) = self.stack.last_mut() {
                    let n = self.data.presets.len().max(1) as i32;
                    *first = (*first as i32 + d).rem_euclid(n) as usize;
                }
            }
            Act::Yes => {
                if let Some(Dialog::NewAvatar(k)) = self.dialog.take() {
                    self.take_preset(k);
                }
            }
            Act::No => {
                self.dialog = None;
            }
        }
    }

    fn take_preset(&mut self, k: usize) {
        if let Some(p) = self.data.presets.get(k) {
            self.m = p.clone();
            self.look = avatar::Look::default();
            self.last.clear();
            self.remember();
            self.have_avatar = true;
            self.stack = vec![Screen::Menu { menu: &ROOT }];
            self.focus = 0;
            self.yaw = 0.0;
            self.cam = None;
            self.built = None;
            self.frame = None;
            self.changed();
            self.play_named("creator_floating_celebrate");
        }
    }
}

/// A preview of one item: a manifest with only that item (and the head and face, for face parts and hair),
/// in the avatar's tones.
pub fn shot_for(data: &Data, m: &[u8], look: &avatar::Look, idle: &Arc<Pose>, cat: &'static Cat, index: usize) -> Shot {
    let t = &data.toc;
    let mut m2 = vec![0u8; avatar_re::manifest::SIZE];
    m2[0xfc..0x120].copy_from_slice(&m[0xfc..0x120]);
    if cat.with_head {
        m2[0x0c..0xfc].copy_from_slice(&m[0x0c..0xfc]);
        m2[0x140..0x160].copy_from_slice(&m[0x140..0x160]);
    }
    let mut pose = None;
    match cat.what {
        What::Worn => {
            edit::set_worn(&mut m2, t, &[edit::entry(t, index)]);
            if !cat.with_head {
                pose = Some(idle.clone());
            }
        }
        What::Face(slot) => edit::set_face(&mut m2, t, slot, Some(index)),
        What::Shape(k) => edit::set_shape(&mut m2, t, k, index),
    }
    let mut l = avatar::Look::default();
    if let Some(&p) = look.palettes.get(&index) {
        l.palettes.insert(index, p);
    }
    let key = work::key_of(&m2, &l, cat as *const Cat as u64);
    Shot { key, m: m2, look: l, pose, size: (0.0, 0.0, edit::female(m)), framing: cat.framing, w: 120, h: 120 }
}

fn colours_path(data: &Data) -> std::path::PathBuf {
    let mut p = data.paths.avatar.clone().into_os_string();
    p.push(".colours");
    p.into()
}

fn visible_tiles(menu: &'static Menu, female: bool) -> Vec<&'static Tile> {
    menu.tiles.iter().filter(|t| !(t.male_only && female)).collect()
}

// ---------------------------------------------------------------------------------------------------------
// Drawing and input

const FULL_UV: Rect = Rect { min: Pos2 { x: 0.0, y: 0.0 }, max: Pos2 { x: 1.0, y: 1.0 } };
const FLIP_UV: Rect = Rect { min: Pos2 { x: 1.0, y: 0.0 }, max: Pos2 { x: 0.0, y: 1.0 } };
const TEXT: Color32 = Color32::from_rgb(235, 235, 235);

/// Text from the editor's scenes (not in its string table): EditorStart.xur and EditorMain.xur's buttons.
const CHOOSE_START: &str = "Choose an avatar as a starting point";
const EMOTE: &str = "Emote";
const ROTATE_LEFT: &str = "Rotate left";
const ROTATE_RIGHT: &str = "Rotate right";

fn inset(r: [f32; 4], x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    // (x, y, w, h) in the 128-unit space of the editor's 1x1 button visuals.
    let k = r[2] / 128.0;
    [r[0] + x * k, r[1] + y * k, w * k, h * k]
}

fn grow(r: [f32; 4], f: f32) -> [f32; 4] {
    let (dw, dh) = (r[2] * (f - 1.0), r[3] * (f - 1.0));
    [r[0] - dw / 2.0, r[1] - dh / 2.0, r[2] + dw, r[3] + dh]
}

fn inside(r: [f32; 4], p: Pos2) -> bool {
    p.x >= r[0] && p.x < r[0] + r[2] && p.y >= r[1] && p.y < r[1] + r[3]
}

impl App {
    fn text(&self, p: &egui::Painter, cv: Canvas, at: [f32; 2], s: &str, px: f32, anchor: Align2, col: Color32) {
        let f = FontId::new(px * cv.k, FontFamily::Proportional);
        let pos = cv.p(at[0], at[1]);
        p.text(pos + Vec2::splat(1.5 * cv.k), anchor, s, f.clone(), Color32::from_rgba_unmultiplied(15, 15, 15, 150));
        p.text(pos, anchor, s, f, col);
    }

    /// Word-wrapped text, each line centred in `r`, from its top.
    fn text_box(&self, p: &egui::Painter, cv: Canvas, r: [f32; 4], s: &str, px: f32, col: Color32) {
        let f = FontId::new(px * cv.k, FontFamily::Proportional);
        let width = |t: &str| p.layout_no_wrap(t.to_string(), f.clone(), col).size().x / cv.k;
        let mut lines: Vec<String> = Vec::new();
        for para in s.split('\n') {
            let mut cur = String::new();
            for w in para.split_whitespace() {
                let next = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
                if width(&next) > r[2] && !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                    cur = w.to_string();
                } else {
                    cur = next;
                }
            }
            lines.push(cur);
        }
        let lh = px * 1.15;
        for (i, l) in lines.iter().enumerate() {
            self.text(p, cv, [r[0] + r[2] / 2.0, r[1] + i as f32 * lh], l, px, Align2::CENTER_TOP, col);
        }
    }

    fn img(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, name: &str, r: [f32; 4], tint: Color32) {
        if let Some(id) = self.image(ctx, name) {
            p.image(id, cv.rr(r), FULL_UV, tint);
        }
    }

    fn hit(&mut self, r: [f32; 4], a: Act, nav: bool) -> bool {
        let sel = self.focus == self.hits.len();
        self.hits.push((r, a, nav));
        sel
    }

    fn header(&self, p: &egui::Painter, cv: Canvas, r: [f32; 4], s: &str) {
        self.text(p, cv, [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0], s, 26.0, Align2::CENTER_CENTER, TEXT);
    }

    fn draw_avatar(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) {
        if matches!(self.stack.last(), Some(Screen::NewAvatar { .. })) {
            return;
        }
        let (Some(c), Some(b)) = (self.cam, self.built.as_ref()) else { return };
        let ground = b.full.0[1];
        let parts = b.parts.clone();
        let feet_y = c.y + (c.look[1] - ground) * c.ppm;
        let sh = [c.x - 0.36 * c.ppm, feet_y - 0.1 * c.ppm, 0.72 * c.ppm, 0.2 * c.ppm];
        self.img(ctx, p, cv, "AvatarShadow.png", sh, Color32::from_white_alpha(170));
        if self.gpu.is_some() {
            // On the GPU, every frame: the same camera as the software path, in window pixels.
            let s = cv.k * ctx.pixels_per_point();
            let rect = [c.x - 300.0, 0.0, 600.0, H];
            let view = shade::View {
                yaw: self.yaw,
                look: c.look,
                ppm: c.ppm * s,
                at_x: (c.x - rect[0]) * s,
                at_y: (c.y - rect[1]) * s,
                w: (rect[2] * s).round() as usize,
                h: (rect[3] * s).round() as usize,
            };
            let (sw, sh) = edit::size(&self.m);
            let size = Size::new(sw, sh, self.female());
            let pose = self.pose();

            let data = self.data.clone();
            if let Some(g) = &mut self.gpu {
                g.draw(&data, &parts, &pose, &size, &view);
                if let Some(id) = g.texture {
                    p.image(id, cv.rr(rect), FULL_UV, Color32::WHITE);
                }
            }
            return;
        }
        if let Some((t, r)) = &self.frame {
            p.image(t.id(), cv.rr(*r), FULL_UV, Color32::WHITE);
        }
    }

    fn draw_menu(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, menu: &'static Menu) {
        let female = self.female();
        if menu.title != NONE {
            self.header(p, cv, main_r(284.69, -26.0, 695.31, 61.93), self.data.s(menu.title));
        }
        for (k, t) in visible_tiles(menu, female).into_iter().take(8).enumerate() {
            let (x, y) = GRID_MAIN[k];
            let r = main_r(x, y, 170.0, 252.733);
            let sel = self.hit(r, Act::Open(k), true);
            let icon = if female && !t.icon_f.is_empty() { t.icon_f } else { t.icon };
            let rr = if sel { grow(r, 1.05) } else { r };
            self.img(ctx, p, cv, icon, rr, if sel { Color32::WHITE } else { Color32::from_gray(205) });
            if sel {
                p.rect_stroke(cv.rr(rr), 3.0 * cv.k, Stroke::new(2.5 * cv.k, Color32::WHITE), egui::StrokeKind::Outside);
            }
            let k8 = rr[2] / 170.0;
            let label = [rr[0] + 9.17 * k8, rr[1] + 170.0 * k8, 151.67 * k8, 80.0 * k8];
            self.text_box(p, cv, label, self.data.s(t.label), 17.0, TEXT);
        }
    }

    fn draw_cell(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, s: &Screen, c: Cell, r: [f32; 4], sel: bool, alpha: f32) {
        let tint = Color32::from_white_alpha((alpha * 255.0) as u8);
        let chosen = self.chosen(s, c);
        let female = self.female();
        match c {
            Cell::Item(i) => {
                self.img(ctx, p, cv, if sel { "border_nofill_bg.png" } else { "border_nofill_bgunselected.png" }, r, tint);
                let shot = match s {
                    Screen::Items { cat, .. } => Some(self.shot_for(*cat, i)),
                    _ => None,
                };
                if let Some(id) = shot.and_then(|sh| self.want_thumb(sh)) {
                    p.image(id, cv.rr(inset(r, 14.0, 14.0, 100.0, 100.0)), FULL_UV, tint);
                }
                if avatar::palettes(&self.data.toc, i).len() > 1 {
                    self.img(ctx, p, cv, "more_colours.png", r, tint);
                }
            }
            Cell::Remove => {
                if let Screen::Items { cat, .. } = s {
                    if let Some((_, m, f)) = cat.remove {
                        let icon = if female && !f.is_empty() { f } else { m };
                        self.img(ctx, p, cv, icon, r, tint);
                    }
                }
                if sel {
                    self.img(ctx, p, cv, "border_nofill_selected.png", r, tint);
                }
            }
            Cell::Tone(_, col) => {
                let sq = inset(r, 14.0, 14.0, 100.0, 100.0);
                p.rect_filled(cv.rr(sq), 2.0 * cv.k, rgb(col).gamma_multiply(alpha));
                if sel {
                    self.img(ctx, p, cv, "colour_tile_selected.png", r, tint);
                } else {
                    p.rect_stroke(cv.rr(sq), 2.0 * cv.k, Stroke::new(1.5 * cv.k, Color32::from_rgba_unmultiplied(15, 15, 15, 128)), egui::StrokeKind::Inside);
                }
            }
            Cell::Variant(i, pi) => {
                let pals = avatar::palettes(&self.data.toc, i);
                let n = ((self.data.toc.rec(i).raw[7] & 0xf) as usize).clamp(1, 3);
                if let Some(pal) = pals.get(pi) {
                    let col = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]).gamma_multiply(alpha);
                    let squares = [(14.0, 100.0), (35.0, 58.0), (50.0, 28.0)];
                    for (k, &(o, w)) in squares.iter().enumerate().take(n) {
                        p.rect_filled(cv.rr(inset(r, o, o, w, w)), 2.0 * cv.k, col(pal[k]));
                    }
                }
                if sel {
                    self.img(ctx, p, cv, if n == 3 { "colour_tile_three_selected.png" } else { "colour_tile_selected.png" }, r, tint);
                }
            }
            Cell::Empty => {}
        }
        if chosen {
            self.img(ctx, p, cv, "item_selected_tick.png", r, tint);
        }
    }

    fn cell_name(&self, s: &Screen, c: Cell) -> Option<String> {
        match c {
            Cell::Item(i) => Some(self.data.name(i)),
            Cell::Remove => match s {
                Screen::Items { cat, .. } => cat.remove.map(|(id, _, _)| self.data.s(id).to_string()),
                _ => None,
            },
            _ => None,
        }
    }

    fn draw_items(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, s: &Screen) {
        let cells = self.cells(s);
        let per = self.per_page(s);
        // Grid (8, from y 80, slots alternating left and right) or Grid2x3 (6, from y 139, left column first).
        let (slots, top, left, right): (&[(f32, f32)], f32, &[usize], &[usize]) =
            if per == 8 { (&GRID8, 80.0, &[0, 2, 4, 6], &[1, 3, 5, 7]) } else { (&GRID_2X3, 139.0, &[0, 1, 2], &[3, 4, 5]) };
        let pages = cells.len().div_ceil(per).max(1);
        let page = App::page_of(s).min(pages - 1);
        let first = cells[page * per..].iter().copied().find(|c| *c != Cell::Empty);
        let title = match s {
            Screen::Items { cat, .. } => match (first, cat.tone) {
                (Some(Cell::Tone(..)), Some((_, t))) => self.data.s(t).to_string(),
                _ => self.data.s(cat.title).to_string(),
            },
            Screen::Variants { index, .. } => self.data.name(*index),
            Screen::Colours { title, .. } => self.data.s(*title).to_string(),
            _ => String::new(),
        };
        self.header(p, cv, main_r(142.84, -26.0, 695.31, 61.93), &title);
        // The neighbouring pages' near columns, half see-through, at the edges (drawn first, hit last).
        let mut edge_hits = Vec::new();
        if pages > 1 {
            let prev = (page + pages - 1) % pages;
            let next = (page + 1) % pages;
            for (row, (&r_slot, &l_slot)) in right.iter().zip(left).enumerate() {
                let y = top + 120.0 * row as f32;
                if let Some(&c) = cells.get(prev * per + r_slot).filter(|c| **c != Cell::Empty) {
                    let r = main_r(-128.0, y, 120.0, 120.0);
                    edge_hits.push((r, Act::Page(-1), false));
                    self.draw_cell(ctx, p, cv, s, c, r, false, 0.5);
                }
                if let Some(&c) = cells.get(next * per + l_slot).filter(|c| **c != Cell::Empty) {
                    let r = main_r(1011.52, y, 120.0, 120.0);
                    edge_hits.push((r, Act::Page(1), false));
                    self.draw_cell(ctx, p, cv, s, c, r, false, 0.5);
                }
            }
        }
        let mut tip = None;
        for (slot, &(bx, by)) in slots.iter().enumerate() {
            let Some(&c) = cells.get(page * per + slot) else { continue };
            if c == Cell::Empty {
                continue;
            }
            let r = main_r(129.0 + bx, top + by, 120.0, 120.0);
            let sel = self.hit(r, Act::Cell(c), true);
            self.draw_cell(ctx, p, cv, s, c, r, sel, 1.0);
            if sel {
                tip = self.cell_name(s, c).map(|n| (n, r, bx > 0.0));
            }
        }
        self.hits.extend(edge_hits);
        if pages > 1 {
            let rh = main_r(996.64, 296.43, 57.0, 54.0);
            let lh = main_r(-42.74, 298.19, 57.0, 54.0);
            self.hits.push((rh, Act::Page(1), false));
            self.hits.push((lh, Act::Page(-1), false));
            if let Some(id) = self.image(ctx, "page_turn_handle_radon_right.png") {
                p.image(id, cv.rr(rh), FULL_UV, Color32::WHITE);
                p.image(id, cv.rr(lh), FLIP_UV, Color32::WHITE);
            }
            let fmt = self.data.s(201).to_string();
            let label = fmt.replacen("%d", &(page + 1).to_string(), 1).replacen("%d", &pages.to_string(), 1);
            let r = main_r(141.84, 569.0, 347.52, 47.0);
            self.text(p, cv, [r[0], r[1] + r[3] / 2.0], &label, 18.0, Align2::LEFT_CENTER, Color32::WHITE);
        }
        // The item name beside it (EditorSkin's ToolTipLeft / ToolTipRight).
        if let Some((name, r, right_column)) = tip {
            let f = FontId::new(18.0 * cv.k, FontFamily::Proportional);
            let tw = p.layout_no_wrap(name.clone(), f, TEXT).size().x / cv.k;
            let (w, h) = (tw + 20.0, 38.0);
            let x = if right_column { r[0] - w - 6.0 } else { r[0] + r[2] + 6.0 };
            let y = r[1] + 6.0;
            p.rect_filled(cv.r(x, y, w, h), 5.0 * cv.k, Color32::from_rgba_unmultiplied(96, 96, 96, 204));
            self.text(p, cv, [x + w / 2.0, y + h / 2.0], &name, 18.0, Align2::CENTER_CENTER, TEXT);
        }
    }

    fn draw_body_size(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) {
        self.header(p, cv, main_r(142.84, -26.0, 695.31, 61.93), self.data.s(117));
        let (w, h) = edit::size(&self.m);
        let nearest = |steps: &[f32], v: f32| {
            steps.iter().enumerate().min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs())).map(|x| x.0).unwrap_or(2)
        };
        let (wi, hi) = (nearest(&self.data.steps[0], w), nearest(&self.data.steps[1], h));
        let n = self.data.steps[0].len().max(1);
        let pitch = 257.0 / (n.saturating_sub(1).max(1)) as f32;
        // Width: HeightAndWidth's ItemButton2 at (350.23, 540), 310 x 131.
        let (bx, by) = (350.23, 540.0);
        self.img(ctx, p, cv, "width_rail_bg.png", main_r(bx + 19.0, by + 26.0, 278.0, 83.0), Color32::WHITE);
        for i in 0..n {
            self.hits.push((main_r(bx + 1.0 + i as f32 * pitch - 6.0, by, pitch, 131.0), Act::Step(0, i), false));
        }
        self.img(ctx, p, cv, "clasp_width.png", main_r(bx + 1.0 + wi as f32 * pitch, by, 51.0, 131.0), Color32::WHITE);
        // Height: ItemButton1 at (713.63, 464.5), the same button turned a quarter (taller upwards).
        let (hx, hy) = (713.63, 464.5);
        self.img(ctx, p, cv, "height_rail_bg.png", main_r(hx + 26.0, hy - 19.0 - 278.0, 83.0, 278.0), Color32::WHITE);
        for i in 0..n {
            self.hits.push((main_r(hx, hy - 1.0 - 51.0 - i as f32 * pitch - 6.0, 131.0, pitch), Act::Step(1, i), false));
        }
        self.img(ctx, p, cv, "clasp_height.png", main_r(hx, hy - 1.0 - 51.0 - hi as f32 * pitch, 131.0, 51.0), Color32::WHITE);
        let r = main_r(172.23, 248.4, 120.0, 120.0);
        let sel = self.hit(r, Act::Accept, true);
        self.img(ctx, p, cv, if sel { "option_dialog_yes_selected.png" } else { "option_dialog_yes_unselected.png" }, r, Color32::WHITE);
    }

    fn draw_new_avatar(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, first: usize) {
        self.text_box(p, cv, [231.98, 70.0, 816.0, 104.0], CHOOSE_START, 26.0, TEXT);
        let n = self.data.presets.len();
        if n == 0 {
            return;
        }
        // Back to front: the outer pair, then inwards, the centre last.
        let focus_preset = self.hits.len();
        let order = [0usize, 6, 1, 5, 2, 4, 3];
        let mut slots: Vec<(usize, usize, [f32; 4])> = Vec::new();
        for s in 0..7 {
            if s >= n {
                break;
            }
            let k = (first + s + n - 1) % n;
            let (x, y) = START[s];
            slots.push((s, k, [x, y, 207.0, 318.76]));
        }
        // Hit order follows the screen left to right; drawing follows `order`.
        let mut sel_slot = None;
        for &(s, k, r) in &slots {
            if (1..=5).contains(&s) {
                if self.hit(r, Act::Preset(k), true) {
                    sel_slot = Some(s);
                }
            }
        }
        let _ = focus_preset;
        // The beam's timeline restarts whenever the focus moves to another avatar.
        let sel_now = sel_slot.unwrap_or(usize::MAX);
        if self.beam.0 != sel_now {
            self.beam = (sel_now, self.time);
        }
        let frames = ((self.time - self.beam.1) * 30.0) as f32;
        for &s in &order {
            let Some(&(_, k, r)) = slots.iter().find(|x| x.0 == s) else { continue };
            let sel = sel_slot == Some(s);
            let edge = s == 0 || s == 6;
            let female = edit::female(&self.data.presets[k]);
            if sel {
                self.draw_beam(ctx, p, cv, r, female, frames);
            }
            let shot = self.preset_shot(k);
            if let Some(id) = self.want_thumb(shot) {
                p.image(id, cv.rr(r), FULL_UV, Color32::from_white_alpha(if edge { 110 } else { 255 }));
            }
        }
        let prev = [96.05, 350.0, 57.0 * 0.8, 54.0 * 0.8];
        let next = [1124.25, 350.0, 57.0 * 0.8, 54.0 * 0.8];
        self.hits.push((prev, Act::Scroll(-1), false));
        self.hits.push((next, Act::Scroll(1), false));
        if let Some(id) = self.image(ctx, "page_turn_handle_radon_right.png") {
            p.image(id, cv.rr(next), FULL_UV, Color32::WHITE);
            p.image(id, cv.rr(prev), FLIP_UV, Color32::WHITE);
        }
    }

    /// EditorSkin's AvatarSelectButton(Female) visual in its focus state, `f` frames (30 a second) after the
    /// avatar took the focus: the beam (256 x 508, scaled 1.2 tall from 263.5 above the visual and pulsing in
    /// width around its middle) fades in over frames 1-10, then eight star sparks rise and stretch inside it on
    /// a loop from frame 30 to 270. The visual blends additively (BlendMode 5); the female one at 0.8 opacity.
    fn draw_beam(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, r: [f32; 4], female: bool, f: f32) {
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t.clamp(0.0, 1.0);
        let opacity = if f < 1.0 { 0.0 } else { lerp(0.0, 1.0, (f - 1.0) / 9.0) };
        let sx = if f < 10.0 {
            lerp(0.0, 0.6, (f - 1.0) / 9.0)
        } else if f < 20.0 {
            lerp(0.6, 0.8, (f - 10.0) / 10.0)
        } else if f < 30.0 {
            lerp(0.8, 0.75, (f - 20.0) / 10.0)
        } else {
            let g = (f - 30.0) % 60.0;
            if g < 30.0 { lerp(0.75, 0.7, g / 30.0) } else { lerp(0.7, 0.75, (g - 30.0) / 30.0) }
        };
        let visual = if female { 0.8 } else { 1.0 };
        let (ox, oy) = (r[0], r[1] - 22.5);
        let add = |a: f32| {
            let v = (255.0 * a.clamp(0.0, 1.0)) as u8;
            Color32::from_rgba_premultiplied(v, v, v, 0)
        };
        let cx = ox - 27.2 + 128.0;
        let beam = [cx - 128.0 * sx, oy - 263.5, 256.0 * sx, 508.0 * 1.2];
        if let Some(id) = self.image(ctx, if female { "avatar_selection_beam_female.png" } else { "avatar_selection_beam.png" }) {
            p.image(id, cv.rr(beam), FULL_UV, add(opacity * visual));
        }
        // Sparks: (start frame, end frame, x, start y, end y, opacity), from the visual's timelines.
        const SPARKS: [(f32, f32, f32, f32, f32, f32); 9] = [
            (30.0, 80.0, 115.0, -25.0, -200.0, 0.6),
            (172.0, 270.0, 115.0, -25.0, -150.0, 0.7),
            (56.0, 106.0, 75.0, -120.0, -259.0, 0.6),
            (104.0, 170.0, 97.0, -100.0, -275.0, 0.6),
            (220.0, 270.0, 99.0, -93.0, -258.0, 0.6),
            (45.0, 120.0, 60.0, -50.0, -241.0, 0.6),
            (80.0, 195.0, 72.0, -130.0, -279.0, 0.6),
            (174.0, 224.0, 105.0, -100.0, -250.0, 0.6),
            (196.0, 259.0, 80.0, -106.0, -274.5, 0.6),
        ];
        let lf = if f < 270.0 { f } else { 30.0 + (f - 30.0) % 240.0 };
        if let Some(star) = self.image(ctx, "bg_star.png") {
            for &(f0, f1, x, y0, y1, op) in &SPARKS {
                if lf < f0 || lf > f1 {
                    continue;
                }
                let t = (lf - f0) / (f1 - f0);
                let (w, h) = (32.0 * 0.7, 32.0 * lerp(0.7, 5.0, t));
                let (px, py) = (ox + x + 16.0, oy + lerp(y0, y1, t) + 16.0);
                p.image(star, cv.r(px - w / 2.0, py - h / 2.0, w, h), FULL_UV, add(lerp(op, 0.0, t) * visual));
            }
        }
    }

    /// The controller legend along the bottom (EditorMain's button row).
    fn draw_legend(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) -> ([f32; 4], [f32; 4]) {
        let y = 688.0;
        let mut x = 200.0;
        let mut button = |app: &mut App, glyph: &str, colour: Option<Color32>, label: &str, act: Option<Act>| -> [f32; 4] {
            let r0 = x;
            match colour {
                Some(c) => {
                    let ctr = cv.p(x + 15.0, y);
                    p.circle_filled(ctr, 15.0 * cv.k, c);
                    p.text(ctr, Align2::CENTER_CENTER, glyph, FontId::new(18.0 * cv.k, FontFamily::Name("bold".into())), Color32::WHITE);
                    x += 36.0;
                }
                None => {
                    if let Some(id) = app.image(ctx, glyph) {
                        let size = app.images.get(glyph).and_then(|t| t.as_ref()).map(|t| t.size_vec2()).unwrap_or(Vec2::new(65.0, 65.0));
                        let k = 38.0 / size.y;
                        p.image(id, cv.r(x, y - 19.0, size.x * k, 38.0), FULL_UV, Color32::WHITE);
                        x += size.x * k + 4.0;
                    }
                }
            }
            app.text(p, cv, [x, y], label, 18.0, Align2::LEFT_CENTER, TEXT);
            let f = FontId::new(18.0 * cv.k, FontFamily::Proportional);
            x += p.layout_no_wrap(label.to_string(), f, TEXT).size().x / cv.k + 34.0;
            let r = [r0, y - 20.0, x - r0 - 24.0, 40.0];
            if let Some(a) = act {
                app.hits.push((r, a, false));
            }
            r
        };
        let new_avatar = matches!(self.stack.last(), Some(Screen::NewAvatar { .. }));
        let select = self.data.s(214).to_string();
        let back = self.data.s(9).to_string();
        button(self, "A", Some(Color32::from_rgb(96, 172, 46)), &select, None);
        if !(new_avatar && !self.have_avatar) && (self.stack.len() > 1 || self.dialog.is_some()) {
            button(self, "B", Some(Color32::from_rgb(206, 44, 38)), &back, Some(Act::Back));
        }
        if new_avatar {
            return ([0.0; 4], [0.0; 4]);
        }
        button(self, "legend_LB.png", None, EMOTE, Some(Act::Emote));
        let lt = button(self, "legend_LT.png", None, ROTATE_LEFT, None);
        let rt = button(self, "legend_RT.png", None, ROTATE_RIGHT, None);
        (lt, rt)
    }

    fn draw_dialog(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) {
        p.rect_filled(cv.r(0.0, 0.0, W, H), 0.0, Color32::from_black_alpha(120));
        let panel = [340.0, 210.0, 600.0, 300.0];
        p.rect_filled(cv.rr(panel), 8.0 * cv.k, Color32::from_rgba_unmultiplied(24, 24, 24, 235));
        let (msg, yes, no) = match &self.dialog {
            Some(Dialog::NewAvatar(_)) => (self.data.s(14).to_string(), Some(self.data.s(12).to_string()), self.data.s(10).to_string()),
            Some(Dialog::Message(m)) => (m.clone(), None, self.data.s(194).to_string()),
            None => return,
        };
        self.text_box(p, cv, [370.0, 235.0, 540.0, 120.0], &msg, 21.0, TEXT);
        let mut buttons: Vec<(String, Act, &str, &str)> = Vec::new();
        if let Some(y) = yes {
            buttons.push((y, Act::Yes, "option_dialog_yes_selected.png", "option_dialog_yes_unselected.png"));
        }
        buttons.push((no, Act::No, "option_dialog_no_selected.png", "option_dialog_no_unselected.png"));
        let n = buttons.len() as f32;
        for (k, (label, act, on, off)) in buttons.into_iter().enumerate() {
            let cx = 640.0 + (k as f32 - (n - 1.0) / 2.0) * 220.0;
            let r = [cx - 48.0, 340.0, 96.0, 96.0];
            let sel = self.hit(r, act, true);
            self.img(ctx, p, cv, if sel { on } else { off }, r, Color32::WHITE);
            self.text(p, cv, [cx, 446.0], &label, 18.0, Align2::CENTER_TOP, TEXT);
        }
    }

    fn nav(&mut self, dir: Vec2) {
        let centre = |r: [f32; 4]| Pos2::new(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let Some(cur) = self.hits.get(self.focus).filter(|h| h.2).map(|h| centre(h.0)) else {
            if let Some(i) = self.hits.iter().position(|h| h.2) {
                self.focus = i;
            }
            return;
        };
        let mut best: Option<(usize, f32)> = None;
        for (i, h) in self.hits.iter().enumerate() {
            if !h.2 || i == self.focus {
                continue;
            }
            let d = centre(h.0) - cur;
            let along = d.dot(dir);
            if along < 4.0 {
                continue;
            }
            let perp = (d - dir * along).length();
            let score = along + 2.5 * perp;
            if best.map(|b| score < b.1).unwrap_or(true) {
                best = Some((i, score));
            }
        }
        match best {
            Some((i, _)) => self.focus = i,
            None if dir.x != 0.0 => {
                let paged = matches!(self.stack.last(), Some(Screen::Items { .. } | Screen::Variants { .. } | Screen::Colours { .. }));
                if paged {
                    self.act(Act::Page(dir.x.signum() as i32));
                } else if let Some(Screen::NewAvatar { .. }) = self.stack.last() {
                    self.act(Act::Scroll(dir.x.signum() as i32));
                }
            }
            None => {}
        }
    }

    fn input(&mut self, ctx: &egui::Context, cv: Canvas, dt: f32, lt: [f32; 4], rt: [f32; 4]) {
        let (hover, pressed, released, down, delta, wheel, keys) = ctx.input(|i| {
            let k = |key: Key| i.key_pressed(key);
            let keys = [
                k(Key::ArrowLeft) || k(Key::A),
                k(Key::ArrowRight) || k(Key::D),
                k(Key::ArrowUp) || k(Key::W),
                k(Key::ArrowDown) || k(Key::S),
                k(Key::Enter) || k(Key::Space),
                k(Key::Escape) || k(Key::Backspace),
                k(Key::Tab),
                k(Key::PageUp),
                k(Key::PageDown),
                i.key_down(Key::Q),
                i.key_down(Key::E),
            ];
            (
                i.pointer.hover_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.primary_down(),
                i.pointer.delta(),
                i.smooth_scroll_delta.y,
                keys,
            )
        });
        let [mut left, mut right, mut up, mut dn, mut enter, mut esc, mut tab, pgup, pgdn, q, e] = keys;

        // Controller: the D-pad or left stick moves (repeating while held), A selects, B goes back, LB plays
        // an emote, the triggers or the right stick turn the avatar.
        let now = self.time;
        let pad = match self.pad_fake.pop_front() {
            Some(s) => s,
            None => self.pad.poll().unwrap_or_default(),
        };
        let edge = pad.buttons & !self.pad_prev;
        self.pad_prev = pad.buttons;
        enter |= edge & pad::A != 0;
        esc |= edge & pad::B != 0;
        tab |= edge & pad::LB != 0;
        let held = if pad.buttons & pad::DPAD_LEFT != 0 || pad.lx < -0.5 {
            Some(0)
        } else if pad.buttons & pad::DPAD_RIGHT != 0 || pad.lx > 0.5 {
            Some(1)
        } else if pad.buttons & pad::DPAD_UP != 0 || pad.ly > 0.5 {
            Some(2)
        } else if pad.buttons & pad::DPAD_DOWN != 0 || pad.ly < -0.5 {
            Some(3)
        } else {
            None
        };
        let fire = match (held, self.pad_dir) {
            (Some(d), Some((p, _))) if d != p => {
                self.pad_dir = Some((d, now + 0.4));
                Some(d)
            }
            (Some(d), None) => {
                self.pad_dir = Some((d, now + 0.4));
                Some(d)
            }
            (Some(d), Some((_, at))) if now >= at => {
                self.pad_dir = Some((d, now + 0.12));
                Some(d)
            }
            (None, _) => {
                self.pad_dir = None;
                None
            }
            _ => None,
        };
        match fire {
            Some(0) => left = true,
            Some(1) => right = true,
            Some(2) => up = true,
            Some(3) => dn = true,
            _ => {}
        }
        self.yaw += (pad.rt - pad.lt + pad.rx) * 150.0 * dt;
        if pad.buttons != 0 || held.is_some() {
            // The controller takes over from the mouse until the mouse moves again.
            self.ptr_last = ctx.input(|i| i.pointer.hover_pos()).map(|h| cv.back(h));
        }

        // Mouse: hovering focuses, a press and release on the same button selects, dragging elsewhere turns
        // the avatar, the wheel turns pages.
        let hv = hover.map(|h| cv.back(h));
        let moved = hv != self.ptr_last;
        self.ptr_last = hv;
        if let (Some(h), true) = (hv, moved) {
            if let Some(i) = self.hits.iter().position(|x| x.2 && inside(x.0, h)) {
                self.focus = i;
            }
        }
        let hit_at = |p: Pos2, hits: &[([f32; 4], Act, bool)]| hits.iter().rev().find(|x| inside(x.0, p)).map(|x| x.1);
        if pressed {
            self.press_at = hv;
        }
        if released {
            if let (Some(a0), Some(h)) = (self.press_at.take(), hv) {
                if let Some(a) = hit_at(a0, &self.hits) {
                    if hit_at(h, &self.hits) == Some(a) {
                        self.act(a);
                        return;
                    }
                }
            }
        }
        if down && self.dialog.is_none() {
            if let (Some(o), Some(h)) = (self.press_at, hv) {
                match hit_at(o, &self.hits) {
                    // Dragging along the body size rails moves the clasp.
                    Some(Act::Step(axis, _)) => {
                        if let Some(a) = self.hits.iter().find(|x| matches!(x.1, Act::Step(ax, _) if ax == axis) && inside_band(x.0, h, axis)).map(|x| x.1) {
                            self.act(a);
                        }
                    }
                    None if inside(lt, o) => self.yaw -= 120.0 * dt,
                    None if inside(rt, o) => self.yaw += 120.0 * dt,
                    None => self.yaw += delta.x / cv.k * 0.5,
                    _ => {}
                }
            }
        }
        self.wheel += wheel;
        if self.wheel.abs() >= 40.0 {
            let d = if self.wheel > 0.0 { -1 } else { 1 };
            self.wheel = 0.0;
            if let Some(Screen::NewAvatar { .. }) = self.stack.last() {
                self.act(Act::Scroll(d));
            } else {
                self.act(Act::Page(d));
            }
        }

        if q {
            self.yaw -= 120.0 * dt;
        }
        if e {
            self.yaw += 120.0 * dt;
        }
        if esc {
            self.back();
            return;
        }
        if tab && self.dialog.is_none() {
            self.emote();
        }
        if pgup {
            self.act(Act::Page(-1));
        }
        if pgdn {
            self.act(Act::Page(1));
        }
        for (pressed, d) in [(left, Vec2::new(-1.0, 0.0)), (right, Vec2::new(1.0, 0.0)), (up, Vec2::new(0.0, -1.0)), (dn, Vec2::new(0.0, 1.0))] {
            if pressed {
                if let Some(Screen::BodySize { .. }) = self.stack.last() {
                    self.size_key(d);
                } else {
                    self.nav(d);
                }
            }
        }
        if enter {
            if let Some(&(_, a, true)) = self.hits.get(self.focus) {
                self.act(a);
            }
        }
    }

    /// Arrow keys on the body size screen step width (left, right) and height (up, down).
    fn size_key(&mut self, d: Vec2) {
        let (w, h) = edit::size(&self.m);
        let (axis, v, dir) = if d.x != 0.0 { (0, w, d.x) } else { (1, h, -d.y) };
        let steps = &self.data.steps[axis];
        let cur = steps.iter().enumerate().min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs())).map(|x| x.0).unwrap_or(0);
        let next = (cur as i32 + dir as i32).clamp(0, steps.len() as i32 - 1) as usize;
        self.act(Act::Step(axis, next));
    }
}

/// Whether `p` is level with a rail step along its axis (so a drag can leave the rail sideways).
fn inside_band(r: [f32; 4], p: Pos2, axis: usize) -> bool {
    if axis == 0 {
        p.x >= r[0] && p.x < r[0] + r[2]
    } else {
        p.y >= r[1] && p.y < r[1] + r[3]
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(ev) = self.inject.pop_front() {
            raw.events.extend(ev);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let dt = ((now - self.time) as f32).clamp(0.0, 0.1);
        self.time = now;
        self.receive(&ctx);
        self.animate(dt);
        self.update_cam(dt);
        if self.gpu.is_none() {
            self.request_frame(ctx.pixels_per_point());
        }
        let win = ui.max_rect();
        let k = (win.width() / W).min(win.height() / H);
        let cv = Canvas { o: win.center() - Vec2::new(W * k / 2.0, H * k / 2.0), k };
        self.cv_last = cv;
        let p = ui.painter().clone();
        p.rect_filled(win, 0.0, Color32::from_rgb(110, 170, 60));
        if let Some(bg) = self.image(&ctx, "background.jpg") {
            let kk = (win.width() / W).max(win.height() / H);
            p.image(bg, Rect::from_center_size(win.center(), Vec2::new(W * kk, H * kk)), FULL_UV, Color32::WHITE);
        }
        self.hits.clear();
        self.draw_avatar(&ctx, &p, cv);
        match self.stack.last().cloned() {
            Some(Screen::Menu { menu }) => self.draw_menu(&ctx, &p, cv, menu),
            Some(s @ (Screen::Items { .. } | Screen::Variants { .. } | Screen::Colours { .. })) => self.draw_items(&ctx, &p, cv, &s),
            Some(Screen::BodySize { .. }) => self.draw_body_size(&ctx, &p, cv),
            Some(Screen::NewAvatar { first }) => self.draw_new_avatar(&ctx, &p, cv, first),
            None => {}
        }
        let (lt, rt) = self.draw_legend(&ctx, &p, cv);
        if self.dialog.is_some() {
            self.hits.clear();
            self.draw_dialog(&ctx, &p, cv);
        }
        if self.focus >= self.hits.len() {
            self.focus = self.hits.iter().position(|h| h.2).unwrap_or(0);
        }
        self.input(&ctx, cv, dt, lt, rt);
        self.tour(&ctx, now);
        if self.exit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

// ---------------------------------------------------------------------------------------------------------
// A scripted walk through the screens, saving a screenshot of each (avedit --tour <dir>).

struct Tour {
    dir: std::path::PathBuf,
    step: usize,
    since: f64,
    shot: Arc<std::sync::Mutex<Option<Arc<egui::ColorImage>>>>,
    frames: u32,
    asked: bool,
}

type Step = (&'static str, fn(&mut App));

const TOUR: &[Step] = &[
    ("01_choose_new_avatar", |_| {}),
    // Input, through egui's own event path: keys move the focus two to the right, Enter takes that avatar,
    // a mouse click opens My Features, the controller moves down a row and A opens that tile, B goes back.
    ("02_keys_right_twice", |a| a.inject_keys(&[Key::ArrowRight, Key::ArrowRight])),
    ("03_enter_takes_it", |a| a.inject_keys(&[Key::Enter])),
    ("03b_click_my_features", |a| a.inject_click(192.76 + 0.88 * (280.0 + 85.0), 67.0 + 0.88 * (66.77 + 126.0))),
    ("03c_pad_down_a", |a| a.inject_pad(&[pad::DPAD_DOWN, pad::A])),
    ("03d_pad_b", |a| a.inject_pad(&[pad::B])),
    ("04_hairstyles", |a| a.open(Go::Items(&HAIR))),
    ("05_hair_colours", |a| {
        a.back();
        a.open(Go::Items(&HAIR));
        let n = a.stack.last().map(|s| a.cells(s)).unwrap_or_default();
        let first_tone = n.iter().position(|c| matches!(c, Cell::Tone(..))).unwrap_or(0);
        let per = a.stack.last().map(|s| a.per_page(s)).unwrap_or(6);
        a.set_page(first_tone / per);
    }),
    ("06_eyes", |a| {
        a.back();
        a.open(Go::Items(&EYES));
    }),
    ("07_nose", |a| {
        a.back();
        a.open(Go::Items(&NOSE));
    }),
    ("08_skin_colour", |a| {
        a.back();
        a.open(Go::Colour(0, 140));
    }),
    ("09_body_size", |a| {
        a.back();
        a.open(Go::BodySize);
        a.act(Act::Step(0, 4));
        a.act(Act::Step(1, 0));
    }),
    ("10_my_style", |a| {
        a.act(Act::Accept);
        a.back();
        a.open(Go::Menu(&STYLE));
    }),
    ("11_tops", |a| a.open(Go::Items(&TOPS))),
    ("12_top_colours", |a| {
        let body = edit::body(&a.m);
        let pick = a.data.items(is_top, body).into_iter().find(|&i| avatar::palettes(&a.data.toc, i).len() > 1);
        if let Some(i) = pick {
            a.cell(Cell::Item(i));
            a.cell(Cell::Item(i));
            a.act(Act::Cell(Cell::Variant(i, 2)));
        }
    }),
    ("13_headwear", |a| {
        a.back();
        a.back();
        a.open(Go::Items(&HEADWEAR));
        let body = edit::body(&a.m);
        if let Some(&i) = a.data.items(is_headwear, body).get(4) {
            a.cell(Cell::Item(i));
        }
    }),
    ("14_new_avatar_dialog", |a| {
        a.back();
        a.back();
        a.open(Go::NewAvatar);
        a.act(Act::Preset(3));
    }),
];

impl App {
    fn inject_keys(&mut self, keys: &[Key]) {
        for &key in keys {
            for pressed in [true, false] {
                self.inject.push_back(vec![egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
            }
        }
    }

    /// A left click at a canvas position: move there, press, release, each on its own frame.
    fn inject_click(&mut self, x: f32, y: f32) {
        let p = self.cv_last.p(x, y);
        self.inject.push_back(vec![egui::Event::PointerMoved(p)]);
        for pressed in [true, false] {
            self.inject.push_back(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
        }
    }

    /// Controller buttons pressed one after another, each held a frame then let go.
    fn inject_pad(&mut self, buttons: &[u16]) {
        for &b in buttons {
            self.pad_fake.push_back(pad::State { buttons: b, ..Default::default() });
            self.pad_fake.push_back(pad::State::default());
        }
    }

    /// Runs the tour: each step, then 2.5 s for renders and previews, then a screenshot.
    fn tour(&mut self, ctx: &egui::Context, now: f64) {
        let Some(t) = &mut self.tour else { return };
        if t.since < 0.0 {
            t.since = now;
            if let Some((_, f)) = TOUR.get(t.step) {
                let f = *f;
                f(self);
            }
            return;
        }
        let Some(t) = &mut self.tour else { return };
        t.frames += 1;
        if !t.asked && now - t.since > 2.5 {
            t.asked = true;
            let slot = t.shot.clone();
            let c2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                *slot.lock().unwrap() = Some(img);
                c2.request_repaint();
            });
            return;
        }
        let img = t.shot.lock().unwrap().take();
        if let Some(img) = img {
            let name = TOUR.get(t.step).map(|s| s.0).unwrap_or("x");
            let [w, h] = img.size;
            let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            let path = t.dir.join(format!("{name}.png"));
            let _ = std::fs::write(&path, avatar_re::png::rgba(w, h, &rgba));
            println!("{}  {:.0} fps", path.display(), t.frames as f64 / (now - t.since));
            t.frames = 0;
            t.step += 1;
            t.since = -1.0;
            t.asked = false;
            if t.step >= TOUR.len() {
                self.exit = true;
            }
        }
    }
}

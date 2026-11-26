//! The editor's screens, laid out from its own scenes on their 1280 x 720 canvas (AvatarEditor.xex MEDIA:
//! EditorMain, GridMain, Grid2x3, HeightAndWidth, EditorStart, EditorSkin), drawn with its own art and strings.
//!
//! The menu tree follows the node list the editor builds at 0x920edea8 (string ids, item slots and the
//! colour each item page offers); which node sits under which is my reconstruction, since the editor wires
//! them in its node classes. Item previews and the avatar are rendered by `shade`, with lights of my choosing.

use crate::editor::data::{blend, Clip, Data, Pose};
use crate::editor::edit;
use crate::editor::pad;
use crate::editor::work::{self, Builder, Framing, Renderer, Shot, Shots, Size};
use crate::{avatar, shade};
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
    /// Props (0x1c) and My Outfits (0x1f): the editor first checks there is something to show (0x920ef518).
    Props,
    Outfits,
    /// Awards (0x10): the earned awards, or with none only the first-visit introduction (0x920ef518).
    Awards,
    /// Avatar Store and Gamer Picture: without an Xbox Live profile both stop with error 0xe, "This feature is
    /// only available with an Xbox Live profile." (0x920e2d38, 0x920e24e8; table 0x92006cd8).
    Live,
}

pub struct Tile {
    pub label: u16,
    /// The picture's base name: the button shows <icon>_unselected.png and, focused, <icon>_selected.png (the
    /// names FUN_920dc690 makes; most menu pictures only exist as _selected).
    pub icon: &'static str,
    pub go: Go,
    /// The female avatar's own label, picture and target where the menu swaps the entry.
    pub female: Option<(u16, &'static str, Go)>,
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
    /// The examine animation slot a choice here may leave for the way back (0x920dbe00 on the page's component
    /// mask: top and bottoms together 15 closet_spin, headwear / glasses / earrings 14 headgear, top / gloves /
    /// wristwear / rings 13 upper body, bottoms 12 lower body, shoes 11; Dress Up's mask as top and bottoms is
    /// my reading).
    pub clip: Option<usize>,
    pub framing: Framing,
    /// Previews show the head too.
    pub with_head: bool,
}

/// The examine slot for an item's own category (a colour variant page keeps its item's).
fn examine_slot(f: u32) -> Option<usize> {
    [
        &DRESS_UP, &TOPS, &BOTTOMS, &SHOES, &HEADWEAR, &GLASSES, &GLOVES, &WRIST, &EARRINGS, &RINGS,
    ]
    .iter()
    .find(|c| (c.pred)(f))
    .and_then(|c| c.clip)
}

/// A side page's component mask and kind (the category table 0x92006310, +0x18; the pages are screens 0x21 to
/// 0x23, the only ones 0x920bfd68 builds the side class for).
fn side_of(cat: &'static Cat) -> Option<(u32, u32)> {
    if std::ptr::eq(cat, &EARRINGS) {
        Some((0x400, 2))
    } else if std::ptr::eq(cat, &WRIST) {
        Some((0x200, 2))
    } else if std::ptr::eq(cat, &RINGS) {
        Some((0x800, 1))
    } else {
        None
    }
}

fn cat_of(f: u32) -> u32 {
    crate::editor::data::category(f)
}
fn is_hair(f: u32) -> bool {
    cat_of(f) == 0xc
}
fn is_eyes(f: u32) -> bool {
    cat_of(f) == 0x7
}
fn is_eyebrows(f: u32) -> bool {
    cat_of(f) == 0x8
}
fn is_mouth(f: u32) -> bool {
    cat_of(f) == 0x6
}
fn is_facial_hair(f: u32) -> bool {
    cat_of(f) == 0x9
}
fn is_features(f: u32) -> bool {
    cat_of(f) == 0xb
}
fn is_nose(f: u32) -> bool {
    cat_of(f) == 0x4
}
fn is_chin(f: u32) -> bool {
    cat_of(f) == 0x3
}
fn is_ears(f: u32) -> bool {
    cat_of(f) == 0x5
}
fn is_top(f: u32) -> bool {
    cat_of(f) == 0xd
}
fn is_bottoms(f: u32) -> bool {
    cat_of(f) == 0xe
}
fn is_shoes(f: u32) -> bool {
    cat_of(f) == 0xf
}
fn is_headwear(f: u32) -> bool {
    cat_of(f) == 0x10
}
fn is_glasses(f: u32) -> bool {
    cat_of(f) == 0x12
}
fn is_gloves(f: u32) -> bool {
    cat_of(f) == 0x11
}
fn is_wrist(f: u32) -> bool {
    cat_of(f) == 0x13
}
fn is_earrings(f: u32) -> bool {
    cat_of(f) == 0x14
}
fn is_rings(f: u32) -> bool {
    cat_of(f) == 0x15
}
fn is_prop(f: u32) -> bool {
    cat_of(f) == 0x16
}
fn is_outfit(f: u32) -> bool {
    cat_of(f) == 0x17
}

const FACE_EYES: Framing = Framing::Head {
    yaw: 0.0,
    y0: 0.27,
    y1: 0.6,
    dx: 0.0,
    dz: 0.0,
};
const FACE_MOUTH: Framing = Framing::Head {
    yaw: 0.0,
    y0: 0.0,
    y1: 0.36,
    dx: 0.0,
    dz: 0.0,
};
const FACE_BEARD: Framing = Framing::Head {
    yaw: 20.0,
    y0: -0.06,
    y1: 0.5,
    dx: 0.0,
    dz: 0.0,
};
const FACE_ALL: Framing = Framing::Head {
    yaw: 15.0,
    y0: 0.12,
    y1: 1.02,
    dx: 0.0,
    dz: 0.0,
};
const ITEM: Framing = Framing::Fit { yaw: 20.0 };
/// Pairs (shoes, gloves, earrings) from the side, so the two overlap.
const SIDE: Framing = Framing::Fit { yaw: 75.0 };

macro_rules! cat {
    ($title:expr, $what:expr, $pred:expr, $tone:expr, $remove:expr, $zoom:expr, $clip:expr, $framing:expr, $head:expr) => {
        Cat {
            title: $title,
            what: $what,
            pred: $pred,
            tone: $tone,
            remove: $remove,
            zoom: $zoom,
            clip: $clip,
            framing: $framing,
            with_head: $head,
        }
    };
}

static HAIR: Cat = cat!(
    165,
    What::Worn,
    is_hair,
    Some((1, 136)),
    None,
    true,
    None,
    Framing::Head {
        yaw: 30.0,
        y0: 0.05,
        y1: 1.3,
        dx: 0.0,
        dz: 0.0
    },
    true
);
static EYES: Cat = cat!(148, What::Face(1), is_eyes, Some((3, 134)), None, true, None, FACE_EYES, true);
static EYEBROWS: Cat = cat!(146, What::Face(2), is_eyebrows, Some((4, 130)), None, true, None, FACE_EYES, true);
static MOUTH: Cat = cat!(169, What::Face(0), is_mouth, Some((2, 138)), None, true, None, FACE_MOUTH, true);
static CHIN: Cat = cat!(152, What::Shape(0), is_chin, None, None, true, None, FACE_ALL, true);
static NOSE: Cat = cat!(
    172,
    What::Shape(1),
    is_nose,
    None,
    None,
    true,
    None,
    Framing::Head {
        yaw: 40.0,
        y0: 0.12,
        y1: 0.55,
        dx: 0.0,
        dz: 0.3
    },
    true
);
static EARS: Cat = cat!(
    144,
    What::Shape(2),
    is_ears,
    None,
    None,
    true,
    None,
    Framing::Head {
        yaw: 80.0,
        y0: 0.15,
        y1: 0.6,
        dx: -0.5,
        dz: -0.05
    },
    true
);
static FACIAL_HAIR: Cat = cat!(
    157,
    What::Face(3),
    is_facial_hair,
    Some((6, 125)),
    Some((204, "remove_facial_hair_selected.png", "")),
    true,
    None,
    FACE_BEARD,
    true
);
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
static TOPS: Cat = cat!(188, What::Worn, is_top, None, None, false, Some(13), ITEM, false);
static BOTTOMS: Cat = cat!(119, What::Worn, is_bottoms, None, None, false, Some(12), ITEM, false);
static SHOES: Cat = cat!(185, What::Worn, is_shoes, None, None, false, Some(11), SIDE, false);
static HEADWEAR: Cat = cat!(
    167,
    What::Worn,
    is_headwear,
    None,
    Some((211, "remove_hat_selected.png", "remove_hat_female_selected.png")),
    false,
    Some(14),
    Framing::Head {
        yaw: 25.0,
        y0: 0.1,
        y1: 1.4,
        dx: 0.0,
        dz: 0.0
    },
    true
);
static GLASSES: Cat = cat!(
    109,
    What::Worn,
    is_glasses,
    None,
    Some((209, "remove_glasses_selected.png", "")),
    false,
    Some(14),
    Framing::Head {
        yaw: 25.0,
        y0: 0.12,
        y1: 0.85,
        dx: 0.0,
        dz: 0.0
    },
    true
);
static GLOVES: Cat = cat!(
    111,
    What::Worn,
    is_gloves,
    None,
    Some((210, "remove_gloves_selected.png", "")),
    false,
    Some(13),
    SIDE,
    false
);
static WRIST: Cat = cat!(
    114,
    What::Worn,
    is_wrist,
    None,
    Some((213, "remove_watch_selected.png", "")),
    false,
    Some(13),
    ITEM,
    false
);
static EARRINGS: Cat = cat!(
    107,
    What::Worn,
    is_earrings,
    None,
    Some((206, "remove_earring_selected.png", "")),
    false,
    Some(14),
    Framing::Head {
        yaw: 0.0,
        y0: -0.15,
        y1: 0.75,
        dx: 0.0,
        dz: 0.0
    },
    true
);
static RINGS: Cat = cat!(
    113,
    What::Worn,
    is_rings,
    None,
    Some((212, "remove_ring_selected.png", "")),
    false,
    Some(13),
    ITEM,
    false
);
static DRESS_UP: Cat = cat!(141, What::Worn, is_outfit, None, None, false, Some(15), ITEM, false);
static PROPS: Cat = cat!(
    121,
    What::Worn,
    is_prop,
    None,
    Some((205, "remove_carry_selected.png", "")),
    false,
    None,
    ITEM,
    false
);

macro_rules! tile {
    ($label:expr, $icon:expr, $go:expr) => {
        Tile {
            label: $label,
            icon: $icon,
            go: $go,
            female: None,
        }
    };
    ($label:expr, $icon:expr, $go:expr, $fl:expr, $fi:expr, $fg:expr) => {
        Tile {
            label: $label,
            icon: $icon,
            go: $go,
            female: Some(($fl, $fi, $fg)),
        }
    };
}

// The menus as the editor builds them (node builders 0x920e8d98 My Features, 0x920e98c0 Face, 0x920e99d8 Mouth
// and Chin, 0x920e9b90 Eyes and Eyebrows, 0x920e9cb8 Color, 0x920e8748 My Style, 0x920e7fc8 Accessories): entry
// order is the getter's index order (grid position), labels and pictures are the entries' own, and the female
// swaps are the getters' gender checks (0x92327340 + 0x118).
static EYES_MENU: Menu = Menu {
    title: 149,
    tiles: &[tile!(151, "eyes", Go::Items(&EYES)), tile!(147, "eyebrows", Go::Items(&EYEBROWS))],
};
static MOUTH_MENU: Menu = Menu {
    title: 153,
    tiles: &[
        tile!(155, "faceshape", Go::Items(&CHIN)),
        tile!(170, "mouth_male", Go::Items(&MOUTH), 170, "mouth", Go::Items(&MOUTH)),
    ],
};
static FACE_MENU: Menu = Menu {
    title: 156,
    tiles: &[
        tile!(158, "facial_hair_male", Go::Items(&FACIAL_HAIR)),
        tile!(161, "facial_skin_male", Go::Items(&FEATURES_CAT)),
    ],
};
static COLOUR_MENU: Menu = Menu {
    title: 124,
    tiles: &[
        tile!(137, "colour_hair", Go::Colour(1, 136)),
        tile!(129, "colour_facial", Go::Colour(7, 128)),
        tile!(131, "colour_eyebrows", Go::Colour(4, 130)),
        tile!(139, "colour_mouth", Go::Colour(2, 138)),
        tile!(133, "colour_eye_shadow", Go::Colour(5, 132)),
        tile!(126, "colour_facial_hair_male", Go::Colour(6, 125)),
        tile!(135, "colour_eyes", Go::Colour(3, 134)),
        tile!(140, "colour_palette_skin", Go::Colour(0, 140)),
    ],
};
static FEATURES: Menu = Menu {
    title: 143,
    tiles: &[
        tile!(166, "hair", Go::Items(&HAIR)),
        tile!(150, "eye_and_eyebrow", Go::Menu(&EYES_MENU)),
        tile!(159, "facial", Go::Menu(&FACE_MENU), 161, "facial_female", Go::Items(&FEATURES_CAT)),
        tile!(118, "body", Go::BodySize, 118, "body_female", Go::BodySize),
        tile!(145, "ears", Go::Items(&EARS)),
        tile!(173, "nose", Go::Items(&NOSE)),
        tile!(154, "mouth_and_chin", Go::Menu(&MOUTH_MENU)),
        tile!(127, "colour_male", Go::Menu(&COLOUR_MENU), 127, "colour_female", Go::Menu(&COLOUR_MENU)),
    ],
};
static ACCESSORIES: Menu = Menu {
    title: 105,
    tiles: &[
        tile!(110, "glasses", Go::Items(&GLASSES)),
        tile!(114, "watch", Go::Items(&WRIST)),
        tile!(112, "gloves", Go::Items(&GLOVES), 112, "gloves_female", Go::Items(&GLOVES)),
        tile!(113, "ring", Go::Items(&RINGS)),
        tile!(108, "earring", Go::Items(&EARRINGS)),
    ],
};
static STYLE: Menu = Menu {
    title: 123,
    tiles: &[
        tile!(188, "tops", Go::Items(&TOPS), 188, "tops_female", Go::Items(&TOPS)),
        tile!(168, "hat", Go::Items(&HEADWEAR), 168, "hat_female", Go::Items(&HEADWEAR)),
        tile!(106, "access", Go::Menu(&ACCESSORIES)),
        tile!(122, "carry", Go::Props),
        tile!(120, "bottoms", Go::Items(&BOTTOMS), 120, "bottoms_female", Go::Items(&BOTTOMS)),
        tile!(185, "shoes", Go::Items(&SHOES)),
        tile!(142, "malecostume", Go::Items(&DRESS_UP), 142, "femalecostume", Go::Items(&DRESS_UP)),
        tile!(177, "loadoutfit", Go::Outfits, 177, "loadoutfit_female", Go::Outfits),
    ],
};
static ROOT: Menu = Menu {
    title: NONE,
    tiles: &[
        // The top menu (0x920ea1a8, getter 0x920ea150): My Features and My Style (male pictures for male
        // avatars), Avatar Store, Save and Exit; Awards, Gamer Picture, Choose New Avatar.
        tile!(164, "goto_creator_male", Go::Menu(&FEATURES), 164, "goto_creator", Go::Menu(&FEATURES)),
        tile!(163, "goto_closet_male", Go::Menu(&STYLE), 163, "goto_closet", Go::Menu(&STYLE)),
        tile!(183, "goto_marketplace", Go::Live),
        tile!(23, "goto_saveandexit", Go::SaveExit),
        tile!(116, "awardables", Go::Awards),
        tile!(186, "photobooth", Go::Live),
        tile!(12, "goto_startover", Go::NewAvatar),
    ],
};

/// Every item category, for the self test.
pub static CATS: &[&Cat] = &[
    &HAIR,
    &EYES,
    &EYEBROWS,
    &MOUTH,
    &CHIN,
    &NOSE,
    &EARS,
    &FACIAL_HAIR,
    &FEATURES_CAT,
    &TOPS,
    &BOTTOMS,
    &SHOES,
    &HEADWEAR,
    &GLASSES,
    &GLOVES,
    &WRIST,
    &EARRINGS,
    &RINGS,
    &PROPS,
    &DRESS_UP,
];

// ---------------------------------------------------------------------------------------------------------
// Layout helpers

/// Canvas (1280 x 720) to window, with the grid scene's transition transform: a slide `dx`, a scale `s` about
/// scnMain's centre (its perspective depth) and an opacity `a`.
#[derive(Clone, Copy)]
struct Canvas {
    o: Pos2,
    k: f32,
    dx: f32,
    s: f32,
    a: f32,
}

/// The face the editor's words are drawn in: the host's own family (the launcher's Segoe UI Semibold, the stand-in for the console's
/// face), else egui's Proportional.
static FACE: std::sync::OnceLock<FontFamily> = std::sync::OnceLock::new();

/// The host's face for the editor's words (the first call counts).
pub fn set_face(family: FontFamily) {
    let _ = FACE.set(family);
}

fn face() -> FontFamily {
    FACE.get().cloned().unwrap_or(FontFamily::Proportional)
}

/// scnMain's centre on the canvas: (192.76 + 0.88 * 1016.45 / 2, 67 + 0.88 * 720 / 2).
const MAIN_CX: f32 = 640.0;
const MAIN_CY: f32 = 383.8;

impl Canvas {
    fn new(o: Pos2, k: f32) -> Canvas {
        Canvas {
            o,
            k,
            dx: 0.0,
            s: 1.0,
            a: 1.0,
        }
    }
    fn p(&self, x: f32, y: f32) -> Pos2 {
        let (x, y) = ((x - MAIN_CX) * self.s + MAIN_CX + self.dx, (y - MAIN_CY) * self.s + MAIN_CY);
        Pos2::new(self.o.x + x * self.k, self.o.y + y * self.k)
    }
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), Vec2::new(w * self.k * self.s, h * self.k * self.s))
    }
    /// A glyph size authored in scnMain's units. XUI's PointSize is in points, drawn at 96 dpi, so a 24 point
    /// label is 32 pixels; and scnMain scales 0.88 onto the canvas (EditorMain's XuiPerspectiveScene), with a
    /// transition's own zoom multiplying it as it does the tiles.
    fn tp(&self, pt: f32) -> f32 {
        pt * (4.0 / 3.0) * 0.88 * self.s
    }
    /// A colour at the layer's opacity.
    fn t(&self, c: Color32) -> Color32 {
        if self.a >= 1.0 {
            c
        } else {
            c.gamma_multiply(self.a.max(0.0))
        }
    }
    fn rr(&self, r: [f32; 4]) -> Rect {
        self.r(r[0], r[1], r[2], r[3])
    }
    fn back(&self, p: Pos2) -> Pos2 {
        Pos2::new((p.x - self.o.x) / self.k, (p.y - self.o.y) / self.k)
    }
}

type M4 = [[f32; 4]; 4];

/// A 4x4 product, row vectors (v' = v a b).
fn mul4(a: &M4, b: &M4) -> M4 {
    let mut r = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}

/// An XUI element's transform to its parent, as 0x9217c230 builds it (row vectors): scale (z kept 1) about the
/// pivot, the rotation quaternion about the pivot (0x921b1cb0, XNA Math's XMMatrixRotationQuaternion), then the
/// position - T(-pivot) S R T(pivot) T(position).
fn xui_local(pos: [f32; 3], scale: [f32; 2], rot: [f32; 4], pivot: [f32; 3]) -> M4 {
    let [x, y, z, w] = rot;
    let r = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    let s = [scale[0], scale[1], 1.0];
    let mut m = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = s[i] * r[i][j];
        }
    }
    // The translation row: (-pivot) S R + pivot + position.
    for j in 0..3 {
        m[3][j] = (0..3).map(|i| -pivot[i] * m[i][j]).sum::<f32>() + pivot[j] + pos[j];
    }
    m[3][3] = 1.0;
    m
}

/// A point of an element's own plane (z 0) through a transform: x, y and z.
fn xui_point(m: &M4, q: [f32; 2]) -> [f32; 3] {
    [0, 1, 2].map(|j| q[0] * m[0][j] + q[1] * m[1][j] + m[3][j])
}

/// An XuiPerspectiveScene's own properties.
struct PerspScene {
    pos: [f32; 3],
    scale: [f32; 2],
    rot: [f32; 4],
    pivot: [f32; 3],
    size: [f32; 2],
    proj: f32,
}

/// EditorBG.xur's scnMirror (class AvatarMirrorParentSceneOverride): 506.667 x 634 at (80, 38.6501, 3000),
/// scale (3, 5.18182, 1), rotation (-0.018149, -0.086984, -0.01026, 0.995987), pivot (253.333, 317, 0),
/// ProjectionScale 1.5. Its x is where it slides in to (FUN_920ef788 keeps it, and x - 640 for out).
const MIRROR: PerspScene = PerspScene {
    pos: [80.0, 38.6501, 3000.0],
    scale: [3.0, 5.18182],
    rot: [-0.018149, -0.086984, -0.01026, 0.995987],
    pivot: [253.333, 317.0, 0.0],
    size: [506.667, 634.0],
    proj: 1.5,
};

/// scnMirrorStencil's x position in scnMirror, which FUN_920ef920 reads for the reflection's plane.
const STENCIL_X: f32 = -10.0;

/// The grid scenes sit in EditorMain's scnMain: at (192.76, 67), scaled 0.88.
fn main_r(x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    [192.76 + 0.88 * x, 67.0 + 0.88 * y, 0.88 * w, 0.88 * h]
}

const GRID_MAIN: [(f32, f32); 8] = [
    (280.0, 66.77),
    (455.0, 66.77),
    (630.0, 66.77),
    (805.0, 66.77),
    (280.0, 323.97),
    (455.0, 323.97),
    (630.0, 323.97),
    (805.0, 323.97),
];
const GRID_2X3: [(f32, f32); 6] = [(0.0, 0.0), (0.0, 120.0), (0.0, 240.0), (631.0, 0.0), (631.0, 120.0), (631.0, 240.0)];
/// Grid.xur's eight item buttons, slot 1 to 8: left and right in turn, four rows.
const GRID8: [(f32, f32); 8] = [
    (0.0, 0.0),
    (631.0, 0.0),
    (0.0, 120.0),
    (631.0, 120.0),
    (0.0, 240.0),
    (631.0, 240.0),
    (0.0, 360.0),
    (631.0, 360.0),
];
/// EditorSkin's AvatarHeightWidthButton: where its `marker` group sits at each body size step (the visual's
/// timeline, frames value0 to value4), in the button's own 310 x 131 units.
const MARKERS: [f32; 5] = [1.0, 68.0, 133.0, 200.0, 263.0];

/// Tutorial.xur's scnGrid is scaled 1.136 about its own centre (508, 360) of scnMain, which is where the
/// introductions' panel, picture and labels sit.
fn tutorial_r(x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    let s = 1.136;
    main_r(508.0 + (x - 508.0) * s, 360.0 + (y - 360.0) * s, w * s, h * s)
}

/// EditorStart's avatar positions, AvatarButton0 to 6 left to right; the outer two (AvatarDummyScrollButtonOverride)
/// show the neighbouring pages' avatars and never take the focus.
const START: [(f32, f32); 7] = [
    (25.0, 166.97),
    (203.48, 220.37),
    (369.99, 229.97),
    (536.5, 238.37),
    (703.01, 229.97),
    (869.52, 220.37),
    (1048.0, 166.97),
];

/// EditorStart's lineup (0x920f7158, which the scene's init 0x920b1fb8 runs on every visit): XAM's random avatars,
/// 50 male and 50 female (XamAvatarGetMetadataRandom with masks 1 and 2), dealt five to a page over twenty pages
/// by 0x920f70b0 from running counters - three men then two women on even pages, two then three on odd ones -
/// then each stripped of headwear, gloves, glasses, wristwear, earrings, rings and props (0x9213c668 with 0x1fc0).
/// The console also stamps +0x380 with the signed-in profile's XUID (0 with none, as here) and +0x388 with its
/// console ID (XeKeysGetConsoleID), which a PC does not have, so both stay 0. If XAM fails, the console fills the
/// pages with two built-in avatars (0x920c2818); the stock pack cannot fail (every required component has records
/// for both bodies), so that path is not copied and the lineup is left empty.
fn new_lineup(data: &Data) -> Vec<Vec<u8>> {
    let t = &data.toc;
    let mut rng = crate::random::os_random;
    let (Ok(men), Ok(women)) = (data.random.generate(t, 1, 50, &mut rng), data.random.generate(t, 2, 50, &mut rng)) else {
        return Vec::new();
    };
    let (mut m, mut f) = (0, 0);
    let mut out = Vec::with_capacity(100);
    for page in 0..20 {
        let n_men = if page % 2 == 0 { 3 } else { 2 };
        for s in 0..5 {
            let mut a = if s < n_men {
                m += 1;
                men[m - 1].clone()
            } else {
                f += 1;
                women[f - 1].clone()
            };
            edit::strip(&mut a, 0x1fc0);
            out.push(a);
        }
    }
    out
}

/// The start screen's floor points (FUN_920b1fb8, FUN_920ae950): AvatarButton1..5 and the two exits converted from
/// their elements' bottom centres; AvatarButton0 and 6 stand where AvatarButton5 and 1 cross back to (d50 = AB5 +
/// Turn_Right_Cross_To_Back's travel, d60 = AB1 + Turn_Left_Cross_To_Back's; widescreen, so not turned).
fn lineup_points(data: &Data) -> crate::editor::lineup::Points {
    let floor = |x: f32, y: f32| crate::editor::stage::canvas_to_floor(x + 207.0 / 2.0, y + 318.76, W / H);
    let mut home = [[0.0f32; 3]; 7];
    for b in 1..=5 {
        home[b] = floor(START[b].0, START[b].1);
    }
    let delta = |name: &str| data.clips.get(name).map(|c| crate::editor::lineup::root_delta(c)).unwrap_or([0.0; 3]);
    let (right, left) = (
        delta(crate::editor::lineup::CROSS_TO_BACK[1]),
        delta(crate::editor::lineup::CROSS_TO_BACK[0]),
    );
    home[0] = [home[5][0] + right[0], home[5][1], home[5][2] + right[2]];
    home[6] = [home[1][0] + left[0], home[1][1], home[1][2] + left[2]];
    // enterExitPosLeft / Right: 207 x 318.76 at (-157, 146.97) and (1230, 146.97).
    crate::editor::lineup::Points {
        home,
        exit_left: floor(-157.0, 146.97),
        exit_right: floor(1230.0, 146.97),
    }
}

/// EditorBG's scnDynamicBG (AvatarDynamicBGOverride, FUN_920c1b38) is the dashboard's aura: the control pack's
/// AuraScene.xur with Back/ImgBG set to background.jpg, under every screen. Over the picture it draws, top to
/// bottom of its tree: Sphere/Color/floor, a 1680 x 800 figure at (-200, 0) filled with a linear gradient
/// (FillType 2, Rotation -90: its stops run down the screen) of 204 grey, alpha 0 to 0.26, 225 at 0.75, 245 at
/// 1, times the Color group's ColorFactor - white at its Default frame (frames Color0..15 tint it for the
/// dashboard's themes; which one a theme picks is not read here); then - in the file, not drawn - Front's Vignette_Bottom (1280 x 720 rising
/// from the bottom edge, Scale (1, -1), opacity 0.4: clear to 0.73, argb(190, 12, 11, 18) at the edge) and
/// Vignette_Top (opacity 0.5: argb(255, 15, 15, 15) at the top, argb(6, 0, 0, 0) 40 % up from the bottom, clear
/// below). Banner, Vignette and TopDark are hidden; the theme pictures are empty. A gradient's colours and alphas
/// are interpolated as they are (straight alpha), as a gradient texture does.
fn draw_aura(p: &egui::Painter, cv: Canvas, win: Rect) {
    type Stop = (f32, [f32; 4]);
    let at = |stops: &[Stop], y: f32| -> [f32; 4] {
        if y <= stops[0].0 {
            return stops[0].1;
        }
        for w in stops.windows(2) {
            let ((y0, a), (y1, b)) = (w[0], w[1]);
            if y <= y1 {
                let t = if y1 > y0 { (y - y0) / (y1 - y0) } else { 1.0 };
                return [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t);
            }
        }
        stops[stops.len() - 1].1
    };
    // Stops as (canvas y, [a, r, g, b]) with alpha 0..1 and the figure's opacity applied.
    let floor: Vec<Stop> = [
        (0.0, [0.0, 204.0, 204.0, 204.0]),
        (0.26, [0.0, 204.0, 204.0, 204.0]),
        (0.75, [225.0, 204.0, 204.0, 204.0]),
        (1.0, [245.0, 204.0, 204.0, 204.0]),
    ]
    .iter()
    .map(|&(s, c)| (s * 800.0, [c[0] / 255.0, c[1], c[2], c[3]]))
    .collect();
    let bottom: Vec<Stop> = [
        (0.0, [0.0, 12.0, 11.0, 18.0]),
        (0.73, [0.0, 12.0, 11.0, 18.0]),
        (1.0, [190.0, 12.0, 11.0, 18.0]),
    ]
    .iter()
    .map(|&(s, c)| (720.0 - (1.0 - s) * 720.0, [c[0] / 255.0 * 0.4, c[1], c[2], c[3]]))
    .collect();
    let top: Vec<Stop> = [(1.0, [255.0, 15.0, 15.0, 15.0]), (0.4, [6.0, 0.0, 0.0, 0.0]), (0.0, [0.0, 0.0, 0.0, 0.0])]
        .iter()
        .map(|&(s, c)| ((1.0 - s) * 720.0, [c[0] / 255.0 * 0.5, c[1], c[2], c[3]]))
        .collect();
    let (x0, x1) = (win.left(), win.right());
    // Front's two vignettes are in 17559's AuraScene.xur and nothing hides them, but the reference footage shows
    // neither (its top is background.jpg to the pixel, its floor exactly this gradient alone), so they are not
    // drawn (the user's call: likely leftovers).
    let _ = (&bottom, &top);
    for stops in [&floor] {
        let mut mesh = egui::epaint::Mesh::default();
        let n = 180;
        for i in 0..=n {
            let y = 720.0 * i as f32 / n as f32;
            let c = at(stops, y);
            let col = Color32::from_rgba_unmultiplied(c[1] as u8, c[2] as u8, c[3] as u8, (c[0] * 255.0).round() as u8);
            let wy = cv.p(0.0, y).y;
            mesh.colored_vertex(Pos2::new(x0, wy), col);
            mesh.colored_vertex(Pos2::new(x1, wy), col);
            if i > 0 {
                let b = 2 * i as u32;
                mesh.add_triangle(b - 2, b - 1, b + 1);
                mesh.add_triangle(b - 2, b + 1, b);
            }
        }
        p.add(egui::Shape::mesh(mesh));
    }
}

/// The floor shadow's quad to clip space: ShadowWorld = RotY(yaw) x T(root on the floor) in the console's world
/// (FUN_920f7d08), column vectors.
fn shadow_mvp(vp: &[[f32; 4]; 4], at: [f32; 3], yaw: f32) -> [[f32; 4]; 4] {
    let (s, c) = yaw.sin_cos();
    let w = [[c, 0.0, s, at[0]], [0.0, 1.0, 0.0, at[1]], [-s, 0.0, c, at[2]], [0.0, 0.0, 0.0, 1.0]];
    let mut r = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = (0..4).map(|k| vp[i][k] * w[k][j]).sum();
        }
    }
    r
}

/// The lineup avatar a start-screen button shows (0x920b0498): page x 5 + the button's number - 1, wrapping at both
/// ends, so AvatarButton0 shows the previous page's last avatar and AvatarButton6 the next page's first.
fn lineup_index(page: usize, slot: usize) -> usize {
    (page * 5 + slot + 99) % 100
}

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cell {
    Remove,
    Item(usize),
    Tone(usize, u32),
    Variant(usize, usize),
    /// My Outfits: Save Outfit, and a saved outfit.
    SaveOutfit,
    Outfit(usize),
    Empty,
}

#[derive(Clone)]
enum Screen {
    Menu { menu: &'static Menu },
    Items { cat: &'static Cat, page: usize },
    Variants { index: usize, page: usize },
    Colours { tone: usize, title: u16, page: usize },
    BodySize { was: (f32, f32) },
    NewAvatar { page: usize },
    Outfits { page: usize },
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
    Yes,
    No,
    /// A dialog's second choice (Delete Outfit).
    Alt,
    /// The legend's Avatar Store entry (it stops at the signed-out message, as the top menu's does).
    Store,
}

/// The grid scenes' transitions: page turns (LeftOut + RightIn, RightOut + LeftIn), into a menu (ForwardOut +
/// ForwardIn) and back (BackwardOut + BackwardIn).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Trans {
    Page(i32),
    Forward,
    Back,
}

/// One of a grid scene's transition timelines: the names its .xur's frame list gives it.
#[derive(Clone, Copy)]
enum Tm {
    LeftIn = 0,
    LeftOut,
    RightIn,
    RightOut,
    ForwardIn,
    ForwardOut,
    BackwardIn,
    BackwardOut,
}

/// An XUI keyframe's curve, as the dashboard keeps it after loading (the 0x18-byte key FUN_9216ebf8 builds):
/// the curve (+4, the KEYD record's flags & 0x3f), the direction (+8, flags >> 6: 0 in, 1 out, 2 in-out) and its
/// two parameters (+0xc, +0x10). The interval from a key to the next runs on the first key's curve (0x921750c0).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Curve {
    kind: u8,
    dir: u8,
    p1: f32,
    p2: f32,
}

impl Curve {
    /// Curve 2, "ease" in the scene tools: the KEYD record's three signed bytes, ease in, ease out and scale
    /// (percent), turned into the Bezier's two control values by FUN_9216b8c8. The first handle is `scale` long at
    /// (1 - in/100) x 45 degrees up from (0, 0), the second the same from (1, 1) back down at (1 - out/100) x 45
    /// degrees (D3DXMatrixRotationZ and D3DXVec2TransformCoord at 0x921b20d8 and 0x921b1998, run in vmxemu);
    /// the loader keeps the y of each (0x9216ef8c). The direction is the record's (0 in every eased key here).
    fn ease(ease_in: i8, ease_out: i8, scale: i8) -> Curve {
        let s = scale as f32 * 0.01;
        let a1 = (-(ease_in as f32)).mul_add(0.01, 1.0) * std::f32::consts::FRAC_PI_4;
        let a2 = (ease_out as f32).mul_add(0.01, -1.0) * -std::f32::consts::FRAC_PI_4;
        Curve {
            kind: 2,
            dir: 0,
            p1: s * a1.sin(),
            p2: -s * a2.sin() + 1.0,
        }
    }

    /// FUN_92174808, the curves this editor's scenes use: 0 linear, 2 the Bezier
    /// 3(1-t)^2 t p1 + 3(1-t) t^2 p2 + t^3, 10 (e^(p1 t) - 1) / (e^p1 - 1) (0x92107168 is powf, e as a float).
    fn base(self, t: f32) -> f32 {
        match self.kind {
            2 => {
                let u = 1.0 - t;
                (u * self.p1 + self.p2 * t) * u * t * 3.0 + t * t * t
            }
            10 => {
                let e = std::f32::consts::E;
                (e.powf(self.p1 * t) - 1.0) / (e.powf(self.p1) - 1.0)
            }
            _ => t,
        }
    }

    /// FUN_92174b28: the curve at `t` (clamped to 0..1) in its direction; curve 1 holds until the end.
    fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if self.kind == 1 {
            return if t >= 0.9999 { 1.0 } else { 0.0 };
        }
        match self.dir {
            0 => self.base(t),
            1 => 1.0 - self.base(1.0 - t),
            2 if t < 0.5 => self.base(t * 2.0) * 0.5,
            2 => 1.0 - self.base(2.0 - t * 2.0) * 0.5,
            _ => 0.0,
        }
    }
}

/// A key of a scene's `items` timeline, at 30 a second: the offset across (scnMain units), the depth into the
/// perspective scene, the opacity, and the curve of the interval that starts here (`551/ease(0,100,50)` in the
/// dumps: ease in, ease out, scale).
#[derive(Clone, Copy)]
struct TKey {
    f: f32,
    x: f32,
    z: f32,
    a: f32,
    ease: Option<(i8, i8, i8)>,
}

const fn tk(f: f32, x: f32, z: f32, a: f32) -> TKey {
    TKey { f, x, z, a, ease: None }
}

const fn tke(f: f32, x: f32, z: f32, a: f32, ease_in: i8, ease_out: i8, scale: i8) -> TKey {
    TKey {
        f,
        x,
        z,
        a,
        ease: Some((ease_in, ease_out, scale)),
    }
}

/// A grid scene: its `items` timeline (the scene's whole area, moved as the screens change) and the frames each
/// In/Out pair runs between.
struct Scene {
    keys: &'static [TKey],
    ranges: [(f32, f32); 8],
}

impl Scene {
    /// The frames of a transition in this scene: `incoming` is the scene arriving, else the one leaving.
    fn range(&self, kind: Trans, incoming: bool) -> (f32, f32) {
        use Tm::*;
        let t = match (kind, incoming) {
            (Trans::Page(d), true) if d > 0 => RightIn,
            (Trans::Page(_), true) => LeftIn,
            (Trans::Page(d), false) if d > 0 => LeftOut,
            (Trans::Page(_), false) => RightOut,
            (Trans::Forward, true) => ForwardIn,
            (Trans::Forward, false) => ForwardOut,
            (Trans::Back, true) => BackwardIn,
            (Trans::Back, false) => BackwardOut,
        };
        self.ranges[t as usize]
    }
}

/// GridMain.xur, frames 471 to 550: the top menu and My Features, My Style (four by two tiles).
static GRID_MAIN_SCENE: Scene = Scene {
    keys: &[
        tk(470.0, 0.0, 0.0, 1.0),
        tk(471.0, -479.0, 0.0, 0.0),
        tk(480.0, 0.0, 0.0, 1.0),
        tk(481.0, 0.0, 0.0, 1.0),
        tk(490.0, -477.0, 0.0, 0.0),
        tk(491.0, 477.0, 0.0, 0.0),
        tk(500.0, 0.0, 0.0, 1.0),
        tk(501.0, 0.0, 0.0, 1.0),
        tk(510.0, 481.0, 0.0, 0.0),
        tk(511.0, 0.0, 100.0, 0.0),
        tk(520.0, 0.0, 0.0, 1.0),
        tk(521.0, 0.0, 0.0, 1.0),
        tk(530.0, 0.0, 100.0, 0.0),
        tk(531.0, 0.0, -100.0, 0.0),
        tk(540.0, 0.0, 0.0, 1.0),
        tk(541.0, 0.0, 0.0, 1.0),
        tk(550.0, 0.0, -100.0, 0.0),
    ],
    ranges: [
        (471.0, 480.0),
        (481.0, 490.0),
        (491.0, 500.0),
        (501.0, 510.0),
        (511.0, 520.0),
        (521.0, 530.0),
        (531.0, 540.0),
        (541.0, 550.0),
    ],
};

/// Grid.xur, frames 551 to 630: the eight-item pages (two by four).
static GRID_SCENE: Scene = Scene {
    keys: &[
        tk(470.0, 0.0, 0.0, 1.0),
        tk(471.0, -100.0, 0.0, 0.0),
        tk(490.0, 0.0, 0.0, 1.0),
        tk(491.0, -1.63934, 0.0, 0.983607),
        tk(510.0, -100.0, 0.0, 0.0),
        tk(511.0, 100.0, 0.0, 0.0),
        tk(530.0, 0.0, 0.0, 1.0),
        tk(531.0, 0.0, 0.0, 1.0),
        tk(550.0, 100.0, 0.0, 0.0),
        tke(551.0, -100.0, 0.0, 0.0, 0, 100, 50),
        tk(560.0, 0.0, 0.0, 1.0),
        tk(561.0, 0.0, 0.0, 1.0),
        tk(570.0, -100.0, 0.0, 0.0),
        tke(571.0, 100.0, 0.0, 0.0, 0, 100, 50),
        tk(580.0, 0.0, 0.0, 1.0),
        tk(581.0, 0.0, 0.0, 1.0),
        tk(590.0, 100.0, 0.0, 0.0),
        tk(591.0, 0.0, 100.0, 0.0),
        tk(600.0, 0.0, 0.0, 1.0),
        tk(601.0, 0.0, 0.0, 1.0),
        tk(607.0, 0.0, 100.0, 0.0),
        tke(608.0, 0.0, -100.0, 0.0, 0, 100, 50),
        tk(620.0, 0.0, 0.0, 1.0),
        tk(621.0, 0.0, 0.0, 1.0),
        tk(630.0, 0.0, -100.0, 0.0),
        tk(631.0, 0.0, 0.0, 1.0),
        tk(640.0, 0.0, -100.0, 0.0),
        tk(641.0, 0.0, -100.0, 0.0),
        tke(650.0, 0.0, 0.0, 1.0, -41, 98, 50),
    ],
    ranges: [
        (551.0, 560.0),
        (561.0, 570.0),
        (571.0, 580.0),
        (581.0, 590.0),
        (591.0, 600.0),
        (601.0, 607.0),
        (608.0, 620.0),
        (621.0, 630.0),
    ],
};

/// Grid2x3.xur, frames 551 to 650: the six-item pages (two by three), colours and My Outfits.
static GRID_2X3_SCENE: Scene = Scene {
    keys: &[
        tk(470.0, 0.0, 0.0, 1.0),
        tk(471.0, -100.0, 0.0, 0.0),
        tk(490.0, 0.0, 0.0, 1.0),
        tk(491.0, -1.63934, 0.0, 0.983607),
        tk(510.0, -100.0, 0.0, 0.0),
        tk(511.0, 100.0, 0.0, 0.0),
        tk(530.0, 0.0, 0.0, 1.0),
        tk(531.0, 0.0, 0.0, 1.0),
        tk(550.0, 100.0, 0.0, 0.0),
        tke(551.0, -100.0, 0.0, 0.0, 0, 100, 50),
        tk(560.0, 0.0, 0.0, 1.0),
        tk(561.0, 0.0, 0.0, 1.0),
        tk(570.0, -100.0, 0.0, 0.0),
        tke(571.0, 100.0, 0.0, 0.0, 0, 100, 50),
        tk(580.0, 0.0, 0.0, 1.0),
        tk(581.0, 0.0, 0.0, 1.0),
        tk(590.0, 100.0, 0.0, 0.0),
        tk(591.0, 0.0, 100.0, 0.0),
        tk(600.0, 0.0, 0.0, 1.0),
        tk(601.0, 0.0, 0.0, 1.0),
        tk(607.0, 0.0, 100.0, 0.0),
        tke(608.0, 0.0, -100.0, 0.0, 0, 100, 50),
        tk(620.0, 0.0, 0.0, 1.0),
        tk(621.0, 0.0, 0.0, 1.0),
        tk(630.0, 0.0, -100.0, 0.0),
        tk(631.0, 0.0, 0.0, 1.0),
        tk(640.0, 0.0, -100.0, 0.0),
        tk(641.0, 0.0, -100.0, 0.0),
        tke(650.0, 0.0, 0.0, 1.0, -41, 98, 50),
    ],
    ranges: [
        (551.0, 560.0),
        (561.0, 570.0),
        (571.0, 580.0),
        (581.0, 590.0),
        (591.0, 600.0),
        (601.0, 610.0),
        (611.0, 620.0),
        (621.0, 630.0),
    ],
};

/// HeightAndWidth.xur, frames 471 to 810: the body size screen. Its Forward and Backward pairs run 50 frames
/// (the items hold at z = 100, or -100, until the last 15), and ApplyOut/ApplyIn (711-810) are its own.
static HEIGHT_WIDTH_SCENE: Scene = Scene {
    keys: &[
        tk(470.0, 0.0, 0.0, 1.0),
        tke(471.0, -100.0, 0.0, 0.0, 0, 100, 50),
        tk(480.0, 0.0, 0.0, 1.0),
        tk(481.0, 0.0, 0.0, 1.0),
        tk(490.0, -100.0, 0.0, 0.0),
        tke(491.0, 100.0, 0.0, 0.0, 0, 100, 50),
        tk(500.0, 0.0, 0.0, 1.0),
        tk(501.0, 0.0, 0.0, 1.0),
        tk(510.0, 100.0, 0.0, 0.0),
        tk(511.0, 0.0, 100.0, 0.0),
        tk(545.0, 0.0, 100.0, 0.0),
        tk(560.0, 0.0, 0.0, 1.0),
        tk(561.0, 0.0, 0.0, 1.0),
        tk(610.0, 0.0, 100.0, 0.0),
        tk(611.0, 0.0, -100.0, 0.0),
        tk(644.0, 0.0, -100.0, 0.0),
        tk(660.0, 0.0, 0.0, 1.0),
        tk(661.0, 0.0, 0.0, 1.0),
        tk(710.0, 0.0, -100.0, 0.0),
        tk(711.0, 0.0, 0.0, 1.0),
        tk(740.0, 0.0, 0.0, 1.0),
        tk(760.0, 0.0, -100.0, 0.0),
        tk(790.0, 0.0, -100.0, 0.0),
        tke(810.0, 0.0, 0.0, 1.0, -41, 98, 50),
    ],
    ranges: [
        (471.0, 480.0),
        (481.0, 490.0),
        (491.0, 500.0),
        (501.0, 510.0),
        (511.0, 560.0),
        (561.0, 610.0),
        (611.0, 660.0),
        (661.0, 710.0),
    ],
};

/// A scene's `items` timeline at frame `f`: the offset across, the depth and the opacity.
fn scene_at(s: &Scene, f: f32) -> (f32, f32, f32) {
    keys_at(s.keys, f)
}

/// A timeline's value at frame `f`: the offset across, the depth and the opacity.
fn keys_at(keys: &[TKey], f: f32) -> (f32, f32, f32) {
    let f = f.clamp(keys[0].f, keys[keys.len() - 1].f);
    for w in keys.windows(2) {
        let (a, b) = (w[0], w[1]);
        if f <= b.f {
            let mut t = ((f - a.f) / (b.f - a.f).max(1e-6)).clamp(0.0, 1.0);
            if let Some((i, o, s)) = a.ease {
                t = Curve::ease(i, o, s).at(t);
            }
            return (a.x + (b.x - a.x) * t, a.z + (b.z - a.z) * t, a.a + (b.a - a.a) * t);
        }
    }
    let l = keys[keys.len() - 1];
    (l.x, l.z, l.a)
}

/// The canvas of a grid scene at frame `f` of its timeline: slid by its offset (scnMain units, x 0.88 on the
/// canvas), scaled about scnMain's centre by its depth (XUI's perspective divides by w = 1 + 0.001 z, about its
/// centre), and drawn at its opacity.
fn scene_cv(cv: Canvas, s: &Scene, f: f32) -> Canvas {
    let (x, z, a) = scene_at(s, f);
    cv_at(cv, x, z, a)
}

/// A canvas moved as a scene's timeline says: its offset across, its depth and its opacity.
fn cv_at(cv: Canvas, x: f32, z: f32, a: f32) -> Canvas {
    let mut c = cv;
    c.dx = 0.88 * x;
    c.s = 1.0 / (1.0 + 0.001 * z);
    c.a = a;
    c
}

/// A popup scene's pop: the frames its scnGrid's ForwardIn and ForwardOut run between, and the keys of its
/// `items` timeline. Dialog.xur 341-350 in and 351-364 out, MessageBox.xur 351-360 out,
/// DialogNatalDeleteApplyOutfit.xur 351-364, Progress.xur 60-69 in and 70-79 out.
struct Popup {
    keys: &'static [TKey],
    in_frames: (f32, f32),
    out_frames: (f32, f32),
}

/// Dialog.xur's pop, which its `items` timeline gives as z = 100 at frame 341, 0 at 350, 0 at 351 and 100 at 364.
static POPUP_DIALOG: Popup = Popup {
    keys: &[
        tk(341.0, 0.0, 100.0, 0.0),
        tk(350.0, 0.0, 0.0, 1.0),
        tk(351.0, 0.0, 0.0, 1.0),
        tk(364.0, 0.0, 100.0, 0.0),
    ],
    in_frames: (341.0, 350.0),
    out_frames: (351.0, 364.0),
};

/// MessageBox.xur is the same until its ForwardOut ends at 360.
static POPUP_MESSAGE: Popup = Popup {
    keys: &[
        tk(341.0, 0.0, 100.0, 0.0),
        tk(350.0, 0.0, 0.0, 1.0),
        tk(351.0, 0.0, 0.0, 1.0),
        tk(360.0, 0.0, 100.0, 0.0),
    ],
    in_frames: (341.0, 350.0),
    out_frames: (351.0, 360.0),
};

/// Tutorial.xur's scnGrid (the first-visit introductions): ForwardIn 341-350, ForwardOut 351-360.
static POPUP_TUTORIAL: Popup = Popup {
    keys: &[
        tk(341.0, 0.0, 100.0, 0.0),
        tk(350.0, 0.0, 0.0, 1.0),
        tk(351.0, 0.0, 0.0, 1.0),
        tk(360.0, 0.0, 100.0, 0.0),
    ],
    in_frames: (341.0, 350.0),
    out_frames: (351.0, 360.0),
};

/// Progress.xur's own scnGrid: ForwardIn 60-69, ForwardOut 70-79.
static POPUP_PROGRESS: Popup = Popup {
    keys: &[
        tk(60.0, 0.0, 100.0, 0.0),
        tk(69.0, 0.0, 0.0, 1.0),
        tk(70.0, 0.0, 0.0, 1.0),
        tk(79.0, 0.0, 100.0, 0.0),
    ],
    in_frames: (60.0, 69.0),
    out_frames: (70.0, 79.0),
};

/// The scene a dialog is drawn in.
fn popup_of(d: &Dialog) -> &'static Popup {
    match d {
        Dialog::Message(_) => &POPUP_MESSAGE,
        Dialog::Intro(..) => &POPUP_TUTORIAL,
        Dialog::OutfitChoice(_) => &POPUP_DIALOG,
        Dialog::Saving(_) => &POPUP_PROGRESS,
        _ => &POPUP_DIALOG,
    }
}

/// The focus pop of the button visuals (frames since focus -> scale), from their Focus timelines: GridTopLevel
/// 61-74, Grid1x1ItemButton and the colour buttons likewise; the selected images show from the last key on.
const POP_TILE: [(f32, f32); 4] = [(0.0, 1.0), (3.0, 0.8), (9.0, 1.4), (13.0, 1.25)];
const POP_ITEM: [(f32, f32); 4] = [(0.0, 0.925), (3.0, 0.7), (9.0, 1.5), (13.0, 1.3)];
const POP_COLOUR: [(f32, f32); 4] = [(0.0, 0.925), (3.0, 0.7), (9.0, 1.6), (13.0, 1.5)];
const POP_DONE: f32 = 13.0;

fn pop(keys: &[(f32, f32)], f: f32) -> f32 {
    for w in keys.windows(2) {
        if f < w[1].0 {
            let t = ((f - w[0].0) / (w[1].0 - w[0].0)).clamp(0.0, 1.0);
            return w[0].1 + (w[1].1 - w[0].1) * t;
        }
    }
    keys.last().map(|k| k.1).unwrap_or(1.0)
}

/// EditorBG's music player: the eight editing tracks (Editing1..8).
const TRACKS: [&str; 8] = [
    "avatars2_background_01",
    "avatars2_background_02",
    "avatars2_background_03",
    "avatars2_background_04",
    "avatars2_background_05",
    "avatars2_background_06",
    "avatars2_background_07",
    "avatars2_background_08",
];

#[derive(Clone)]
enum Dialog {
    StartOver,
    Message(String),
    /// A first-visit introduction (title, text) with OK: Outfits 0x5c, Props 0x5e.
    Intro(u16, u16),
    /// A saved outfit: wear it or delete it (string 0x11), then the delete confirmation (0xd).
    OutfitChoice(usize),
    DeleteOutfit(usize),
    /// Naming a new outfit (the keyboard: "Outfit Name", "Enter a name for your outfit.").
    Name(String),
    /// The Saving progress screen (node 0x4c, Progress.xur): text and the Spinner, no buttons.
    Saving(f64),
}

/// A saved outfit: what is worn (manifest 0x160 and the basic outfit at 0x300) and the colour variants chosen.
#[derive(Clone)]
struct Outfit {
    name: String,
    worn: Vec<u8>,
    palettes: Vec<(usize, usize)>,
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
    /// Which dialog is up, the pop it is playing (incoming or outgoing, and when it started) and the popup left
    /// on screen while its Out plays.
    dialog_id: Option<std::mem::Discriminant<Dialog>>,
    dialog_t: Option<(bool, f64)>,
    dialog_out: Option<Dialog>,
    dialog_last: Option<Dialog>,
    /// The editor model's renderer (the avatar library's player, lineup::Player), the entries queued for its next
    /// list ((slot, loops), at most four: 0x920f82a8), the examine animation an item choice leaves for the way
    /// back (mgr+0x3b8) and the look animation (mgr+0x3b0) that slot 2 is on editor avatars.
    av: crate::editor::lineup::Player,
    queue: Vec<(usize, bool)>,
    pending: Option<usize>,
    look_clip: Option<Arc<Clip>>,
    idle_pose: Arc<Pose>,
    rng: u64,
    yaw: f32,
    cam: Option<Cam>,
    last: HashMap<u32, usize>,
    time: f64,
    ptr_last: Option<Pos2>,
    press_at: Option<Pos2>,
    wheel: f32,
    pad: PadFrom,
    pad_prev: u16,
    /// Whether the editor reads the pad, the keys and the mouse (a host turns it off while something is over the editor: the Guide).
    input_on: bool,
    pad_dir: Option<(u8, f64)>,
    /// Events and controller states the tour feeds in, one batch per frame.
    inject: std::collections::VecDeque<Vec<egui::Event>>,
    pad_fake: std::collections::VecDeque<pad::State>,
    cv_last: Canvas,
    audio: crate::editor::audio::Audio,
    music_want: Option<(&'static str, bool)>,
    /// The fade (seconds) the wanted track starts with: the director's own where it gives one, else half a second.
    music_fade_s: f32,
    /// EditorStart: its 100 avatars, when its first avatar stood (timer 0x458 starts then and starts the music on
    /// its second tick, 1.4 s later), whether every shown avatar stands, the avatar pressed and when (timer 0x459
    /// hands it to the editor 2.15 s later), and the (page, focus) last greeted with beam_select.
    lineup: Vec<Vec<u8>>,
    /// The lineup's live avatars (lineup.rs), their built models by lineup index (for this lineup, `stage_gen`),
    /// and the builder making them.
    stage: Option<crate::editor::lineup::Lineup>,
    models: HashMap<usize, Arc<Vec<shade::Part>>>,
    models_asked: HashSet<usize>,
    stage_gen: u64,
    many: work::Many,
    start_arrived: Option<f64>,
    start_ready: bool,
    /// When the page handles appeared (their Normal state starts then).
    handles_t: Option<f64>,
    picked: Option<(usize, f64)>,
    beam_said: Option<(usize, usize)>,
    editing_music: bool,
    /// The start screen's music (its theme, then the title theme and silence), its deck, and the editor's gap
    /// between tracks.
    start_music: bool,
    start_deck: Vec<usize>,
    gap_t: Option<f64>,
    /// The editing tracks still to play, shuffled (the music director pops from the end, 0x920adcd0).
    deck: Vec<usize>,
    /// (screen depth, page, focus) last frame, and when the focus last moved (the focus pop starts then).
    focus_key: (usize, usize, usize),
    focus_t: f64,
    /// The grid transition playing: the screen leaving and the kind, with its start time.
    trans: Option<(Trans, f64)>,
    leaving: Option<Screen>,
    exiting: Option<f64>,
    /// The player's gamertag, the top menu's header (empty: none).
    gamertag: String,
    /// A host's own picture under every screen in place of background.jpg and the aura (set_backdrop).
    backdrop: Option<TextureHandle>,
    /// The Saving screen's outro has played out (or waited long enough).
    outro_over: bool,
    /// Save and Exit wrote the avatar this frame, for the host (take_saved).
    saved_now: bool,
    /// The host's work on the save is under way: the Saving screen stays (hold_exit).
    hold: bool,
    /// Right stick look (smoothed, -1..1) and the nine look poses.
    gaze: [f32; 2],
    looks: Vec<Arc<Clip>>,
    /// Trigger turning: speed factor 1..3 (0x920ca618), whether the balance animation is on, and the timer that
    /// holds a change back (1 s before starting, 0.2 s before stopping).
    accel: f32,
    balancing: bool,
    balance_t: f32,
    /// Seconds without input (a random idle from 10 s on), the 60 Hz checks of it, and the timer that holds it at 0
    /// while not below 0 (+0x61d7: 3 s on the start screen, 0.2 s while balancing).
    idle_t: f32,
    idle_acc: f32,
    idle_hold: f32,
    /// The expression the look animation shows (0x920ac670's e).
    expr: u8,
    /// The side pages' mirrored placement (0x920df6b8 with 1) and the manifest of the avatar now loaded.
    side_flip: bool,
    built_m: Option<Vec<u8>>,
    side_due: bool,
    /// The avatar each editing screen started from, by stack depth: focus tries things on over it, B puts it
    /// back (the editor keeps one per screen, 0x920c7d00 / 0x920c7e30).
    saved: HashMap<usize, (Vec<u8>, avatar::Look)>,
    /// The focus that was last tried on.
    tried: Option<(usize, usize, usize)>,
    /// When each menu tile last went back to Normal (its nod), and the disabled tile shaking after a press.
    normal_t: HashMap<usize, f64>,
    shake: Option<(usize, f64)>,
    /// The Color menu entries' on / off state by tone (kept between visits, 0x920e9f60).
    colour_on: [bool; 9],
    /// Popups already introduced (Props, Outfits), kept next to the avatar.
    seen: HashSet<u16>,
    outfits: Vec<Outfit>,
    /// An expression held for a time (0x18754 / 0x18758 of the control loop; also the eye shadow page's open-eyes
    /// peeks), the stick history, the turn-back timer (+0x1875c), and the delayed spin sound.
    expr_held: u8,
    expr_t: f32,
    hist: Vec<(u8, f32)>,
    spring_t: f32,
    spin_sfx_t: Option<f32>,
    /// The two idle look timers (+0x18768, +0x1876c): while one runs the avatar looks at the focused button.
    look_t: [f32; 2],
    look_screen: usize,
    /// The avatar's placement on the console stage (current, blending to the screen's), whether it has been
    /// set, the screen id it is for, and the shake after a stick spin.
    place: crate::editor::stage::Place,
    place_set: bool,
    stage_id: u32,
    jitter_t: f32,
    /// EditorBG's scnMirror sliding in and out (AvatarMirrorParentSceneOverride): the eased x, the scene's x
    /// position, and the time not yet run through its every-frame timer.
    mirror_cur: f32,
    mirror_x: f32,
    mirror_acc: f32,
    face_acc: f32,
    rs_held: bool,
    /// The focus of each screen under the top one.
    focus_back: Vec<usize>,
    tour: Option<Tour>,
    gpu: Option<crate::editor::gpu::Gpu>,
}

impl App {
    /// The player's gamertag, which the top menu shows above its tiles.
    pub fn set_gamertag(&mut self, name: &str) {
        self.gamertag = name.to_string();
    }

    /// A host's own picture (any format the image crate reads) under every screen in place of the dashboard's background.jpg and
    /// its aura (the Encore theme's backdrop, not the 360's); a picture that does not read leaves the 360's.
    pub fn set_backdrop(&mut self, ctx: &egui::Context, bytes: &[u8]) {
        self.backdrop = backdrop_texture(ctx, bytes);
    }

    /// The editor on `data`, drawn with `render_state`'s GPU when there is one, its controller and sound from `pad` and `sound`.
    pub fn new(
        ctx: &egui::Context,
        render_state: Option<&eframe::egui_wgpu::RenderState>,
        data: Arc<Data>,
        tour: Option<std::path::PathBuf>,
        pad: PadFrom,
        sound: SoundTo,
    ) -> App {
        let ctx = ctx.clone();
        // The faces are the host's (avedit's main, or the launcher's own): the editor draws in its Proportional family.
        let saved = std::fs::read(&data.paths.avatar).ok().filter(|m| m.len() == crate::manifest::SIZE);
        let have = saved.is_some();
        // Without an avatar the editor opens on EditorStart (0x920c2db8 pushes screen 3), whose lineup is made now;
        // the avatar being edited is not shown there until one is picked.
        let lineup = if have { Vec::new() } else { new_lineup(&data) };
        let m = saved
            .or_else(|| lineup.first().cloned())
            .unwrap_or_else(|| vec![0; crate::manifest::SIZE]);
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
        let idle = data
            .clips
            .get("idle_n_look_up")
            .cloned()
            .or_else(|| data.clips.values().next().cloned())
            .unwrap_or_else(|| {
                Arc::new(Clip {
                    name: String::new(),
                    fps: 30.0,
                    frames: vec![vec![([0.0; 3], [0.0, 0.0, 0.0, 1.0]); data.bones.len()]],
                    faces: Vec::new(),
                })
            });
        let idle_pose = Arc::new(idle.pose(0.0));
        let files = data.files.clone();
        let builder = Builder::new(data.clone(), ctx.clone());
        let renderer = Renderer::new(data.clone(), ctx.clone());
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .saturating_sub(2)
            .clamp(1, 4);
        let shots = Shots::new(data.clone(), ctx.clone(), workers);
        let many = work::Many::new(data.clone(), ctx.clone());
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
            stack: vec![if have {
                Screen::Menu { menu: &ROOT }
            } else {
                Screen::NewAvatar { page: 0 }
            }],
            focus: if have { 0 } else { 2 },
            hits: Vec::new(),
            exit: false,
            dialog: None,
            dialog_id: None,
            dialog_t: None,
            dialog_out: None,
            dialog_last: None,
            av: crate::editor::lineup::Player::new(idle, true),
            queue: Vec::new(),
            pending: None,
            look_clip: None,
            idle_pose,
            rng: 0x2545_f491_4f6c_dd1d,
            yaw: 0.0,
            cam: None,
            last: HashMap::new(),
            time: 0.0,
            ptr_last: None,
            press_at: None,
            wheel: 0.0,
            pad,
            pad_prev: 0,
            input_on: true,
            pad_dir: None,

            inject: Default::default(),
            pad_fake: Default::default(),
            cv_last: Canvas::new(Pos2::ZERO, 1.0),
            audio: match sound {
                SoundTo::Own => crate::editor::audio::Audio::new(files),
                SoundTo::Host { rate } => crate::editor::audio::Audio::hosted(files, rate),
            },
            // With an avatar: music state 1 (ApplicationIntro, then the editing tracks, 0x920ed998); without one the
            // director stays in its initial state 4, nothing, until the start screen's timer 0x458 (DAT_923125c8).
            music_want: if have {
                Some(("avatar_steve_burke_ver3_intro_main_screen", false))
            } else {
                None
            },
            music_fade_s: 0.5,
            lineup,
            stage: None,
            models: HashMap::new(),
            models_asked: HashSet::new(),
            stage_gen: 0,
            many,
            start_arrived: None,
            start_ready: false,
            handles_t: None,
            picked: None,
            beam_said: None,
            editing_music: have,
            start_music: false,
            start_deck: Vec::new(),
            gap_t: None,
            deck: Vec::new(),
            focus_key: (usize::MAX, 0, 0),
            focus_t: 0.0,
            trans: None,
            leaving: None,
            exiting: None,
            gamertag: String::new(),
            backdrop: None,
            outro_over: false,
            saved_now: false,
            hold: false,
            gaze: [0.0; 2],
            looks: Vec::new(),
            accel: 1.0,
            balancing: false,
            balance_t: 1.0,
            idle_t: 0.0,
            idle_acc: 0.0,
            idle_hold: 0.0,
            expr: 0,
            side_flip: false,
            built_m: None,
            side_due: false,
            saved: HashMap::new(),
            tried: None,
            normal_t: HashMap::new(),
            shake: None,
            colour_on: [true; 9],
            seen: HashSet::new(),
            outfits: Vec::new(),
            expr_held: 0,
            expr_t: 0.0,
            hist: Vec::new(),
            spring_t: 0.0,
            spin_sfx_t: None,
            look_t: [0.0; 2],
            look_screen: 0,
            place: [0.0; 6],
            place_set: false,
            stage_id: 0,
            jitter_t: 0.0,
            // FUN_920ef788: the eased x starts off screen (x - 640) while the scene keeps its authored x until
            // the first tick moves it.
            mirror_cur: MIRROR.pos[0] - 640.0,
            mirror_x: MIRROR.pos[0],
            mirror_acc: 0.0,
            face_acc: 0.0,
            rs_held: false,
            focus_back: Vec::new(),
            gpu: render_state.map(crate::editor::gpu::Gpu::new),
            tour: tour.map(|dir| Tour {
                dir,
                step: 0,
                since: -1.0,
                shot: Arc::new(std::sync::Mutex::new(None)),
                asked: false,
                frames: 0,
                film: std::env::var("AVEDIT_FILM").ok().and_then(|s| {
                    let v: Vec<f64> = s.split(':').filter_map(|x| x.parse().ok()).collect();
                    (v.len() == 3).then(|| (v[0], v[1], v[2]))
                }),
                film_next: 0.0,
                film_n: 0,
                film_shot: Arc::new(std::sync::Mutex::new(None)),
                film_asked: false,
            }),
        };
        // The look animation's nine poses (0x920ac6f8) and the clip it runs on: slot 2, record 30.
        let looks: Vec<Arc<Clip>> = crate::editor::data::LOOKS.iter().filter_map(|&r| app.data.record_clip(r)).collect();
        if looks.len() == 9 {
            app.looks = looks;
        }
        app.look_clip = app.data.slot(2);
        // A new model's renderer starts on the library's default animation, Generic Stand 0 (slot 1), with its
        // first random restart within 3 s.
        if let Some(c) = app.data.slot(1) {
            let at = app.rand(3000) as f32 * 0.001;
            app.av = crate::editor::lineup::Player::library(c, at);
        }
        app.load_outfits();
        if let Ok(s) = std::fs::read_to_string(side_path(&app.data, "seen")) {
            app.seen = s.lines().filter_map(|l| l.trim().parse().ok()).collect();
        }
        app.changed();
        if !have {
            // EditorStart's init plays UI sound 8 on every visit.
            app.new_stage();
            app.audio.sfx("avatars_more_choices");
        }
        app
    }

    /// The lineup's seven live avatars for a fresh lineup (the buttons' inits 0x920b2bc8 / 0x920b1b58).
    fn new_stage(&mut self) {
        let points = lineup_points(&self.data);
        let st = {
            let mut r = |n: u32| self.rand(n as usize) as u32;
            crate::editor::lineup::Lineup::new(points, &mut r)
        };
        self.stage = Some(st);
        self.stage_gen += 1;
        self.models.clear();
        self.models_asked.clear();
    }

    /// One frame of the lineup: models asked for and taken in, then the scene's and the buttons' frames.
    fn step_stage(&mut self, dt: f32) {
        while let Ok((key, b)) = self.many.rx.try_recv() {
            if key >> 8 == self.stage_gen && b.err.is_none() {
                self.models.insert((key & 0xff) as usize, b.parts);
            }
        }
        let Some(st) = self.stage.as_ref() else { return };
        let mut want: Vec<usize> = st.actors.iter().filter_map(|a| a.k).collect();
        // The scene also loads the middle avatar of the pages either side while idle (FUN_920ae6d8).
        if st.busy == 0 && st.all_ready {
            want.push(((st.page + 19) % 20) * 5 + 2);
            want.push(((st.page + 1) % 20) * 5 + 2);
        }
        for k in want {
            if k < self.lineup.len() && self.models_asked.insert(k) {
                self.many.request(self.stage_gen << 8 | k as u64, self.lineup[k].clone());
            }
        }
        // The focused select button: the five middle hits, left to right.
        let focus = (self.focus < 5 && matches!(self.hits.get(self.focus), Some((_, Act::Preset(_), _)))).then_some(self.focus as i32);
        let data = self.data.clone();
        let models = &self.models;
        let has = |k: usize| models.contains_key(&k);
        let mut seed = self.rng;
        let mut rand = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n.max(1) as u64) as u32
        };
        // A list that does not end in a loop gets slot 2 (Animation Creator Look Neutral) after it (0x920f84e8),
        // which the editor's flags 2 make loop.
        let tail = |d: &Data| d.slot(2).map(|c| vec![(c, true)]).unwrap_or_default();
        let Some(st) = self.stage.as_mut() else { return };
        let mut ctx = crate::editor::lineup::Ctx {
            data: &data,
            has_model: &has,
            rand: &mut rand,
            focus,
            tail: &tail,
        };
        st.update(&mut ctx, dt);
        self.rng = seed;
        let sounds: Vec<&str> = std::mem::take(&mut st.sounds);
        let (arrived, ready) = (st.arrived, st.all_ready && st.pressed.is_none());
        for s in sounds {
            self.audio.sfx(s);
        }
        if arrived && self.start_arrived.is_none() {
            self.start_arrived = Some(self.time);
        }
        self.start_ready = ready;
    }

    /// The lineup's avatars in the start screen's 3D (scnAvatar's draw list, 0x920f9418): each its floor shadow, then
    /// itself, in the scene's order (AvatarButton6, 0, 5, 1, 4, 2, 3), through the start screen's camera, lit as
    /// FUN_920af4c0 lights it - the console's rig turned to face it and dimmed to black from z 2.0 to 3.5.
    fn draw_lineup(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) {
        if self.gpu.is_none() {
            return;
        }
        if !self.gpu.as_ref().map(|g| g.has_shadow()).unwrap_or(true) {
            let shadow = self.data.files.read(&format!("{}AvatarShadow.png", crate::pack::MEDIA));
            if let Some(i) = shadow.and_then(|b| image::load_from_memory(&b).ok()) {
                let i = i.to_rgba8();
                if let Some(g) = self.gpu.as_mut() {
                    g.set_shadow(i.width(), i.height(), i.as_raw());
                }
            }
        }
        let Some(st) = self.stage.as_ref() else { return };
        let vp = crate::editor::stage::lineup_view_proj(W / H);
        struct One {
            parts: Arc<Vec<shade::Part>>,
            pose: Pose,
            size: Size,
            mvp: [[f32; 4]; 4],
            nrm: [[f32; 4]; 4],
            eye: [f32; 3],
            rig: shade::Rig,
            shadow: [[f32; 4]; 4],
            face: [u8; 5],
        }
        let mut list = Vec::new();
        for b in [6usize, 0, 5, 1, 4, 2, 3] {
            let a = &st.actors[b];
            let (Some(k), Some(pl)) = (a.k, a.player.as_ref()) else { continue };
            let (Some(parts), Some(m)) = (self.models.get(&k), self.lineup.get(k)) else {
                continue;
            };
            let world = crate::editor::stage::lineup_world(a.pos, a.yaw);
            let (mvp, nrm) = crate::editor::stage::matrices_world(&world, &vp);
            let eye = crate::editor::stage::to_model(&world, crate::editor::stage::EYE);
            let r = a.root_raw();
            let lit = [a.pos[0] + r[0], a.pos[1], a.pos[2] + r[2]];
            let ang = (lit[0] - crate::editor::stage::EYE[0]).atan2(lit[2] - crate::editor::stage::EYE[2]);
            let dim = ((lit[2] - 2.0) / 1.5).clamp(0.0, 1.0);
            let rr = a.root();
            let at = [a.pos[0] + rr[0], crate::editor::stage::LINEUP_FLOOR, a.pos[2] + rr[2]];
            let (w, h) = edit::size(m);
            list.push(One {
                parts: parts.clone(),
                pose: pl.pose(),
                size: Size::new(w, h, edit::female(m)),
                mvp,
                nrm,
                eye,
                rig: shade::Rig::console(ang, if lit[2] > 2.0 { dim } else { 0.0 }),
                shadow: shadow_mvp(&vp, at, a.yaw),
                face: pl.face(),
            });
        }
        let items: Vec<crate::editor::gpu::Item> = list
            .iter()
            .map(|o| crate::editor::gpu::Item {
                parts: o.parts.clone(),
                pose: &o.pose,
                size: &o.size,
                mvp: o.mvp,
                nrm: o.nrm,
                eye: o.eye,
                face: o.face,
                rig: o.rig.clone(),
                shadow: Some(o.shadow),
            })
            .collect();
        let s = cv.k * ctx.pixels_per_point();
        let (w, h) = ((W * s).round() as u32, (H * s).round() as u32);
        let data = self.data.clone();
        if let Some(g) = &mut self.gpu {
            g.draw_many(crate::editor::gpu::MAIN, &data, &items, w, h);
            if let Some(id) = g.texture(crate::editor::gpu::MAIN) {
                p.image(id, cv.r(0.0, 0.0, W, H), FULL_UV, Color32::WHITE);
            }
        }
    }

    /// EditorStart (0x920b1fb8): the stack cleared to the start screen, a fresh lineup, page 0, the focus on the
    /// middle avatar (AvatarButton3), UI sound 8 (Avatars_more_choices). The music is left as it is until the
    /// first avatar stands.
    fn enter_start(&mut self) {
        self.lineup = new_lineup(&self.data);
        self.new_stage();
        self.stack = vec![Screen::NewAvatar { page: 0 }];
        self.focus_back.clear();
        self.saved.clear();
        self.focus = 2;
        self.trans = None;
        self.leaving = None;
        self.start_arrived = None;
        self.start_ready = false;
        self.picked = None;
        self.beam_said = None;
        self.shots.clear();
        self.asked.clear();
        self.audio.sfx("avatars_more_choices");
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

    /// The editor avatar's pose: its renderer's tracks mixed (lineup::Player), the look animation's own where
    /// slot 2 plays.
    fn pose(&self) -> Pose {
        let look = self.look_clip.clone();
        self.av.pose_by(&|c, t| {
            let l = look.as_ref()?;
            (Arc::ptr_eq(c, l) && self.looks.len() == 9).then(|| self.look_pose(t))
        })
    }

    /// The look animation's body (0x920ac900): the right stick, scaled down to length 1 when longer, picks the
    /// Creator Look poses - up or down by its y, the avatar's left or right by its x (x >= 0 is Look Left) - and
    /// blends them at the track's time: neutral to up/down by |y|, side to corner by |y|, then the two by |x|.
    fn look_pose(&self, t: f32) -> Pose {
        let (mut x, mut y) = (self.gaze[0], self.gaze[1]);
        let mag = (x * x + y * y).sqrt();
        if mag > 1.0 {
            x /= mag;
            y /= mag;
        }
        let at = |k: usize| self.looks[k].pose(t);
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

    /// The face as the mix leaves it: the newest track with weight above 0 writes all five slices; the look
    /// animation writes record 30's and then its expression over the channels that expression names
    /// (0x920ac900), so an expression shows only while slot 2 is on top.
    fn avatar_face(&self) -> [u8; 5] {
        let look = self.look_clip.clone();
        let (e, now) = (self.expr, self.time as f32);
        self.av.face_by(&|c, t| {
            let l = look.as_ref()?;
            if !Arc::ptr_eq(c, l) {
                return None;
            }
            let mut f = l.face(t);
            match e {
                1..=6 | 10 => f = expression_slices(e, now),
                7 => {
                    f[3] = 13;
                    f[4] = 13;
                }
                8 => f[0] = 8,
                9 => f[0] = 7,
                _ => {}
            }
            Some(f)
        })
    }

    /// An editor animation slot as the list builder resolves it (0x920c2e60): slot 2 is the look animation;
    /// entry kind 3 (a held prop's own animation) is slot 2 too when the model has none, as the stock pack's
    /// avatars do (0x920f84e8).
    fn slot_clip(&self, n: usize) -> Option<Arc<Clip>> {
        match n {
            2 | 3 => self.look_clip.clone(),
            _ => self.data.slot(n),
        }
    }

    /// Queues a slot for the editor model's next list (0x920c2508 -> 0x920f82a8): at most four, and only the
    /// balance loop is queued looping.
    fn queue_slot(&mut self, n: usize, looping: bool) {
        if self.queue.len() < 4 {
            self.queue.push((n, looping));
        }
    }

    /// The queue as one list (0x920f8890 -> 0x920f84e8, then PlayAnimations with flags 2): its entries up to the
    /// first that loops; without one, slot 2 follows. The tracks already playing carry on under it.
    fn flush_queue(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let mut list = Vec::new();
        let mut looped = false;
        for (n, l) in std::mem::take(&mut self.queue) {
            if let Some(c) = self.slot_clip(n) {
                list.push((c, false));
            }
            if l {
                looped = true;
                break;
            }
        }
        if !looped {
            list.extend(self.slot_clip(2).map(|c| (c, false)));
        }
        if !list.is_empty() {
            if std::env::var_os("AVEDIT_LOG").is_some() {
                let names: Vec<&str> = list.iter().map(|(c, _)| c.name.as_str()).collect();
                eprintln!("list at {:.2}s: {}", self.time, names.join(", "));
            }
            self.av.play(&list);
        }
    }

    /// Any input: the idle timer starts over.
    fn woke(&mut self) {
        self.idle_t = 0.0;
    }

    fn animate(&mut self, dt: f32) {
        self.dialog_changed();
        // 0x920ca618: from 10 seconds without input an idle may start (idle_due); 0x920c87e8 picks what plays. The
        // seconds stay at 0 on the start screen (stage id 3) and while the hold timer is not below 0.
        let start = matches!(self.stack.last(), Some(Screen::NewAvatar { .. }));
        if start {
            self.idle_hold = 3.0;
        }
        if self.balancing {
            self.idle_hold = 0.2;
        }
        let held = start || self.idle_hold >= 0.0;
        self.idle_hold -= dt;
        if held {
            self.idle_t = 0.0;
        } else {
            self.idle_t += dt;
        }
        if !held && self.exiting.is_none() && self.idle_due(dt) {
            self.idle_t = 0.0;
            // 0x920c87e8 weighs five kinds: 20 and 20 start a 5..9 s timer each and play nothing, 30 the held
            // prop's own animation (entry kind 3, only with a prop; none in the stock pack is listed), 5 slots
            // 51..53 (inside the editor), 50 a random one of the sixteen idle slots (0x92006d38 male,
            // 0x92006de0 female).
            let w = [20usize, 20, 0, 5, 50];
            let mut r = self.rand(w.iter().sum());
            let mut kind = 4;
            for (k, &x) in w.iter().enumerate() {
                if r < x {
                    kind = k;
                    break;
                }
                r -= x;
            }
            // An idle that plays turns the avatar back to the front for 0.2 s.
            if kind >= 2 {
                self.spring_t = 0.2;
            }
            match kind {
                2 => self.queue_slot(3, false),
                3 => {
                    let s = [51, 52, 53][self.rand(3)];
                    self.queue_slot(s, false);
                }
                4 => {
                    let s = if self.female() {
                        crate::editor::data::IDLES_F[self.rand(16)]
                    } else {
                        crate::editor::data::IDLES_M[self.rand(16)]
                    };
                    self.queue_slot(s, false);
                }
                // The other two start 5..9 s of looking at the focused button ("ItemButton%i", 0x920c9ae8).
                k => self.look_t[k] = (self.rand(5) + 5) as f32,
            }
        }
        // The model's frame (0x920f8a38): the queue played as a list, then the renderer advanced; with no list
        // left on the default animation, the library's random restart (0x921405d8).
        self.flush_queue();
        self.av.advance(dt);
        if self.av.restart_due() {
            let r = self.rand(1 << 30) as u32;
            let next = 3.0 + self.rand(6000) as f32 * 0.001;
            if let Some(c) = crate::editor::lineup::library_idle(&self.data, self.female(), r) {
                self.av.restart(c, next);
            }
        }
    }

    /// The next editing track (EditorBG's Editing1..8 after its intro): the music director plays the eight in a
    /// shuffled order and shuffles again when they run out (0x920ad5f8: 2n swaps of two random places, the
    /// second moved on by one when both are the same; tracks taken from the end).
    fn next_track(&mut self) -> usize {
        if self.deck.is_empty() {
            self.deck = self.shuffled(TRACKS.len());
        }
        self.deck.pop().unwrap_or(0)
    }

    /// The console's id for the screen on top (what its stage places the avatar by).
    fn stage_screen(&self) -> u32 {
        let menus: [(&'static Menu, u32); 8] = [
            (&ROOT, 2),
            (&FEATURES, 4),
            (&STYLE, 0x16),
            (&EYES_MENU, 0xd),
            (&MOUTH_MENU, 7),
            (&FACE_MENU, 9),
            (&COLOUR_MENU, 0x15),
            (&ACCESSORIES, 0x1d),
        ];
        let cats: [(&'static Cat, u32); 20] = [
            (&HAIR, 6),
            (&CHIN, 8),
            (&EARS, 0xa),
            (&NOSE, 0xb),
            (&MOUTH, 0xc),
            (&EYES, 0xe),
            (&EYEBROWS, 0xf),
            (&FACIAL_HAIR, 0x13),
            (&FEATURES_CAT, 0x14),
            (&TOPS, 0x17),
            (&BOTTOMS, 0x18),
            (&SHOES, 0x19),
            (&HEADWEAR, 0x1a),
            (&PROPS, 0x1c),
            (&DRESS_UP, 0x1e),
            (&GLASSES, 0x20),
            (&EARRINGS, 0x21),
            (&WRIST, 0x22),
            (&RINGS, 0x23),
            (&GLOVES, 0x24),
        ];
        let of_cat = |c: &Cat| cats.iter().find(|x| std::ptr::eq(x.0, c)).map(|x| x.1).unwrap_or(0x1e);
        match self.stack.last() {
            Some(Screen::Menu { menu }) => menus.iter().find(|x| std::ptr::eq(x.0, *menu)).map(|x| x.1).unwrap_or(2),
            Some(Screen::Items { cat, .. }) => of_cat(cat),
            // A colour variant page keeps its item's placement (my reading).
            Some(Screen::Variants { index, .. }) => {
                let f = self.data.toc.rec(*index).flags();
                cats.iter().find(|x| (x.0.pred)(f)).map(|x| x.1).unwrap_or(0x1e)
            }
            Some(Screen::Colours { tone, .. }) => [0x37, 0x38, 0x39, 0x3b, 0x3c, 0x3d, 0x3a, 0x3f].get(*tone).copied().unwrap_or(0x15),
            Some(Screen::BodySize { .. }) => 5,
            Some(Screen::NewAvatar { .. }) => 3,
            Some(Screen::Outfits { .. }) => 0x1f,
            None => 2,
        }
    }

    /// One frame of the stage: the screen's placement (the overlay one under a dialog), blended in; a change of
    /// placement also turns the avatar back to the front for 1.2 s (0x942727ac); a stick spin shakes it for 0.2 s.
    fn update_stage(&mut self, dt: f32) {
        let dialog = self.dialog.is_some() || self.dialog_out.is_some();
        let id = if dialog { u32::MAX } else { self.stage_screen() };
        let (_, h) = edit::size(&self.m);
        let mut target = if id == u32::MAX {
            crate::editor::stage::OVERLAY
        } else {
            crate::editor::stage::target(id, h)
        };
        // A side page's placement shows the other side (0x920c34f0 with its flag: yaw -> -yaw - 0.29).
        if self.side_flip && (0x21..=0x23).contains(&id) {
            target[1] = -target[1] - 0.29;
        }
        if !self.place_set {
            self.place = target;
            self.place_set = true;
        } else {
            crate::editor::stage::step(&mut self.place, &target, dt);
        }
        if id != self.stage_id {
            if self.stage_id != 0 {
                self.spring_t = 1.2;
            }
            self.stage_id = id;
        }
        if self.jitter_t > 0.0 {
            self.jitter_t -= dt;
            let a = (self.rand(20) as f32 - 10.0) * 0.02;
            let b = (self.rand(20) as f32 - 10.0) * 0.02;
            self.place[3] += a * a.abs();
            self.place[4] += b * b.abs();
        }
    }

    /// The mirror's slide (FUN_920ef800, timer 0x452 set with interval 0, so once a frame, at 60 a second as
    /// the editor's other per-frame checks): the target is the scene's own x on My Style (the screen stack's
    /// top, 0x92328ab4 via 0x920ebf88, is 0x16; a dialog's overlay screen is not) and x - 640 elsewhere; the
    /// eased x moves 0.08 of the way each tick and the scene follows it only once it is more than one unit
    /// away. The stencil scene (the reflection) shows while the scene is not at x - 640.
    fn update_mirror(&mut self, dt: f32) {
        let on = MIRROR.pos[0];
        let target = if self.stage_id == 0x16 { on } else { on - 640.0 };
        self.mirror_acc += dt;
        while self.mirror_acc >= 1.0 / 60.0 {
            self.mirror_acc -= 1.0 / 60.0;
            self.mirror_cur = target * 0.08 + self.mirror_cur * 0.92;
            if (self.mirror_x - self.mirror_cur).abs() > 1.0 {
                self.mirror_x = self.mirror_cur;
            }
        }
    }

    fn mirror_shown(&self) -> bool {
        self.mirror_x != MIRROR.pos[0] - 640.0
    }

    /// The music director's shuffle (0x920ad5f8): the list in order, then 2n swaps of two random places, the
    /// second moved on by one when both are the same; tracks are taken from the end.
    fn shuffled(&mut self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).collect();
        for _ in 0..2 * n {
            let a = self.rand(n);
            let mut b = self.rand(n);
            if a == b {
                b = (b + 1) % n;
            }
            v.swap(a, b);
        }
        v
    }

    /// A popup appearing or leaving starts its scene's pop: Dialog.xur's scnGrid plays ForwardIn as the popup
    /// opens, with popup_appearing at frame 341, and ForwardOut as it closes, popup_disappearing at 351. The
    /// popup that just closed stays on screen until its Out ends. A different popup taking the place of the one
    /// up (a choice then its confirmation) pops in as well; the same one only changing its text does not.
    fn dialog_changed(&mut self) {
        let cur = self.dialog.as_ref().map(std::mem::discriminant);
        if cur == self.dialog_id {
            // The popup's own text may change under it (the outfit name being typed).
            if let Some(d) = &self.dialog {
                self.dialog_last = Some(d.clone());
            }
            return;
        }
        let opening = self.dialog.is_some();
        if !opening {
            self.dialog_out = self.dialog_last.take();
        }
        if let Some(d) = &self.dialog {
            self.dialog_last = Some(d.clone());
        }
        self.dialog_id = cur;
        self.dialog_t = Some((opening, self.time));
    }

    /// The idle check of 0x920ca618, once a frame at 60 a second: an idle starts when random(20) + 10 is
    /// below the seconds without input.
    fn idle_due(&mut self, dt: f32) -> bool {
        self.idle_acc += dt;
        while self.idle_acc >= 1.0 / 60.0 {
            self.idle_acc -= 1.0 / 60.0;
            if ((self.rand(20) + 10) as f32) < self.idle_t {
                self.idle_acc = 0.0;
                return true;
            }
        }
        false
    }

    /// The face for this frame (0x920ca618, its expression handed to 0x920ac670). An expression set with a
    /// timer (the stick gestures, the eye shadow page's peeks) holds while the timer runs; otherwise Eye Shadow
    /// Color keeps the eyes shut (expression 7) with a 1 in 200 chance each frame of opening them for 0.2 to
    /// 0.69 s. The right stick's click, held, is expression 9.
    fn update_face(&mut self, dt: f32) {
        let mut e = 0u8;
        let shadow_page = matches!(self.stack.last(), Some(Screen::Colours { tone: 5, .. })) && self.dialog.is_none();
        if self.expr_t > 0.0 {
            self.expr_t -= dt;
            e = self.expr_held;
        } else if shadow_page {
            e = 7;
            // The editor checks once a frame, at 60 a second.
            self.face_acc += dt;
            while self.face_acc >= 1.0 / 60.0 {
                self.face_acc -= 1.0 / 60.0;
                if self.rand(200) == 0 {
                    self.expr_held = 0;
                    self.expr_t = self.rand(50) as f32 * 0.01 + 0.2;
                    e = 0;
                    self.face_acc = 0.0;
                }
            }
        }
        if self.rs_held {
            e = 9;
        }
        // Handed to the look animation (0x920ac670), which shows it while slot 2 is on top.
        self.expr = e;
        // Sound request 8 plays through EditorBG's scnPlaySoundSpin, whose timeline starts the sound 51 frames in.
        if let Some(t) = &mut self.spin_sfx_t {
            *t -= dt;
            if *t <= 0.0 {
                self.spin_sfx_t = None;
                self.audio.sfx("character_spinning_on_spot");
            }
        }
    }

    /// The right stick's history (0x920c7ea0, every frame): the stick's 3 x 3 cell (past 12000 of 32767 on an
    /// axis; row 0 up, column 0 left) and how long it has stayed there, newest first, 32 kept.
    fn record_stick(&mut self, rx: f32, ry: f32, dt: f32) {
        let t = 12000.0 / 32767.0;
        let mut d = 4i32;
        if rx < -t {
            d = 3;
        }
        if rx > t {
            d += 1;
        }
        if ry > t {
            d -= 3;
        }
        if ry < -t {
            d += 3;
        }
        let d = d as u8;
        match self.hist.first_mut() {
            Some(h) if h.0 == d => h.1 += dt,
            _ => {
                self.hist.insert(0, (d, 0.0));
                self.hist.truncate(32);
            }
        }
    }

    /// The right stick's gestures (0x920c7f98), read from its history (skipping a fresh centre entry):
    /// left-right waggles hold expression 2 for a second, up-down waggles expression 1, three quick circles
    /// expression 10 for four seconds; holding a side over a second and flicking across spins the avatar
    /// (closet_spin / _mirrored, sound request 8, 1.2 s turning back to the front) and clears the history.
    fn gestures(&mut self) {
        let h = self.hist.clone();
        let n = h.len();
        let b = usize::from(n >= 1 && h[0].0 == 4 && h[0].1 <= 1.0);
        // A history entry against a code: 0..8 a cell, 9..11 a column, 12..14 a row; within `max` seconds.
        let ok = |i: usize, code: u8, max: f32| -> bool {
            let Some(&(d, dur)) = h.get(i) else { return false };
            let hit = match code {
                9..=11 => d % 3 == code - 9,
                12..=14 => d / 3 == code - 12,
                c => d == c,
            };
            hit && (max == 0.0 || dur <= max)
        };
        // 0x920c7a58: the table against entries start.., or else (the flag) against them in reverse.
        let seq = |start: usize, table: &[u8], max: f32| -> bool {
            let m = table.len();
            (0..m).all(|k| ok(start + k, table[k], max)) || (0..m).all(|k| ok(start + m - 1 - k, table[k], max))
        };
        if seq(b, &[9, 10, 11, 10, 9, 10, 11], 1.0) {
            self.expr_held = 2;
            self.expr_t = 1.0;
        }
        if seq(b, &[12, 13, 14, 13, 12, 13, 14], 1.0) {
            self.expr_held = 1;
            self.expr_t = 1.0;
        }
        if (0..3).all(|k| seq(b + 8 * k, &[2, 1, 0, 3, 6, 7, 8, 5], 0.5)) {
            self.expr_held = 10;
            self.expr_t = 4.0;
        }
        let col = |i: usize| h.get(i).map(|e| e.0 % 3);
        let dur = |i: usize| h.get(i).map(|e| e.1).unwrap_or(0.0);
        // Held on one side over a second, then across: through the centre within 0.1 s, or straight over.
        let flick = |from: u8, to: u8| {
            let main = col(b + 2) == Some(from) && dur(b + 2) > 1.0 && col(b + 1) == Some(1) && dur(b + 1) <= 0.1 && col(b) == Some(to);
            main || (col(b + 1) == Some(from) && dur(b + 1) > 1.0 && col(b) == Some(to))
        };
        let spin = if flick(2, 0) {
            Some(16)
        } else if flick(0, 2) {
            Some(15)
        } else {
            None
        };
        // The bonk: with the camera close (the root within 1.75 of the eye across the floor, FUN_920c9190), up held
        // over half a second then down (through the middle within 0.1 s, or straight) held over 0.125 s, the
        // avatar head-butts the screen if it faces within 63 degrees of the camera: sound 9 (EditorBG's
        // scnPlaySoundBonk: glassy_thonk and bird_tweets), expression 10 for 2 s, 1.2 s turning back. The history
        // clears either way.
        let row = |i: usize| h.get(i).map(|e| e.0 / 3);
        let (ex, ez) = (self.place[3] - crate::editor::stage::EYE[0], self.place[5] - crate::editor::stage::EYE[2]);
        let close = ex * ex + ez * ez < 3.0625;
        let main = row(b + 2) == Some(0) && dur(b + 2) > 0.5 && row(b + 1) == Some(1) && dur(b + 1) <= 0.1 && row(b) == Some(2) && dur(b) > 0.125;
        let alt = row(b + 1) == Some(0) && dur(b + 1) > 0.5 && row(b) == Some(2) && dur(b) > 0.125;
        if spin.is_none() && close && (main || alt) {
            // The turntable in the console's sense (its left-handed y) plus the placement's yaw.
            let turn = -((self.yaw / 180.0 + 1.0).rem_euclid(2.0) - 1.0) * std::f32::consts::PI;
            if (turn + self.place[1]).abs() < 1.0995574 {
                self.audio.sfx("glassy_thonk");
                self.audio.sfx("bird_tweets");
                self.expr_held = 10;
                self.expr_t = 2.0;
                self.spring_t = 1.2;
            }
            self.hist.clear();
        }
        if let Some(s) = spin {
            if std::env::var_os("AVEDIT_LOG").is_some() {
                eprintln!("gesture spin slot {s} at {:.2}s", self.time);
            }
            self.queue_slot(s, false);
            self.spring_t = 1.2;
            self.spin_sfx_t = Some(51.0 / 30.0);
            self.jitter_t = 0.2;
            self.hist.clear();
        }
    }

    /// The right stick's click: a belch (sound requests 1..7, EditorBG's scnPlayAvatarSound frames) picked by
    /// where the stick is now (its history's newest cell): up the highest, down the lowest (0x920c8a38's tables,
    /// female 5 4 3 2 1, male 7 6 5 4 3, indexed down / left / centre / right / up).
    fn belch(&mut self) {
        let Some(&(d, _)) = self.hist.first() else { return };
        let k = match d {
            0..=2 => 4,
            6..=8 => 0,
            3 => 1,
            4 => 2,
            _ => 3,
        };
        let id = if self.female() { [5, 4, 3, 2, 1][k] } else { [7, 6, 5, 4, 3][k] };
        // Sound requests 1..7 (table 0x92312788) as EditorBG plays them.
        let file = match id {
            1 => "burp_highest",
            2 => "burp_high2",
            3 => "burp_high",
            4 => "burp_medium3",
            5 => "burp_medium",
            6 => "burp_low3",
            _ => "burp_low",
        };
        self.audio.sfx(file);
    }

    /// LB: an emote from the editor's tables (0x920c8bc0), the longer ones on the main screens.
    fn emote(&mut self) {
        let main = matches!(self.stack.last(), Some(Screen::Menu { .. }));
        let list: &[usize] = match (self.female(), main) {
            (true, true) => &crate::editor::data::EMOTES_MAIN_F,
            (true, false) => &crate::editor::data::EMOTES_F,
            (false, true) => &crate::editor::data::EMOTES_MAIN_M,
            (false, false) => &crate::editor::data::EMOTES_M,
        };
        let n = list[self.rand(list.len())];
        if self.data.slot(n).is_some() {
            self.audio.sfx("emote_trigger");
            self.queue_slot(n, false);
            // An emote turns the avatar back to the front for 0.2 s (0x920c8bc0).
            self.spring_t = 0.2;
        }
    }

    // ----- results from the workers -------------------------------------------------------------------

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(b) = self.builder.rx.try_recv() {
            if b.seq == self.seq {
                self.built = Some(b);
                self.built_m = Some(self.m.clone());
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
            self.thumbs
                .insert(key, ctx.load_texture(format!("t{key:x}"), img, TextureOptions::LINEAR));
        }
    }

    fn image(&mut self, ctx: &egui::Context, name: &str) -> Option<TextureId> {
        if name.is_empty() {
            return None;
        }
        if !self.images.contains_key(name) {
            // "dash/..." names the dashboard's own pictures (the button legend glyphs), which the pack carries in pictures/dash.
            // The editor's own pictures go through its picture table: a name may load another file, and the
            // "_unselected" ones are that file run through shader_unselected_icons.
            let (file, made) = self
                .data
                .pictures
                .get(&name.to_lowercase())
                .cloned()
                .unwrap_or_else(|| (name.to_string(), false));
            let bytes = match name.strip_prefix("dash/") {
                Some(rest) => self.data.files.read(&format!("{}{rest}", crate::pack::DASH_PICTURES)),
                None => self.data.files.read(&format!("{}{file}", crate::pack::MEDIA)),
            };
            let t = bytes.and_then(|b| image::load_from_memory(&b).ok()).map(|i| {
                let mut i = i.to_rgba8();
                if made {
                    crate::editor::data::unselected_icon(&mut i);
                }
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
        let full = |x: f32, feet: f32, px: f32| Cam {
            x,
            y: feet,
            ppm: px / (hi[1] - lo[1]).max(0.1),
            look: [(lo[0] + hi[0]) / 2.0, lo[1], (lo[2] + hi[2]) / 2.0],
        };
        let head = |x: f32, y: f32, px: f32| match b.head {
            Some((hl, hh)) => {
                let (w, h) = edit::size(&self.m);
                let size = Size::new(w, h, self.female());
                let rest = work::rest_bone(&self.data, &size, 19);
                let bind = self.data.bind.get(19).copied().unwrap_or([0.0; 3]);
                // On the face: the avatar head is mostly cranium, the eyes sit about 0.4 up from the chin.
                let f = [0.5, 0.42, 0.5];
                let c = [0, 1, 2].map(|k| hl[k] + (hh[k] - hl[k]) * f[k] - bind[k] + rest[k]);
                Cam {
                    x,
                    y,
                    ppm: px / (hh[1] - hl[1]).max(0.05),
                    look: c,
                }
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
                Cam {
                    x: l(c.x, t.x),
                    y: l(c.y, t.y),
                    ppm: l(c.ppm, t.ppm),
                    look: [0, 1, 2].map(|k| l(c.look[k], t.look[k])),
                }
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
        let view = shade::View {
            yaw: self.yaw,
            look: c.look,
            ppm: c.ppm * s,
            at_x: (c.x - rect[0]) * s,
            at_y: (c.y - rect[1]) * s,
            w,
            h,
        };
        let (sw, sh) = edit::size(&self.m);
        let job = work::RenderJob {
            parts: b.parts.clone(),
            pose: self.pose(),
            size: Size::new(sw, sh, self.female()),
            view,
            rect,
        };
        self.renderer.request(job);
        self.rendering = true;
    }

    // ----- previews -----------------------------------------------------------------------------------

    fn shot_for(&self, cat: &'static Cat, index: usize) -> Shot {
        // Previews show the avatar the page started from, not what focus has tried on, so moving the focus
        // does not redraw every preview.
        let (m, look) = self.saved.get(&self.stack.len()).map(|s| (&s.0, &s.1)).unwrap_or((&self.m, &self.look));
        let mut s = shot_for(&self.data, m, look, &self.idle_pose, cat, index);
        // The side pages mirror their previews by the side of what the page's avatar wears (0x920df708).
        if side_of(cat).is_some() && self.side(m) {
            s.mirror = true;
            s.key ^= 0x5157_4e1d_e000_0000;
        }
        s
    }

    /// The side test of the earrings, wristwear and rings pages (0x920df5d0), on an avatar: the last worn item
    /// with the page's component mask, the x of its first mesh part's first vertex, and the page's kind (wristwear
    /// and earrings 2, rings 1: +0x18 of the category table at 0x92006310); true means the other side, when
    /// kind 1 finds x >= 0 or kind 2 finds x < 0. False on any other screen or without such an item.
    fn side(&self, m: &[u8]) -> bool {
        let Some(Screen::Items { cat, .. }) = self.stack.last() else {
            return false;
        };
        let Some((mask, kind)) = side_of(cat) else { return false };
        let t = &self.data.toc;
        let Some(e) = edit::worn(m)
            .into_iter()
            .rev()
            .find(|e| u16::from_be_bytes([e[16], e[17]]) as u32 == mask)
        else {
            return false;
        };
        let Some(x) = avatar::stock(t, &e[..16]).and_then(|a| avatar::first_vertex_x(&a)) else {
            return false;
        };
        (kind == 1) == (x >= 0.0)
    }

    /// A focus move on a side page (0x920df990 -> 0x920df8d8): when the focused item is worn now or by the page's
    /// avatar (0x920deff0), the loaded avatar is tested and the screen's placement set again, mirrored for the
    /// other side (0x920df6b8 -> 0x920c34f0: yaw -> -yaw - 0.29), with the 1.2 s turn back to the front.
    fn side_focus(&mut self) {
        let Some(Screen::Items { cat, .. }) = self.stack.last() else { return };
        if side_of(cat).is_none() {
            return;
        }
        let Some((_, Act::Cell(Cell::Item(i)), _)) = self.hits.get(self.focus).copied() else {
            return;
        };
        let t = &self.data.toc;
        let worn = |m: &[u8]| edit::worn_records(m, t).contains(&i);
        let saved = self.saved.get(&self.stack.len()).map(|s| worn(&s.0)).unwrap_or(false);
        if !(worn(&self.m) || saved) {
            return;
        }
        let loaded = self.built_m.clone().unwrap_or_else(|| self.m.clone());
        self.side_flip = self.side(&loaded);
        if std::env::var_os("AVEDIT_LOG").is_some() {
            eprintln!("side test on #{i} at {:.2}s: {}", self.time, self.side_flip);
        }
        self.spring_t = 1.2;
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

    // ----- cells of item pages ------------------------------------------------------------------------

    fn cells(&self, s: &Screen) -> Vec<Cell> {
        let body = edit::body(&self.m);
        match s {
            Screen::Items { cat, .. } => {
                let mut v = Vec::new();
                if cat.remove.is_some() {
                    v.push(Cell::Remove);
                }
                if let Some(placed) = self.placed(cat) {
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
            Screen::Variants { index, .. } => (0..avatar::palettes(&self.data.toc, *index).len())
                .map(|p| Cell::Variant(*index, p))
                .collect(),
            Screen::Colours { tone, .. } => {
                // Eye Shadow Color starts with its remove button (0x920d9ae0: Grid1x1Button_deleteitem,
                // remove_eyeshadow), five colours beside it on the first page.
                let mut v: Vec<Cell> = if *tone == 5 { vec![Cell::Remove] } else { Vec::new() };
                v.extend(self.data.palettes.get(*tone).into_iter().flatten().map(|&c| Cell::Tone(*tone, c)));
                v
            }
            Screen::Outfits { .. } => {
                let mut v = vec![Cell::SaveOutfit];
                v.extend((0..self.outfits.len()).map(Cell::Outfit));
                v
            }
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
            Screen::Items { cat, .. } if self.placed(cat).is_some() => 8,
            _ => 6,
        }
    }

    /// The scene a screen is drawn in: the top menu's GridMain (four by two), Grid for the categories that place
    /// their items on its eight buttons, Grid2x3 for the six-item pages, HeightAndWidth for the body size.
    fn scene_of(&self, s: &Screen) -> &'static Scene {
        match s {
            Screen::Menu { .. } => &GRID_MAIN_SCENE,
            Screen::BodySize { .. } => &HEIGHT_WIDTH_SCENE,
            Screen::Items { cat, .. } if self.placed(cat).is_some() => &GRID_SCENE,
            Screen::Items { .. } | Screen::Variants { .. } | Screen::Colours { .. } | Screen::Outfits { .. } => &GRID_2X3_SCENE,
            Screen::NewAvatar { .. } => &GRID_MAIN_SCENE,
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
            Screen::Items { page, .. } | Screen::Variants { page, .. } | Screen::Colours { page, .. } | Screen::Outfits { page } => *page,
            _ => 0,
        }
    }

    fn set_page(&mut self, p: usize) {
        if let Some(Screen::Items { page, .. } | Screen::Variants { page, .. } | Screen::Colours { page, .. } | Screen::Outfits { page }) =
            self.stack.last_mut()
        {
            *page = p;
        }
        self.shots.clear();
        self.asked.clear();
    }

    // ----- actions ------------------------------------------------------------------------------------

    /// Screens that keep the avatar they started from (item pages, colours, colour variants, My Outfits).
    fn saves(s: &Screen) -> bool {
        matches!(
            s,
            Screen::Items { .. } | Screen::Colours { .. } | Screen::Variants { .. } | Screen::Outfits { .. }
        )
    }

    fn push(&mut self, s: Screen) {
        // The grid scenes' ForwardOut / ForwardIn, with down_a_menu_in_the_hierarchy (their sound timeline).
        self.leaving = self.stack.last().cloned();
        self.trans = Some((Trans::Forward, self.time));
        if !matches!(s, Screen::NewAvatar { .. }) {
            self.audio.sfx("down_a_menu_in_the_hierarchy");
        }
        let saves = App::saves(&s);
        // The editor keeps each screen's focus on its stack entry and restores it on the way back (0x920ed2f0 /
        // 0x920ed5d8).
        self.focus_back.push(self.focus);
        // A screen going on clears the examine animation left for the way back (0x920c3758), and the placement it
        // sets is never mirrored.
        self.pending = None;
        self.side_flip = false;
        self.stack.push(s);
        if saves {
            self.saved.insert(self.stack.len(), (self.m.clone(), self.look.clone()));
        }
        self.focus = 0;
        self.tried = None;
        self.shots.clear();
        self.asked.clear();
    }

    fn pop(&mut self) {
        // A screen coming off plays the examine animation an item choice left (0x920c3820); B's pops never find
        // one, since every screen going on clears it.
        if let Some(n) = self.pending.take() {
            self.queue_slot(n, false);
        }
        // Its placement is set unmirrored (0x920c34f0 with 0).
        self.side_flip = false;
        self.saved.remove(&self.stack.len());
        self.leaving = self.stack.pop();
        self.trans = Some((Trans::Back, self.time));
        self.focus = self.focus_back.pop().unwrap_or(0);
        self.tried = None;
        self.shots.clear();
        self.asked.clear();
    }

    /// A choice made: back out of every editing screen to the menu under them (0x920dd0b0).
    fn pop_saving(&mut self) {
        while self.stack.len() > 1 && self.stack.last().map(App::saves).unwrap_or(false) {
            self.pop();
        }
    }

    fn back(&mut self) {
        if self.tour.is_some() {
            eprintln!("back at {:.2}s", self.time);
        }
        // The Saving screen takes no input.
        if matches!(self.dialog, Some(Dialog::Saving(_))) {
            return;
        }
        if self.dialog.take().is_some() {
            self.audio.sfx("popup_disappearing");
            return;
        }
        match self.stack.last().cloned() {
            Some(Screen::BodySize { was }) => {
                edit::set_size(&mut self.m, was.0, was.1);
            }
            // The start screen's stack is only itself and its legend has no B: there is no way back.
            Some(Screen::NewAvatar { .. }) => return,
            // B on the top menu saves and leaves (0x920c59e0 opens the Saving screen there).
            Some(Screen::Menu { menu }) if std::ptr::eq(menu, &ROOT) => {
                self.save_exit();
                return;
            }
            _ => {}
        }
        // An editing screen puts back the avatar it started from (0x920c7e30).
        if let Some((m, look)) = self.saved.get(&self.stack.len()).cloned() {
            self.m = m;
            self.look = look;
            self.changed();
        }
        if self.stack.len() > 1 {
            // BackwardOut / BackwardIn; the B button plays btn_Back.
            self.pop();
            self.audio.sfx("btn_back");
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
            Go::Colour(tone, title) => {
                self.push(Screen::Colours { tone, title, page: 0 });
                // Focus starts on the colour worn.
                let s = self.stack.last().cloned().unwrap();
                let cells = self.cells(&s);
                if let Some(k) = cells.iter().position(|&c| matches!(c, Cell::Tone(..)) && self.chosen(&s, c)) {
                    self.set_page(k / 6);
                    self.focus = k % 6;
                }
            }
            Go::BodySize => {
                let was = edit::size(&self.m);
                self.push(Screen::BodySize { was });
            }
            Go::NewAvatar => {
                // Choose New Avatar (0x920ea1a8) opens screen 0x51 first, a dialog asking (string 14, no title).
                self.audio.sfx("popup_appearing");
                self.dialog = Some(Dialog::StartOver);
            }
            Go::SaveExit => self.save_exit(),
            Go::Props => {
                // 0x920ef518: the Props page opens when there are two or more props or one is worn; the first
                // visit shows Introducing Props either way.
                let body = edit::body(&self.m);
                let n = self.data.items(is_prop, body).len();
                let worn = edit::worn_records(&self.m, &self.data.toc)
                    .iter()
                    .any(|&i| is_prop(self.data.toc.rec(i).flags()));
                if n > 1 || worn {
                    self.open(Go::Items(&PROPS));
                }
                self.introduce(203, 202);
            }
            Go::Outfits => {
                self.push(Screen::Outfits { page: 0 });
                self.introduce(198, 197);
            }
            Go::Awards => self.introduce(8, 7),
            Go::Live => {
                self.audio.sfx("popup_appearing");
                self.dialog = Some(Dialog::Message(self.data.s(22).to_string()));
            }
        }
    }

    /// A first-visit introduction, once per avatar file.
    fn introduce(&mut self, title: u16, body: u16) {
        if self.seen.insert(title) {
            let list: Vec<String> = self.seen.iter().map(|s| s.to_string()).collect();
            let _ = std::fs::write(side_path(&self.data, "seen"), list.join("\n"));
            self.audio.sfx("popup_appearing");
            self.dialog = Some(Dialog::Intro(title, body));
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
            Ok(()) => {
                // The outro music under the Saving screen; the window closes after. Nothing new plays on the avatar:
                // no editor code queues the run-off slots 59..66 for the editor's models (only the start screen's
                // buttons do, through 0x920f82a8).
                self.exiting = Some(self.time);
                self.saved_now = true;
                self.dialog = Some(Dialog::Saving(self.time));
                self.editing_music = false;
                self.start_music = false;
                self.gap_t = None;
                self.music_want = Some(("avatar_steve_burke_ver3_outro_music", false));
            }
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

    /// Puts a cell's choice on the avatar the screen started from: the item buttons do this 0.01 s after focus
    /// rests on them (their timer, 0x920dc090, 0.3 s only under a flag nothing sets), the colour buttons likewise
    /// (0x920dd190).
    fn try_on(&mut self, c: Cell) {
        let Some((m, look)) = self.saved.get(&self.stack.len()).cloned() else {
            return;
        };
        let Some(s) = self.stack.last().cloned() else { return };
        self.m = m;
        self.look = look;
        let data = self.data.clone();
        let t = &data.toc;
        match (&s, c) {
            (Screen::Items { cat, .. }, Cell::Item(i)) => match cat.what {
                What::Worn => {
                    self.remember();
                    edit::wear(&mut self.m, t, i);
                    self.keep_dressed();
                    self.remember();
                }
                What::Face(slot) => edit::set_face(&mut self.m, t, slot, Some(i)),
                What::Shape(k) => edit::set_shape(&mut self.m, t, k, i),
            },
            (Screen::Items { cat, .. }, Cell::Remove) => match cat.what {
                What::Worn => edit::take_off(&mut self.m, t, cat.pred),
                What::Face(slot) => edit::set_face(&mut self.m, t, slot, None),
                What::Shape(_) => {}
            },
            // Eye shadow colours put on the worn eyes' own shadow (their companion); the page's first button
            // takes the shadow off (0x920dd370).
            (Screen::Colours { .. }, Cell::Remove) => edit::set_face(&mut self.m, t, 4, None),
            (_, Cell::Tone(k, col)) => {
                edit::set_tone(&mut self.m, k, col);
                // The presets keep both facial feature tones equal.
                if k == 7 {
                    edit::set_tone(&mut self.m, 8, col);
                }
                if k == 5 {
                    let shadow = edit::face(&self.m, t, 1).and_then(|e| data.companion(e));
                    edit::set_face(&mut self.m, t, 4, shadow);
                }
            }
            (_, Cell::Variant(i, p)) => {
                self.look.palettes.insert(i, p);
            }
            _ => {}
        }
        self.changed();
    }

    /// A pressed: the choice stays. An item with colour variants opens them; anything else goes back to the menu
    /// (0x920dbca0, 0x920dd1e0).
    fn cell(&mut self, c: Cell) {
        let Some(s) = self.stack.last().cloned() else { return };
        match c {
            Cell::SaveOutfit => return self.save_outfit(),
            Cell::Outfit(k) => {
                self.audio.sfx("popup_appearing");
                self.dialog = Some(Dialog::OutfitChoice(k));
                return;
            }
            Cell::Empty => return,
            _ => {}
        }
        self.try_on(c);
        if let (Screen::Items { cat, .. }, Cell::Item(i)) = (&s, c) {
            if cat.what == What::Worn && avatar::palettes(&self.data.toc, i).len() > 1 {
                let p = self.look.palettes.get(&i).copied().unwrap_or(0);
                self.push(Screen::Variants { index: i, page: 0 });
                self.focus = p % 6;
                self.set_page(p / 6);
                self.tried = Some((self.stack.len(), p / 6, p % 6));
                return;
            }
        }
        // The item pages' A (0x920dee00, whichever cell): half the time (rand(100) < 50) the page leaves the
        // examine animation its component mask picks (0x920dbe00) for the way back, where the first pop plays it
        // (0x920c3820).
        let examine = match &s {
            Screen::Items { cat, .. } => cat.clip,
            Screen::Variants { index, .. } => examine_slot(self.data.toc.rec(*index).flags()),
            _ => None,
        };
        if self.rand(100) < 50 {
            self.pending = examine;
        }
        self.saved.clear();
        self.pop_saving();
    }

    /// Whether a Color menu entry is on: the editor turns an entry off when the worn item in its slot takes no
    /// colour, and leaves it as it was when the slot holds nothing it lists (0x920e9f60); facial hair colour is
    /// on with facial hair; eye shadow and skin are always on.
    fn refresh_colour_on(&mut self) {
        let data = self.data.clone();
        let t = &data.toc;
        let listed = |i: Option<usize>| i.filter(|&i| crate::editor::data::listed(t.rec(i).raw));
        let hair = listed(edit::worn_records(&self.m, t).into_iter().find(|&i| is_hair(t.rec(i).flags())));
        let slots = [
            (1usize, hair),
            (7, listed(edit::face(&self.m, t, 5))),
            (4, listed(edit::face(&self.m, t, 2))),
            (2, listed(edit::face(&self.m, t, 0))),
            (3, listed(edit::face(&self.m, t, 1))),
        ];
        for (k, item) in slots {
            if let Some(i) = item {
                self.colour_on[k] = crate::editor::data::colourable(t.rec(i).raw);
            }
        }
        self.colour_on[6] = edit::face(&self.m, t, 3).is_some();
    }

    fn entry_on(&self, go: Go) -> bool {
        match go {
            Go::Colour(k, _) => self.colour_on.get(k).copied().unwrap_or(true),
            _ => true,
        }
    }

    // ----- My Outfits ---------------------------------------------------------------------------------

    /// The avatar in a saved outfit, standing (the outfit buttons' preview).
    fn outfit_thumb(&mut self, k: usize) -> Option<TextureId> {
        // The outfit's preview is the saved avatar itself (mask 0xfff with flags 0x30000: exactly what it wears).
        let o = self.outfits.get(k)?.clone();
        let m = o.worn.clone();
        let mut look = self.look.clone();
        for (i, p) in o.palettes {
            look.palettes.insert(i, p);
        }
        let (w, h) = edit::size(&m);
        let female = edit::female(&m);
        let key = work::key_of(&m, &look, 0x0f17);
        self.want_thumb(Shot {
            key,
            m,
            look,
            pose: Some(self.idle_pose.clone()),
            size: (w, h, female),
            framing: Framing::Stand { yaw: 0.0, metres: 2.0 },
            mirror: false,
            w: 141,
            h: 193,
        })
    }

    fn load_outfits(&mut self) {
        self.outfits.clear();
        let Ok(s) = std::fs::read_to_string(side_path(&self.data, "outfits")) else {
            return;
        };
        for l in s.lines() {
            let mut it = l.split('\t');
            let (Some(name), Some(hex)) = (it.next(), it.next()) else { continue };
            let pals = it.next().unwrap_or("");
            let worn: Vec<u8> = (0..hex.len() / 2)
                .filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
                .collect();
            let palettes = pals
                .split(',')
                .filter_map(|p| {
                    let (a, b) = p.split_once(':')?;
                    Some((a.parse().ok()?, b.parse().ok()?))
                })
                .collect();
            if worn.len() == OUTFIT_BYTES {
                self.outfits.push(Outfit {
                    name: name.to_string(),
                    worn,
                    palettes,
                });
            }
        }
    }

    fn write_outfits(&self) -> std::io::Result<()> {
        let mut s = String::new();
        for o in &self.outfits {
            let hex: String = o.worn.iter().map(|b| format!("{b:02x}")).collect();
            let pals: Vec<String> = o.palettes.iter().map(|(a, b)| format!("{a}:{b}")).collect();
            s.push_str(&format!("{}\t{}\t{}\n", o.name.replace(['\t', '\n'], " "), hex, pals.join(",")));
        }
        std::fs::write(side_path(&self.data, "outfits"), s)
    }

    /// Save Outfit: at most 99 (0x920bdb10's check), named on the keyboard; the name offered is "Outfit" and the
    /// next number after the highest one in use (0x920bda68).
    fn save_outfit(&mut self) {
        if self.outfits.len() >= 99 {
            self.audio.sfx("popup_appearing");
            self.dialog = Some(Dialog::Message(self.data.s(196).to_string()));
            return;
        }
        let word = self.data.s(174).to_string();
        let next = self
            .outfits
            .iter()
            .filter_map(|o| o.name.strip_prefix(&word).and_then(|r| r.trim().parse::<u32>().ok()))
            .max()
            .unwrap_or(0)
            + 1;
        self.audio.sfx("popup_appearing");
        self.dialog = Some(Dialog::Name(format!("{word} {next}")));
    }

    /// Save Outfit keeps the whole avatar (the 1000-byte manifest first in the outfit file, 0x920be5f8); an
    /// outfit that would change nothing over an existing one is not saved again (0x920bd820).
    fn outfit_named(&mut self, name: String) {
        let applied = |app: &App, m: &[u8]| {
            let mut x = app.m.clone();
            outfit_onto(&mut x, m, &app.data);
            x
        };
        let mine = applied(self, &self.m.clone());
        if self.outfits.iter().any(|o| applied(self, &o.worn) == mine) {
            return;
        }
        let t = &self.data.toc;
        let palettes = edit::worn_records(&self.m, t)
            .into_iter()
            .filter_map(|i| self.look.palettes.get(&i).map(|&p| (i, p)))
            .collect();
        self.outfits.push(Outfit {
            name,
            worn: self.m.clone(),
            palettes,
        });
        let msg = match self.write_outfits() {
            Ok(()) => self.data.s(195).to_string(),
            Err(_) => self.data.s(29).to_string(),
        };
        self.dialog = Some(Dialog::Message(msg));
    }

    fn wear_outfit(&mut self, k: usize) {
        let Some(o) = self.outfits.get(k).cloned() else { return };
        let data = self.data.clone();
        outfit_onto(&mut self.m, &o.worn, &data);
        for (i, p) in o.palettes {
            self.look.palettes.insert(i, p);
        }
        self.changed();
        self.saved.clear();
        self.pop_saving();
    }

    fn act(&mut self, a: Act) {
        if self.tour.is_some() {
            eprintln!("act {:?} at {:.2}s, focus {}", a, self.time, self.focus);
        }
        // A button press: the visuals' Press frame plays passing_over_an_item; a disabled one plays its
        // PressDisable frame instead (Focus_negative, and the label shakes).
        let off = match (a, self.stack.last()) {
            (Act::Open(k), Some(Screen::Menu { menu })) => menu_entries(menu, self.female()).get(k).map(|e| !self.entry_on(e.2)).unwrap_or(false),
            _ => false,
        };
        if off {
            self.audio.sfx("focus_negative");
            if let Act::Open(k) = a {
                self.shake = Some((k, self.time));
            }
            return;
        }
        if matches!(
            a,
            Act::Open(_) | Act::Cell(_) | Act::Accept | Act::Preset(_) | Act::Yes | Act::No | Act::Alt
        ) {
            self.audio.sfx("passing_over_an_item");
        }
        match a {
            Act::Store => {
                self.audio.sfx("popup_appearing");
                self.dialog = Some(Dialog::Message(self.data.s(22).to_string()));
            }
            Act::Back => self.back(),
            Act::Open(k) => {
                if let Some(Screen::Menu { menu }) = self.stack.last() {
                    if let Some(e) = menu_entries(menu, self.female()).get(k).copied() {
                        self.open(e.2);
                    }
                }
            }
            Act::Cell(c) => self.cell(c),
            Act::Page(d) => {
                if let Some(s) = self.stack.last().cloned() {
                    let n = self.cells(&s).len().div_ceil(self.per_page(&s)).max(1);
                    let p = (App::page_of(&s) as i32 + d).rem_euclid(n as i32) as usize;
                    if n > 1 {
                        // LeftOut + RightIn going on, RightOut + LeftIn going back, with the page sound.
                        self.leaving = Some(s);
                        self.trans = Some((Trans::Page(d), self.time));
                        self.audio.sfx("new_left_or_right_arrows_move_between_screens");
                    }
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
                // HeightAndWidth's sfx{Width,Height}{Increase,Decrease}1..4 and sfxFail (0x920d32a8): up plays Increase
                // with the step reached, down Decrease with the step reached plus one, no change sfxFail.
                let old = edit::size(&self.m);
                let from = if axis == 0 { old.0 } else { old.1 };
                let steps = &self.data.steps[axis];
                let at = |v: f32| steps.iter().position(|s| (s - v).abs() < 1e-3).unwrap_or(2);
                let (j, side) = (at(from), if axis == 0 { "width" } else { "height" });
                if i == j {
                    self.audio.sfx("general_button_press_back");
                } else if i > j {
                    self.audio.sfx(&format!("{side}_increase_0{}", i.clamp(1, 4)));
                } else {
                    self.audio.sfx(&format!("{side}_decrease_0{}", (i + 1).clamp(1, 4)));
                }
                edit::set_size(&mut self.m, w, h);
            }
            Act::Accept => {
                if let Some(Screen::BodySize { .. }) = self.stack.last() {
                    self.pop();
                }
            }
            Act::Preset(k) => {
                // A on a standing avatar (0x920b0010): no question; UI sound 6 (Transition_select_to_editor), the
                // music director to state 2 (the editing tracks, without ApplicationIntro) over 0.8 s, and timer
                // 0x459 hands the avatar to the editor 2.15 s later. Every other avatar stops.
                // Only a floating avatar takes the press (state 3); it celebrates (creator_floating_celebrate).
                let on_start = matches!(self.stack.last(), Some(Screen::NewAvatar { .. }));
                let data = self.data.clone();
                let floating = self.stage.as_mut().filter(|st| st.pressed.is_none()).and_then(|st| {
                    let a = st.actors.iter_mut().find(|a| !a.dummy && a.k == Some(k) && a.state == 3)?;
                    let celebrate = crate::editor::lineup::clip(&data, crate::editor::lineup::CELEBRATE)?;
                    let mut seq = vec![(celebrate, false)];
                    seq.extend(data.slot(2).map(|c| (c, true)));
                    a.player.as_mut()?.play(&seq);
                    a.state = 5;
                    let idx = a.idx;
                    st.pressed = Some(idx);
                    Some(())
                });
                if on_start && self.picked.is_none() && floating.is_some() {
                    self.picked = Some((k, self.time));
                    self.audio.sfx("transition_select_to_editor");
                    self.start_music = false;
                    self.editing_music = true;
                    self.gap_t = None;
                    self.deck.clear();
                    let t = self.next_track();
                    self.music_want = Some((TRACKS[t], false));
                    self.music_fade_s = 0.8;
                }
            }
            Act::Scroll(d) => {
                // A page turn (0x920b0508 next, 0x920b0560 previous), only while every avatar stands: twenty
                // pages, wrapping; UI sound 8 (Avatars_more_choices) forward, 7 (Avatars_run_in) back.
                // The asked-for page moves at once; the scene turns the buttons on its next frame.
                if self.picked.is_none() && self.start_ready {
                    if let Some(st) = self.stage.as_mut() {
                        st.want = (st.page as i32 + d).rem_euclid(20) as usize;
                        st.next = d > 0;
                        self.audio.sfx(if d > 0 { "avatars_more_choices" } else { "avatars_run_in" });
                        self.start_ready = false;
                    }
                }
            }
            Act::Yes => match self.dialog.take() {
                // Start Over's Yes (0x920dd960): the stack cleared to the start screen, the music to state 4
                // (nothing) over 0.6 s.
                Some(Dialog::StartOver) => {
                    self.editing_music = false;
                    self.start_music = false;
                    self.gap_t = None;
                    self.music_want = None;
                    self.audio.silence(0.6);
                    self.enter_start();
                }
                // Wear the outfit.
                Some(Dialog::OutfitChoice(k)) => self.wear_outfit(k),
                Some(Dialog::DeleteOutfit(k)) => {
                    if k < self.outfits.len() {
                        self.outfits.remove(k);
                        let _ = self.write_outfits();
                    }
                }
                Some(Dialog::Name(name)) => {
                    let name = name.trim().to_string();
                    if !name.is_empty() {
                        self.audio.sfx("saving_an_outfit");
                        self.outfit_named(name);
                    }
                }
                _ => {}
            },
            Act::No => {
                self.dialog = None;
            }
            Act::Alt => {
                // Delete Outfit asks first (0xd).
                if let Some(Dialog::OutfitChoice(k)) = self.dialog.take() {
                    self.dialog = Some(Dialog::DeleteOutfit(k));
                }
            }
        }
    }

    /// Timer 0x459 (0x920c64d0): the picked lineup avatar becomes the one being edited and the stack becomes the
    /// top menu (0x920edb00). The sound and the music changed at the press.
    fn take_lineup(&mut self, k: usize) {
        self.picked = None;
        self.start_ready = false;
        // 0x920c64d0: the lineup's built model becomes the editor's (0x920f8350), its transform the stage placement,
        // snapped (0x920c2650 with 1.0), from which the editor blends to the top menu's; the celebration plays on.
        let actor = self
            .stage
            .as_mut()
            .and_then(|st| st.actors.iter_mut().find(|a| !a.dummy && a.k == Some(k)));
        let (handed, player) = match actor {
            Some(a) => (Some((a.pos, a.yaw)), a.player.take()),
            None => (None, None),
        };
        let model = self.models.get(&k).cloned();
        if let Some(p) = self.lineup.get(k) {
            self.m = p.clone();
            self.look = avatar::Look::default();
            self.last.clear();
            self.remember();
            self.have_avatar = true;
            self.stack = vec![Screen::Menu { menu: &ROOT }];
            self.focus_back.clear();
            self.saved.clear();
            self.focus = 0;
            self.yaw = 0.0;
            self.cam = None;
            self.built = None;
            self.frame = None;
            self.changed();
            if let Some((pos, yaw)) = handed {
                self.place = [0.0, yaw, 0.0, pos[0], pos[1], pos[2]];
                self.place_set = true;
            } else {
                self.place_set = false;
            }
            if let Some(parts) = model {
                let full = shade::bounds(&parts);
                let head = parts.iter().find(|p| p.mask == 1).map(|p| shade::bounds(std::slice::from_ref(p)));
                self.built = Some(work::Built {
                    seq: self.seq,
                    parts,
                    full,
                    head,
                    err: None,
                });
            }
            // Its renderer, tracks and all: the celebration and the list after it play on where they are.
            if let Some(p) = player {
                self.av = p;
            }
            self.lineup.clear();
            self.stage = None;
            self.models.clear();
            self.models_asked.clear();
            self.leaving = None;
            self.trans = Some((Trans::Forward, self.time));
        }
    }

    /// The start screen's timers, once a frame: 0x458 starts when the first avatar stands and on its second tick,
    /// 1.4 s later, sets the music director to state 0 (the selection theme, then the title theme and silence)
    /// with a 0.1 s fade (0x920ad580); 0x459 hands the picked avatar over 2.15 s after the press.
    fn update_start(&mut self, dt: f32) {
        if !matches!(self.stack.last(), Some(Screen::NewAvatar { .. })) {
            return;
        }
        self.step_stage(dt);
        if let Some(t0) = self.start_arrived {
            if self.time - t0 >= 1.4 && !self.start_music && !self.editing_music && self.picked.is_none() {
                self.start_music = true;
                self.start_deck.clear();
                self.music_want = Some(("avatar_steve_burke_ver3_intro_selection_screen", false));
                self.music_fade_s = 0.1;
            }
        }
        if let Some((k, t0)) = self.picked {
            if self.time - t0 >= 2.15 {
                self.take_lineup(k);
            }
        }
    }
}

/// A preview of one item: a manifest with only that item (and the head and face, for face parts and hair),
/// in the avatar's tones.
pub fn shot_for(data: &Data, m: &[u8], look: &avatar::Look, idle: &Arc<Pose>, cat: &'static Cat, index: usize) -> Shot {
    let t = &data.toc;
    let mut m2 = vec![0u8; crate::manifest::SIZE];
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
    Shot {
        key,
        m: m2,
        look: l,
        pose,
        size: (0.0, 0.0, edit::female(m)),
        framing: cat.framing,
        mirror: false,
        w: 120,
        h: 120,
    }
}

fn colours_path(data: &Data) -> std::path::PathBuf {
    side_path(data, "colours")
}

/// A file kept next to the avatar file (<avatar>.<ext>).
fn side_path(data: &Data, ext: &str) -> std::path::PathBuf {
    let mut p = data.paths.avatar.clone().into_os_string();
    p.push(".");
    p.push(ext);
    p.into()
}

/// The bytes an outfit keeps: the whole manifest.
const OUTFIT_BYTES: usize = crate::manifest::SIZE;

/// An outfit put on an avatar as 0x920da1e8 does: every worn item but hair comes off, the outfit's worn items
/// but hair go on, the lip and eye shadow colours (tones 2 and 5) are the outfit's, and eye shadow is off when
/// the outfit has none, else the shadow of the avatar's own eyes. Body, head, shape, size, hair and the other
/// colours stay.
fn outfit_onto(m: &mut [u8], outfit: &[u8], data: &Data) {
    let t = &data.toc;
    let flags = |e: &[u8; 32]| u32::from_be_bytes([e[0], e[1], e[2], e[3]]);
    let mut list: Vec<[u8; 32]> = edit::worn(m).into_iter().filter(|e| flags(e) == 4).collect();
    list.extend(edit::worn(outfit).into_iter().filter(|e| flags(e) != 4));
    edit::set_worn(m, t, &list);
    for k in [2, 5] {
        edit::set_tone(m, k, edit::tone(outfit, k));
    }
    let shadow = if edit::face(outfit, t, 4).is_none() {
        None
    } else {
        edit::face(m, t, 1).and_then(|e| data.companion(e))
    };
    edit::set_face(m, t, 4, shadow);
}

/// A menu's entries for this avatar: (label, picture base name, target).
fn menu_entries(menu: &'static Menu, female: bool) -> Vec<(u16, &'static str, Go)> {
    menu.tiles
        .iter()
        .map(|t| match (female, t.female) {
            (true, Some(f)) => f,
            _ => (t.label, t.icon, t.go),
        })
        .collect()
}

/// The face expressions the editor sets (0x920ac900, a switch on its expression number): the slices of
/// [mouth, eyebrow side 0, eyebrow side 1, eye side 0, eye side 1]; 10 cycles the eyes every 0.1 s.
fn expression_slices(e: u8, t: f32) -> [u8; 5] {
    match e {
        1 => [6, 4, 4, 6, 6],
        2 => [2; 5],
        3 => [6, 0, 0, 6, 6],
        4 => [1; 5],
        5 => [3; 5],
        6 => [5, 3, 4, 5, 3],
        7 => [0, 0, 0, 13, 13],
        8 => [8, 0, 0, 0, 0],
        9 => [7, 0, 0, 0, 0],
        10 => {
            let k = (t / 0.1) as usize % 4;
            [3, 1, 1, [9, 11, 10, 12][k], [11, 10, 12, 9][k]]
        }
        _ => [0; 5],
    }
}

/// GridTopLevel's Normal timeline (frames 0..31): the tile nods 5 degrees forward and back about its top edge
/// (rotation about x, pivot (85, 0)); the angle in radians (which way is positive is my reading).
fn nod(f: f32) -> f32 {
    let deg = if f < 10.0 {
        5.0 * f / 10.0
    } else if f < 20.0 {
        5.0 - 10.0 * (f - 10.0) / 10.0
    } else if f < 31.0 {
        -5.0 + 5.0 * (f - 20.0) / 11.0
    } else {
        0.0
    };
    deg.to_radians()
}

// ---------------------------------------------------------------------------------------------------------
// Drawing and input

const FULL_UV: Rect = Rect {
    min: Pos2 { x: 0.0, y: 0.0 },
    max: Pos2 { x: 1.0, y: 1.0 },
};
const FLIP_UV: Rect = Rect {
    min: Pos2 { x: 1.0, y: 0.0 },
    max: Pos2 { x: 0.0, y: 1.0 },
};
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

/// A picture turned by `angle` (radians, clockwise on screen) about its centre.
fn tex_rot(p: &egui::Painter, cv: Canvas, id: TextureId, r: [f32; 4], angle: f32, tint: Color32) {
    let rect = cv.rr(r);
    let c = rect.center();
    let (s, co) = angle.sin_cos();
    let rot = |q: Pos2| {
        let d = q - c;
        c + Vec2::new(d.x * co - d.y * s, d.x * s + d.y * co)
    };
    let mut mesh = egui::epaint::Mesh::with_texture(id);
    mesh.add_rect_with_uv(rect, FULL_UV, cv.t(tint));
    for v in &mut mesh.vertices {
        v.pos = rot(v.pos);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// EditorSkin's Spinner (the dashboard's Loading_Large, whose sharedres loadingRing.png is the same file as outerRing.png) at `r`, `f`
/// frames (30 a second) after it appeared: `ring` turning a quarter every 13 frames clockwise, over a 10 % black copy one unit (`unit`
/// on the canvas) lower. Its ringGroup fades and grows from 0, 0.9 to 1, 1 by frame 39 on key 0's curve, 10 outward with p = 3.
fn draw_spinner(p: &egui::Painter, cv: Canvas, ring: TextureId, r: [f32; 4], unit: f32, f: f32) {
    let fade = Curve {
        kind: 10,
        dir: 1,
        p1: 3.0,
        p2: 0.0,
    }
    .at(f / 39.0);
    let r = grow(r, 0.9 + 0.1 * fade);
    let angle = (f / 13.0) * std::f32::consts::FRAC_PI_2;
    tex_rot(
        p,
        cv,
        ring,
        [r[0], r[1] + unit, r[2], r[3]],
        angle,
        Color32::from_black_alpha((25.5 * fade) as u8),
    );
    tex_rot(p, cv, ring, r, angle, Color32::from_white_alpha((255.0 * fade) as u8));
}

/// The pack's files the splash is drawn from, which a host fetches ahead of the rest of the pack.
pub const SPLASH_FILES: [&str; 2] = ["media/background.jpg", "media/outerRing.png"];

/// EditorSplash.xur, the editor's loading screen: 0x920c1f30 loads it into EditorBG's mainSceneParent while the editor has nothing to
/// show yet, where EditorStart or EditorMain go once it has. The scene is blank but for the Spinner control, 100 x 100 at (590, 310)
/// with its 72 x 72 visual centred in it (Anchor 48), over EditorBG's aura: (604, 324), where the dashboard's own DashLoading.xur puts
/// its 72 x 72 Loading_Large over the aura too. A host draws it while the editor's pack is fetched and read; it needs only
/// background.jpg and outerRing.png (SPLASH_FILES).
#[derive(Clone)]
pub struct Splash {
    background: TextureHandle,
    ring: TextureHandle,
    /// Whether the dashboard's aura is drawn over the background (not over a host's own backdrop).
    aura: bool,
    t0: Option<f64>,
}

/// A host's backdrop is drawn darkened (the user, 2026-11-20: the Encore theme's picture was too bright behind the tiles and the avatar).
const BACKDROP_TINT: Color32 = Color32::from_gray(95);

fn backdrop_texture(ctx: &egui::Context, bytes: &[u8]) -> Option<TextureHandle> {
    let i = image::load_from_memory(bytes).ok()?.to_rgba8();
    let img = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
    Some(ctx.load_texture("editor-backdrop", img, TextureOptions::LINEAR))
}

impl Splash {
    /// The same loading screen over a host's own backdrop (App::set_backdrop's) in place of background.jpg and the aura; a picture that
    /// does not read leaves it as it was.
    pub fn with_backdrop(mut self, ctx: &egui::Context, bytes: &[u8]) -> Splash {
        if let Some(t) = backdrop_texture(ctx, bytes) {
            self.background = t;
            self.aura = false;
        }
        self
    }

    /// The splash from SPLASH_FILES' bytes, in that order (on any thread); None when one does not read as a picture.
    pub fn new(ctx: &egui::Context, background: &[u8], ring: &[u8]) -> Option<Splash> {
        let tex = |name: &str, b: &[u8]| {
            let i = image::load_from_memory(b).ok()?.to_rgba8();
            let img = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
            Some(ctx.load_texture(name, img, TextureOptions::LINEAR))
        };
        Some(Splash {
            background: tex("splash-background", background)?,
            ring: tex("splash-ring", ring)?,
            aura: true,
            t0: None,
        })
    }

    /// The same pictures with the Spinner's fade-in to play again.
    pub fn fresh(&self) -> Splash {
        Splash { t0: None, ..self.clone() }
    }

    /// One frame over `ui`'s rectangle, laid out as the editor's own frames are (App::frame).
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let t0 = *self.t0.get_or_insert(now);
        let win = ui.max_rect();
        let k = (win.width() / W).min(win.height() / H);
        let cv = Canvas::new(win.center() - Vec2::new(W * k / 2.0, H * k / 2.0), k);
        let p = ui.painter().clone();
        let kk = (win.width() / W).max(win.height() / H);
        p.image(
            self.background.id(),
            Rect::from_center_size(win.center(), Vec2::new(W * kk, H * kk)),
            FULL_UV,
            if self.aura { Color32::WHITE } else { BACKDROP_TINT },
        );
        if self.aura {
            draw_aura(&p, cv, win);
        }
        draw_spinner(&p, cv, self.ring.id(), [604.0, 324.0, 72.0, 72.0], 1.0, ((now - t0) * 30.0) as f32);
        ctx.request_repaint();
    }
}

/// What a host draws before the splash's pictures are on this PC: EditorBG's scnFade, 15, 15, 15 over the whole window.
pub fn splash_blank(ui: &mut egui::Ui) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, Color32::from_rgb(15, 15, 15));
}

impl App {
    /// Text with the skin's drop shadow: 15,15,15 at 128/255, one unit down and right - the styles give
    /// category_header, DialogText, GridTopLevel and the legend 128, and only category_page_number 196.
    #[allow(clippy::too_many_arguments)]
    fn text(&self, p: &egui::Painter, cv: Canvas, at: [f32; 2], s: &str, px: f32, anchor: Align2, col: Color32) {
        let f = FontId::new(px * cv.k, face());
        let pos = cv.p(at[0], at[1]);
        p.text(
            pos + Vec2::splat(cv.k * cv.s),
            anchor,
            s,
            f.clone(),
            cv.t(Color32::from_rgba_unmultiplied(15, 15, 15, 128)),
        );
        p.text(pos, anchor, s, f, cv.t(col));
    }

    /// Word-wrapped text, each line at the box's left (DialogTextLeftAlign).
    fn text_box_left(&self, p: &egui::Painter, cv: Canvas, r: [f32; 4], s: &str, px: f32, col: Color32) {
        let f = FontId::new(px * cv.k, face());
        let width = |t: &str| p.layout_no_wrap(t.to_string(), f.clone(), col).size().x / cv.k;
        let mut y = r[1];
        for para in s.split('\n') {
            let mut cur = String::new();
            let mut lines: Vec<String> = Vec::new();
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
            for l in lines {
                self.text(p, cv, [r[0], y], l.trim_end_matches('\r'), px, Align2::LEFT_TOP, col);
                y += px * 1.15;
            }
            y += px * 0.2;
        }
    }

    /// Word-wrapped text, each line centred in `r`; with `centre` the lines sit in the middle of its height.
    #[allow(clippy::too_many_arguments)]
    fn text_box_at(&self, p: &egui::Painter, cv: Canvas, r: [f32; 4], s: &str, px: f32, col: Color32, centre: bool) {
        let f = FontId::new(px * cv.k, face());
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
        // A box with a height (r[3] > 0 and room to spare) centres its lines vertically too.
        let top = r[1] + ((r[3] - lines.len() as f32 * lh) / 2.0).max(0.0) * if centre { 1.0 } else { 0.0 };
        for (i, l) in lines.iter().enumerate() {
            self.text(p, cv, [r[0] + r[2] / 2.0, top + i as f32 * lh], l, px, Align2::CENTER_TOP, col);
        }
    }

    fn img(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, name: &str, r: [f32; 4], tint: Color32) {
        if let Some(id) = self.image(ctx, name) {
            p.image(id, cv.rr(r), FULL_UV, cv.t(tint));
        }
    }

    /// A picture on a quadrilateral (canvas corners: top left, top right, bottom right, bottom left).
    fn img_quad(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, name: &str, q: [Pos2; 4], tint: Color32) {
        let Some(id) = self.image(ctx, name) else { return };
        let mut mesh = egui::epaint::Mesh::with_texture(id);
        let uv = [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
        let col = cv.t(tint);
        for k in 0..4 {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: cv.p(q[k].x, q[k].y),
                uv: uv[k],
                color: col,
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        p.add(egui::Shape::mesh(mesh));
    }

    fn hit(&mut self, r: [f32; 4], a: Act, nav: bool) -> bool {
        let sel = self.focus == self.hits.len();
        self.hits.push((r, a, nav));
        sel
    }

    /// A screen's category name (EditorSkin's category_header, PointSize 24): the label box runs from 142.84 to
    /// 838.15 of scnMain and the text is set against its left, level with its middle, as the console shows
    /// ("Dress Up", "Headwear" at the left of the screen).
    fn header(&self, p: &egui::Painter, cv: Canvas, r: [f32; 4], s: &str) {
        self.text(p, cv, [r[0], r[1] + r[3] / 2.0], s, cv.tp(24.0), Align2::LEFT_CENTER, TEXT);
    }

    /// The avatar on the console's stage, rendered over the whole canvas into a GPU slot: its fixed perspective
    /// camera and the screen's placement (avedit::stage), seen directly or through a world-space transform put
    /// in front of the view (the mirror's reflection, which 0x920c5580 multiplies into the view matrix: the
    /// camera in the avatar's space is then the reflected eye). Returns the slot's texture.
    fn render_avatar(&mut self, ctx: &egui::Context, cv: Canvas, slot: usize, refl: Option<&M4>) -> Option<TextureId> {
        let parts = self.built.as_ref()?.parts.clone();
        let s = cv.k * ctx.pixels_per_point();
        let (w, h) = ((W * s).round() as u32, (H * s).round() as u32);
        let (mvp, nrm) = crate::editor::stage::matrices_seen(&self.place, self.yaw, W / H, refl);
        let seen_from = refl
            .map(|r| crate::editor::stage::apply(r, crate::editor::stage::EYE))
            .unwrap_or(crate::editor::stage::EYE);
        let eye = crate::editor::stage::world_to_model(&self.place, self.yaw, seen_from);
        // The editor never sets its models' light, so the renderer's own shines, fixed in the world; the library
        // takes it through the view it draws with (0x9214c1d8), so the reflection's view reflects it too.
        let dir = match refl {
            Some(r) => {
                let (a, o) = (crate::editor::stage::apply(r, shade::LIGHT_DIR), crate::editor::stage::apply(r, [0.0; 3]));
                [a[0] - o[0], a[1] - o[1], a[2] - o[2]]
            }
            None => shade::LIGHT_DIR,
        };
        let rig = shade::Rig::along(dir, 0.0);
        let (sw, sh) = edit::size(&self.m);
        let size = Size::new(sw, sh, self.female());
        let pose = self.pose();
        // The floor shadow, drawn first (0x920f7d08 with 1, for this draw and the reflection's alike): the 1 m
        // quad under the animated root as the model's world places it, turned with that world's yaw, on the floor
        // 0x920c41b0 gives off the start screen - the placement's own y (mgr+0x370).
        let world = crate::editor::stage::model_to_world(&self.place, self.yaw);
        let r = pose.first().map(|b| b.0).unwrap_or([0.0; 3]);
        let mut at = crate::editor::stage::apply(&world, [r[0], 0.0, r[2]]);
        at[1] = self.place[4];
        let shadow = shadow_mvp(&crate::editor::stage::view_proj_seen(W / H, refl), at, self.place[1]);
        let data = self.data.clone();
        let face = self.avatar_face();
        let g = self.gpu.as_mut()?;
        let item = crate::editor::gpu::Item {
            parts,
            pose: &pose,
            size: &size,
            mvp,
            nrm,
            eye,
            face,
            rig,
            shadow: Some(shadow),
        };
        g.draw_many(slot, &data, &[item], w, h);
        g.texture(slot)
    }

    fn draw_avatar(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) {
        if matches!(self.stack.last(), Some(Screen::NewAvatar { .. })) {
            // EditorStart's scnAvatar, drawn before its buttons.
            self.draw_lineup(ctx, p, cv);
            return;
        }
        if self.gpu.is_some() {
            if self.built.is_none() {
                return;
            }
            if let Some(id) = self.render_avatar(ctx, cv, crate::editor::gpu::MAIN, None) {
                p.image(id, cv.r(0.0, 0.0, W, H), FULL_UV, Color32::WHITE);
            }
            return;
        }
        let (Some(c), Some(b)) = (self.cam, self.built.as_ref()) else { return };
        let ground = b.full.0[1];
        let feet_y = c.y + (c.look[1] - ground) * c.ppm;
        let sh = [c.x - 0.36 * c.ppm, feet_y - 0.1 * c.ppm, 0.72 * c.ppm, 0.2 * c.ppm];
        self.img(ctx, p, cv, "AvatarShadow.png", sh, Color32::from_white_alpha(170));
        if let Some((t, r)) = &self.frame {
            p.image(t.id(), cv.rr(*r), FULL_UV, Color32::WHITE);
        }
    }

    fn draw_menu(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, menu: &'static Menu) {
        if std::ptr::eq(menu, &COLOUR_MENU) {
            self.refresh_colour_on();
        }
        if menu.title != NONE {
            self.header(p, cv, main_r(284.69, -26.0, 695.31, 61.93), self.data.s(menu.title));
        } else if !self.gamertag.is_empty() {
            // The top menu's header is the player's gamertag.
            let name = self.gamertag.clone();
            self.header(p, cv, main_r(284.69, -26.0, 695.31, 61.93), &name);
        }
        let f = (self.time - self.focus_t) as f32 * 30.0;
        let mut tiles = Vec::new();
        for (k, e) in menu_entries(menu, self.female()).into_iter().take(8).enumerate() {
            let (x, y) = GRID_MAIN[k];
            let r = main_r(x, y, 170.0, 252.733);
            let sel = self.hit(r, Act::Open(k), true);
            tiles.push((k, e, r, sel));
        }
        // The focused tile is drawn last, over its neighbours.
        tiles.sort_by_key(|x| x.3);
        for (k, (label, icon, go), r, sel) in tiles {
            let on = self.entry_on(go);
            // GridTopLevel's states: (scale, "unselected" opacity, "selected" opacity, label shift).
            // Normal 0..60 (disabled: NormalDisable 140..194 at 0.35) nods; Focus 61..74 pops to 1.25 and shows
            // the selected picture from 74; FocusDisable 195..208 pops at 0.5, then only the selected picture
            // at 0.5 (the press-disabled one); PressDisable 289..307 shakes the label 10 units.
            let (scale, un, se, dx) = if sel {
                let shake = self
                    .shake
                    .filter(|s| s.0 == k)
                    .map(|s| (self.time - s.1) as f32 * 30.0)
                    .filter(|&t| t < 18.0);
                if let Some(t) = shake {
                    let tri = 1.0 - ((t % 6.0) - 3.0).abs() / 3.0;
                    (1.0, 0.0, 0.5, 10.0 * tri)
                } else if on {
                    (pop(&POP_TILE, f), 1.0, if f >= POP_DONE { 1.0 } else { 0.0 }, 0.0)
                } else if f < POP_DONE {
                    (pop(&POP_TILE, f.min(9.0)), 0.5, 0.0, 0.0)
                } else {
                    (1.0, 0.0, 0.5, 0.0)
                }
            } else {
                let since = self.normal_t.get(&k).or(self.normal_t.get(&usize::MAX)).copied().unwrap_or(0.0);
                let nf = ((self.time - since) as f32 * 30.0).max(0.0);
                (1.0, if on { 1.0 } else { 0.35 }, 0.0, nod(nf))
            };
            // The pop scales about the tile's centre. The nod turns it about its top edge: the bottom edge rises
            // by cos and goes back by sin, seen through scnMain's perspective (w = 1 + 0.001 z about its centre).
            let rr = if sel { grow(r, scale) } else { r };
            let tilt = if sel { 0.0 } else { dx };
            let dx = if sel { dx } else { 0.0 };
            let quad = (tilt != 0.0).then(|| {
                let (s, c) = tilt.sin_cos();
                let bot = rr[1] + rr[3] * c;
                let w = 1.0 + 0.001 * rr[3] * s;
                let pr = |x: f32, y: f32| Pos2::new(MAIN_CX + (x - MAIN_CX) / w, MAIN_CY + (y - MAIN_CY) / w);
                [
                    Pos2::new(rr[0], rr[1]),
                    Pos2::new(rr[0] + rr[2], rr[1]),
                    pr(rr[0] + rr[2], bot),
                    pr(rr[0], bot),
                ]
            });
            let alpha = |o: f32| Color32::from_white_alpha((o.clamp(0.0, 1.0) * 255.0) as u8);
            if un > 0.0 {
                let name = format!("{icon}_unselected.png");
                match quad {
                    Some(q) => self.img_quad(ctx, p, cv, &name, q, alpha(un)),
                    None => self.img(ctx, p, cv, &name, rr, alpha(un)),
                }
            }
            if se > 0.0 {
                let name = if on {
                    format!("{icon}_selected.png")
                } else {
                    format!("{icon}_pressdisable.png")
                };
                self.img(ctx, p, cv, &name, rr, alpha(se));
            }
            let k8 = rr[2] / 170.0;
            // The label sits in the band under the picture (the picture is the top two thirds of the tile, 168.5 of 252.733), centred
            // in it both ways, as the console has it.
            let lr = [rr[0] + (9.17 + dx) * k8, rr[1] + 168.5 * k8, 151.67 * k8, 84.2 * k8];
            // GridTopLevel's label is 17 point, drawn at 96 dpi (4/3); k8 already carries scnMain's 0.88 and the tile's pop.
            self.text_box_at(p, cv, lr, self.data.s(label), 17.0 * (4.0 / 3.0) * k8 * cv.s, TEXT, true);
        }
    }

    /// EditorBG's mirror, scnMirror, drawn behind the avatar. It is an XuiPerspectiveScene: each point goes
    /// through its children's transforms and the scene's own (`MIRROR`), then the scene's projection divides it
    /// by w = 1 + 0.001 x ProjectionScale x z about the scene's centre (the XuiPerspectiveScene render, 0x92181cb0:
    /// T(-c) P T(c) with P's _34 = 0.001 (0x92001b30) x ProjectionScale, c = (ProjectionCenterU, V) of the scene,
    /// 0.5 and 0.5 by default (0x9215b3d0)). At z = 3000 that is w = 5.5, so the 3 x 5.18 scale lands as a tall,
    /// narrow glass turned 10 degrees, centred on x + 253.333.
    ///
    /// Its children, in order: "mirror shadow" (Show=false, not drawn); scnMirrorModelBG at (-12, 77) with two
    /// XuiFigures, a 352 x 444 at (-10, -10) of 15,15,15 at opacity 0.9 and a 332 x 424 of 159,152,176 (both the
    /// rectangle figure#0, StrokeWidth 0 by default (0x9215c2e8), FillType 1, solid, by default (0x9215c790));
    /// scnMirrorStencil at (-10, 78), whose AvatarMirrorSceneOverride draws its 332 x 424 figure at (5, 0) into
    /// the stencil only and the avatar again, reflected, where it was drawn (FUN_920ef920); "mirror sheen",
    /// closet_mirror_sheen.png 512 square at (-118, 27), opacity 0.5, BlendMode 5 (additive); scnMirrorModelFG at
    /// (-10, 79) with "mirror bg", closet_mirror_border.png 512 square at (-93.9468, -48.8253) turned by
    /// (-0.001745, 0.002618, 0, -1) about its own origin. The child scenes' rotations are the identity and they
    /// have no scale, so they only move their contents.
    fn draw_mirror(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) {
        let scene = xui_local([self.mirror_x, MIRROR.pos[1], MIRROR.pos[2]], MIRROR.scale, MIRROR.rot, MIRROR.pivot);
        let c = xui_point(&scene, [MIRROR.size[0] * 0.5, MIRROR.size[1] * 0.5]);
        let k = 0.001 * MIRROR.proj;
        let proj = move |m: &M4, u: f32, v: f32| {
            let q = xui_point(m, [u, v]);
            let w = 1.0 + k * q[2];
            Pos2::new(c[0] + (q[0] - c[0]) / w, c[1] + (q[1] - c[1]) / w)
        };
        let at = |dx: f32, dy: f32| mul4(&xui_local([dx, dy, 0.0], [1.0, 1.0], [0.0, 0.0, 0.0, 1.0], [0.0; 3]), &scene);
        let rect = |m: &M4, r: [f32; 4]| {
            [
                proj(m, r[0], r[1]),
                proj(m, r[0] + r[2], r[1]),
                proj(m, r[0] + r[2], r[1] + r[3]),
                proj(m, r[0], r[1] + r[3]),
            ]
        };
        let fg = mul4(
            &xui_local([-93.9468, -48.8253, 0.0], [1.0, 1.0], [-0.001745, 0.002618, 0.0, -1.0], [0.0; 3]),
            &at(-10.0, 79.0),
        );
        let frame = rect(&fg, [0.0, 0.0, 512.0, 512.0]);
        // The console's screen is the canvas: nothing of the scene shows past it (it slides in from x - 640).
        if frame.iter().all(|q| q.x < 0.0) {
            return;
        }
        let p = p.with_clip_rect(cv.r(0.0, 0.0, W, H).intersect(p.clip_rect()));
        let bg = at(-12.0, 77.0);
        let fill = |q: [Pos2; 4], c: Color32| egui::Shape::convex_polygon(q.iter().map(|&v| cv.p(v.x, v.y)).collect(), c, egui::Stroke::NONE);
        p.add(fill(
            rect(&bg, [-10.0, -10.0, 352.0, 444.0]),
            Color32::from_rgba_unmultiplied(15, 15, 15, (0.9f32 * 255.0).round() as u8),
        ));
        p.add(fill(rect(&bg, [0.0, 0.0, 332.0, 424.0]), Color32::from_rgb(159, 152, 176)));
        // The reflection, only where the stencil figure covers: the avatar drawn again over the whole canvas
        // and shown through that quad.
        let glass = rect(&at(-10.0, 78.0), [5.0, 0.0, 332.0, 424.0]);
        if self.mirror_shown() && self.gpu.is_some() && glass.iter().any(|q| q.x > 0.0) {
            let r = crate::editor::stage::reflection(STENCIL_X);
            if let Some(id) = self.render_avatar(ctx, cv, crate::editor::gpu::MIRROR, Some(&r)) {
                let mut mesh = egui::epaint::Mesh::with_texture(id);
                for q in glass {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: cv.p(q.x, q.y),
                        uv: Pos2::new(q.x / W, q.y / H),
                        color: Color32::WHITE,
                    });
                }
                mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                p.add(egui::Shape::mesh(mesh));
            }
        }
        let sheen = at(-118.0, 27.0);
        let half = (0.5f32 * 255.0).round() as u8;
        self.img_map(
            ctx,
            &p,
            cv,
            "closet_mirror_sheen.png",
            &|u, v| proj(&sheen, 512.0 * u, 512.0 * v),
            Color32::from_rgba_premultiplied(half, half, half, 0),
        );
        self.img_map(
            ctx,
            &p,
            cv,
            "closet_mirror_border.png",
            &|u, v| proj(&fg, 512.0 * u, 512.0 * v),
            Color32::WHITE,
        );
    }

    /// A picture over a map of its unit square onto the canvas (a perspective one), cut into a 16 x 16 grid so
    /// the texture follows the map.
    fn img_map(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, name: &str, f: &dyn Fn(f32, f32) -> Pos2, tint: Color32) {
        const N: u32 = 16;
        let Some(id) = self.image(ctx, name) else { return };
        let mut mesh = egui::epaint::Mesh::with_texture(id);
        let col = cv.t(tint);
        for j in 0..=N {
            for i in 0..=N {
                let (u, v) = (i as f32 / N as f32, j as f32 / N as f32);
                let q = f(u, v);
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: cv.p(q.x, q.y),
                    uv: Pos2::new(u, v),
                    color: col,
                });
            }
        }
        for j in 0..N {
            for i in 0..N {
                let a = j * (N + 1) + i;
                let b = a + N + 1;
                mesh.indices.extend_from_slice(&[a, a + 1, b + 1, a, b + 1, b]);
            }
        }
        p.add(egui::Shape::mesh(mesh));
    }

    /// EditorMain's RotateHandleContainer (1018 x 63 at (0, 580.72) of scnMain) holds AvatarRotateHandle: the
    /// 328 x 72 bar with its two arrows (rotate_bar.png, at (75, -7.46) of the handle scene), and the LT and RT
    /// tabs at its ends, drawn over the avatar's feet as the footage has it. Its left and right halves are the
    /// hold-to-turn targets.
    fn draw_rotate_bar(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) -> ([f32; 4], [f32; 4]) {
        if matches!(self.stack.last(), Some(Screen::NewAvatar { .. })) {
            return ([0.0; 4], [0.0; 4]);
        }
        // GridMain.xur (the menus' grid) has its own RotateHandleContainer, 300 x 60 at (4.333, 577.667) scaled 0.8 about its centre, at
        // the left under the avatar; the 480 x 70 handle scene is centred in it (as it is in the others' 1018 x 63), so the bar lands at
        // (22.333, 573.699) at 0.8. The other grids' container spans the whole scene and the bar is at its middle.
        let (bar, l, r) = if matches!(self.stack.last(), Some(Screen::Menu { .. })) {
            let (s, x, y) = (0.8, 22.333, 573.699);
            (
                main_r(x, y, 328.0 * s, 72.0 * s),
                main_r(x + 10.0 * s, y + 13.24 * s, 44.0 * s, 44.0 * s),
                main_r(x + 274.0 * s, y + 13.24 * s, 44.0 * s, 44.0 * s),
            )
        } else {
            (
                main_r(344.0, 569.76, 328.0, 72.0),
                main_r(354.0, 583.0, 44.0, 44.0),
                main_r(618.0, 583.0, 44.0, 44.0),
            )
        };
        self.img(ctx, p, cv, "rotate_bar.png", bar, Color32::WHITE);
        self.img(ctx, p, cv, "legend_LT.png", l, Color32::WHITE);
        self.img(ctx, p, cv, "legend_RT.png", r, Color32::WHITE);
        let (lt, rt) = (
            [bar[0], bar[1], bar[2] / 2.0, bar[3]],
            [bar[0] + bar[2] / 2.0, bar[1], bar[2] / 2.0, bar[3]],
        );
        (lt, rt)
    }

    fn draw_screen(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, s: &Screen) {
        match s.clone() {
            Screen::Menu { menu } => self.draw_menu(ctx, p, cv, menu),
            s @ (Screen::Items { .. } | Screen::Variants { .. } | Screen::Colours { .. } | Screen::Outfits { .. }) => self.draw_items(ctx, p, cv, &s),
            Screen::BodySize { .. } => self.draw_body_size(ctx, p, cv),
            Screen::NewAvatar { page } => self.draw_new_avatar(ctx, p, cv, page),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cell(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, s: &Screen, c: Cell, r: [f32; 4], sel: bool, alpha: f32) {
        let tint = Color32::from_white_alpha((alpha * 255.0) as u8);
        let chosen = self.chosen(s, c);
        let female = self.female();
        match c {
            Cell::Item(i) => {
                self.img(
                    ctx,
                    p,
                    cv,
                    if sel { "border_nofill_bg.png" } else { "border_nofill_bgunselected.png" },
                    r,
                    tint,
                );
                let shot = match s {
                    Screen::Items { cat, .. } => Some(self.shot_for(cat, i)),
                    _ => None,
                };
                if let Some(id) = shot.and_then(|sh| self.want_thumb(sh)) {
                    p.image(id, cv.rr(inset(r, 14.0, 14.0, 100.0, 100.0)), FULL_UV, cv.t(tint));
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
                if let Screen::Colours { .. } = s {
                    self.img(ctx, p, cv, "remove_eyeshadow_selected.png", r, tint);
                }
                if sel {
                    self.img(ctx, p, cv, "border_nofill_selected.png", r, tint);
                }
            }
            Cell::SaveOutfit => {
                // Save Outfit, greyed (its press-disabled picture) once storage is full.
                let full = self.outfits.len() >= 99;
                self.img(
                    ctx,
                    p,
                    cv,
                    if full {
                        "saveoutfit_pressdisable.png"
                    } else {
                        "saveoutfit_selected.png"
                    },
                    r,
                    tint,
                );
                if sel {
                    self.img(ctx, p, cv, "border_nofill_selected.png", r, tint);
                }
            }
            Cell::Outfit(k) => {
                self.img(
                    ctx,
                    p,
                    cv,
                    if sel { "border_nofill_bg.png" } else { "border_nofill_bgunselected.png" },
                    r,
                    tint,
                );
                if let Some(id) = self.outfit_thumb(k) {
                    p.image(id, cv.rr(inset(r, 14.0, 14.0, 100.0, 100.0)), FULL_UV, cv.t(tint));
                }
            }
            Cell::Tone(_, col) => {
                let sq = inset(r, 14.0, 14.0, 100.0, 100.0);
                p.rect_filled(cv.rr(sq), 2.0 * cv.k, cv.t(rgb(col).gamma_multiply(alpha)));
                if sel {
                    self.img(ctx, p, cv, "colour_tile_selected.png", r, tint);
                } else {
                    p.rect_stroke(
                        cv.rr(sq),
                        2.0 * cv.k,
                        Stroke::new(1.5 * cv.k, Color32::from_rgba_unmultiplied(15, 15, 15, 128)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            Cell::Variant(i, pi) => {
                let pals = avatar::palettes(&self.data.toc, i);
                let n = ((self.data.toc.rec(i).raw[7] & 0xf) as usize).clamp(1, 3);
                if let Some(pal) = pals.get(pi) {
                    let col = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]).gamma_multiply(alpha);
                    let squares = [(14.0, 100.0), (35.0, 58.0), (50.0, 28.0)];
                    for (k, &(o, w)) in squares.iter().enumerate().take(n) {
                        p.rect_filled(cv.rr(inset(r, o, o, w, w)), 2.0 * cv.k, cv.t(col(pal[k])));
                    }
                }
                if sel {
                    self.img(
                        ctx,
                        p,
                        cv,
                        if n == 3 {
                            "colour_tile_three_selected.png"
                        } else {
                            "colour_tile_selected.png"
                        },
                        r,
                        tint,
                    );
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
                Screen::Colours { .. } => Some(self.data.s(207).to_string()),
                _ => None,
            },
            Cell::SaveOutfit => Some(self.data.s(179).to_string()),
            Cell::Outfit(k) => self.outfits.get(k).map(|o| o.name.clone()),
            _ => None,
        }
    }

    fn draw_items(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, s: &Screen) {
        let cells = self.cells(s);
        let per = self.per_page(s);
        // Grid (8, from y 80, slots alternating left and right) or Grid2x3 (6, from y 139, left column first).
        let (slots, top, left, right): (&[(f32, f32)], f32, &[usize], &[usize]) = if per == 8 {
            (&GRID8, 80.0, &[0, 2, 4, 6], &[1, 3, 5, 7])
        } else {
            (&GRID_2X3, 139.0, &[0, 1, 2], &[3, 4, 5])
        };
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
            Screen::Outfits { .. } => self.data.s(176).to_string(),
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
        let mut drawn = Vec::new();
        for (slot, &(bx, by)) in slots.iter().enumerate() {
            let Some(&c) = cells.get(page * per + slot) else { continue };
            if c == Cell::Empty {
                continue;
            }
            let r = main_r(129.0 + bx, top + by, 120.0, 120.0);
            let sel = self.hit(r, Act::Cell(c), true);
            drawn.push((c, r, sel, bx > 0.0));
        }
        // The focused button pops (the visuals' Focus timelines) and is drawn last.
        let f = (self.time - self.focus_t) as f32 * 30.0;
        drawn.sort_by_key(|x| x.2);
        for (c, r, sel, right) in drawn {
            let keys: &[(f32, f32)] = if matches!(c, Cell::Tone(..) | Cell::Variant(..)) {
                &POP_COLOUR
            } else {
                &POP_ITEM
            };
            let rr = if sel { grow(r, pop(keys, f)) } else { r };
            self.draw_cell(ctx, p, cv, s, c, rr, sel && f >= POP_DONE, 1.0);
            if sel && f >= POP_DONE {
                tip = self.cell_name(s, c).map(|n| (n, rr, right));
            }
        }
        self.hits.extend(edge_hits);
        if pages > 1 {
            let rh = main_r(996.64, 296.43, 57.0, 54.0);
            let lh = main_r(-42.74, 298.19, 57.0, 54.0);
            self.hits.push((rh, Act::Page(1), false));
            self.hits.push((lh, Act::Page(-1), false));
            if let Some(id) = self.image(ctx, "page_turn_handle_radon_right.png") {
                p.image(id, cv.rr(rh), FULL_UV, cv.t(Color32::WHITE));
                p.image(id, cv.rr(lh), FLIP_UV, cv.t(Color32::WHITE));
            }
            let fmt = self.data.s(201).to_string();
            let label = fmt.replacen("%d", &(page + 1).to_string(), 1).replacen("%d", &pages.to_string(), 1);
            let r = main_r(141.84, 569.0, 347.52, 47.0);
            self.text(p, cv, [r[0], r[1] + r[3] / 2.0], &label, cv.tp(16.0), Align2::LEFT_CENTER, Color32::WHITE);
        }
        // The item name beside it (EditorSkin's ToolTipLeft / ToolTipRight).
        if let Some((name, r, right_column)) = tip {
            let f = FontId::new(cv.tp(18.0) * cv.k, face());
            let tw = p.layout_no_wrap(name.clone(), f, TEXT).size().x / cv.k;
            let (w, h) = (tw + 20.0, 38.0);
            let x = if right_column { r[0] - w - 6.0 } else { r[0] + r[2] + 6.0 };
            let y = r[1] + 6.0;
            p.rect_filled(cv.r(x, y, w, h), 5.0 * cv.k, cv.t(Color32::from_rgba_unmultiplied(96, 96, 96, 204)));
            self.text(p, cv, [x + w / 2.0, y + h / 2.0], &name, cv.tp(18.0), Align2::CENTER_CENTER, TEXT);
        }
    }

    fn draw_body_size(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) {
        self.header(p, cv, main_r(142.84, -26.0, 695.31, 61.93), self.data.s(117));
        let (w, h) = edit::size(&self.m);
        let nearest = |steps: &[f32], v: f32| {
            steps
                .iter()
                .enumerate()
                .min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs()))
                .map(|x| x.0)
                .unwrap_or(2)
        };
        let (wi, hi) = (nearest(&self.data.steps[0], w), nearest(&self.data.steps[1], h));
        let n = self.data.steps[0].len().max(1);
        // Each step's clasp sits where AvatarHeightWidthButton's own timeline puts its marker (value0..value4).
        let at = |i: usize| MARKERS.get(i).copied().unwrap_or(*MARKERS.last().unwrap());
        // A step's mouse strip runs from the middle of the gap either side of its clasp to the button's ends.
        let band = |i: usize| {
            (
                if i == 0 { 0.0 } else { (at(i - 1) + at(i)) / 2.0 },
                if i + 1 >= n { 310.0 } else { (at(i) + at(i + 1)) / 2.0 },
            )
        };
        // Width: HeightAndWidth's ItemButton2 at (350.23, 540), 310 x 131.
        let (bx, by) = (350.23, 540.0);
        self.img(ctx, p, cv, "width_rail_bg.png", main_r(bx + 19.0, by + 26.0, 278.0, 83.0), Color32::WHITE);
        for i in 0..n {
            let (a, b) = band(i);
            self.hits.push((main_r(bx + a, by, b - a, 131.0), Act::Step(0, i), false));
        }
        self.img(ctx, p, cv, "clasp_width.png", main_r(bx + at(wi), by, 51.0, 131.0), Color32::WHITE);
        // Height: ItemButton1 at (713.63, 464.5), the same button turned a quarter (taller upwards).
        let (hx, hy) = (713.63, 464.5);
        self.img(
            ctx,
            p,
            cv,
            "height_rail_bg.png",
            main_r(hx + 26.0, hy - 19.0 - 278.0, 83.0, 278.0),
            Color32::WHITE,
        );
        for i in 0..n {
            let (a, b) = band(i);
            self.hits.push((main_r(hx, hy - b, 131.0, b - a), Act::Step(1, i), false));
        }
        self.img(
            ctx,
            p,
            cv,
            "clasp_height.png",
            main_r(hx, hy - at(hi) - 51.0, 131.0, 51.0),
            Color32::WHITE,
        );
        let r = main_r(172.23, 248.4, 120.0, 120.0);
        let sel = self.hit(r, Act::Accept, true);
        self.img(
            ctx,
            p,
            cv,
            if sel {
                "option_dialog_yes_selected.png"
            } else {
                "option_dialog_yes_unselected.png"
            },
            r,
            Color32::WHITE,
        );
    }

    fn draw_new_avatar(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, page: usize) {
        // EditorStart is its own 1280 x 720 canvas (not scnMain): the title's XuiText is 816 x 104 at
        // (231.976, 55.73), centred both ways in it, at 24 points.
        self.text_box_at(p, cv, [231.98, 55.73, 816.0, 104.0], CHOOSE_START, 24.0 * (4.0 / 3.0) * cv.s, TEXT, true);
        // groupIndex (0x920ae640): string 201 with (page + 1, 20), an XuiLabel 640 x 54 at (320, 625) in the
        // marketplace_category_page_number visual - its 640.33 x 50.13 presenter at 15 points, 235 white, shadow 128,
        // TextStyle 0x1411, whose 0x400 centres it as the title's 0x1401 does (the header's and the item pages'
        // number, left in the footage, have 0x100 instead).
        let _ = page;
        let shown = self.stage.as_ref().map(|st| st.page).unwrap_or(0);
        let label = self.data.s(201).replacen("%d", &(shown + 1).to_string(), 1).replacen("%d", "20", 1);
        self.text(
            p,
            cv,
            [320.0 + 640.33 / 2.0, 625.0 + 50.1273 / 2.0],
            &label,
            15.0 * (4.0 / 3.0) * cv.s,
            Align2::CENTER_CENTER,
            TEXT,
        );
        if self.lineup.len() < 100 {
            return;
        }
        let picked = self.picked.map(|p| p.0);
        // The five select buttons, AvatarButton1 to 5 left to right: each takes the focus; the avatar standing in
        // it (lineup.rs) acts on it. A button is enabled only while its avatar stands or floats (states 2 and 3,
        // 0x920b3144 -> XuiControlSetEnable), so a running avatar's zone can be neither moved to nor pointed at;
        // the default focus (AvatarButton3) stays where it is, disabled, until its avatar arrives.
        let mut sel_slot = None;
        for s in 1..=5 {
            let r = [START[s].0, START[s].1, 207.0, 318.76];
            let k = self
                .stage
                .as_ref()
                .and_then(|st| st.actors[s].k)
                .unwrap_or_else(|| lineup_index(shown, s));
            let enabled = self.stage.as_ref().map(|st| matches!(st.actors[s].state, 2 | 3)).unwrap_or(false);
            if self.hit(r, Act::Preset(k), enabled) {
                sel_slot = Some(s);
            }
        }
        // No focus beam. 17559's EditorSkin still gives AvatarSelectButton(Female) a Focus state with an additive
        // beam (avatar_selection_beam*.png, opacity 1 from frame 10) and the code sets that visual on every select
        // button (0x920b0e34) and enables it while its avatar stands or floats - but the reference footage of the
        // screen shows no beam over the focused, floating avatar, so it is not drawn (the user's call: likely an
        // NXE-era leftover in the files).
        let _ = (sel_slot, picked);
        // The page turn handles (AvatarSelectionPrevious / NextOverride) show and take presses only while every
        // avatar stands (DAT_92326c70).
        // Each is a 60 x 60 XuiButton (scrollPrevious/NextHandle at (96.05, 350) and (1124.25, 350)) scaled 0.8 about
        // its centre (30, 30), so 48 x 48 set in by 6; its visual (EditorSkin's PageLeft/RightRadon, 57 x 54) is
        // sized to the button and the arrow image in it is anchored on all four sides, so it fills it (SizeMode 2
        // read as stretch). The visual's Normal state holds still to frame 105, then nudges the arrow 10 units
        // outward and back twice by frame 145 (the left one mirrored), and stays put after. (The PageScrollHandle
        // scenes the handle class also loads are the Kinect grab handle, not shown with a pad.)
        let shown = self.start_ready && picked.is_none();
        if shown && self.handles_t.is_none() {
            self.handles_t = Some(self.time);
        } else if !shown {
            self.handles_t = None;
        }
        if let Some(t0) = self.handles_t {
            let f = (self.time - t0) as f32 * 30.0;
            let nudge = pop(&[(105.0, 0.0), (115.0, 10.0), (125.0, 0.0), (135.0, 10.0), (145.0, 0.0)], f) * 0.8;
            let prev = [96.05 + 6.0, 350.0 + 6.0, 48.0, 48.0];
            let next = [1124.25 + 6.0, 350.0 + 6.0, 48.0, 48.0];
            self.hits.push((prev, Act::Scroll(-1), false));
            self.hits.push((next, Act::Scroll(1), false));
            if let Some(id) = self.image(ctx, "page_turn_handle_radon_right.png") {
                p.image(id, cv.rr([next[0] + nudge, next[1], next[2], next[3]]), FULL_UV, Color32::WHITE);
                p.image(id, cv.rr([prev[0] - nudge, prev[1], prev[2], prev[3]]), FLIP_UV, Color32::WHITE);
            }
        }
    }

    /// The controller legend along the bottom (EditorMain's button row).
    /// The control pack's legend (controlpack://LegendScene.xur, which the editor loads as
    /// scnEditorBG/legendSceneParent): a 1088 x 32 row at (96, 632) on the 1280 x 720 canvas, each button a
    /// 32 x 32 glyph (Legend_A/B/X/Y.png) with its label in a 32 tall box 30 units to its right, white at 128
    /// shadow, the packed row centred in it.
    fn draw_legend(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas) -> ([f32; 4], [f32; 4]) {
        const TOP: f32 = 632.0;
        const GLYPH: f32 = 32.0;
        const LABEL: f32 = 30.0;
        const GAP: f32 = 34.0;
        const PX: f32 = 18.0;
        let new_avatar = matches!(self.stack.last(), Some(Screen::NewAvatar { .. }));
        let mut entries: Vec<(&'static str, String, Option<Act>)> = Vec::new();
        entries.push(("dash/Legend_A.png", self.data.s(214).to_string(), None));
        // The start screen's legend (0x920b5ec0, screen 3) is A Select alone.
        if !new_avatar && (self.stack.len() > 1 || self.dialog.is_some()) {
            entries.push(("dash/Legend_B.png", self.data.s(9).to_string(), Some(Act::Back)));
        }
        // The footage's item pages read "A Select   B Back   Y Avatar Store": the emote and the turning are not
        // in the legend (turning is the LT/RT bar under the avatar's feet), and the store is the Y entry.
        let store = !new_avatar
            && matches!(
                self.stack.last(),
                Some(Screen::Items { .. } | Screen::Variants { .. } | Screen::Colours { .. } | Screen::Outfits { .. })
            );
        if store {
            entries.push(("dash/Legend_Y.png", self.data.s(215).to_string(), Some(Act::Store)));
        }
        let _ = (EMOTE, ROTATE_LEFT, ROTATE_RIGHT);
        // The row is packed glyph, label, gap and centred on the canvas (the row itself is 96 .. 1184). The
        // scene's four buttons are square 32 x 32 glyphs with the label at 30; the shoulder glyphs are wider,
        // so their label starts past the glyph instead.
        let f = FontId::new(PX * cv.k, face());
        let glyph_w = |app: &mut App, ctx: &egui::Context, glyph: &str| -> f32 {
            let _ = app.image(ctx, glyph);
            app.images
                .get(glyph)
                .and_then(|t| t.as_ref())
                .map(|t| {
                    let s = t.size_vec2();
                    GLYPH * (s.x / s.y.max(1.0))
                })
                .unwrap_or(GLYPH)
        };
        let mut labels = Vec::new();
        for (glyph, label, _) in &entries {
            let gw = glyph_w(self, ctx, glyph);
            labels.push(gw.max(LABEL) + p.layout_no_wrap(label.clone(), f.clone(), Color32::WHITE).size().x / cv.k);
        }
        let widths = labels;
        let mut x = 96.0;
        let mut rects = Vec::new();
        for ((glyph, label, act), w) in entries.into_iter().zip(&widths) {
            let mut gw = GLYPH;
            if let Some(id) = self.image(ctx, glyph) {
                let size = self
                    .images
                    .get(glyph)
                    .and_then(|t| t.as_ref())
                    .map(|t| t.size_vec2())
                    .unwrap_or(Vec2::new(32.0, 32.0));
                let k = GLYPH / size.y.max(1.0);
                gw = size.x * k;
                p.image(id, cv.r(x, TOP, gw, GLYPH), FULL_UV, Color32::WHITE);
            }
            self.text(
                p,
                cv,
                [x + gw.max(LABEL), TOP + GLYPH / 2.0],
                &label,
                PX,
                Align2::LEFT_CENTER,
                Color32::WHITE,
            );
            let r = [x, TOP, *w, GLYPH];
            if let Some(a) = act {
                self.hits.push((r, a, false));
            }
            rects.push(r);
            x += *w + GAP;
        }
        if new_avatar || rects.len() < 5 {
            return ([0.0; 4], [0.0; 4]);
        }
        (rects[3], rects[4])
    }

    /// The editor's dialog scenes, in the grid's place beside the avatar (Dialog.xur, MessageBox.xur,
    /// DialogNatalDeleteApplyOutfit.xur): the text in a strip under the avatar, Yes in the left column and No in
    /// the right, as pictures only (DialogYesButton / DialogNoButton).
    /// Tutorial.xur, the first-visit introductions (Outfits, Props, Awards): the screen dimmed to 200/255 black
    /// over a 700 x 559 panel (109,109,109), the topic's picture 628 wide, its title at 24 point centred and its
    /// text at 18 point against the left, with the OK button at the panel's left. The scene is scaled 1.136
    /// about its centre and its labels scaled 0.88 back, which leaves the text at its own size.
    fn draw_intro(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, title: u16, body: u16) {
        let r = tutorial_r;
        p.rect_filled(
            cv.rr(r(-328.0, -147.0, 1719.0, 980.0)),
            0.0,
            cv.t(Color32::from_rgba_unmultiplied(15, 15, 15, 200)),
        );
        p.rect_filled(cv.rr(r(158.0, 43.2817, 700.0, 559.415)), 0.0, cv.t(Color32::from_rgb(109, 109, 109)));
        let (img, h, dy) = match title {
            198 => ("outfits_tutorial.png", 247.366, 4.95775),
            203 => ("popup_props.png", 228.0, 12.0),
            _ => ("popup_awards.jpg", 228.0, 0.0),
        };
        self.img(ctx, p, cv, img, r(194.0, 93.0 + dy, 628.0, h), Color32::WHITE);
        let t = self.data.s(title).to_string();
        let tr = r(194.0, 54.0, 552.6, 62.0);
        self.text(
            p,
            cv,
            [tr[0] + tr[2] / 2.0, tr[1] + tr[3] / 2.0],
            &t,
            cv.tp(24.0),
            Align2::CENTER_CENTER,
            TEXT,
        );
        let br = r(382.1, 344.26, 441.27, 243.94);
        self.text_box_left(p, cv, br, self.data.s(body), cv.tp(18.0), TEXT);
        let ok = r(215.021, 368.394, 128.0, 128.0);
        let sel = self.hit(ok, Act::No, true);
        self.img(
            ctx,
            p,
            cv,
            if sel {
                "option_dialog_yes_selected.png"
            } else {
                "option_dialog_yes_unselected.png"
            },
            ok,
            Color32::WHITE,
        );
    }

    fn draw_dialog(&mut self, ctx: &egui::Context, p: &egui::Painter, cv: Canvas, d: &Dialog) {
        enum Kind {
            YesNo,
            Ok,
            Outfit(usize),
            Progress(f64),
        }
        let (title, msg, kind) = match d {
            Dialog::StartOver => (None, self.data.s(14).to_string(), Kind::YesNo),
            Dialog::Message(m) => (None, m.clone(), Kind::Ok),
            Dialog::Intro(t, b) => return self.draw_intro(ctx, p, cv, *t, *b),
            Dialog::OutfitChoice(k) => (
                self.outfits.get(*k).map(|o| o.name.clone()),
                self.data.s(17).to_string(),
                Kind::Outfit(*k),
            ),
            Dialog::DeleteOutfit(_) => (None, self.data.s(13).to_string(), Kind::YesNo),
            // Naming goes through the console's keyboard; here the name is typed into the strip.
            Dialog::Name(n) => (Some(self.data.s(199).to_string()), format!("{}\n\n{}|", self.data.s(200), n), Kind::YesNo),
            Dialog::Saving(t0) => (None, self.data.s(184).to_string(), Kind::Progress(*t0)),
        };
        if let Some(t) = title {
            self.header(p, cv, main_r(142.84, -26.0, 695.31, 61.93), &t);
        }
        // Progress.xur (its scene sits at -17, -85): a small box, the text, and the Spinner.
        if let Kind::Progress(t0) = kind {
            let (ox, oy) = (-17.0, -85.0);
            p.rect_filled(
                cv.rr(main_r(345.0 + ox, 269.0 + oy, 326.0, 182.0)),
                0.0,
                cv.t(Color32::from_rgba_unmultiplied(15, 15, 15, 77)),
            );
            self.text_box_at(p, cv, main_r(350.0 + ox, 278.5 + oy, 316.0, 79.0), &msg, cv.tp(18.0), TEXT, true);
            if let Some(ring) = self.image(ctx, "outerRing.png") {
                let f = ((self.time - t0) * 30.0) as f32;
                draw_spinner(p, cv, ring, main_r(472.0 + ox, 360.0 + oy, 72.0, 72.0), 0.88, f);
            }
            return;
        }
        let strip = main_r(179.0, 440.794, 658.0, 138.0);
        p.rect_filled(cv.rr(strip), 0.0, cv.t(Color32::from_rgba_unmultiplied(15, 15, 15, 77)));
        let label = main_r(187.0, 446.794, 640.0, 120.0);
        self.text_box_at(p, cv, label, &msg, cv.tp(18.0), TEXT, true);
        let button = |s: &mut App, r: [f32; 4], act: Act, on: &str, off: &str| {
            let sel = s.hit(r, act, true);
            s.img(ctx, p, cv, if sel { on } else { off }, r, Color32::WHITE);
        };
        match kind {
            Kind::Ok => button(
                self,
                main_r(115.0, 260.0, 128.0, 128.0),
                Act::No,
                "option_dialog_yes_selected.png",
                "option_dialog_yes_unselected.png",
            ),
            Kind::YesNo => {
                button(
                    self,
                    main_r(115.0, 260.0, 128.0, 128.0),
                    Act::Yes,
                    "option_dialog_yes_selected.png",
                    "option_dialog_yes_unselected.png",
                );
                button(
                    self,
                    main_r(773.0, 260.0, 128.0, 128.0),
                    Act::No,
                    "option_dialog_no_selected.png",
                    "option_dialog_no_unselected.png",
                );
            }
            Kind::Progress(_) => {}
            Kind::Outfit(k) => {
                // Wear: the outfit's box art; delete: the tall No button.
                let r = main_r(104.0, 155.0, 180.0, 230.0);
                let sel = self.hit(r, Act::Yes, true);
                self.img(
                    ctx,
                    p,
                    cv,
                    if sel { "box_art_panel_selected.png" } else { "box_art_panel.png" },
                    r,
                    Color32::WHITE,
                );
                if let Some(id) = self.outfit_thumb(k) {
                    p.image(id, cv.rr(main_r(104.0 + 18.75, 155.0 + 19.5, 141.0, 193.0)), FULL_UV, Color32::WHITE);
                }
                let r = main_r(732.0, 156.0, 180.0, 235.0);
                button(
                    self,
                    r,
                    Act::Alt,
                    "option_dialog_no_tall_selected.png",
                    "option_dialog_no_tall_unselected.png",
                );
            }
        }
    }

    fn nav(&mut self, dir: Vec2) {
        // The start screen's buttons swallow every key unless all seven avatars are ready and the focused one
        // floats (0x920b05b8).
        if matches!(self.stack.last(), Some(Screen::NewAvatar { .. })) {
            let floating = self
                .stage
                .as_ref()
                .map(|st| st.actors.iter().any(|a| !a.dummy && a.state == 3 && a.idx == self.focus as i32))
                .unwrap_or(false);
            if !(self.start_ready && floating) {
                return;
            }
        }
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
            Some((i, _)) => {
                if std::env::var_os("AVEDIT_LOG").is_some() {
                    eprintln!("nav focus {} -> {i} at {:.2}s", self.focus, self.time);
                }
                self.focus = i
            }
            None if dir.x != 0.0 => {
                let paged = matches!(
                    self.stack.last(),
                    Some(Screen::Items { .. } | Screen::Variants { .. } | Screen::Colours { .. } | Screen::Outfits { .. })
                );
                if paged {
                    self.act(Act::Page(dir.x.signum() as i32));
                } else if let Some(Screen::NewAvatar { .. }) = self.stack.last() {
                    // Left on AvatarButton1 / Right on AvatarButton5 turns the page (0x920b05b8) and, the key
                    // left unhandled, the scene's NavLeft / NavRight (AvatarButton1 <-> AvatarButton5) wraps the
                    // focus to the other end.
                    if self.start_ready && self.picked.is_none() {
                        self.act(Act::Scroll(dir.x.signum() as i32));
                        self.focus = if dir.x > 0.0 { 0 } else { 4 };
                    }
                }
            }
            None => {}
        }
    }

    fn input(&mut self, ctx: &egui::Context, cv: Canvas, dt: f32, lt: [f32; 4], rt: [f32; 4]) {
        // Naming an outfit: typed text goes into the name, so letters and Backspace don't steer.
        let naming = matches!(self.dialog, Some(Dialog::Name(_)));
        if let Some(Dialog::Name(name)) = &mut self.dialog {
            let (typed, bs) = ctx.input(|i| {
                let t: String = i
                    .events
                    .iter()
                    .filter_map(|e| if let egui::Event::Text(t) = e { Some(t.clone()) } else { None })
                    .collect();
                (t, i.key_pressed(Key::Backspace))
            });
            name.push_str(&typed);
            if bs {
                name.pop();
            }
            // The outfit name buffer holds 0x80 characters with its terminator.
            while name.chars().count() > 0x7f {
                name.pop();
            }
        }
        let (hover, pressed, released, down, delta, wheel, keys) = ctx.input(|i| {
            let k = |key: Key| i.key_pressed(key);
            let letter = |key: Key| !naming && i.key_pressed(key);
            let keys = [
                k(Key::ArrowLeft) || letter(Key::A),
                k(Key::ArrowRight) || letter(Key::D),
                k(Key::ArrowUp) || letter(Key::W),
                k(Key::ArrowDown) || letter(Key::S),
                k(Key::Enter) || letter(Key::Space),
                k(Key::Escape) || letter(Key::Backspace),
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
            // A tour drives itself: real controllers stay out of it, so runs repeat.
            None if self.tour.is_some() => Default::default(),
            None => match &mut self.pad {
                PadFrom::Own(p) => p.poll().unwrap_or_default(),
                PadFrom::Host(s) => *s,
            },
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
        // Right stick: the avatar looks that way (XInput's right-stick dead zone 8689, smoothed 8 a second, as
        // 0x920ca618 does).
        let dz = |v: f32| if v.abs() < 8689.0 / 32767.0 { 0.0 } else { v };
        let stick = [dz(pad.rx), dz(pad.ry)];
        let mut target = stick;
        // The idle look timers (0x920c9ae8): the avatar's head turns to the camera (the first timer, this+0x18768)
        // or to the focused "ItemButton" (the second, this+0x1876c; the camera wins when both run) until they run
        // out or the screen changes. The editor's camera eye sits at (0.5, 0.75, -2.5) from the avatar's root and
        // the head at 1.2 x the body's height factor; a button is a point one unit past the eye, offset by its
        // screen position (-1..1). The head's yaw and pitch towards the point (the yaw net of the turntable) over
        // 65 degrees are the stick values, none outside a 65 degree cone. In view space here: x right, y up, z
        // towards the viewer.
        // Taking the stick ends them too.
        if stick != [0.0, 0.0] || self.stack.len() != self.look_screen {
            self.look_t = [0.0; 2];
            self.look_screen = self.stack.len();
        }
        if self.look_t.iter().any(|&t| t > 0.0) {
            let (_, h) = edit::size(&self.m);
            // In the console's world: the eye, the head 1.2 x the height factor above the avatar's root, a button
            // one unit (two on screens 0x45..0x48, which this copy does not have) past the eye at its screen offset.
            let eye = crate::editor::stage::EYE;
            let pl = self.place;
            let head = [pl[3], pl[4] + 1.2 * (0.9 + 0.1 * (h + 1.0)), pl[5]];
            let point = if self.look_t[0] > 0.0 {
                Some(eye)
            } else {
                self.hits.get(self.focus).map(|b| {
                    let (bx, by) = (b.0[0] + b.0[2] / 2.0, b.0[1] + b.0[3] / 2.0);
                    [eye[0] + (bx - W / 2.0) / (W / 2.0), eye[1] + (H / 2.0 - by) / (H / 2.0), eye[2] + 1.0]
                })
            };
            for t in &mut self.look_t {
                *t = (*t - dt).max(0.0);
            }
            self.hist.clear();
            target = [0.0, 0.0];
            if let Some(p) = point {
                // Into the avatar's own frame (its placement and the turntable): forward +z, its +x screen right.
                let a = crate::editor::stage::world_to_model(&pl, self.yaw, p);
                let o = crate::editor::stage::world_to_model(&pl, self.yaw, head);
                let (lx, ly, lz) = (a[0] - o[0], a[1] - o[1], a[2] - o[2]);
                let yaw = lx.atan2(lz);
                let pitch = ly.atan2(lz);
                let cone = (pitch.cos() * yaw.cos()).clamp(-1.0, 1.0).acos();
                if cone < 1.134464 && lz > 0.0 {
                    target = [(yaw / 1.134464).clamp(-1.0, 1.0), (pitch / 1.134464).clamp(-1.0, 1.0)];
                }
            }
        }
        let k = (dt * 8.0).min(1.0);
        for i in 0..2 {
            self.gaze[i] += (target[i] - self.gaze[i]) * k;
        }
        // Triggers (Q / E on the keyboard) turn the avatar half a turn a second, up to three times that while held
        // hard (the factor grows by one a second past 0.8 and falls back when let go); past two the avatar
        // balances (closet_balance_left_into, _left, _outof: slots 17-19).
        let mut turn = pad.rt - pad.lt;
        if q {
            turn -= 1.0;
        }
        if e {
            turn += 1.0;
        }
        let turn = turn.clamp(-1.0, 1.0);
        // While the turn-back timer runs (after idles, emotes and stick spins) the avatar turns back towards the
        // front at -(8 |yaw| + 1) yaw half-turns a second (yaw in half-turns), and the triggers wait.
        if self.spring_t > 0.0 && {
            self.spring_t -= dt;
            self.spring_t > 0.0
        } {
            let y = (self.yaw / 180.0 + 1.0).rem_euclid(2.0) - 1.0;
            self.yaw = (y - (8.0 * y.abs() + 1.0) * y * dt) * 180.0;
        } else {
            self.accel = if turn.abs() > 0.8 {
                (self.accel + dt).min(3.0)
            } else {
                (self.accel - dt).max(1.0)
            };
            self.yaw += turn * 180.0 * self.accel * dt;
        }
        // Past a factor of two the avatar balances (0x920ca618): a timer counts down every frame and is held at
        // 1 s while it neither balances nor wants to; a change goes through once it is below 0 and sets it to
        // 0.2 s. Starting queues the way in and its loop (slots 17, 18 looping) and asks for sound 10, Wobble;
        // stopping queues the way out (19).
        let balance = self.accel > 2.0;
        self.balance_t -= dt;
        if balance == self.balancing {
            if !balance {
                self.balance_t = 1.0;
            }
        } else if self.balance_t < 0.0 {
            self.balance_t = 0.2;
            self.balancing = balance;
            if balance {
                self.queue_slot(17, false);
                self.queue_slot(18, true);
                self.audio.sfx("wobble");
            } else {
                self.queue_slot(19, false);
            }
        }
        // The right stick's history, its click (held: expression 9; pressed: a belch by where the stick is) and,
        // without the click, its gestures.
        self.record_stick(pad.rx, pad.ry, dt);
        self.rs_held = pad.buttons & pad::RS != 0;
        if edge & pad::RS != 0 {
            self.belch();
        }
        if !self.rs_held {
            self.gestures();
        }
        let active = pad.buttons != 0
            || turn != 0.0
            || stick != [0.0, 0.0]
            || held.is_some()
            || keys.iter().any(|&k| k)
            || ctx.input(|i| i.pointer.is_moving() || i.pointer.any_down());
        if active {
            self.woke();
        }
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
                if std::env::var_os("AVEDIT_LOG").is_some() && i != self.focus {
                    eprintln!("hover focus {} -> {i} at {:.2}s", self.focus, self.time);
                }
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
                        if let Some(a) = self
                            .hits
                            .iter()
                            .find(|x| matches!(x.1, Act::Step(ax, _) if ax == axis) && inside_band(x.0, h, axis))
                            .map(|x| x.1)
                        {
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
        for (pressed, d) in [
            (left, Vec2::new(-1.0, 0.0)),
            (right, Vec2::new(1.0, 0.0)),
            (up, Vec2::new(0.0, -1.0)),
            (dn, Vec2::new(0.0, 1.0)),
        ] {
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
        let cur = steps
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs()))
            .map(|x| x.0)
            .unwrap_or(0);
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

/// Where the editor's controller comes from: its own XInput reader (avedit), or the state its host gives it each frame (set_pad).
pub enum PadFrom {
    Own(pad::Pad),
    Host(pad::State),
}

/// Where the editor's sound goes: an output stream of its own (avedit), or the host's mixer at the host's rate (App::sound).
pub enum SoundTo {
    Own,
    Host { rate: u32 },
}

/// The editor has closed: after Save and Exit (`saved`), or at the end of a tour (nothing saved).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done {
    pub saved: bool,
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(ev) = self.inject.pop_front() {
            raw.events.extend(ev);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.frame(ui).is_some() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl App {
    /// The controller's state this frame, from a host that reads the pad itself (PadFrom::Host).
    pub fn set_pad(&mut self, s: pad::State) {
        if let PadFrom::Host(h) = &mut self.pad {
            *h = s;
        }
    }

    /// The avatar as it is now (after Save and Exit: as saved), with its colour variants.
    pub fn avatar(&self) -> (Vec<u8>, avatar::Look) {
        (self.m.clone(), self.look.clone())
    }

    /// The data the editor runs on (a host renders the saved avatar's pictures with it: work::portraits).
    pub fn data(&self) -> Arc<Data> {
        self.data.clone()
    }

    /// Whether the editor takes the pad, the keys and the mouse. Turned back on, buttons already held count as held, not pressed.
    pub fn set_input(&mut self, on: bool) {
        if on && !self.input_on {
            self.pad_prev = u16::MAX;
        }
        self.input_on = on;
    }

    /// Whether Save and Exit wrote the avatar since the last call: the Saving screen is up, and a host starts its own work on the save
    /// (avatar() is what was saved).
    pub fn take_saved(&mut self) -> bool {
        std::mem::take(&mut self.saved_now)
    }

    /// While on, the Saving screen stays after its outro and the editor does not close: a host's work on the save is under way.
    pub fn hold_exit(&mut self, on: bool) {
        self.hold = on;
    }

    /// The editor's music and sounds, for a host that mixes them (SoundTo::Host).
    pub fn sound(&self) -> crate::editor::audio::Feed {
        self.audio.feed()
    }

    /// One frame of the editor in `ui`'s rectangle; Some once it is done (after Save and Exit, or at the end of a tour).
    pub fn frame(&mut self, ui: &mut egui::Ui) -> Option<Done> {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let dt = ((now - self.time) as f32).clamp(0.0, 0.1);
        self.time = now;
        self.receive(&ctx);
        self.animate(dt);
        self.update_face(dt);
        self.update_stage(dt);
        self.update_mirror(dt);
        self.update_start(dt);
        self.update_cam(dt);
        if self.gpu.is_none() {
            self.request_frame(ctx.pixels_per_point());
        }
        let win = ui.max_rect();
        let k = (win.width() / W).min(win.height() / H);
        let cv = Canvas::new(win.center() - Vec2::new(W * k / 2.0, H * k / 2.0), k);
        self.cv_last = cv;
        let p = ui.painter().clone();
        p.rect_filled(win, 0.0, Color32::from_rgb(110, 170, 60));
        if let Some(own) = &self.backdrop {
            // the host's backdrop alone: the aura's grey floor would wash it out
            let kk = (win.width() / W).max(win.height() / H);
            p.image(
                own.id(),
                Rect::from_center_size(win.center(), Vec2::new(W * kk, H * kk)),
                FULL_UV,
                BACKDROP_TINT,
            );
        } else {
            if let Some(bg) = self.image(&ctx, "background.jpg") {
                let kk = (win.width() / W).max(win.height() / H);
                p.image(
                    bg,
                    Rect::from_center_size(win.center(), Vec2::new(W * kk, H * kk)),
                    FULL_UV,
                    Color32::WHITE,
                );
            }
            draw_aura(&p, cv, win);
        }
        self.hits.clear();
        self.draw_mirror(&ctx, &p, cv);
        self.draw_avatar(&ctx, &p, cv);
        let (bar_lt, bar_rt) = self.draw_rotate_bar(&ctx, &p, cv);
        // The grid transition: the leaving scene plays its Out timeline and the new one its In timeline, each
        // scene on its own frames (a page turn runs one scene on both sides).
        let top = self.stack.last().cloned();
        let el = self.trans.map(|(_, t0)| ((self.time - t0) as f32 * 30.0).max(0.0));
        let (mut out, mut inc) = (None, None);
        if let (Some((kind, _)), Some(el)) = (self.trans, el) {
            if let Some(old) = self.leaving.clone() {
                if !matches!(old, Screen::NewAvatar { .. }) {
                    let sc = self.scene_of(&old);
                    let (a, b) = sc.range(kind, false);
                    if el < b - a {
                        out = Some((sc, old, a + el));
                    }
                }
            }
            if let Some(s) = top.clone() {
                if !matches!(s, Screen::NewAvatar { .. }) {
                    let sc = self.scene_of(&s);
                    let (a, b) = sc.range(kind, true);
                    if el < b - a {
                        inc = Some((sc, s, a + el));
                    }
                }
            }
        }
        let done = out.is_none() && inc.is_none();
        if let Some((sc, old, f)) = out {
            let (n, fo) = (self.hits.len(), self.focus);
            self.focus = usize::MAX;
            self.draw_screen(&ctx, &p, scene_cv(cv, sc, f), &old);
            self.hits.truncate(n);
            self.focus = fo;
        }
        let cvi = match &inc {
            Some((sc, _, f)) => scene_cv(cv, sc, *f),
            None => cv,
        };
        // The popup on screen this frame: the one up, or the one just closed while its ForwardOut plays, and
        // where in its scene's pop timeline it is.
        let mut pop: Option<(Dialog, &'static Popup, f32)> = None;
        if let Some((incoming, t0)) = self.dialog_t {
            let el = ((self.time - t0) as f32 * 30.0).max(0.0);
            let (d, opening) = if incoming {
                (self.dialog.clone(), true)
            } else {
                (self.dialog_out.clone(), false)
            };
            if let Some(d) = d {
                let p = popup_of(&d);
                let (a, b) = if opening { p.in_frames } else { p.out_frames };
                if el < b - a {
                    pop = Some((d, p, a + el));
                } else if !opening {
                    self.dialog_out = None;
                    self.dialog_t = None;
                }
            }
        }
        // Landed (or nothing playing): the popup stands at the end of its In.
        if pop.is_none() {
            if let Some(d) = self.dialog.clone() {
                let p = popup_of(&d);
                pop = Some((d, p, p.in_frames.1));
            }
        }
        // A dialog scene takes the grid's place (the start lineup stays under its own).
        if let Some(s) = &top {
            if pop.is_none() || matches!(s, Screen::NewAvatar { .. }) {
                self.draw_screen(&ctx, &p, cvi, s);
            }
        }
        if self.trans.is_some() && done {
            self.trans = None;
            self.leaving = None;
        }
        self.draw_legend(&ctx, &p, cv);
        if let Some((d, pc, f)) = &pop {
            let (x, z, a) = keys_at(pc.keys, *f);
            self.hits.clear();
            // A popup on its way out takes no input.
            let (n, fo) = (self.hits.len(), self.focus);
            if !matches!(self.dialog_t, Some((true, _))) {
                self.focus = usize::MAX;
            }
            self.draw_dialog(&ctx, &p, cv_at(cv, x, z, a), d);
            if self.focus == usize::MAX {
                self.hits.truncate(n);
                self.focus = fo;
            }
        }
        // (A popup on its way out leaves no targets at all for a frame or so: the focus stays put through it.)
        if !self.hits.is_empty() && self.focus >= self.hits.len() {
            self.focus = self.hits.iter().position(|h| h.2).unwrap_or(0);
        }
        if self.input_on {
            self.input(&ctx, cv, dt, bar_lt, bar_rt);
        }
        self.tour(&ctx, now);
        // The focused control's own focus handler, a frame after the move, once its page has laid out its targets.
        if self.side_due && self.hits.get(self.focus).is_some() {
            self.side_due = false;
            self.side_focus();
        }
        // Focus moved: the visuals' Focus frame plays selecting_an_item (the starter lineup: beam_select).
        let key = (self.stack.len(), self.stack.last().map(App::page_of).unwrap_or(0), self.focus);
        if key != self.focus_key {
            if std::env::var_os("AVEDIT_LOG").is_some() {
                eprintln!("focus {:?} -> {:?} at {:.2}s ({} hits)", self.focus_key, key, self.time, self.hits.len());
            }
            // (The start screen's avatars greet with beam_select themselves when they start floating: lineup.rs.)
            let new_avatar = matches!(self.stack.last(), Some(Screen::NewAvatar { .. }));
            if self.focus_key.0 != usize::MAX && !new_avatar {
                self.audio.sfx("selecting_an_item");
            }
            // A tile that loses focus goes back to Normal (its nod); a new screen starts all of them there.
            if (key.0, key.1) == (self.focus_key.0, self.focus_key.1) {
                self.normal_t.insert(self.focus_key.2, self.time);
            } else {
                self.normal_t.clear();
                self.normal_t.insert(usize::MAX, self.time);
            }
            self.focus_key = key;
            self.focus_t = self.time;
            self.side_due = true;
        }
        // Resting on an item or colour tries it on after 0.01 s (the buttons' focus timer).
        if self.tried != Some(key) && self.dialog.is_none() && self.time - self.focus_t >= 0.01 {
            if let Some((_, Act::Cell(c), _)) = self.hits.get(self.focus).copied() {
                if !matches!(c, Cell::SaveOutfit | Cell::Outfit(_) | Cell::Empty) {
                    self.try_on(c);
                }
            }
            self.tried = Some(key);
        }
        // Music: the wanted track starts once decoded; while editing, the eight tracks follow one another.
        if let Some((name, looping)) = self.music_want {
            if self.audio.music_fade(name, looping, self.music_fade_s) {
                self.music_want = None;
                self.music_fade_s = 0.5;
            }
        }
        // EditorBG's music director (0x920adeb0, states 0x920016d8): the start screen plays its theme once, then
        // the title theme and a silence track shuffled; the editor its intro, then the editing tracks shuffled, the
        // next starting a second after one ends (0x920adbd0).
        let ended = self.music_want.is_none() && self.audio.music_ended();
        if ended && self.start_music {
            if self.start_deck.is_empty() {
                self.start_deck = self.shuffled(2);
            }
            let k = self.start_deck.pop().unwrap_or(0);
            self.music_want = Some((["avatars2_title", "silence"][k], false));
        }
        if ended && self.editing_music {
            self.gap_t = Some(self.time);
        }
        if let Some(t) = self.gap_t {
            if self.time - t > 1.0 {
                self.gap_t = None;
                if self.editing_music {
                    let t = self.next_track();
                    self.music_want = Some((TRACKS[t], false));
                }
            }
        }
        if let Some(t0) = self.exiting {
            let waited = self.time - t0;
            self.outro_over |= ended || waited > 15.0 || (self.music_want.is_some() && waited > 3.0);
            // a host's work on the save keeps the Saving screen up until it is done (hold_exit)
            if self.outro_over && !self.hold {
                self.exit = true;
            }
        }
        ctx.request_repaint();
        self.exit.then_some(Done { saved: self.tour.is_none() })
    }
}

// ---------------------------------------------------------------------------------------------------------
// A scripted walk through the screens, saving a screenshot of each (avedit --tour <dir>).

struct Tour {
    dir: std::path::PathBuf,
    step: usize,
    since: f64,
    shot: Arc<std::sync::Mutex<Option<Arc<egui::ColorImage>>>>,
    /// AVEDIT_FILM="start:end:step" (seconds of app time): a frame saved every step in that window, the next due
    /// time, the count and the frame being taken.
    film: Option<(f64, f64, f64)>,
    film_next: f64,
    film_n: usize,
    film_shot: Arc<std::sync::Mutex<Option<Arc<egui::ColorImage>>>>,
    film_asked: bool,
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
    ("03b_click_my_features", |a| {
        a.inject_click(192.76 + 0.88 * (280.0 + 85.0), 67.0 + 0.88 * (66.77 + 126.0))
    }),
    ("03c_pad_down_a", |a| a.inject_pad(&[pad::DPAD_DOWN, pad::A])),
    ("03d_pad_b", |a| a.inject_pad(&[pad::B])),
    ("03e_right_stick_up_right", |a| {
        a.inject_hold(
            pad::State {
                rx: 1.0,
                ry: 0.7,
                ..Default::default()
            },
            600,
        )
    }),
    ("03f_trigger_held", |a| {
        a.inject_hold(
            pad::State {
                rt: 1.0,
                ..Default::default()
            },
            600,
        )
    }),
    ("04_hairstyles", |a| {
        a.tour_go(&[&FEATURES]);
        a.open(Go::Items(&HAIR));
    }),
    ("05_hair_colours", |a| {
        let n = a.stack.last().map(|s| a.cells(s)).unwrap_or_default();
        let first_tone = n.iter().position(|c| matches!(c, Cell::Tone(..))).unwrap_or(0);
        let per = a.stack.last().map(|s| a.per_page(s)).unwrap_or(6);
        a.set_page(first_tone / per);
    }),
    ("06_eyes", |a| {
        a.tour_go(&[&FEATURES, &EYES_MENU]);
        a.open(Go::Items(&EYES));
    }),
    ("07_colour_menu", |a| {
        a.tour_go(&[&FEATURES]);
        a.open(Go::Menu(&COLOUR_MENU));
        a.focus = 2;
    }),
    ("08_eye_shadow_colours", |a| {
        a.tour_go(&[&FEATURES, &COLOUR_MENU]);
        a.open(Go::Colour(5, 132));
    }),
    ("09_body_size", |a| {
        a.tour_go(&[&FEATURES]);
        a.open(Go::BodySize);
        a.act(Act::Step(0, 4));
        a.act(Act::Step(1, 0));
    }),
    ("10_my_style", |a| {
        a.act(Act::Accept);
        a.tour_go(&[&STYLE]);
    }),
    ("11_tops", |a| a.open(Go::Items(&TOPS))),
    ("12_top_colours", |a| {
        let body = edit::body(&a.m);
        let pick = a
            .data
            .items(is_top, body)
            .into_iter()
            .find(|&i| avatar::palettes(&a.data.toc, i).len() > 1);
        if let Some(i) = pick {
            a.cell(Cell::Item(i));
            a.focus = 2;
        }
    }),
    ("13_headwear_try_on", |a| {
        a.tour_go(&[&STYLE]);
        a.open(Go::Items(&HEADWEAR));
        a.focus = 4;
    }),
    ("14_props", |a| {
        a.back();
        a.tour_go(&[&STYLE]);
        a.open(Go::Props);
    }),
    ("15_my_outfits", |a| {
        a.tour_go(&[&STYLE]);
        a.open(Go::Outfits);
    }),
    ("16_name_outfit", |a| {
        a.dialog = None;
        a.cell(Cell::SaveOutfit);
    }),
    // One ear only: Left Feather Earring (male 184, female 1276), then Right (1266, 1280).
    ("16b_left_earring", |a| a.tour_earring(184, 1276)),
    ("16c_left_settled", |_| {}),
    ("16d_right_earring", |a| a.tour_earring(1266, 1280)),
    ("16e_right_settled", |_| {}),
    ("17_start_over_dialog", |a| {
        a.tour_go(&[]);
        a.open(Go::NewAvatar);
    }),
    ("18_start_over_yes", |a| a.act(Act::Yes)),
    // The page handles take presses only once every avatar stands.
    ("18b_lineup_stands", |_| {}),
    ("19_next_page", |a| a.act(Act::Scroll(1))),
    // The page turn and the run on that follows, every 2.5 s.
    ("20_turn_5s", |_| {}),
    ("21_turn_7s", |_| {}),
    ("22_turn_10s", |_| {}),
];

impl App {
    /// Tour only: wears a one-sided earring (the record for the body) and opens Earrings.
    fn tour_earring(&mut self, male: usize, female: usize) {
        self.tour_go(&[&STYLE, &ACCESSORIES]);
        let data = self.data.clone();
        let r = if self.female() { female } else { male };
        edit::wear(&mut self.m, &data.toc, r);
        self.changed();
        self.open(Go::Items(&EARRINGS));
    }

    /// Tour only: straight to a menu path, no transitions or kept avatars.
    fn tour_go(&mut self, menus: &[&'static Menu]) {
        self.dialog = None;
        self.saved.clear();
        self.stack = vec![Screen::Menu { menu: &ROOT }];
        self.focus_back.clear();
        for &m in menus {
            self.stack.push(Screen::Menu { menu: m });
            self.focus_back.push(0);
        }
        self.focus = 0;
        self.trans = None;
        self.leaving = None;
        self.tried = None;
        self.yaw = 0.0;
    }
}

impl App {
    fn inject_keys(&mut self, keys: &[Key]) {
        for &key in keys {
            for pressed in [true, false] {
                self.inject.push_back(vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                }]);
            }
        }
    }

    /// A left click at a canvas position: move there, press, release, each on its own frame.
    fn inject_click(&mut self, x: f32, y: f32) {
        let p = self.cv_last.p(x, y);
        self.inject.push_back(vec![egui::Event::PointerMoved(p)]);
        for pressed in [true, false] {
            self.inject.push_back(vec![egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }]);
        }
    }

    /// A controller state held for `frames` frames.
    fn inject_hold(&mut self, s: pad::State, frames: usize) {
        for _ in 0..frames {
            self.pad_fake.push_back(s);
        }
    }

    /// Controller buttons pressed one after another, each held a frame then let go.
    fn inject_pad(&mut self, buttons: &[u16]) {
        for &b in buttons {
            self.pad_fake.push_back(pad::State {
                buttons: b,
                ..Default::default()
            });
            self.pad_fake.push_back(pad::State::default());
        }
    }

    /// Runs the tour: each step, then 2.5 s for renders and previews, then a screenshot.
    fn tour(&mut self, ctx: &egui::Context, now: f64) {
        let Some(t) = &mut self.tour else { return };
        if t.since < 0.0 {
            t.since = now;
            if let Some((_, f)) = tour_list().get(t.step) {
                let f = *f;
                f(self);
            }
            return;
        }
        let Some(t) = &mut self.tour else { return };
        t.frames += 1;
        if let Some((a, b, step)) = t.film {
            if let Some(img) = t.film_shot.lock().unwrap().take() {
                let [w, h] = img.size;
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                let _ = std::fs::write(t.dir.join(format!("film_{:04}.png", t.film_n)), crate::png::rgba(w, h, &rgba));
                t.film_n += 1;
                t.film_asked = false;
            }
            if !t.film_asked && now >= a && now <= b && now >= t.film_next {
                t.film_asked = true;
                t.film_next = now + step;
                let slot = t.film_shot.clone();
                let c2 = ctx.clone();
                ctx.request_screenshot(move |img| {
                    *slot.lock().unwrap() = Some(img);
                    c2.request_repaint();
                });
            }
        }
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
            let name = tour_list().get(t.step).map(|s| s.0).unwrap_or("x");
            let [w, h] = img.size;
            let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            let path = t.dir.join(format!("{name}.png"));
            let _ = std::fs::write(&path, crate::png::rgba(w, h, &rgba));
            println!("{}  {:.0} fps", path.display(), t.frames as f64 / (now - t.since));
            t.frames = 0;
            t.step += 1;
            t.since = -1.0;
            t.asked = false;
            if t.step >= tour_list().len() {
                self.exit = true;
            }
        }
    }
}

/// The tour: the full one, or with AVEDIT_NAVTOUR set, a walk through the menus with key presses only.
fn tour_list() -> &'static [Step] {
    if std::env::var_os("AVEDIT_NAVTOUR").is_some() {
        NAV_TOUR
    } else {
        TOUR
    }
}

const NAV_TOUR: &[Step] = &[
    ("n01_start", |_| {}),
    ("n02_enter_avatar", |a| a.inject_keys(&[Key::Enter])),
    ("n03_enter_features", |a| a.inject_keys(&[Key::Enter])),
    ("n04_right_right_down", |a| {
        a.inject_keys(&[Key::ArrowRight, Key::ArrowRight, Key::ArrowDown])
    }),
    ("n05_left_enter", |a| a.inject_keys(&[Key::ArrowLeft, Key::Enter])),
    ("n06_right_right", |a| a.inject_keys(&[Key::ArrowRight, Key::ArrowRight])),
    ("n07_down_enter", |a| a.inject_keys(&[Key::ArrowDown, Key::Enter])),
    ("n08_esc", |a| a.inject_keys(&[Key::Escape])),
    ("n09_up_enter_hair", |a| {
        a.inject_keys(&[Key::ArrowUp, Key::ArrowLeft, Key::ArrowLeft, Key::ArrowLeft, Key::Enter])
    }),
    ("n10_right_down", |a| a.inject_keys(&[Key::ArrowRight, Key::ArrowDown])),
    ("n11_esc", |a| a.inject_keys(&[Key::Escape])),
    ("n12_spin_right_then_left", |a| {
        a.inject_hold(
            pad::State {
                rx: 1.0,
                ..Default::default()
            },
            260,
        );
        a.inject_hold(
            pad::State {
                rx: -1.0,
                ..Default::default()
            },
            20,
        );
    }),
    ("n13_click_right_stick", |a| a.inject_pad(&[pad::RS])),
    ("n14_esc_root", |a| a.inject_keys(&[Key::Escape])),
];

#[cfg(test)]
mod tests {
    use super::Curve;

    /// The two eased keys of Grid, Grid2x3 and HeightAndWidth, worked by hand from FUN_9216b8c8: s = 0.5, the
    /// first handle at (1 - in/100) x 45 degrees, the second at (1 - out/100) x 45 degrees from (1, 1).
    #[test]
    fn ease_controls() {
        let a = Curve::ease(0, 100, 50);
        assert!((a.p1 - 0.353_553_4).abs() < 1e-6 && (a.p2 - 1.0).abs() < 1e-6);
        let b = Curve::ease(-41, 98, 50);
        assert!((b.p1 - 0.5 * (1.41_f32 * std::f32::consts::FRAC_PI_4).sin()).abs() < 1e-6);
        assert!((b.p2 - (1.0 - 0.5 * (0.02_f32 * std::f32::consts::FRAC_PI_4).sin())).abs() < 1e-6);
        // 3 (1/4)(1/2) p1 + 3 (1/2)(1/4) p2 + 1/8
        assert!((a.at(0.5) - 0.632_582_5).abs() < 1e-6);
        assert_eq!((a.at(0.0), a.at(1.0)), (0.0, 1.0));
    }

    /// The Spinner's fade: curve 10 outward with p = 3, 1 - (e^(3 (1 - t)) - 1) / (e^3 - 1).
    #[test]
    fn expo_out() {
        let c = Curve {
            kind: 10,
            dir: 1,
            p1: 3.0,
            p2: 0.0,
        };
        assert!((c.at(0.5) - 0.817_574).abs() < 1e-5);
        assert!(c.at(0.0).abs() < 1e-6 && (c.at(1.0) - 1.0).abs() < 1e-6);
    }
}

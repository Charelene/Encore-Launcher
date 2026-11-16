//! Motion, as XB360_DASH (DashX360Native, github Trinculo54/XB360_DASH) moves the dashboard, and the looks it moves between.
//!
//! XB360_DASH does not play the skin's frame segments. Every item has a focus WEIGHT, 1 focused and 0 not, which eases toward where it
//! belongs every frame (src/Navigator.cpp Update: `w += (goal - w) * (1 - exp(-k dt))`, settled within 0.01); an item is drawn between its
//! resting look and its focused look at that weight (src/Scene.cpp BlendCommandLists: sizes and colours interpolated, what only one look
//! has faded in or out). A press drives the same weight 1 -> 0 -> 1 on its own clock (Navigator.cpp PressWeight), and the screen change
//! it asked for waits until the press has played. An item drawn on the fixed layer (a list's rows, My Games' cards, the selector's glow)
//! does not blend: the item with the highest weight is drawn focused, every other at rest (Scene.cpp Draw, "Page chrome").
//!
//! The two looks are the skin's own keys (skin.xur, dash xzp17, printed by `xurdump xur`): an item's resting look is its `Normal` frame
//! and its focused look the end of its `Focus` segment; a disabled item's are `NormalDisable` and the end of `FocusDisable`, except where
//! XB360_DASH's measurements of the console say otherwise (named where it happens). A key the file marks `none` holds its value until
//! the next key; every other key blends linearly into the next.

use crate::art::FPS;

/// (frame, value, held): `held` for a key whose interpolation is `none`.
pub type Track = &'static [(f32, f32, bool)];

/// A key that blends into the next.
const fn l(f: f32, v: f32) -> (f32, f32, bool) {
    (f, v, false)
}

/// A key that holds until the next (`none`).
const fn n(f: f32, v: f32) -> (f32, f32, bool) {
    (f, v, true)
}

/// The value of `t` at `frame`, held before the first key and after the last.
pub fn sample(t: Track, frame: f32) -> f32 {
    let Some(&(f0, v0, _)) = t.first() else { return 0.0 };
    if frame <= f0 {
        return v0;
    }
    for w in t.windows(2) {
        let ((a, va, held), (b, vb, _)) = (w[0], w[1]);
        if frame < b {
            return if held || b <= a { va } else { va + (vb - va) * (frame - a) / (b - a) };
        }
    }
    t[t.len() - 1].1
}

/// Every track of a control at one frame.
pub fn at_frame<const N: usize>(tracks: &[Track; N], frame: f32) -> [f32; N] {
    std::array::from_fn(|i| sample(tracks[i], frame))
}

/// `a` to `b` at `w` (Scene.cpp LerpF, per value).
pub fn mix<const N: usize>(a: [f32; N], b: [f32; N], w: f32) -> [f32; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * w)
}

/// A segment between two named frames: here only to name the frames a look is read at and the cue a segment plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub from: f32,
    pub to: f32,
}

pub const fn seg(from: f32, to: f32) -> Seg {
    Seg { from, to }
}

// --- XB360_DASH's timing ----------------------------------------------------------------------------------------------------------------

/// Navigator.h kFocusBlendSmoothing: how fast a weight eases on a screen that does not name its own (the hub, My Games), per second.
pub const FOCUS_K: f32 = 18.0;
/// settings_build.py FOCUS_BLEND_SECONDS: a list row settles in 0.05 s (btn_1line_icon_1text's Normal 5 -> Focus 7, two frames);
/// Navigator.cpp turns seconds into a rate as k = 4 / T.
pub const LIST_FOCUS_SECONDS: f32 = 0.05;
pub const LIST_FOCUS_K: f32 = 4.0 / LIST_FOCUS_SECONDS;
/// Navigator.h kCameraSmoothing: the hub's pages sliding, a list scrolling (Navigator.cpp Update uses the camera's rate for both).
pub const CAMERA_K: f32 = 14.0;
/// hub_build.py PRESS_IN_SECONDS / PRESS_OUT_SECONDS: btn_LiveTile's Press keys (36..55), 8 frames down and 12 back, linear.
pub const PRESS_IN: f32 = 8.0 / FPS;
pub const PRESS_OUT: f32 = 12.0 / FPS;
/// hub_build.py INTRO_*: the hub's arrival, timed against a recording of a console: black for 0.40 s, then 0.76 s in which everything
/// fades up linearly and the pages rise 90 units into place, eased out (SceneManifest.cpp ApplyEase Out).
pub const INTRO_HOLD: f32 = 0.40;
pub const INTRO_SECONDS: f32 = 0.76;
pub const INTRO_RISE: f32 = 90.0;
/// hub_build.py TWIST_GLOW_SECONDS / TWIST_GLOW_FLOOR: the selector's glow breathes between 35 % and full once every 1.6 s.
pub const TWIST_GLOW_SECONDS: f32 = 1.6;
pub const TWIST_GLOW_FLOOR: f32 = 0.35;

/// How far an exponential ease at rate `k` gets in `dt` seconds (Navigator.cpp: the 1 - exp form, so a long frame never overshoots).
pub fn ease(k: f32, dt: f32) -> f32 {
    1.0 - (-k * dt).exp()
}

/// Eases `v` toward `target` at rate `k` and settles it within 0.05 (Navigator.cpp Update, the camera and the list); true while moving.
pub fn chase(v: &mut f32, target: f32, k: f32, dt: f32) -> bool {
    if (target - *v).abs() < 0.05 {
        *v = target;
        return false;
    }
    *v += (target - *v) * ease(k, dt);
    if (target - *v).abs() < 0.05 {
        *v = target;
    }
    true
}

/// The selector's glow at `seconds` on the app's clock (Scene.cpp PulseFactor: a raised cosine from the floor up to 1).
pub fn pulse(seconds: f32) -> f32 {
    let wave = 0.5 - 0.5 * (std::f32::consts::TAU * seconds / TWIST_GLOW_SECONDS).cos();
    TWIST_GLOW_FLOOR + (1.0 - TWIST_GLOW_FLOOR) * wave
}

/// The hub's arrival (Navigator.cpp IntroProgress and BuildLayers): `t` seconds since it began.
#[derive(Clone, Copy, Debug)]
pub struct Intro {
    pub t: f32,
}

impl Intro {
    pub fn playing(&self) -> bool {
        self.t < INTRO_HOLD + INTRO_SECONDS
    }

    /// 0 through the black hold, then up to 1 as it arrives.
    pub fn progress(&self) -> f32 {
        ((self.t - INTRO_HOLD) / INTRO_SECONDS).clamp(0.0, 1.0)
    }

    /// (opacity of everything, how far below its place the pages are).
    pub fn now(&self) -> (f32, f32) {
        let p = self.progress();
        let moved = 1.0 - (1.0 - p) * (1.0 - p);
        (p, INTRO_RISE * (1.0 - moved))
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let was = self.playing();
        self.t += dt;
        was
    }

    pub fn done() -> Intro {
        Intro {
            t: INTRO_HOLD + INTRO_SECONDS,
        }
    }
}

/// A press in flight: `t` seconds since A.
#[derive(Clone, Copy, Debug)]
struct Press<K> {
    item: K,
    t: f32,
}

/// The weight a press gives its item at `t` (Navigator.cpp PressWeight): 1 -> 0 over PRESS_IN, back to 1 over PRESS_OUT, linear.
pub fn press_weight(t: f32) -> f32 {
    let depth = if t < PRESS_IN {
        t / PRESS_IN
    } else {
        (1.0 - (t - PRESS_IN) / PRESS_OUT).max(0.0)
    };
    1.0 - depth
}

/// The focus weights of one screen's items (Navigator.cpp m_focusWeights): only items in play are kept, the focused one and those still
/// easing back to rest, so this is one or two entries.
#[derive(Clone, Debug)]
pub struct Focus<K: Copy + PartialEq> {
    weights: Vec<(K, f32)>,
    press: Option<Press<K>>,
}

impl<K: Copy + PartialEq> Focus<K> {
    /// `focused` fully focused and nothing else (Navigator.cpp SnapFocusWeights: a screen arrives settled).
    pub fn new(focused: K) -> Focus<K> {
        Focus {
            weights: vec![(focused, 1.0)],
            press: None,
        }
    }

    pub fn snap(&mut self, focused: K) {
        self.weights = vec![(focused, 1.0)];
        self.press = None;
    }

    pub fn weight(&self, item: K) -> f32 {
        self.weights.iter().find(|(k, _)| *k == item).map_or(0.0, |(_, w)| *w)
    }

    /// The item drawn focused on the fixed layer: the highest weight (the later one on a tie, as Scene.cpp's stable sort leaves it).
    pub fn top(&self) -> Option<K> {
        self.weights
            .iter()
            .fold(None::<(K, f32)>, |best, &(k, w)| match best {
                Some((_, bw)) if bw > w => best,
                _ => Some((k, w)),
            })
            .map(|(k, _)| k)
    }

    /// How many items have any weight (the focused one and those still easing back).
    #[cfg(test)]
    fn in_play(&self) -> usize {
        self.weights.len()
    }

    /// A press of `item` starts (an enabled item on a screen that animates presses).
    pub fn press(&mut self, item: K) {
        self.press = Some(Press { item, t: 0.0 });
    }

    pub fn pressing(&self) -> Option<K> {
        self.press.map(|p| p.item)
    }

    /// Advances `dt` seconds with `focused` holding the focus, easing each weight at `k(item)` per second. -> (still moving, the item whose
    /// press played out in this step).
    pub fn tick(&mut self, focused: K, dt: f32, k: impl Fn(K) -> f32) -> (bool, Option<K>) {
        if !self.weights.iter().any(|(i, _)| *i == focused) {
            self.weights.push((focused, 0.0));
        }
        let mut moving = false;
        for (item, w) in &mut self.weights {
            let goal = if *item == focused { 1.0 } else { 0.0 };
            *w += (goal - *w) * ease(k(*item), dt);
            if (goal - *w).abs() < 0.01 {
                *w = goal;
            } else {
                moving = true;
            }
        }
        self.weights.retain(|(item, w)| *item == focused || *w > 0.0);
        // the press runs on its own clock and overwrites its item's weight (Navigator.cpp Update); moving focus abandons it
        let mut done = None;
        if let Some(p) = &mut self.press {
            p.t += dt;
            if p.item != focused {
                self.press = None;
            } else if p.t >= PRESS_IN + PRESS_OUT {
                done = Some(p.item);
                self.press = None;
            } else {
                let (item, w) = (p.item, press_weight(p.t));
                if let Some(e) = self.weights.iter_mut().find(|(i, _)| *i == item) {
                    e.1 = w;
                }
                moving = true;
            }
        }
        (moving || done.is_some(), done)
    }
}

/// skin.xur (dash, xzp17) `btn_LiveTile`: every hub tile.
pub mod live_tile {
    use super::{Seg, Track, at_frame, l, mix, n, seg};

    pub const NORMAL: Seg = seg(0.0, 1.0);
    pub const FOCUS: Seg = seg(19.0, 35.0);
    pub const PRESS: Seg = seg(36.0, 55.0);
    pub const NORMAL_DISABLE: Seg = seg(71.0, 72.0);
    pub const FOCUS_DISABLE: Seg = seg(73.0, 89.0);
    pub const PRESS_DISABLE: Seg = seg(90.0, 105.0);

    /// `_slotGroup` (icon and caption) Scale; `Background` keys the same scales
    pub const SCALE: Track = &[
        n(0.0, 1.0),
        l(2.0, 1.0),
        l(18.0, 1.08),
        l(19.0, 1.0),
        l(35.0, 1.08),
        l(43.0, 1.0),
        l(55.0, 1.08),
        l(70.0, 1.0),
        n(71.0, 1.0),
        l(105.0, 1.0),
        l(120.0, 1.0),
    ];
    /// `_slotGroup` Opacity
    pub const CONTENT: Track = &[n(0.0, 1.0), l(2.0, 1.0), l(70.0, 1.0), n(71.0, 0.3), l(105.0, 0.3), l(120.0, 1.0)];
    /// `Shadow` (hubslotshadow.png nine-grid, black) Opacity
    pub const SHADOW: Track = &[
        n(0.0, 0.0),
        l(2.0, 0.0),
        l(18.0, 0.4),
        l(19.0, 0.0),
        l(35.0, 0.4),
        l(43.0, 0.1),
        l(55.0, 0.4),
        n(70.0, 0.0),
        l(73.0, 0.0),
        l(89.0, 0.1),
        l(94.0, 0.05),
        l(105.0, 0.1),
        n(120.0, 0.0),
    ];
    /// `figFlash` Opacity
    pub const FLASH: Track = &[
        n(0.0, 0.0),
        l(2.0, 0.0),
        l(9.0, 0.08),
        l(18.0, 0.0),
        l(19.0, 0.0),
        l(26.0, 0.08),
        l(35.0, 0.0),
        l(43.0, 0.08),
        l(55.0, 0.0),
        l(62.0, 0.08),
        n(70.0, 0.0),
        l(73.0, 0.0),
        l(81.0, 0.08),
        l(89.0, 0.0),
        l(94.0, 0.08),
        l(105.0, 0.0),
        l(120.0, 0.0),
    ];
    /// `imgCornerHighlight` (focus_state_white.png) Opacity
    pub const HIGHLIGHT: Track = &[
        n(0.0, 0.0),
        n(2.0, 0.0),
        l(9.0, 0.0),
        l(18.0, 0.44),
        n(19.0, 0.0),
        l(26.0, 0.0),
        l(35.0, 0.44),
        l(43.0, 0.0),
        l(55.0, 0.44),
        n(70.0, 0.0),
        l(73.0, 0.0),
        l(89.0, 0.17),
        l(94.0, 0.0),
        l(105.0, 0.17),
        l(120.0, 0.0),
    ];
    /// `imgCornerHighlight` Scale
    pub const HIGHLIGHT_SCALE: Track = &[
        n(0.0, 1.0),
        n(2.0, 1.04),
        l(9.0, 1.05),
        l(18.0, 1.08),
        n(19.0, 1.05),
        l(26.0, 1.05),
        l(35.0, 1.08),
        l(43.0, 1.0),
        l(55.0, 1.08),
        n(70.0, 1.0),
        l(120.0, 1.0),
    ];
    /// `figFlash` Scale
    pub const FLASH_SCALE: Track = &[
        n(0.0, 1.0),
        l(2.0, 1.0),
        l(9.0, 1.05),
        l(18.0, 1.08),
        l(19.0, 1.0),
        l(26.0, 1.05),
        l(35.0, 1.08),
        l(43.0, 1.0),
        l(55.0, 1.08),
        l(62.0, 1.02),
        n(70.0, 1.0),
        l(120.0, 1.0),
    ];

    pub const TRACKS: [Track; 7] = [SCALE, CONTENT, SHADOW, FLASH, HIGHLIGHT, HIGHLIGHT_SCALE, FLASH_SCALE];
    pub const I_SCALE: usize = 0;
    pub const I_CONTENT: usize = 1;
    pub const I_SHADOW: usize = 2;
    pub const I_FLASH: usize = 3;
    pub const I_HIGHLIGHT: usize = 4;
    #[allow(dead_code)] // imgCornerHighlight's scale: the dash draws the measured focus fill in its place (livetile.rs)
    pub const I_HIGHLIGHT_SCALE: usize = 5;
    pub const I_FLASH_SCALE: usize = 6;

    /// The resting look: `Normal`, or `NormalDisable` (the slot's contents at 0.3, hub_build.py TILE_LABEL_DISABLED_ALPHA 77).
    pub fn rest(enabled: bool) -> [f32; 7] {
        at_frame(&TRACKS, if enabled { NORMAL.from } else { NORMAL_DISABLE.to })
    }

    /// The focused look: the end of `Focus` (1.08, the shadow at 0.4, the corner highlight at 0.44), or of `FocusDisable` without its
    /// shadow: XB360_DASH (hub_build.py, the focus block) draws a focused disabled tile where it rests, its contents still dimmed, marked
    /// only by a weaker shine, and with no shadow ("nothing has lifted off the page").
    pub fn focused(enabled: bool) -> [f32; 7] {
        if enabled {
            at_frame(&TRACKS, FOCUS.to)
        } else {
            let mut v = at_frame(&TRACKS, FOCUS_DISABLE.to);
            v[I_SHADOW] = 0.0;
            v
        }
    }

    /// A tile at focus weight `w`: what the draw code reads (indices I_*).
    pub fn look(w: f32, enabled: bool) -> [f32; 7] {
        mix(rest(enabled), focused(enabled), w.clamp(0.0, 1.0))
    }

    /// The cue `SoundXACT` plays as each segment starts.
    pub fn cue(s: Seg) -> Option<&'static str> {
        match s {
            FOCUS => Some("slot_roll_on"),
            PRESS => Some("snd_buttonselect"),
            FOCUS_DISABLE => Some("btn_InactiveFocus"),
            PRESS_DISABLE => Some("btn_InactiveSelect"),
            _ => None,
        }
    }
}

/// skin.xur (dash, xzp17) `btn_1line_icon_1text`: a row of a settings list. Colours are carried by their green channel, which tells the
/// file's colours apart: text 109 = (101,109,114), 58 = (51,58,64), 235 = (235,235,235); the bar 138 = (0,138,0), 50 = (50,50,50),
/// 182 = (28,182,28); the icon 58 and 235 as the text.
pub mod list_row {
    use super::{Seg, Track, at_frame, l, n, seg};

    pub const NORMAL: Seg = seg(5.0, 6.0);
    pub const FOCUS: Seg = seg(7.0, 8.0);
    pub const NORMAL_DISABLE: Seg = seg(369.0, 370.0);
    pub const FOCUS_DISABLE: Seg = seg(371.0, 386.0);
    pub const PRESS: Seg = seg(387.0, 397.0);
    pub const PRESS_DISABLE: Seg = seg(398.0, 408.0);

    /// txt_line3 TextColor
    pub const TEXT_G: Track = &[
        l(0.0, 109.0),
        n(4.0, 58.0),
        n(7.0, 235.0),
        l(368.0, 235.0),
        n(369.0, 58.0),
        n(371.0, 109.0),
        n(387.0, 235.0),
        n(398.0, 109.0),
        l(409.0, 58.0),
        l(419.0, 235.0),
        n(420.0, 109.0),
        n(430.0, 109.0),
    ];
    /// txt_line3 Opacity
    pub const TEXT_OPACITY: Track = &[l(0.0, 1.0), l(368.0, 1.0), n(369.0, 0.5), n(371.0, 1.0), n(430.0, 1.0)];
    /// GreenHighlight Opacity
    pub const BAR: Track = &[
        n(0.0, 0.0),
        n(7.0, 1.0),
        l(368.0, 1.0),
        n(369.0, 0.0),
        n(371.0, 0.3),
        l(387.0, 1.0),
        l(397.0, 1.0),
        l(398.0, 0.5),
        n(408.0, 0.3),
        l(409.0, 0.0),
        n(419.0, 1.0),
        n(420.0, 0.3),
        n(430.0, 0.3),
    ];
    /// GreenHighlight FillColor
    pub const BAR_G: Track = &[
        n(0.0, 138.0),
        n(7.0, 138.0),
        l(368.0, 138.0),
        n(369.0, 50.0),
        n(371.0, 50.0),
        l(387.0, 138.0),
        l(397.0, 182.0),
        l(398.0, 50.0),
        n(408.0, 50.0),
        l(409.0, 138.0),
        n(419.0, 138.0),
        n(420.0, 50.0),
        n(430.0, 50.0),
    ];
    /// image_presenter ColorFactor
    pub const ICON_G: Track = &[
        n(0.0, 58.0),
        n(7.0, 235.0),
        l(368.0, 235.0),
        n(369.0, 58.0),
        l(387.0, 235.0),
        l(397.0, 235.0),
        n(398.0, 58.0),
        l(409.0, 58.0),
        l(419.0, 235.0),
        n(420.0, 58.0),
        n(430.0, 58.0),
    ];
    /// image_presenter Opacity
    pub const ICON_OPACITY: Track = &[
        n(0.0, 1.0),
        n(7.0, 1.0),
        l(368.0, 1.0),
        n(369.0, 0.5),
        l(387.0, 1.0),
        l(397.0, 0.7),
        n(398.0, 0.5),
        l(409.0, 1.0),
        l(419.0, 1.0),
        n(420.0, 0.5),
        n(430.0, 0.5),
    ];
    /// Top and Bottom Show
    pub const RULES: Track = &[
        n(0.0, 1.0),
        n(7.0, 0.0),
        n(369.0, 1.0),
        n(387.0, 0.0),
        n(398.0, 1.0),
        n(409.0, 0.0),
        n(420.0, 1.0),
        n(430.0, 1.0),
    ];
    pub const TRACKS: [Track; 7] = [TEXT_G, TEXT_OPACITY, BAR, BAR_G, ICON_G, ICON_OPACITY, RULES];
    pub const I_TEXT_OPACITY: usize = 1;
    pub const I_BAR: usize = 2;
    pub const I_ICON_OPACITY: usize = 5;

    /// A row as XB360_DASH draws it: on the fixed layer, so it does not blend; `focused` is whether it is the screen's top weight.
    /// Resting: `Normal`, or `NormalDisable` (the resting row at half opacity, settings_build.py ROW_DISABLED_ALPHA 128). Focused: the
    /// end of `Focus`; a disabled row as settings_build.py draws it: the focused row (the green bar, the light text and icon, no rules)
    /// with its text and icon still at half opacity.
    pub fn look(focused: bool, enabled: bool) -> [f32; 7] {
        match (focused, enabled) {
            (false, true) => at_frame(&TRACKS, NORMAL.to),
            (false, false) => at_frame(&TRACKS, NORMAL_DISABLE.to),
            (true, true) => at_frame(&TRACKS, FOCUS.to),
            (true, false) => {
                let mut v = at_frame(&TRACKS, FOCUS.to);
                v[I_TEXT_OPACITY] = 0.5;
                v[I_ICON_OPACITY] = 0.5;
                v
            }
        }
    }

    /// The file Xaudio_Sound01 plays as each segment starts.
    pub fn sound(s: Seg) -> Option<&'static str> {
        match s {
            FOCUS => Some("xam/btn_Focus"),
            FOCUS_DISABLE => Some("xam/btn_InactiveFocus"),
            PRESS => Some("xam/btn_Select"),
            PRESS_DISABLE => Some("xam/btn_InactiveSelect"),
            _ => None,
        }
    }
}

/// skin.xur (dash, xzp17) `btn_Offline`: the button on the social page beside the tiles (its segments are btn_LiveTile's). Its
/// `_Background` (fill (0,138,0) times the glass) fades in behind it and it grows by 1.05 x 1.1 with its contents (hub_build.py
/// ME_BUTTON_FOCUS_SCALE).
pub mod side_button {
    use super::{Track, at_frame, l, live_tile, mix, n};

    /// `_Background` Opacity
    pub const PLATE: Track = &[
        n(0.0, 0.0),
        l(2.0, 0.0),
        l(18.0, 1.0),
        l(19.0, 0.0),
        l(35.0, 1.0),
        l(43.0, 1.0),
        l(55.0, 1.0),
        n(70.0, 0.0),
    ];
    /// `_Background` and `_slotGroup` Scale x
    pub const SCALE_X: Track = &[
        n(0.0, 1.0),
        l(2.0, 1.0),
        l(18.0, 1.05),
        l(19.0, 1.0),
        l(35.0, 1.05),
        l(43.0, 1.0),
        l(55.0, 1.05),
        n(70.0, 1.0),
    ];
    /// and y
    pub const SCALE_Y: Track = &[
        n(0.0, 1.0),
        l(2.0, 1.0),
        l(18.0, 1.1),
        l(19.0, 1.0),
        l(35.0, 1.1),
        l(43.0, 1.0),
        l(55.0, 1.1),
        n(70.0, 1.0),
    ];
    pub const TRACKS: [Track; 3] = [PLATE, SCALE_X, SCALE_Y];

    /// The button at focus weight `w`: [plate, scale x, scale y].
    pub fn look(w: f32) -> [f32; 3] {
        mix(
            at_frame(&TRACKS, live_tile::NORMAL.from),
            at_frame(&TRACKS, live_tile::FOCUS.to),
            w.clamp(0.0, 1.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn keys_blend_or_hold_as_the_file_marks_them() {
        const T: Track = &[l(10.0, 0.0), n(20.0, 1.0), l(30.0, 0.0)];
        assert_eq!(sample(T, 0.0), 0.0);
        assert_eq!(sample(T, 15.0), 0.5);
        assert_eq!(sample(T, 25.0), 1.0, "held until the next key");
        assert_eq!(sample(T, 30.0), 0.0);
    }

    #[test]
    fn the_timing_is_xb360_dashs() {
        assert_eq!(FOCUS_K, 18.0);
        assert_eq!(CAMERA_K, 14.0);
        assert_eq!(LIST_FOCUS_K, 80.0);
        assert_eq!((PRESS_IN, PRESS_OUT), (8.0 / 60.0, 12.0 / 60.0));
        assert_eq!((INTRO_HOLD, INTRO_SECONDS, INTRO_RISE), (0.40, 0.76, 90.0));
        assert_eq!((TWIST_GLOW_SECONDS, TWIST_GLOW_FLOOR), (1.6, 0.35));
    }

    #[test]
    fn a_weight_eases_at_eighteen_a_second_and_settles() {
        let mut f = Focus::new(0);
        f.tick(1, DT, |_| FOCUS_K);
        let w = f.weight(1);
        assert!((w - (1.0 - (-18.0f32 / 60.0).exp())).abs() < 1e-5);
        assert!((f.weight(0) - (1.0 - w)).abs() < 1e-5, "the tile leaving shrinks as the other grows");
        // within 2 % at k t = 4, settled at 1 % after that (Navigator.cpp)
        let mut frames = 1;
        while f.weight(1) < 1.0 {
            f.tick(1, DT, |_| FOCUS_K);
            frames += 1;
        }
        assert!((14..=17).contains(&frames), "{frames} frames");
        assert_eq!(f.weight(0), 0.0);
        assert_eq!(f.in_play(), 1, "an item back at rest is dropped");
    }

    #[test]
    fn moving_again_mid_morph_never_snaps() {
        let mut f = Focus::new(0);
        for _ in 0..3 {
            f.tick(1, DT, |_| FOCUS_K);
        }
        let (a, b) = (f.weight(0), f.weight(1));
        f.tick(2, DT, |_| FOCUS_K);
        assert!(f.weight(0) < a && f.weight(1) < b && f.weight(2) > 0.0);
        assert_eq!(f.in_play(), 3, "any number in flight at once");
    }

    #[test]
    fn the_fixed_layer_follows_the_top_weight() {
        let mut f = Focus::new(0);
        f.tick(1, DT, |_| LIST_FOCUS_K);
        assert_eq!(f.top(), Some(1), "a list row is the focused one on the first frame");
        let mut f = Focus::new(0);
        f.tick(1, DT, |_| FOCUS_K);
        assert_eq!(f.top(), Some(0), "at k 18 the old one stays on top for a few frames");
        f.tick(1, DT, |_| FOCUS_K);
        f.tick(1, DT, |_| FOCUS_K);
        assert_eq!(f.top(), Some(1));
    }

    #[test]
    fn a_press_sinks_in_eight_frames_springs_in_twelve_and_then_acts() {
        assert_eq!(press_weight(0.0), 1.0);
        assert!(press_weight(PRESS_IN) < 1e-5);
        assert!((press_weight(PRESS_IN + PRESS_OUT / 2.0) - 0.5).abs() < 1e-5);
        let mut f = Focus::new(7);
        f.press(7);
        let mut acted = None;
        let mut frames = 0;
        while acted.is_none() && frames < 100 {
            acted = f.tick(7, DT, |_| FOCUS_K).1;
            frames += 1;
        }
        assert_eq!(acted, Some(7));
        assert!((20..=21).contains(&frames), "{frames}");
        assert!(f.weight(7) > 0.9, "it ends focused again");
        // moving focus abandons a press
        f.press(7);
        assert_eq!(f.tick(8, DT, |_| FOCUS_K).1, None);
        assert_eq!(f.pressing(), None);
    }

    #[test]
    fn a_focused_tile_grows_to_its_focus_look_and_a_disabled_one_stays_dim() {
        let v = live_tile::look(1.0, true);
        assert_eq!(
            (v[live_tile::I_SCALE], v[live_tile::I_SHADOW], v[live_tile::I_HIGHLIGHT]),
            (1.08, 0.4, 0.44)
        );
        assert_eq!(live_tile::look(0.0, true), [1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0]);
        for w in [0.0, 0.5, 1.0] {
            let v = live_tile::look(w, false);
            assert!((v[live_tile::I_CONTENT] - 0.3).abs() < 1e-6, "dimmed at rest and focused alike");
            assert_eq!((v[live_tile::I_SCALE], v[live_tile::I_SHADOW]), (1.0, 0.0), "it does not lift");
        }
        assert!((live_tile::look(1.0, false)[live_tile::I_HIGHLIGHT] - 0.17).abs() < 1e-6);
        let half = live_tile::look(0.5, true);
        assert!((half[live_tile::I_SCALE] - 1.04).abs() < 1e-6 && (half[live_tile::I_SHADOW] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn rows_rest_with_rules_and_focus_with_the_bar_and_disabled_rows_stay_at_half() {
        assert_eq!(list_row::look(false, true), [58.0, 1.0, 0.0, 138.0, 58.0, 1.0, 1.0]);
        assert_eq!(list_row::look(true, true), [235.0, 1.0, 1.0, 138.0, 235.0, 1.0, 0.0]);
        assert_eq!(list_row::look(false, false), [58.0, 0.5, 0.0, 50.0, 58.0, 0.5, 1.0]);
        assert_eq!(list_row::look(true, false), [235.0, 0.5, 1.0, 138.0, 235.0, 0.5, 0.0]);
    }

    #[test]
    fn the_side_button_grows_by_one_oh_five_by_one_one() {
        assert_eq!(side_button::look(0.0), [0.0, 1.0, 1.0]);
        assert_eq!(side_button::look(1.0), [1.0, 1.05, 1.1]);
    }

    #[test]
    fn the_intro_holds_black_then_fades_up_and_rises_eased_out() {
        let mut i = Intro { t: 0.0 };
        assert_eq!(i.now(), (0.0, 90.0));
        i.t = INTRO_HOLD + INTRO_SECONDS / 2.0;
        let (a, rise) = i.now();
        assert!((a - 0.5).abs() < 1e-5 && (rise - 22.5).abs() < 1e-3, "{a} {rise}");
        assert!(i.playing());
        i.tick(1.0);
        assert_eq!(i.now(), (1.0, 0.0));
        assert!(!i.playing());
    }

    #[test]
    fn the_glow_breathes_between_its_floor_and_full() {
        assert!((pulse(0.0) - 0.35).abs() < 1e-6);
        assert!((pulse(0.8) - 1.0).abs() < 1e-6);
        assert!((pulse(1.6) - 0.35).abs() < 1e-5);
    }

    #[test]
    fn the_camera_settles_exactly() {
        let mut c = 0.0;
        let mut frames = 0;
        while chase(&mut c, 975.6, CAMERA_K, DT) {
            frames += 1;
        }
        assert_eq!(c, 975.6);
        assert!(frames < 60, "{frames}");
    }
}

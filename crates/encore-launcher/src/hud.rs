//! The 360's HUD (system UI) as the dash draws it: the scenes the Guide, the on-screen keyboard and the profile flows are made of. They
//! are authored on an 852 x 480 canvas (`HUDScene` Width=852 Height=480) and their looks come from the HUD skin
//! (`$flash_huduiskin\xzp0\skin.xur`, printed by `xurdump xur`), not the dash skin the settings lists use (form.rs).
//!
//! What is read from the files and what is not:
//! - The canvas: HUD scenes are 852 x 480 and are drawn on the 720p canvas at 1.5 from its top-left corner, as the FH2MP Guide places
//!   them (guide-xbox-one: guide/src/ui.h `ux`, `uy`, `uu`: "the 360's own 853x480 layout at 1.5").
//! - The blade behind a scene: `$flash_xam\xzp6\hudbkgnd.xur` `HUDRootScene`, element `Blade_Center` (Visual `HUD_Bladedark`: the nine-grid
//!   `Blade_dark.png`, 25-pixel margins, inset 2 units), its sizes per state (Half 386 x 235 at (231,122), Full 595 x 375 at (126,48)) and
//!   its timeline segments ClosedToHalf 1-19, HalfToClosed 20-34, HalfToFull 35-74, FullToHalf 75-98, ClosedToFull 99-122, FullToClosed
//!   123-139, with the scene itself (`AppHostElementId`) fading in at the end of each opening, and `GuideSound` playing `HUD_open.xma` /
//!   `HUD_close.xma`. Keys marked `ease` are eased with a smoothstep: the file's ease parameters are not printed by xurdump, so the curve is
//!   my reconstruction; which segment the 360 plays between two scenes (OpenType 1 = Half, 2 = Full) is my reading of the segment names.
//! - The legend: `hudbkgnd.xur` `Legend` (at (241,350) on the Half blade, (155,415) on the Full one): A, B, X, Y each an 18 x 18
//!   `sharedres://?-Button.png` with its letter in 8 pt over it and the caption in 10 pt beside it, at fixed places 87 / 88 units apart.
//! - Rows: `btn_standard_list` (287 x 28) and `btn_SignIn` (287 x 46): their Normal, Focus, Press,
//!   NormalDisable and FocusDisable keys and their sounds. Their `GreenHighlight` names no FillType: XUI's default is a solid fill, so the
//!   figure is its FillColor ((0,138,0), (28,182,28) at the end of Press, (50,50,50) disabled) and its unused Gradient stops are not drawn.

use crate::art::{Al, Face, R, Rgba, Surface, at, r, rgb};
use crate::theme::Theme;
use crate::timeline::{Track, sample};

/// The HUD canvas on the dash's 1280 x 720 one (my reading, above).
pub const K: f32 = 1.5;
pub const X0: f32 = 0.0;

/// The same surface, drawing in HUD units.
pub fn surface<'a>(s: &Surface<'a>) -> Surface<'a> {
    Surface {
        p: s.p.clone(),
        origin: s.pos(X0, 0.0),
        s: s.s * K,
        art: s.art,
        ctx: s.ctx.clone(),
    }
}

/// Dash units -> HUD units.
pub fn to_hud(x: f32, y: f32) -> (f32, f32) {
    ((x - X0) / K, y / K)
}

// --- sounds ----------------------------------------------------------------------------------------------------------------------------

/// The HUD skin's rows: Focus -> sharedres://btn_Focus.xma, Press -> btn_selectG.xma, PressDisable -> sharedres://btn_InactiveSelect.xma.
pub const FOCUS: &str = "xam/btn_Focus";
pub const SELECT: &str = "xam/btn_selectG";
pub const INACTIVE_FOCUS: &str = "xam/btn_InactiveFocus";
pub const INACTIVE_SELECT: &str = "xam/btn_InactiveSelect";
/// XuiBackButton / legend_B on HUD scenes.
pub const BACK: &str = "xam/btn_backG";
/// hudbkgnd.xur GuideSound.
pub const OPEN: &str = "xam/HUD_open";
pub const CLOSE: &str = "xam/HUD_close";
/// btn_KbrdChar, btn_topImageJ, btn_LeftImageJ, btn_RightImageJ: Focus -> vk_Focus.xma, Press -> vk_Select.xma.
pub const VK_FOCUS: &str = "xam/vk_Focus";
pub const VK_SELECT: &str = "xam/vk_Select";
/// Every sound above, for loading them up front with the dash's own.
pub const SOUNDS: [&str; 9] = [FOCUS, SELECT, INACTIVE_FOCUS, INACTIVE_SELECT, BACK, OPEN, CLOSE, VK_FOCUS, VK_SELECT];

// --- the blade -------------------------------------------------------------------------------------------------------------------------

/// How much of the HUD is open: the scene's OpenType (1 Half, 2 Full).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blade {
    Closed,
    Half,
    Full,
}

#[derive(Clone, Copy, PartialEq)]
enum Interp {
    Linear,
    Ease,
    Hold,
}

/// One key of `Blade_Center`: (frame, x, y, w, h, scale x, scale y, opacity, how it goes on to the next key).
#[derive(Clone, Copy)]
struct Key(f32, f32, f32, f32, f32, f32, f32, f32, Interp);

use Interp::{Ease, Hold, Linear};

const HALF: (f32, f32, f32, f32) = (231.0, 122.0, 386.0, 235.0);
const FULL: (f32, f32, f32, f32) = (126.0, 48.0, 595.0, 375.0);
/// `Blade_Center` Pivot, the same in every key.
const PIVOT: (f32, f32) = (193.0, 117.5);

/// A timeline segment of hudbkgnd.xur.
struct Seg {
    from: Blade,
    to: Blade,
    start: f32,
    end: f32,
    blade: &'static [Key],
    /// `AppHostElementId` Opacity (the scene)
    content: Track,
    /// `GuideSound`: the frame its file starts and the file
    sound: (f32, &'static str),
}

const fn k(f: f32, b: (f32, f32, f32, f32), sx: f32, sy: f32, op: f32, i: Interp) -> Key {
    Key(f, b.0, b.1, b.2, b.3, sx, sy, op, i)
}

/// Where Blade_Center starts from and shrinks to: (233,124) at the Half size.
const SMALL: (f32, f32, f32, f32) = (233.0, 124.0, 386.0, 235.0);

const SEGS: [Seg; 6] = [
    Seg {
        from: Blade::Closed,
        to: Blade::Half,
        start: 1.0,
        end: 19.0,
        blade: &[k(1.0, SMALL, 0.5, 0.05, 0.0, Ease), k(19.0, HALF, 1.0, 1.0, 1.0, Hold)],
        content: &[(1.0, 0.0, false), (11.0, 0.0, false), (15.0, 1.0, true)],
        sound: (1.0, OPEN),
    },
    Seg {
        from: Blade::Half,
        to: Blade::Closed,
        start: 20.0,
        end: 34.0,
        blade: &[k(20.0, HALF, 1.0, 1.0, 1.0, Linear), k(34.0, SMALL, 0.3, 0.05, 0.0, Ease)],
        content: &[(20.0, 0.0, true)],
        sound: (20.0, CLOSE),
    },
    Seg {
        from: Blade::Half,
        to: Blade::Full,
        start: 35.0,
        end: 74.0,
        blade: &[
            k(35.0, HALF, 1.0, 1.0, 1.0, Hold),
            k(55.0, HALF, 1.0, 1.0, 1.0, Ease),
            k(74.0, FULL, 1.0, 1.0, 1.0, Hold),
        ],
        content: &[(35.0, 0.0, true), (69.0, 0.0, false), (74.0, 1.0, true)],
        sound: (55.0, OPEN),
    },
    Seg {
        from: Blade::Full,
        to: Blade::Half,
        start: 75.0,
        end: 98.0,
        blade: &[k(75.0, FULL, 1.0, 1.0, 1.0, Linear), k(93.0, HALF, 1.0, 1.0, 1.0, Hold)],
        content: &[(75.0, 0.0, true), (93.0, 1.0, true)],
        sound: (75.0, CLOSE),
    },
    Seg {
        from: Blade::Closed,
        to: Blade::Full,
        start: 99.0,
        end: 122.0,
        blade: &[k(99.0, SMALL, 0.5, 0.05, 0.0, Ease), k(118.0, FULL, 1.0, 1.0, 1.0, Hold)],
        content: &[(99.0, 0.0, true), (118.0, 0.0, false), (122.0, 1.0, true)],
        sound: (99.0, OPEN),
    },
    Seg {
        from: Blade::Full,
        to: Blade::Closed,
        start: 123.0,
        end: 139.0,
        blade: &[k(123.0, FULL, 1.0, 1.0, 1.0, Linear), k(139.0, HALF, 0.1, 0.1, 0.0, Hold)],
        content: &[(123.0, 0.0, true)],
        sound: (123.0, CLOSE),
    },
];

/// XUI's `ease` key, as a smoothstep (my reconstruction: the file's ease parameters are not read).
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The blade's rectangle (HUD units, scaled about its pivot) and opacity at `frame` of `keys`.
fn blade_at(keys: &[Key], frame: f32) -> (R, f32) {
    let get = |a: &Key| (a.1, a.2, a.3, a.4, a.5, a.6, a.7);
    let v = match keys.iter().position(|kf| kf.0 > frame) {
        Some(0) => get(&keys[0]),
        None => get(&keys[keys.len() - 1]),
        Some(i) => {
            let (a, b) = (&keys[i - 1], &keys[i]);
            let t = (frame - a.0) / (b.0 - a.0);
            let t = match a.8 {
                Hold => 0.0,
                Linear => t,
                Ease => smooth(t),
            };
            let (pa, pb) = (get(a), get(b));
            let l = |x: f32, y: f32| x + (y - x) * t;
            (
                l(pa.0, pb.0),
                l(pa.1, pb.1),
                l(pa.2, pb.2),
                l(pa.3, pb.3),
                l(pa.4, pb.4),
                l(pa.5, pb.5),
                l(pa.6, pb.6),
            )
        }
    };
    let (x, y, w, h, sx, sy, op) = v;
    let (px, py) = (x + PIVOT.0, y + PIVOT.1);
    (r(px - PIVOT.0 * sx, py - PIVOT.1 * sy, w * sx, h * sy), op)
}

/// The HUD's background state: which blade is up, and the segment playing between two.
#[derive(Clone, Debug)]
pub struct Hud {
    pub blade: Blade,
    /// The segment playing (an index of SEGS) and its frame.
    playing: Option<(usize, f32)>,
    pub sounds: Vec<String>,
}

impl Default for Hud {
    fn default() -> Hud {
        Hud::new()
    }
}

impl Hud {
    pub fn new() -> Hud {
        Hud {
            blade: Blade::Closed,
            playing: None,
            sounds: Vec::new(),
        }
    }

    /// Already settled at `b` (a screenshot, or a scene that opens where the last one was).
    pub fn settled(b: Blade) -> Hud {
        Hud { blade: b, ..Hud::new() }
    }

    /// The blade goes to `to`: the segment from where it is (Closed -> Full, Half -> Full and so on); nothing when it is there already.
    pub fn go(&mut self, to: Blade) {
        let from = self.target();
        if from == to {
            return;
        }
        if let Some(i) = SEGS.iter().position(|s| s.from == from && s.to == to) {
            self.playing = Some((i, SEGS[i].start));
            self.blade = to;
            if SEGS[i].sound.0 <= SEGS[i].start {
                self.sounds.push(SEGS[i].sound.1.into());
            }
        }
    }

    /// Where the blade is going (or is).
    pub fn target(&self) -> Blade {
        self.blade
    }

    /// The segment is still playing.
    #[cfg(test)]
    pub fn moving(&self) -> bool {
        self.playing.is_some()
    }

    /// Closed and done closing.
    pub fn shut(&self) -> bool {
        self.blade == Blade::Closed && self.playing.is_none()
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let Some((i, f)) = self.playing else { return false };
        let s = &SEGS[i];
        let next = f + dt * crate::art::FPS;
        if f < s.sound.0 && next >= s.sound.0 && s.sound.0 > s.start {
            self.sounds.push(s.sound.1.into());
        }
        self.playing = (next < s.end).then_some((i, next));
        true
    }

    /// The blade now: (rect, opacity), None when closed.
    pub fn blade_now(&self) -> Option<(R, f32)> {
        match self.playing {
            Some((i, f)) => Some(blade_at(SEGS[i].blade, f)),
            None => match self.blade {
                Blade::Closed => None,
                Blade::Half => Some((r(HALF.0, HALF.1, HALF.2, HALF.3), 1.0)),
                Blade::Full => Some((r(FULL.0, FULL.1, FULL.2, FULL.3), 1.0)),
            },
        }
    }

    /// The scene's opacity now (AppHostElementId).
    pub fn content(&self) -> f32 {
        match self.playing {
            Some((i, f)) => sample(SEGS[i].content, f),
            None if self.blade == Blade::Closed => 0.0,
            None => 1.0,
        }
    }

    /// Where the legend sits for the blade that is up.
    pub fn legend_at(&self) -> (f32, f32) {
        if self.blade == Blade::Full { (155.0, 415.0) } else { (241.0, 350.0) }
    }

    /// The blade, behind the scene.
    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        let Some((a, op)) = self.blade_now() else { return };
        let op = op * alpha;
        if op <= 0.0 {
            return;
        }
        // HUD_Bladedark: the nine-grid at (2,2), its width the element's and its height 3 less (84 x 245 in an 84 x 248 visual)
        let inner = r(a.x + 2.0, a.y + 2.0, a.w, a.h - 3.0);
        if th.x360 {
            // while the blade is smaller than its two corners (the opening's first frames) the corners shrink with it
            let corner = (inner.w / 50.0).min(inner.h / 50.0).min(1.0);
            s.nine_scaled("xam/Blade_dark.png", inner, [25.0; 4], corner, true, rgb(255, 255, 255), op);
        } else {
            s.gradient(inner, th.form_panel, -90.0, op);
        }
    }
}

// --- text ------------------------------------------------------------------------------------------------------------------------------

/// `text` broken into lines no wider than `width` by `measure`: at spaces and after dashes, and inside a word that is wider than a line
/// on its own (a recovery code, a path). Line breaks in the text are kept.
pub fn wrap(text: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        // pieces end after a space or a dash
        let mut pieces: Vec<String> = Vec::new();
        let mut cur = String::new();
        for c in para.chars() {
            cur.push(c);
            if c == ' ' || c == '-' {
                pieces.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            pieces.push(cur);
        }
        let mut line = String::new();
        for p in pieces {
            let joined = format!("{line}{p}");
            if measure(joined.trim_end()) <= width {
                line = joined;
                continue;
            }
            if !line.trim_end().is_empty() {
                out.push(line.trim_end().to_string());
            }
            line = String::new();
            // a piece wider than a line: as many characters as fit, then the next line
            if measure(p.trim_end()) > width {
                for c in p.chars() {
                    let next = format!("{line}{c}");
                    if measure(next.trim_end()) > width && !line.is_empty() {
                        out.push(line.trim_end().to_string());
                        line = c.to_string();
                    } else {
                        line = next;
                    }
                }
            } else {
                line = p;
            }
        }
        out.push(line.trim_end().to_string());
    }
    out
}

/// The height of one line at `pt` in the surface's units (the font's row), less two units: the labels' LineSpacingAdjust -2.
pub fn line_height(s: &Surface, pt: f32) -> f32 {
    let g = s.p.layout_no_wrap("Ag".into(), s.font(pt, Face::Regular), eframe::egui::Color32::WHITE);
    g.size().y / s.s - 2.0
}

/// A text label that wraps inside `a` and never draws past its bottom: lines that do not fit are left out, the last shown one ending in
/// an ellipsis. -> the lines drawn.
#[allow(clippy::too_many_arguments)]
pub fn paragraph(s: &Surface, text: &str, a: R, pt: f32, c: Rgba, shadow: Rgba, h: Al, alpha: f32) -> usize {
    if text.is_empty() || alpha <= 0.0 {
        return 0;
    }
    let measure = |t: &str| s.measure(t, pt, Face::Regular);
    let mut lines = wrap(text, a.w, &measure);
    let lh = line_height(s, pt).max(1.0);
    let fit = ((a.h / lh).floor() as usize).max(1);
    if lines.len() > fit {
        lines.truncate(fit);
        let last = lines.last_mut().expect("one line at least");
        while !last.is_empty() && measure(&format!("{last}…")) > a.w {
            last.pop();
        }
        last.push('…');
    }
    for (i, l) in lines.iter().enumerate() {
        s.text(
            l,
            r(a.x, a.y + i as f32 * lh, a.w, lh),
            pt,
            Face::Regular,
            c,
            shadow,
            h,
            Al::Center,
            alpha,
        );
    }
    lines.len()
}

/// `Label_Head`: the scene's title, 12 pt white at 235 (it sits above the blade).
pub fn head(s: &Surface, text: &str, x: f32, y: f32, w: f32, alpha: f32) {
    s.text(
        text,
        r(x, y, w, 26.0),
        12.0,
        Face::Regular,
        [255, 255, 255, 235],
        [0; 4],
        Al::Start,
        Al::Center,
        alpha,
    );
}

/// `RightPanelShader` 287 x 350 (or the size given): the darker panel beside a list, (151,157,161) down to (105,110,115).
pub fn shader(s: &Surface, th: &Theme, a: R, alpha: f32) {
    if th.x360 {
        s.gradient(a, &[(0.0, rgb(151, 157, 161)), (1.0, rgb(105, 110, 115))], -90.0, alpha);
    } else {
        s.gradient(a, th.form_shader, -90.0, alpha);
    }
}

/// The text colour of a label in the HUD skin: the file's on the Xbox theme, the theme's list ink on the others.
pub fn ink(th: &Theme, file: Rgba) -> Rgba {
    if th.x360 { file } else { th.form_ink }
}

// --- rows ------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowVisual {
    /// btn_standard_list 287 x 28: text 12 pt at (18,-1).
    Standard,
    /// btn_SignIn 287 x 46: a 40 x 40 picture at (6,2) as it is, text 12 pt at (53,0) 26 high.
    SignIn,
}

impl RowVisual {
    pub fn height(self) -> f32 {
        if self == RowVisual::Standard { 28.0 } else { 46.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub key: String,
    pub label: String,
    pub icon: Option<String>,
    pub enabled: bool,
}

impl Row {
    pub fn new(key: &str, label: impl Into<String>) -> Row {
        Row {
            key: key.into(),
            label: label.into(),
            icon: None,
            enabled: true,
        }
    }
    pub fn icon(mut self, name: &str) -> Row {
        self.icon = Some(name.into());
        self
    }
}

/// Press: GreenHighlight (0,138,0) -> (28,182,28) over frames 38 -> 48 (ten frames, linear).
pub const PRESS_FRAMES: f32 = 10.0;

/// One row at (x, y), `w` wide (287, or the list item's 272 in a sign-in pane): resting, focused, or `press` (0..1 through its Press
/// segment) on a focused one.
#[allow(clippy::too_many_arguments)]
pub fn draw_row(s: &Surface, th: &Theme, v: RowVisual, x: f32, y: f32, w: f32, row: &Row, focused: bool, press: Option<f32>, alpha: f32) {
    let h = v.height();
    // Top / Bottom: 1 unit of (51,58,64) at 0.15 (always shown; the bar covers them)
    let bottom = if v == RowVisual::SignIn { 45.0 } else { 27.0 };
    let rule = if th.x360 { rgb(51, 58, 64) } else { th.form_rule };
    s.fill(r(x, y - 1.0, w, 1.0), rule, 0.15 * alpha);
    s.fill(r(x, y + bottom, w, 1.0), rule, 0.15 * alpha);
    // the bar: w x (h + 1) at (0,-1)
    let bar = r(x, y - 1.0, w, h + 1.0);
    let rest_ink = match v {
        RowVisual::SignIn => ink(th, rgb(88, 96, 102)),
        RowVisual::Standard => ink(th, rgb(51, 58, 64)),
    };
    // (text, its shadow, its opacity, the picture's opacity)
    let (text, shadow, text_op, pic_op) = match (focused, row.enabled) {
        (true, true) => {
            let c = match press {
                Some(p) => at(&[(0.0, th.form_bar), (1.0, th.form_bar_press)], p),
                None => th.form_bar,
            };
            s.fill(bar, c, alpha);
            let shadow_a = if press.is_some() { 0 } else { 22 };
            (th.form_ink_focus, [235, 235, 235, shadow_a], 1.0, press.map_or(1.0, |p| 1.0 - 0.3 * p))
        }
        (true, false) => {
            s.fill(bar, rgb(50, 50, 50), 0.3 * alpha);
            (ink(th, rgb(101, 109, 114)), [235, 235, 235, 150], 1.0, 0.5)
        }
        (false, true) => (rest_ink, [235, 235, 235, if v == RowVisual::SignIn { 150 } else { 255 }], 1.0, 1.0),
        (false, false) => (rest_ink, [255, 255, 255, 255], 0.5, 0.5),
    };
    let shadow = if th.x360 { shadow } else { [0; 4] };
    let a = match v {
        RowVisual::Standard => r(x + 18.0, y - 1.0, 250.0, 28.0),
        RowVisual::SignIn => {
            if let Some(i) = &row.icon {
                s.image(i, r(x + 6.0, y + 2.0, 40.0, 40.0), rgb(255, 255, 255), pic_op * alpha);
            }
            r(x + 53.0, y, 230.0, 26.0)
        }
    };
    s.text(&row.label, a, 12.0, Face::Regular, text, shadow, Al::Start, Al::Center, text_op * alpha);
}

/// The sound a row's Focus segment plays (FocusDisable plays btn_Focus too, in btn_standard_list and btn_SignIn alike).
pub fn row_focus_sound(_enabled: bool) -> &'static str {
    FOCUS
}

pub fn row_press_sound(enabled: bool) -> &'static str {
    if enabled { SELECT } else { INACTIVE_SELECT }
}

// --- legend ----------------------------------------------------------------------------------------------------------------------------

/// The buttons of the HUD legend, at their places in hudbkgnd.xur `Legend`: (button group x, its picture, its letter).
const LEGEND: [(char, f32, &str); 4] = [
    ('A', 0.0, "xam/A-Button.png"),
    ('B', 87.0, "xam/B-Button.png"),
    ('X', 175.0, "xam/X-Button.png"),
    ('Y', 263.0, "xam/Y-Button.png"),
];

/// The legend: `items` are (button letter, caption); a button not named is not shown. `flat`: the Encore theme, whose keys are the
/// Guide's outlined ones (encore.rs badge) in the places of the 360's buttons.
pub fn legend(s: &Surface, at: (f32, f32), items: &[(char, String)], flat: bool, alpha: f32) {
    let slots: Vec<(char, f32, String)> = LEGEND
        .iter()
        .filter_map(|(b, x, _)| items.iter().find(|(c, _)| c == b).map(|(_, t)| (*b, *x, t.clone())))
        .collect();
    draw_legend(s, at, &slots, flat, alpha);
}

/// The legend with the buttons named one after another in the places hudbkgnd.xur gives the first ones (the canvas's Guide pages:
/// A, B, then Y where X would be when there is no X).
pub fn legend_packed(s: &Surface, at: (f32, f32), items: &[(char, String)], flat: bool, alpha: f32) {
    let slots: Vec<(char, f32, String)> = items.iter().zip(LEGEND).map(|((b, t), (_, x, _))| (*b, x, t.clone())).collect();
    draw_legend(s, at, &slots, flat, alpha);
}

fn draw_legend(s: &Surface, at: (f32, f32), slots: &[(char, f32, String)], flat: bool, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    for (b, x, caption) in slots {
        let Some((_, _, pic)) = LEGEND.iter().find(|(c, _, _)| c == b) else {
            continue;
        };
        let (gx, gy) = (at.0 + x, at.1);
        if flat {
            let key = b.to_string();
            crate::encore::badge_k(s, &key, crate::encore::key_ring(&key), gx, gy + 10.0, 0.9, alpha);
        } else {
            s.image(pic, r(gx, gy + 1.0, 18.0, 18.0), rgb(255, 255, 255), alpha);
            glyph_letter(s, *b, gx + 1.0, gy + 2.0, alpha);
        }
        s.text(
            caption,
            r(gx + 24.0, gy, 200.0, 18.0),
            10.0,
            Face::Regular,
            rgb(235, 235, 235),
            [15, 15, 15, 128],
            Al::Start,
            Al::Center,
            alpha,
        );
    }
}

/// A button's letter over its round picture: 8 pt (245,245,245) in a 16 x 16 box, a faint black shadow.
pub fn glyph_letter(s: &Surface, letter: char, x: f32, y: f32, alpha: f32) {
    s.text(
        &letter.to_string(),
        r(x, y, 16.0, 16.0),
        8.0,
        Face::Regular,
        rgb(245, 245, 245),
        [0, 0, 0, 30],
        Al::Center,
        Al::Center,
        alpha,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten units a character: a measure the expectations can be worked out by hand with.
    fn tens(t: &str) -> f32 {
        t.chars().count() as f32 * 10.0
    }

    #[test]
    fn text_wraps_at_spaces_and_no_line_is_wider_than_the_box() {
        let lines = wrap("This code is the only way back in", 120.0, &tens);
        assert_eq!(lines, ["This code is", "the only way", "back in"]);
        assert!(lines.iter().all(|l| tens(l) <= 120.0));
    }

    #[test]
    fn a_recovery_code_breaks_after_its_dashes_and_never_overflows() {
        let code = "FH2R1-ABCDE-FGHIJ-KLMNO-PQRST-UVWXY-Z2345-67ABC-DEFGH-IJKLM-NOP";
        let lines = wrap(code, 190.0, &tens);
        assert_eq!(lines, ["FH2R1-ABCDE-FGHIJ-", "KLMNO-PQRST-UVWXY-", "Z2345-67ABC-DEFGH-", "IJKLM-NOP"]);
        assert_eq!(lines.concat(), code, "nothing lost or added");
        assert!(lines.iter().all(|l| tens(l) <= 190.0));
    }

    #[test]
    fn a_word_wider_than_the_box_is_cut_by_characters() {
        let lines = wrap(r"Saved to C:\Users\someone\Documents\encore-recovery-code.txt", 100.0, &tens);
        assert!(lines.iter().all(|l| tens(l) <= 100.0), "{lines:?}");
        assert_eq!(
            lines.concat().replace(' ', ""),
            r"SavedtoC:\Users\someone\Documents\encore-recovery-code.txt"
        );
    }

    #[test]
    fn line_breaks_in_the_text_are_kept() {
        assert_eq!(wrap("one\n\ntwo", 500.0, &tens), ["one", "", "two"]);
    }

    /// hudbkgnd.xur: ClosedToFull ends at Blade_Center (126,48) 595 x 375 by frame 118, with the scene faded in over 118 -> 122 and
    /// HUD_open.xma at 99; FullToClosed plays HUD_close.xma at 123 and ends closed at 139.
    #[test]
    fn the_blade_opens_to_full_with_the_hud_sound_and_closes_with_the_other() {
        let mut h = Hud::new();
        h.go(Blade::Full);
        assert_eq!(h.sounds, [OPEN]);
        assert_eq!(h.content(), 0.0);
        let (a, op) = h.blade_now().unwrap();
        assert_eq!(op, 0.0);
        assert!(
            (a.w - 386.0 * 0.5).abs() < 1e-3 && (a.h - 235.0 * 0.05).abs() < 1e-3,
            "starts small: {a:?}"
        );
        // 19 frames to frame 118: the blade is full size, the scene still clear
        for _ in 0..19 {
            h.tick(1.0 / 60.0);
        }
        let (a, op) = h.blade_now().unwrap();
        assert!((a.x - 126.0).abs() < 1e-2 && (a.y - 48.0).abs() < 1e-2, "{a:?}");
        assert!((a.w - 595.0).abs() < 1e-2 && (a.h - 375.0).abs() < 1e-2 && op == 1.0);
        assert!(h.content() < 0.05);
        for _ in 0..5 {
            h.tick(1.0 / 60.0);
        }
        assert!(!h.moving() && h.content() == 1.0);
        h.sounds.clear();
        h.go(Blade::Closed);
        assert_eq!(h.sounds, [CLOSE]);
        assert_eq!(h.content(), 0.0, "the scene goes at once");
        for _ in 0..17 {
            h.tick(1.0 / 60.0);
        }
        assert!(h.shut());
        assert!(h.blade_now().is_none());
    }

    /// HalfToFull holds the Half blade for 20 frames, plays HUD_open.xma at frame 55 and grows to Full by 74.
    #[test]
    fn half_to_full_holds_then_grows_and_sounds_at_frame_55() {
        let mut h = Hud::settled(Blade::Half);
        h.go(Blade::Full);
        assert!(h.sounds.is_empty(), "no sound at frame 35");
        for _ in 0..19 {
            h.tick(1.0 / 60.0);
        }
        assert!(h.sounds.is_empty());
        assert_eq!(h.blade_now().unwrap().0, r(231.0, 122.0, 386.0, 235.0), "still Half at frame 54");
        h.tick(1.0 / 60.0);
        assert_eq!(h.sounds, [OPEN]);
        for _ in 0..20 {
            h.tick(1.0 / 60.0);
        }
        assert_eq!(h.blade_now().unwrap().0, r(126.0, 48.0, 595.0, 375.0));
        assert_eq!(h.legend_at(), (155.0, 415.0));
    }

    #[test]
    fn hud_units_map_onto_the_dash_canvas_at_one_and_a_half() {
        assert_eq!(to_hud(426.0 * 1.5, 360.0), (426.0, 240.0));
    }
}

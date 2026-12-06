//! Notifications: Trinculo54's Xbox 360 notification from the in-game Guide (guide/src/achievements.cpp draw_ach_toast_360, ach_toast_seconds; dd0daec
//! "Settings > Notifications, with the Xbox 360's achievement notification"; branch `guide-xbox-one`, FH2MP develop) ported to the dash,
//! with the Guide's toast queue (guide.cpp toast_to: one at a time, the others waiting, four at most, the oldest waiting giving way) and
//! its kinds (guide.h ToastKind: Invite, Info, Saving, Warning), and the sound the Xbox 360 theme plays for every toast (b3e32d1:
//! NotifyPopup).
//!
//! The Guide drew it from xam's notify.xur (the scr_Notification visual, 241 frames at 60 a second, in the 360's 853 x 480 units at 1.5):
//! a ring of four quadrants pops out over a dark disc while a green burst spreads from it, a pill unrolls to its right and overshoots, the
//! player's quadrant lights, two lines of text fade in; while it holds, what is in the ring takes turns (the Guide's emblem where the 360
//! has its logo, then the notification's own picture); then it all goes the way it came. The hold is the timeline's loop (65 to 185) gone
//! round once more: 359 frames, about 6 s. It is centred and stands under the dash's legend (canvas y 640 to 704).
//!
//! Ported as the Guide draws the normal tier; the lines are the notification's title and detail, the picture its icon. **[reconstruction]**
//! A Warning lights the player's quadrant in the Guide's warning red (guide.cpp toast_color: "only a warning is red").

use std::collections::VecDeque;
use std::f32::consts::PI;

use eframe::egui::Pos2;

use crate::art::{Al, Face, Rgba, Surface, r, rgb};
use crate::guideui::{self as ui, alpha};
use crate::theme::Guide;

/// Where a toast stands on the dash's canvas (its top; 64 high). The Guide's own stand at 600 over the game; over the dash that is the
/// row of the legend (A Select, B Back ...), which a notification must not cover, so they stand below it.
const TOAST_Y: f32 = 640.0;

/// guide.h ToastKind.
#[allow(dead_code)] // Invite and Saving come with the launcher's social screens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Invite,
    Info,
    Saving,
    Warning,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub kind: ToastKind,
    pub title: String,
    pub detail: String,
    /// The notification's picture: a Material Icons glyph (guideui I_*).
    pub icon: u32,
}

/// achievements.cpp NK: (frame, how to the next key: 'n' held, 'l' linear, 'e' the timeline's ease, value).
type Nk = (f32, char, f32);

/// achievements.cpp ease360: the timeline's ease with its parameters 0, 100, 50.
fn ease360(t: f32) -> f32 {
    if t <= 0.5 { t / 0.75 } else { (0.75 - (1.0 - t) * (1.0 - t)) / 0.75 }
}

/// achievements.cpp key.
fn key(k: &[Nk], f: f32) -> f32 {
    let mut i = 0;
    while i + 1 < k.len() && k[i + 1].0 <= f {
        i += 1;
    }
    if k[i].1 == 'n' || i + 1 == k.len() || f <= k[i].0 {
        return k[i].2;
    }
    let t = (f - k[i].0) / (k[i + 1].0 - k[i].0);
    k[i].2 + (k[i + 1].2 - k[i].2) * if k[i].1 == 'e' { ease360(t) } else { t }
}

// notify.xur's tracks, as achievements.cpp keeps them
const PILL_SX: [Nk; 7] = [
    (0.0, 'n', 0.1),
    (23.0, 'l', 0.1),
    (27.0, 'l', 0.1),
    (44.0, 'l', 1.194),
    (51.0, 'n', 1.0),
    (228.0, 'l', 1.0),
    (240.0, 'n', 0.076),
];
const PILL_DX: [Nk; 7] = [
    (0.0, 'n', 29.064),
    (23.0, 'l', 29.064),
    (27.0, 'l', 29.074),
    (44.0, 'l', -5.928),
    (51.0, 'n', 0.262),
    (228.0, 'l', 0.287),
    (240.0, 'n', 29.852),
];
const PILL_A: [Nk; 5] = [
    (0.0, 'n', 0.0),
    (23.0, 'l', 0.0),
    (27.0, 'n', 0.95),
    (228.0, 'l', 0.95),
    (240.0, 'n', 0.0),
];
const BACK_S: [Nk; 7] = [
    (0.0, 'e', 0.1),
    (28.0, 'l', 1.45),
    (39.0, 'n', 1.0),
    (196.0, 'l', 1.0),
    (210.0, 'n', 1.4),
    (215.0, 'l', 1.4),
    (233.0, 'n', 0.2),
];
const BACK_A: [Nk; 7] = [
    (0.0, 'e', 0.0),
    (28.0, 'l', 1.0),
    (39.0, 'n', 1.0),
    (196.0, 'l', 1.0),
    (210.0, 'n', 0.682),
    (215.0, 'l', 0.682),
    (233.0, 'n', 0.0),
];
const QUAD_S: [Nk; 7] = [
    (0.0, 'e', 0.154),
    (28.0, 'l', 1.6),
    (39.0, 'n', 1.0),
    (196.0, 'l', 1.0),
    (210.0, 'n', 1.45),
    (215.0, 'l', 1.45),
    (233.0, 'n', 0.2),
];
const QUAD_A: [Nk; 3] = [(0.0, 'e', 0.0), (28.0, 'n', 1.0), (233.0, 'n', 0.0)];
const BURST_S: [Nk; 5] = [
    (0.0, 'n', 0.09),
    (5.0, 'e', 0.09),
    (37.0, 'l', 1.12),
    (43.0, 'l', 0.9),
    (48.0, 'n', 0.718),
];
const BURST_A: [Nk; 8] = [
    (0.0, 'n', 0.0),
    (5.0, 'e', 0.5),
    (37.0, 'l', 1.0),
    (43.0, 'l', 0.3),
    (48.0, 'n', 0.0),
    (186.0, 'l', 0.0),
    (205.0, 'l', 0.5),
    (210.0, 'n', 0.0),
];
const LOGO_S: [Nk; 6] = [
    (0.0, 'n', 0.1),
    (5.0, 'e', 0.1),
    (37.0, 'l', 1.5),
    (43.0, 'n', 0.95),
    (222.0, 'l', 0.95),
    (233.0, 'n', 0.2),
];
const LOGO_A: [Nk; 13] = [
    (0.0, 'n', 0.0),
    (5.0, 'e', 0.5),
    (37.0, 'l', 1.0),
    (43.0, 'n', 1.0),
    (60.0, 'l', 1.0),
    (65.0, 'n', 0.0),
    (125.0, 'l', 0.0),
    (130.0, 'n', 1.0),
    (180.0, 'l', 1.0),
    (185.0, 'n', 0.0),
    (195.0, 'l', 0.0),
    (210.0, 'n', 1.0),
    (233.0, 'n', 0.0),
];
const ICON_A: [Nk; 7] = [
    (0.0, 'n', 0.0),
    (65.0, 'l', 0.0),
    (70.0, 'n', 1.0),
    (120.0, 'l', 1.0),
    (125.0, 'n', 0.0),
    (186.0, 'l', 1.0),
    (192.0, 'n', 0.0),
];
const TEXT_A: [Nk; 5] = [(0.0, 'n', 0.0), (38.0, 'l', 0.0), (44.0, 'n', 1.0), (217.0, 'l', 1.0), (223.0, 'n', 0.0)];

/// achievements.cpp loops360 / frames360 for the normal tier: the hold gone round once more.
const LOOPS: f32 = 1.0;
pub const FRAMES: f32 = 185.0 + 120.0 * LOOPS + 54.0;
/// ach_toast_seconds(Normal, style 1).
pub const SECONDS: f32 = FRAMES / 60.0 + 0.05;
/// guide.cpp toast_to: at most four wait.
const WAITING_MAX: usize = 4;

// the normal tier's colours (achievements.cpp TINT[0]): the lit quadrant, the burst's inner and outer glow, the pill's halo, the first
// line, the emblem's ink
const LIT: Rgba = rgb(165, 232, 55);
const BURST_IN: Rgba = rgb(15, 235, 15);
const BURST_OUT: Rgba = rgb(130, 235, 15);
const HALO: Rgba = rgb(235, 235, 235);
const TITLE: Rgba = rgb(235, 235, 235);
const EMBLEM_INK: Rgba = rgb(40, 130, 20);
/// guide.cpp toast_color for a warning.
const WARNING: Rgba = rgb(0xee, 0x3b, 0x23);

/// guide.cpp draw_toast: the FH2MP Guide's own toast plays 6.3 s.
pub const ENCORE_SECONDS: f32 = 6.3;

#[derive(Default)]
pub struct Toasts {
    waiting: VecDeque<Toast>,
    /// The one showing and when it started (the dash's clock).
    now: Option<(Toast, f64)>,
    pub sounds: Vec<String>,
    /// The Encore theme's colours while it shows (the dash sets it before each tick): its toasts are the FH2MP Guide's own (draw_encore);
    /// None: the 360's.
    pub encore: Option<Guide>,
}

impl Toasts {
    /// guide.cpp toast_to: shown at once, or after the one that shows (four wait at most; the oldest waiting gives way).
    pub fn push(&mut self, kind: ToastKind, title: impl Into<String>, detail: impl Into<String>, icon: u32) {
        let t = Toast {
            kind,
            title: title.into(),
            detail: detail.into(),
            icon,
        };
        if t.title.trim().is_empty() && t.detail.trim().is_empty() {
            return;
        }
        tracing::info!(target: "dash", title = %t.title, detail = %t.detail, "toast.queued");
        if self.waiting.len() >= WAITING_MAX {
            self.waiting.pop_front();
        }
        self.waiting.push_back(t);
    }

    pub fn showing(&self) -> Option<&Toast> {
        self.now.as_ref().map(|n| &n.0)
    }

    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// The clock moves on: the one showing goes after its time (the 360's 359 frames, the Guide's 6.3 s), the next starts with its
    /// sound: the 360's NotifyPopup, or in the Encore theme the Guide's regular achievement sound (guide.cpp toast_sound; the user's
    /// stereo NotifyPopup of 2026-11-18, sound.rs ach_dir). -> whether one shows.
    pub fn tick(&mut self, clock: f64) -> bool {
        let lasts = if self.encore.is_some() { ENCORE_SECONDS } else { SECONDS };
        if self.now.as_ref().is_some_and(|(_, at)| (clock - at) as f32 > lasts) {
            self.now = None;
        }
        if self.now.is_none()
            && let Some(t) = self.waiting.pop_front()
        {
            self.now = Some((t, clock));
            let sound = if self.encore.is_some() { "ach/normal" } else { "xam/NotifyPopup" };
            self.sounds.push(sound.into());
        }
        self.now.is_some()
    }

    pub fn draw(&self, s: &Surface, clock: f64) {
        if let Some((t, at)) = &self.now {
            match &self.encore {
                Some(g) => draw_encore(s, t, (clock - at) as f32, g),
                None => draw_360(s, t, (clock - at) as f32),
            }
        }
    }
}

/// guide.cpp draw_toast, the FH2MP Guide's own toast (Trinculo54's), `t` seconds in, for the Encore theme: a square in the accent (a
/// warning's red) with the notification's icon, and beside it a flat panel in the theme's TOAST (theme.cpp: the panel's colour) with the
/// title in the accent over the detail in white, 17 px, the whole centred at TOAST_Y (canvas). The square zooms in (to 1.08 over 0.3 s,
/// back to 1 by 0.45 s); the panel unfolds from its centre (0.6 to 1.05 s) while the square slides half its width; both go the way they
/// came (5.4 to 6.3 s). The Guide's invite picture, which slides up in the square at 2 s, has no counterpart: the dash's toasts carry an
/// icon only. Both lines are in capitals, as guide.cpp toast_to puts them (before it measures them, so the panel is as wide as the
/// capitals), and the panel stops short of the canvas' edges (PANEL_MAX), which the Guide's few words never reach.
fn draw_encore(s: &Surface, n: &Toast, t: f32, g: &Guide) {
    if !(0.0..=ENCORE_SECONDS).contains(&t) {
        return;
    }
    let (title, detail) = capitals(n);
    let seg = |t0: f32, t1: f32, x1: f32, y1: f32, x2: f32, y2: f32| ui::css_bezier(x1, y1, x2, y2, ((t - t0) / (t1 - t0)).clamp(0.0, 1.0));
    // nZoom: 0 -> 1.08 (0.3 s, cubic-bezier(.2,.8,.3,1.2)) -> 1 (0.45 s, ease-out) ... 5.85 s -> 0 (6.3 s, cubic-bezier(.6,0,.9,.4))
    let (zoom, zop) = if t < 0.3 {
        let e = seg(0.0, 0.3, 0.2, 0.8, 0.3, 1.2);
        (1.08 * e, e.min(1.0))
    } else if t < 0.45 {
        (1.08 - 0.08 * seg(0.3, 0.45, 0.0, 0.0, 0.58, 1.0), 1.0)
    } else if t < 5.85 {
        (1.0, 1.0)
    } else {
        let e = seg(5.85, 6.3, 0.6, 0.0, 0.9, 0.4);
        (1.0 - e, 1.0 - e)
    };
    // nSlide / nUnfold: 0.6 -> 1.05 s open, 5.4 -> 5.85 s close, cubic-bezier(.7,0,.25,1); the panel is as wide as its text plus 22 / 12
    const PX: f32 = 17.0;
    let pt = PX * 0.75;
    let (title, detail) = (
        cut(s, &title, pt, Face::Bold, PANEL_MAX - 34.0),
        cut(s, &detail, pt, Face::Regular, PANEL_MAX - 34.0),
    );
    let tw = s.measure(&title, pt, Face::Bold).max(s.measure(&detail, pt, Face::Regular));
    let pw = tw.ceil() + 22.0 + 12.0;
    let unfold = if t < 5.4 {
        seg(0.6, 1.05, 0.7, 0.0, 0.25, 1.0)
    } else {
        1.0 - seg(5.4, 5.85, 0.7, 0.0, 0.25, 1.0)
    };
    let shift = pw * 0.5 * (1.0 - unfold);
    let (bx, by) = (640.0 - (64.0 + pw) * 0.5, TOAST_Y);
    let kc = if n.kind == ToastKind::Warning { WARNING } else { g.accent };
    if unfold > 0.001 {
        let panel = r(bx + 64.0 + shift, by, pw - 2.0 * shift, 64.0);
        s.fill(panel, g.n.panel, 1.0);
        let c = s.clipped(panel);
        let line = |text: &str, cy: f32, face: Face, col: Rgba| {
            c.text(text, r(bx + 64.0 + 22.0, cy, pw, 0.0), pt, face, col, [0; 4], Al::Start, Al::Center, 1.0);
        };
        if detail.is_empty() {
            line(&title, by + 32.0, Face::Bold, kc);
        } else {
            // two 22-unit lines centred in the 64-unit panel: their line boxes are centred on by + 21 and by + 43
            line(&title, by + 21.0, Face::Bold, kc);
            line(&detail, by + 43.0, Face::Regular, rgb(255, 255, 255));
        }
    }
    // the square: slides with the panel, zooms in and out
    let side = 64.0 * zoom;
    if side > 0.5 {
        let (cx, cy) = (bx + 32.0 + shift, by + 32.0);
        s.fill(r(cx - side / 2.0, cy - side / 2.0, side, side), kc, zop);
        ui::icon_mid(s, 46.0 * zoom, cx, cy, alpha(rgb(255, 255, 255), zop), n.icon);
    }
}

/// The widest a toast gets on the 1280-wide canvas, its square included: 40 of canvas each side. The Guide has no limit (its own toasts
/// are a few words); a warning from Play can be a sentence, which is cut with "..." (its whole text is in the log).
const PANEL_MAX: f32 = 1280.0 - 2.0 * 40.0 - 64.0;

/// guide.cpp toast_to: the title and the detail in capitals (toupper in the C locale: the ASCII letters only).
fn capitals(n: &Toast) -> (String, String) {
    (n.title.to_ascii_uppercase(), n.detail.to_ascii_uppercase())
}

/// `text` as it is when it fits `max` units across in `face` at `pt`, else its longest start that fits with "..." after it.
fn cut(s: &Surface, text: &str, pt: f32, face: Face, max: f32) -> String {
    if s.measure(text, pt, face) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let with = |n: usize| format!("{}...", chars[..n].iter().collect::<String>().trim_end());
    // the most characters that still fit, found by halving
    let (mut fit, mut over) = (0, chars.len());
    while fit + 1 < over {
        let mid = (fit + over) / 2;
        if s.measure(&with(mid), pt, face) <= max {
            fit = mid;
        } else {
            over = mid;
        }
    }
    with(fit)
}

/// achievements.cpp emblem (turn 0): a white disc with the mark cut out of it in the ink.
fn emblem(s: &Surface, c: Pos2, d: f32, ink: Rgba, op: f32, glyph: u32) {
    if d < 1.0 || op <= 0.004 {
        return;
    }
    ui::circle_filled(s, c, d / 2.0, alpha(rgb(255, 255, 255), op));
    ui::icon_mid(s, d * 0.64, c.x, c.y, alpha(ink, op), glyph);
}

/// achievements.cpp draw_ach_toast_360, the normal tier, `t` seconds in.
fn draw_360(s: &Surface, n: &Toast, t: f32) {
    let big_f = t * 60.0;
    let out_from = 185.0 + 120.0 * LOOPS;
    let f = if big_f <= 185.0 {
        big_f
    } else if big_f < out_from {
        65.0 + (big_f - 185.0) % 120.0
    } else {
        (186.0 + (big_f - out_from)).min(240.0)
    };
    let lit_col = if n.kind == ToastKind::Warning { WARNING } else { LIT };

    // the 360's units on the canvas: centred, standing where the dash's toasts do (TOAST_Y, 64 high)
    let (cx0, cy0, u) = (229.7f32, 374.8f32, 1.5f32);
    let p = |x: f32, y: f32| Pos2::new(x * 1.5, TOAST_Y + 32.0 + (y - cy0) * 1.5);
    let oc = p(cx0, cy0);

    // the pill: a half circle round the ring at its left, 12-unit corners at its right end, which the timeline moves
    let pa = key(&PILL_A, f);
    let half = 22.35f32;
    let xr = 196.667 + (645.7 - 196.667) * key(&PILL_SX, f) + key(&PILL_DX, f);
    let pill = |d: f32| {
        let r = half - d;
        let rc = (12.0f32.min((xr - cx0) * 0.5) - d).max(1.0);
        let mut pts = Vec::new();
        ui::arc(oc, r * u, PI * 0.5, PI * 1.5, 24, &mut pts);
        ui::arc(p(xr - d - rc, cy0 - r + rc), rc * u, -PI * 0.5, 0.0, 8, &mut pts);
        ui::arc(p(xr - d - rc, cy0 + r - rc), rc * u, 0.0, PI * 0.5, 8, &mut pts);
        pts
    };
    if pa > 0.004 && xr > cx0 + 4.0 {
        // the halo: the figure's light edge
        for (w, share) in [(9.0, 20.0), (5.0, 30.0)] {
            ui::path(s, &pill(0.0), None, Some((w * u, alpha(HALO, pa * share / 255.0))));
        }
        ui::path(s, &pill(0.0), Some(alpha(rgb(44, 44, 44), pa)), None);
        ui::path(s, &pill(1.2), Some(alpha(rgb(52, 52, 52), pa)), None);
        ui::path(s, &pill(2.6), Some(alpha(rgb(60, 60, 60), pa)), None);
        ui::path(s, &pill(-0.4), None, Some((1.1 * u, alpha(HALO, pa * 0.47))));
    }

    // the dark disc under the ring: 15,15,15 out to 18.4 units, gone by 21
    let (bs, ba) = (key(&BACK_S, f), key(&BACK_A, f));
    if ba > 0.004 {
        let dark = rgb(15, 15, 15);
        ui::circle_filled(s, oc, 18.4 * bs * u, alpha(dark, ba));
        ui::circle(s, oc, 19.3 * bs * u, alpha(dark, ba * 0.6), 1.8 * bs * u);
        ui::circle(s, oc, 20.5 * bs * u, alpha(dark, ba * 0.25), 1.4 * bs * u);
    }

    // the ring: four quadrants, lighter at the top left than at the bottom right; the player's (top left) lit from frame 44 to 192
    let (rs, ra) = (key(&QUAD_S, f), key(&QUAD_A, f));
    if ra > 0.004 {
        const GREY: [u8; 4] = [134, 114, 96, 114];
        let gap = 0.169f32;
        let lit = (44.0..192.0).contains(&f).then_some(0);
        for (q, g) in GREY.iter().enumerate() {
            let a0 = PI + q as f32 * PI * 0.5 + gap;
            let a1 = PI + (q + 1) as f32 * PI * 0.5 - gap;
            let col = if lit == Some(q) {
                alpha(lit_col, ra)
            } else {
                alpha(rgb(*g, *g, *g), ra)
            };
            ui::arc_stroke(s, oc, 15.7 * rs * u, a0, a1, 12, 4.2 * rs * u, col);
        }
    }

    // the burst: a dark middle inside a glow that spreads and thins
    let (sc, op) = (key(&BURST_S, f), key(&BURST_A, f));
    if op > 0.004 {
        ui::circle_filled(s, oc, 14.0 * sc * u, alpha(rgb(15, 15, 15), op));
        ui::circle(s, oc, 16.6 * sc * u, alpha(BURST_IN, op * 150.0 / 255.0), 2.6 * sc * u);
        ui::circle(s, oc, 18.7 * sc * u, alpha(BURST_OUT, op * 100.0 / 255.0), 2.4 * sc * u);
        ui::circle(s, oc, 20.4 * sc * u, alpha(BURST_IN, op * 45.0 / 255.0), 1.8 * sc * u);
    }

    // in the ring, in turns: the Guide's emblem where the 360 has its logo; then the notification's own picture
    let (ls, la, ia) = (key(&LOGO_S, f), key(&LOGO_A, f), key(&ICON_A, f));
    if la > 0.004 {
        emblem(s, oc, 28.5 * ls * u, EMBLEM_INK, la, ui::I_TROPHY);
    }
    if ia > 0.004 {
        ui::icon_mid(s, 22.0 * u, oc.x, oc.y, alpha(rgb(235, 235, 235), ia), n.icon);
    }

    // the words: the 360's two lines, 14.7 high in 235 from x 255.7
    let ta = key(&TEXT_A, f);
    if ta > 0.004 {
        let (l1, l2) = (p(255.667, 366.1), p(255.667, 383.9));
        if n.detail.is_empty() {
            // one line: centred on the pill, as the Guide's toast puts a title without detail
            let m = p(255.667, cy0);
            ui::text_fit(s, 14.667 * u, m.x, m.y, 373.0 * u, alpha(TITLE, ta), &n.title);
        } else {
            ui::text_fit(s, 14.667 * u, l1.x, l1.y, 373.0 * u, alpha(TITLE, ta), &n.title);
            ui::text_fit(s, 14.667 * u, l2.x, l2.y, 373.0 * u, alpha(rgb(235, 235, 235), ta), &n.detail);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_at_a_time_with_notifypopup_and_four_waiting_at_most() {
        let mut t = Toasts::default();
        for i in 0..6 {
            t.push(ToastKind::Info, format!("T{i}"), "", ui::I_SETTINGS);
        }
        assert_eq!(t.waiting(), 4, "the oldest waiting gave way");
        assert!(t.tick(100.0));
        assert_eq!(t.showing().unwrap().title, "T2");
        assert_eq!(t.sounds, ["xam/NotifyPopup"]);
        assert!(t.tick(100.0 + SECONDS as f64 - 0.01));
        assert_eq!(t.showing().unwrap().title, "T2");
        t.tick(100.0 + SECONDS as f64 + 0.01);
        assert_eq!(t.showing().unwrap().title, "T3");
        assert_eq!(t.sounds.len(), 2);
        t.push(ToastKind::Info, "", " ", ui::I_SETTINGS);
        assert_eq!(t.waiting(), 2, "an empty one is not queued");
    }

    /// guide.cpp draw_toast and toast_sound: in the Encore theme a toast plays the Guide's 6.3 s with the regular achievement sound.
    #[test]
    fn the_encore_theme_plays_the_guides_toast_with_the_regular_achievement_sound() {
        let mut t = Toasts {
            encore: Some(Guide::of("encore")),
            ..Toasts::default()
        };
        t.push(ToastKind::Info, "A", "", ui::I_SETTINGS);
        t.push(ToastKind::Warning, "B", "b", ui::I_SETTINGS);
        assert!(t.tick(10.0));
        assert_eq!(t.sounds, ["ach/normal"]);
        assert!(t.tick(10.0 + 6.29));
        assert_eq!(t.showing().unwrap().title, "A", "the Guide's toast is still on at 6.29 s");
        t.tick(10.0 + 6.31);
        assert_eq!(t.showing().unwrap().title, "B");
        // back in the 360 theme, its own sound
        t.encore = None;
        t.tick(10.0 + 6.31 + SECONDS as f64 + 0.01);
        t.push(ToastKind::Info, "C", "", ui::I_SETTINGS);
        t.tick(30.0);
        assert_eq!(t.sounds, ["ach/normal", "ach/normal", "xam/NotifyPopup"]);
    }

    /// The words a toast draws in `t` at `clock`, in the order they were drawn, through a headless egui frame.
    fn drawn_words(t: &Toasts, clock: f64) -> Vec<String> {
        use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
        use eframe::egui::{FontData, FontFamily, Pos2, RawInput, Shape};
        let ctx = eframe::egui::Context::default();
        // the icons' family, which the dash registers (dash.rs add_fonts) and the notification's picture is drawn in
        ctx.add_font(FontInsert::new(
            ui::ICONS,
            FontData::from_static(include_bytes!("../../../guide/third_party/material-icons/MaterialIcons-Regular.ttf")),
            vec![InsertFontFamily {
                family: FontFamily::Name(ui::ICONS.into()),
                priority: FontPriority::Highest,
            }],
        ));
        let art = crate::art::Art::new(None, false);
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let s = Surface {
                p: ui.painter().clone(),
                origin: Pos2::ZERO,
                s: 1.0,
                art: &art,
                ctx: ctx.clone(),
            };
            t.draw(&s, clock);
        });
        // egui panics when a frame's texture changes are dropped unapplied; nothing paints them here
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|c| match &c.shape {
                Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            // the pictures are glyphs of the icon font (the private use area), not words
            .filter(|w| !w.chars().all(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)))
            .collect()
    }

    /// The user (2026-12-01): the dash's toasts were "not even to spec, it looks different compared to what's popping up in guide/game".
    /// guide.cpp toast_to puts the title and the detail in capitals (toupper) before it draws them; the dash drew them as given
    /// ("Forza Horizon 2" over "Installed the Guide"). Only the ASCII letters change, as toupper does in the C locale.
    #[test]
    fn the_encore_toast_has_both_lines_in_capitals_as_the_guides_has() {
        let n = Toast {
            kind: ToastKind::Info,
            title: "Forza Horizon 2".into(),
            detail: "FH2MP 1.4.1 could not be installed: the game starts without it".into(),
            icon: ui::I_SETTINGS,
        };
        assert_eq!(
            capitals(&n),
            (
                "FORZA HORIZON 2".to_string(),
                "FH2MP 1.4.1 COULD NOT BE INSTALLED: THE GAME STARTS WITHOUT IT".to_string()
            )
        );
        let accented = Toast {
            title: "Caf\u{e9} \u{e0}".into(),
            ..n
        };
        assert_eq!(
            capitals(&accented).0,
            "CAF\u{e9} \u{e0}",
            "toupper in the C locale leaves the rest as it is"
        );
        // and drawn so, in the Encore theme (the 360 theme's notification keeps the words as given: the 360 draws its own)
        let mut t = Toasts {
            encore: Some(Guide::of("encore")),
            ..Toasts::default()
        };
        t.push(ToastKind::Warning, "Forza Horizon 2", "the Guide was not updated", ui::I_SETTINGS);
        assert!(t.tick(10.0));
        assert_eq!(drawn_words(&t, 12.0), ["FORZA HORIZON 2", "THE GUIDE WAS NOT UPDATED"]);
        let mut t360 = Toasts::default();
        t360.push(ToastKind::Warning, "Forza Horizon 2", "the Guide was not updated", ui::I_SETTINGS);
        assert!(t360.tick(10.0));
        assert_eq!(drawn_words(&t360, 12.0), ["Forza Horizon 2", "the Guide was not updated"]);
    }

    /// A warning from Play can be a sentence of a hundred words; the Guide's toast is as wide as its words with no limit, which would
    /// run off the canvas. The panel stops at PANEL_MAX and the words end in "...".
    #[test]
    fn a_toast_wider_than_the_canvas_is_cut_with_dots() {
        use eframe::egui::{Pos2, RawInput};
        let ctx = eframe::egui::Context::default();
        let art = crate::art::Art::new(None, false);
        let long = "Extra Options found two mod lists and loads no mods until one goes. Move the mod folders into mods\\Forza Horizon 2, then delete mods\\loadorder.txt. ".repeat(3);
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let s = Surface {
                p: ui.painter().clone(),
                origin: Pos2::ZERO,
                s: 1.0,
                art: &art,
                ctx: ctx.clone(),
            };
            let pt = 17.0 * 0.75;
            assert!(
                s.measure(&long, pt, Face::Regular) > PANEL_MAX,
                "the sentence is wider than the canvas allows"
            );
            let cut = cut(&s, &long, pt, Face::Regular, PANEL_MAX - 34.0);
            assert!(cut.ends_with("..."), "{cut}");
            assert!(
                s.measure(&cut, pt, Face::Regular) <= PANEL_MAX - 34.0,
                "{cut} is {}",
                s.measure(&cut, pt, Face::Regular)
            );
            assert!(
                long.starts_with(cut.trim_end_matches("...").trim_end()),
                "it is the start of the sentence"
            );
            assert_eq!(
                super::cut(&s, "Short", pt, Face::Regular, PANEL_MAX - 34.0),
                "Short",
                "a short one is as it is"
            );
        });
        out.textures_delta.clear();
    }

    /// achievements.cpp: 185 + 120 + 54 frames (the hold gone round once more), about six seconds.
    #[test]
    fn the_360_notification_lasts_359_frames() {
        assert_eq!(FRAMES, 359.0);
        assert!((SECONDS - 6.0333).abs() < 1e-3);
        assert_eq!(key(&TEXT_A, 100.0), 1.0);
        assert_eq!(key(&TEXT_A, 230.0), 0.0);
        assert_eq!(key(&ICON_A, 90.0), 1.0);
        assert_eq!(key(&LOGO_A, 90.0), 0.0);
        assert!((key(&PILL_SX, 44.0) - 1.194).abs() < 1e-6);
        assert_eq!(key(&PILL_SX, 100.0), 1.0);
    }
}

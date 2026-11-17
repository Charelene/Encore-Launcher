//! What the Game Details and My Games boards (Encore's canvas, GameDetails / MyGames) draw around their own content: the page text in
//! #ebebeb with its shadow, the gamertag and gamer picture, the pivot names along the top, the cover box, soft shadows, wrapped text,
//! dates. Numbers are the boards' (CSS pixels = design units; font sizes in px are divided by 4/3 into points).

use eframe::egui;

use crate::art::{Al, Face, R, Rgba, Surface, colour, r, rgb};

/// The boards' page text, in both themes (the artboard's `color:#ebebeb`).
pub const INK: Rgba = rgb(235, 235, 235);
pub const WHITE: Rgba = rgb(255, 255, 255);
/// `text-shadow: 1px 1px 1px rgba(15,15,15,0.5)`.
pub const SHADOW: Rgba = [15, 15, 15, 127];
/// A row's wash: `rgba(255,255,255,0.12)` resting, `0.26` focused (GameDetails ROW / ROW_F).
pub const WASH: f32 = 0.12;
pub const WASH_FOCUS: f32 = 0.26;

/// The boards' gamertag (left 900, top 30, 247 wide, right-aligned, 24 px on a 40 px line) and gamer picture (1158, 37, 33 x 33); the same
/// places the hub uses.
const GAMERTAG: R = r(900.0, 30.0, 247.2, 40.0);
const GAMERTAG_PT: f32 = 18.0;
const GAMERPIC: R = r(1158.1, 37.5, 32.6, 32.6);

pub fn gamer(s: &Surface, gamertag: &str, gamerpic: u32, alpha: f32) {
    s.text(gamertag, GAMERTAG, GAMERTAG_PT, Face::Regular, INK, [0; 4], Al::End, Al::Center, alpha);
    s.image(&crate::art::player_picture(gamerpic), GAMERPIC, WHITE, alpha);
}

/// The pivot names (GameDetails `tablist`: left 155, 44 apart, 32 px, the current one at full opacity and the others at half). Drawn as
/// the hub draws its own page selector (the same control): the current name in the regular face with its shadow, the others in the light
/// face, on the hub's line (top 97, 84 high, measured on the console; the board's 56-unit line would put the names 14 units higher than the
/// hub's). -> each name's box, for the pointer.
pub fn twist(s: &Surface, names: &[String], current: usize, alpha: f32) -> Vec<R> {
    const X: f32 = 155.0;
    const Y: f32 = 97.0;
    const H: f32 = 84.0;
    const PT: f32 = 24.0;
    const GAP: f32 = 44.0;
    let mut x = X;
    let mut out = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let w = s.measure(name, PT, Face::Light);
        let b = r(x, Y, 600.0, H);
        if i == current {
            s.text(name, b, PT, Face::Regular, INK, [15, 15, 15, 127], Al::Start, Al::Center, alpha);
        } else {
            s.text(name, b, PT, Face::Light, INK, [15, 15, 15, 127], Al::Start, Al::Center, alpha * 0.5);
        }
        out.push(r(x, Y, w, H));
        x += w + GAP;
    }
    out
}

/// A soft shadow round `a` (CSS `box-shadow: 0 0 <blur>px rgba(0,0,0,<alpha>)`): a gaussian of half the blur radius, as a browser draws
/// it, the same blurred box the tiles' shadows are (Surface::blurred).
pub fn soft_shadow(s: &Surface, a: R, blur: f32, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    s.blurred(a, blur / 2.0, rgb(0, 0, 0), &|c| c * alpha);
}

/// The cover's box where a game's cover art would be (the boards' `background:#181c22; border:1px solid #464e5a`); the art itself is
/// never shipped, so the box is all there is.
pub fn cover(s: &Surface, a: R, art: &str, alpha: f32) {
    s.fill(a, rgb(0x46, 0x4e, 0x5a), alpha);
    let inner = r(a.x + 1.0, a.y + 1.0, a.w - 2.0, a.h - 2.0);
    s.fill(inner, rgb(0x18, 0x1c, 0x22), alpha);
    s.photo(art, inner, alpha);
}

/// Text wrapped to `w` from (x, y), with the boards' shadow. -> its height in units.
#[allow(clippy::too_many_arguments)]
pub fn wrapped(s: &Surface, text: &str, x: f32, y: f32, w: f32, pt: f32, c: Rgba, alpha: f32) -> f32 {
    if text.is_empty() || alpha <= 0.0 {
        return 0.0;
    }
    let font = s.font(pt, Face::Regular);
    let shadow = s.p.layout(text.to_string(), font.clone(), colour(SHADOW, alpha), w * s.s);
    let g = s.p.layout(text.to_string(), font, colour(c, alpha), w * s.s);
    let h = g.size().y / s.s;
    s.p.galley(s.pos(x + 1.0, y + 1.0), shadow, egui::Color32::TRANSPARENT);
    s.p.galley(s.pos(x, y), g, egui::Color32::TRANSPARENT);
    h
}

/// `text` cut to fit `w` units with an ellipsis.
pub fn fit(s: &Surface, text: &str, w: f32, pt: f32, face: Face) -> String {
    if s.measure(text, pt, face) <= w {
        return text.to_string();
    }
    // the longest start that fits with the ellipsis, found by halving (a notice is hundreds of characters)
    let chars: Vec<char> = text.chars().collect();
    let cut = |n: usize| format!("{}…", chars[..n].iter().collect::<String>().trim_end());
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if s.measure(&cut(mid), pt, face) <= w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 { String::new() } else { cut(lo) }
}

/// A day as the launcher writes it (local time).
pub fn day(t: std::time::SystemTime) -> String {
    let d: chrono::DateTime<chrono::Local> = t.into();
    d.format("%Y-%m-%d").to_string()
}

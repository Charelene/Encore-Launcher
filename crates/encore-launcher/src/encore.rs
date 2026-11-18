//! The Encore theme's drawing: the FH2MP Guide's own flat look (its canvas "FH2MP Guide", guide/src/theme.cpp's colours), as canvas
//! boards 14-18 of "360 Style Launcher" lay the dash's screens out in it: the page frame (its title, the gamer picture, the clock),
//! flat rows under the accent's bar, the round pad keys and the legend under the page.
//!
//! Every size is the boards' (CSS pixels on the 1280 x 720 canvas, which is the dash's design surface); the colours are the Guide's of the
//! player's Color and Type (theme.rs Guide). The boards' gamer picture is a lettered square; here it is the player's picture.

use eframe::egui::{self, Stroke, StrokeKind};

use crate::art::{Al, Face, R, Rgba, Surface, colour, r, rgb};
use crate::guideui as gui;
use crate::theme::Guide;

const fn hex(v: u32) -> Rgba {
    rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The boards' pad keys: A, B, X, Y rings (the FH2MP Guide's KEY colours).
pub const KEY_A: Rgba = hex(0x5fd11c);
pub const KEY_B: Rgba = hex(0xff4a4f);
pub const KEY_X: Rgba = hex(0x3c8cff);
pub const KEY_Y: Rgba = hex(0xffb41f);
/// Text of a row with nothing behind it yet (board 14's greyed rows).
pub const DISABLED: Rgba = hex(0x7a7c82);
pub const WHITE: Rgba = rgb(255, 255, 255);

/// The page frame of boards 15-18 (the Guide's own: 862 wide from x 205, its header 55 high from y 41).
pub const FRAME: R = r(205.0, 41.0, 862.0, 55.0);
/// Board 14's wider frame for the blades (960 from x 160).
pub const HUB_FRAME: R = r(160.0, 41.0, 960.0, 55.0);

/// The ring colour of a pad key by its name ("A", "Legend_A.png").
pub fn key_ring(key: &str) -> Rgba {
    match key.trim_start_matches("Legend_").chars().next() {
        Some('A') => KEY_A,
        Some('B') => KEY_B,
        Some('X') => KEY_X,
        Some('Y') => KEY_Y,
        _ => WHITE,
    }
}

/// A line of text in the Guide's face, `px` high, its line box centred on `cy`, from `x` (Al::End: ending at `x`), cut with "..." to
/// `max_w`. -> its width.
#[allow(clippy::too_many_arguments)]
pub fn text(s: &Surface, px: f32, x: f32, cy: f32, max_w: f32, h: Al, c: Rgba, t: &str, op: f32) -> f32 {
    let w = gui::measure(s, t, px).min(max_w);
    let left = match h {
        Al::Start => x,
        Al::Center => x - w / 2.0,
        Al::End => x - w,
    };
    gui::text_fit(s, px, left, cy, max_w, gui::alpha(c, op), t);
    w
}

/// Text set on its side, reading downwards (CSS `writing-mode: vertical-rl`), centred across on `cx`, starting `top`.
pub fn vertical(s: &Surface, px: f32, cx: f32, top: f32, c: Rgba, t: &str, op: f32) {
    let col = gui::alpha(c, op);
    let g = s.p.layout_no_wrap(t.to_string(), gui::font(s, "regular", px), col);
    let h = g.size().y / s.s;
    // turned a quarter clockwise about its top-left corner: the line's top faces right, so that corner sits at the right of the column
    let at = s.pos(cx + h / 2.0, top);
    s.p.add(egui::epaint::TextShape::new(at, g, col).with_angle(std::f32::consts::FRAC_PI_2));
}

/// A rectangle's outline `w` thick inside its edge, corners rounded by `round`.
fn ring(s: &Surface, a: R, w: f32, round: f32, c: Rgba, op: f32) {
    let inner = r(a.x + w / 2.0, a.y + w / 2.0, a.w - w, a.h - w);
    s.p.rect_stroke(
        s.rect(inner),
        (round - w / 2.0).max(0.0) * s.s,
        Stroke::new(w * s.s, colour(c, op)),
        StrokeKind::Middle,
    );
}

/// ui.h badge as the boards draw it (as keyboard.rs badge ports it from Trinculo54's Guide code), centred on the line `cy` from `x`:
/// a key 20 across (A, B, X, Y) or a box 34 x 22 rounded 6 (LB, RB), black with a 2-unit ring in `ring` and its letters in it (12 px, 11
/// for a shoulder), bold. -> its width.
pub fn badge(s: &Surface, key: &str, ring_c: Rgba, x: f32, cy: f32, op: f32) -> f32 {
    let wide = key.chars().count() > 1;
    let (w, h, round) = if wide { (34.0, 22.0, 6.0) } else { (20.0, 20.0, 10.0) };
    let a = r(x, cy - h / 2.0, w, h);
    s.p.rect_filled(s.rect(a), round * s.s, colour(rgb(0, 0, 0), op));
    ring(s, a, 2.0, round, ring_c, op);
    let px = if wide { 11.0 } else { 12.0 };
    s.text(key, a, px * 0.75, Face::Bold, ring_c, [0; 4], Al::Center, Al::Center, op);
    w
}

/// The legend under a page (boards 14-18): each key and its word 7 apart, 19 px, entries 22 apart; "LB RB" is the two shoulders 8 apart
/// sharing one word. `items`: (key or "Legend_A.png", word). Starts at `x` on the line `cy`.
pub fn legend(s: &Surface, g: &Guide, items: &[(&str, String)], x: f32, cy: f32, op: f32) {
    let mut x = x;
    for (key, word) in items {
        let key = key.trim_start_matches("Legend_").trim_start_matches("ico_32x_").trim_end_matches(".png");
        if key == "LBRB" {
            x += badge(s, "LB", g.n.muted3, x, cy, op) + 8.0;
            x += badge(s, "RB", g.n.muted3, x, cy, op);
        } else {
            let ring = if key.chars().count() > 1 { g.n.muted3 } else { key_ring(key) };
            x += badge(s, key, ring, x, cy, op);
        }
        // a key without a word shares the next one's (LB RB Switch), 8 after it
        if word.is_empty() {
            x += 8.0;
            continue;
        }
        x += 7.0;
        x += text(s, 19.0, x, cy, 400.0, Al::Start, WHITE, word, op) + 22.0;
    }
}

/// A page frame's header (boards 14-18): the title 27 in, 22 px on the line 20 down; the player's picture 48 square at `pic_x` from the
/// frame's left; the clock 22 px ending 30 from its right.
pub fn header(s: &Surface, frame: R, title: &str, pic_x: f32, picture: &str, op: f32) {
    let cy = frame.y + 20.0 + 11.0;
    text(s, 22.0, frame.x + 27.0, cy, pic_x - 40.0, Al::Start, WHITE, title, op);
    s.image(picture, r(frame.x + pic_x, frame.y, 48.0, 48.0), WHITE, op);
    let clock = chrono::Local::now().format("%-I:%M %p").to_string();
    text(s, 22.0, frame.x + frame.w - 30.0, cy, 200.0, Al::End, WHITE, &clock, op);
    // the clock turns over on the minute
    s.ctx.request_repaint_after(std::time::Duration::from_secs(1));
}

/// What sits at a row's left: nothing (board 14), a Material Icons glyph, or a picture (a 360 pack icon tinted with the row's text, or a
/// gamer picture as it is).
pub enum Lead<'a> {
    None,
    Glyph(u32),
    Picture(&'a str, bool),
}

/// What a row shows: its words, the count or value on its right, its picture on the left, its icon on the right (Material Icons; a
/// chevron where it opens a list) and whether it does anything yet.
pub struct Row<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub lead: Lead<'a>,
    pub trail: Option<u32>,
    /// The right icon's colour at rest (None: MUTED, as a chevron); focused it is INK.
    pub trail_c: Option<Rgba>,
    pub enabled: bool,
}

/// A list's row sizes: its text, its left picture's box and its right icon's box (both glyphs fill their box).
pub struct Sizes {
    pub label: f32,
    pub lead: f32,
    pub trail: f32,
    /// The right icon's size in its box, the value's size, and the space between the row's parts.
    pub icon: f32,
    pub value: f32,
    pub gap: f32,
}

/// Board 14's blade rows: 26 px words, a 32 icon on the right.
pub const BLADE: Sizes = Sizes {
    label: 26.0,
    lead: 0.0,
    trail: 32.0,
    icon: 32.0,
    value: 20.0,
    gap: 16.0,
};
/// Board 17's settings rows: a 28 picture in a 30 box on the left, 23 px words, a 26 chevron on the right (its box kept on every row, so
/// the values line up).
pub const LIST: Sizes = Sizes {
    label: 23.0,
    lead: 30.0,
    trail: 26.0,
    icon: 26.0,
    value: 20.0,
    gap: 16.0,
};

/// One flat row of a blade or list `a` (boards 14, 16-18), laid out as their flex rows: 30 in, then the left picture, the words, the value
/// (MUTED) and the right icon, `z.gap` apart, 22 from the right; a 1-unit rule along its bottom in LINE. `lit`: the accent's bar is
/// on it (its text in INK, its rule in DARK; the bar itself is drawn by the list).
#[allow(clippy::too_many_arguments)]
pub fn row(s: &Surface, g: &Guide, a: R, z: &Sizes, it: &Row, lit: bool, op: f32) {
    s.fill(r(a.x, a.y + a.h - 1.0, a.w, 1.0), if lit { g.dark } else { g.n.line }, op);
    let fg = if lit {
        g.ink
    } else if it.enabled {
        WHITE
    } else {
        DISABLED
    };
    let meta = if lit { g.ink } else { g.n.muted };
    let cy = a.y + (a.h - 1.0) / 2.0;
    let mut left = a.x + 30.0;
    if z.lead > 0.0 {
        let px = z.lead - 2.0;
        match it.lead {
            Lead::None => {}
            Lead::Glyph(icon) => gui::icon_mid(s, px, left + z.lead / 2.0, cy, gui::alpha(fg, op), icon),
            Lead::Picture(name, tint) => {
                let c = if tint { fg } else { WHITE };
                s.image(
                    name,
                    r(left + 1.0, cy - px / 2.0, px, px),
                    c,
                    if it.enabled || !tint { op } else { op * 0.6 },
                );
            }
        }
        left += z.lead + z.gap;
    }
    let mut right = a.x + a.w - 22.0;
    if z.trail > 0.0 {
        if let Some(icon) = it.trail {
            gui::icon_mid(
                s,
                z.icon,
                right - z.trail / 2.0,
                cy,
                gui::alpha(if lit { g.ink } else { it.trail_c.unwrap_or(meta) }, op),
                icon,
            );
        }
        right -= z.trail + z.gap;
    }
    let vw = if it.value.is_empty() {
        0.0
    } else {
        text(s, z.value, right, cy, a.w * 0.4, Al::End, meta, it.value, op) + z.gap
    };
    text(s, z.label, left, cy, (right - vw - left).max(0.0), Al::Start, fg, it.label, op);
}

/// The accent's bar under a list's focused row (`a`: that row), with its 1-unit bottom edge in DARK.
pub fn bar(s: &Surface, g: &Guide, a: R, op: f32) {
    s.fill(a, g.accent, op);
    s.fill(r(a.x, a.y + a.h - 1.0, a.w, 1.0), g.dark, op);
}

/// Text wrapped to `w` from (x, y), `px` high and a third of that apart, cut to `max` lines with "..." on the last. -> the lines drawn.
#[allow(clippy::too_many_arguments)]
pub fn para(s: &Surface, px: f32, x: f32, y: f32, w: f32, max: usize, c: Rgba, t: &str, op: f32) -> usize {
    let lines = gui::wrap_lines(s, t, px, w);
    let step = px * 4.0 / 3.0;
    for (i, l) in lines.iter().take(max).enumerate() {
        let last = i + 1 == max && lines.len() > max;
        let l = if last { format!("{l}...") } else { l.clone() };
        text(s, px, x, y + step * (i as f32 + 0.5), w, Al::Start, c, &l, op);
    }
    lines.len().min(max)
}

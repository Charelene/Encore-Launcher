//! The in-game Guide's drawing helpers (Trinculo54's) (guide/src/ui.h and guide.cpp of branch `guide-xbox-one`, FH2MP develop), as the dash needs them for
//! the Guide's message box and the Guide's Xbox 360 notification: the Xbox 360 theme's colours (theme.cpp XBOX360 and theme_apply), the
//! 360's 853 x 480 units at 1.5 on the 1280 x 720 canvas (ux, uy, uu, View), the canvas' easing (css_bezier, ease_guide), CSS-like text
//! (text_fit, wrapped, row_text), the pad's key discs (badge with KEY_DISCS) and the legend (hint_bar), and the Material Icons glyphs the
//! Guide draws its icons with (icon_mid). The Guide's canvas is the dash's design surface: the same 1280 x 720 units.

use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Shape, Stroke, Vec2};

use crate::art::{Rgba, Surface, colour, rgb};

/// The font family the Material Icons glyphs are in (dash.rs add_fonts: guide/third_party/material-icons, Apache-2.0).
pub const ICONS: &str = "icons";
/// The family the Guide's text is in (Segoe UI, as dash.rs registers it).
const TEXT: &str = "regular";

/// guide.cpp Guide::draw: what is behind the Guide (and a message box) is dimmed with black at this alpha.
pub const DIM: u8 = 178;

/// Material Icons (filled): the Guide's icons (ui.h).
pub const I_TROPHY: u32 = 0xea23;
pub const I_SETTINGS: u32 = 0xe8b8;
pub const I_FLAG: u32 = 0xe153;
/// Material Icons' "warning" (MaterialIcons-Regular.codepoints): the picture of a warning toast, as the Guide's own warnings have the
/// picture of what is wrong (ui.h I_MEMORY, I_CLOUD_OFF).
pub const I_WARNING: u32 = 0xe002;

/// The Xbox 360 theme (theme.cpp: the preset "xbox360" and the XBOX360 neutrals, as theme_apply hands them out).
pub mod x360 {
    use crate::art::{Rgba, rgb};
    pub const ACCENT: Rgba = rgb(0x00, 0x8a, 0x00);
    pub const INK: Rgba = rgb(0xeb, 0xeb, 0xeb);
    pub const LINE: Rgba = rgb(0xc2, 0xc4, 0xc8);
    pub const MUTED: Rgba = rgb(0x65, 0x6d, 0x72);
    pub const TEXT: Rgba = rgb(0x33, 0x3a, 0x40);
    pub const PANEL_HI: Rgba = rgb(0xe8, 0xeb, 0xec);
    pub const PANEL_LO: Rgba = rgb(0xc9, 0xcf, 0xd1);
    pub const SIDE_HI: Rgba = rgb(0x97, 0x9d, 0xa1);
    pub const SIDE_LO: Rgba = rgb(0x69, 0x6e, 0x73);
    pub const SIDE_TEXT: Rgba = rgb(0xeb, 0xeb, 0xeb);
    pub const EMBOSS: Rgba = rgb(0xeb, 0xeb, 0xeb);
    /// The pad's keys in this theme (KEY_DISCS): the 360 legend's filled discs.
    pub const RING_A: Rgba = rgb(91, 169, 41);
    pub const RING_B: Rgba = rgb(183, 51, 51);
}

/// The Guide's size against the canvas and the centre it is drawn around (ui.h GUIDE_K, GUIDE_CY).
const GUIDE_K: f32 = 1.0;
const GUIDE_CY: f32 = 355.5;

/// The 360's units as canvas units (ui.h ux, uy, uu).
pub fn ux(x: f32) -> f32 {
    640.0 + (x * 1.5 - 640.0) / GUIDE_K
}
pub fn uy(y: f32) -> f32 {
    360.0 + (y * 1.5 - GUIDE_CY) / GUIDE_K
}
pub fn uu(n: f32) -> f32 {
    n * 1.5 / GUIDE_K
}

/// guide.cpp css_bezier: CSS cubic-bezier(x1, y1, x2, y2) at t, solved by halving.
pub fn css_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let bx = |u: f32| 3.0 * (1.0 - u) * (1.0 - u) * u * x1 + 3.0 * (1.0 - u) * u * u * x2 + u * u * u;
    let by = |u: f32| 3.0 * (1.0 - u) * (1.0 - u) * u * y1 + 3.0 * (1.0 - u) * u * u * y2 + u * u * u;
    let (mut lo, mut hi, mut u) = (0.0f32, 1.0f32, t);
    for _ in 0..30 {
        u = (lo + hi) * 0.5;
        if bx(u) < t {
            lo = u;
        } else {
            hi = u;
        }
    }
    by(u)
}

/// ui.h ease_guide: the canvas' cubic-bezier(.1, .9, .2, 1).
pub fn ease_guide(t: f32) -> f32 {
    css_bezier(0.1, 0.9, 0.2, 1.0, t)
}

/// guide.h Tween: a value gliding to where it was sent over `secs`, eased as the canvas eases.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tween {
    from: f32,
    to: f32,
    start: f64,
    secs: f32,
}

impl Tween {
    pub fn set(&mut self, v: f32) {
        self.from = v;
        self.to = v;
        self.secs = 0.0;
    }
    pub fn go(&mut self, v: f32, now: f64, secs: f32) {
        if (v - self.to).abs() < 1e-4 {
            return;
        }
        self.from = self.value(now);
        self.to = v;
        self.start = now;
        self.secs = secs;
    }
    pub fn value(&self, now: f64) -> f32 {
        if self.secs <= 0.0 {
            return self.to;
        }
        let t = ((now - self.start) as f32 / self.secs).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * ease_guide(t)
    }
}

/// ui.h View: canvas units to the surface, with the Guide's open zoom around its centre.
#[derive(Clone, Copy)]
pub struct View {
    pub zoom: f32,
}

impl View {
    pub fn pt(&self, x: f32, y: f32) -> Pos2 {
        let k = GUIDE_K * self.zoom;
        Pos2::new(640.0 + (x - 640.0) * k, GUIDE_CY + (y - 360.0) * k)
    }
    pub fn sz(&self, v: f32) -> f32 {
        v * self.zoom * GUIDE_K
    }
}

/// `c` at `op` of its alpha (ui.h alpha).
pub fn alpha(c: Rgba, op: f32) -> Color32 {
    colour(c, op.clamp(0.0, 1.0))
}

/// A point of the canvas on the surface.
pub fn at(s: &Surface, p: Pos2) -> Pos2 {
    s.pos(p.x, p.y)
}

/// A rectangle filled top to bottom from `hi` to `lo` (AddRectFilledMultiColor with two colours).
pub fn vertical(s: &Surface, p0: Pos2, p1: Pos2, hi: Color32, lo: Color32) {
    let (a, b) = (at(s, p0), at(s, p1));
    let mut m = egui::Mesh::default();
    m.colored_vertex(a, hi);
    m.colored_vertex(Pos2::new(b.x, a.y), hi);
    m.colored_vertex(b, lo);
    m.colored_vertex(Pos2::new(a.x, b.y), lo);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    s.p.add(m);
}

/// A rectangle with a colour at each corner (top left, top right, bottom right, bottom left).
pub fn corners(s: &Surface, p0: Pos2, p1: Pos2, c: [Color32; 4]) {
    let (a, b) = (at(s, p0), at(s, p1));
    let mut m = egui::Mesh::default();
    m.colored_vertex(a, c[0]);
    m.colored_vertex(Pos2::new(b.x, a.y), c[1]);
    m.colored_vertex(b, c[2]);
    m.colored_vertex(Pos2::new(a.x, b.y), c[3]);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    s.p.add(m);
}

/// ui.h blade_shadow: the blade's own rectangle in black, 4 units lower, soft over about 6 units each way (27 of 255 along a side and gone 5
/// out; 56 under the foot and gone 9 down); only what shows around the blade. `u`: canvas units per 360 unit.
pub fn blade_shadow(s: &Surface, p0: Pos2, p1: Pos2, u: f32, op: f32) {
    const SX: [f32; 7] = [-5.5, -3.5, -1.5, 0.0, 2.5, 4.5, 6.5];
    const SA: [f32; 7] = [0.0, 0.14, 0.36, 0.525, 0.79, 0.93, 1.0];
    const FY: [f32; 8] = [0.5, 1.5, 2.5, 3.5, 4.5, 6.5, 8.5, 9.5];
    const FA: [f32; 8] = [1.0, 0.91, 0.79, 0.64, 0.48, 0.23, 0.07, 0.0];
    let (mut xs, mut ax, mut ys, mut ay) = ([0.0f32; 14], [0.0f32; 14], [0.0f32; 16], [0.0f32; 16]);
    for i in 0..7 {
        xs[i] = p0.x + SX[i] * u;
        ax[i] = SA[i];
        xs[13 - i] = p1.x - SX[i] * u;
        ax[13 - i] = SA[i];
        ys[i] = p0.y + (SX[i] + 4.0) * u;
        ay[i] = SA[i];
    }
    ys[7] = p1.y;
    ay[7] = 1.0;
    for i in 0..8 {
        ys[8 + i] = p1.y + FY[i] * u;
        ay[8 + i] = FA[i];
    }
    if ys[6] >= ys[7] || xs[6] >= xs[7] {
        return;
    }
    let col = |i: usize, j: usize| Color32::from_rgba_unmultiplied(0, 0, 0, (56.0 * ax[i] * ay[j] * op + 0.5) as u8);
    for j in 0..15 {
        for i in 0..13 {
            if (3..=9).contains(&i) && j <= 6 {
                continue;
            }
            corners(
                s,
                Pos2::new(xs[i], ys[j]),
                Pos2::new(xs[i + 1], ys[j + 1]),
                [col(i, j), col(i + 1, j), col(i + 1, j + 1), col(i, j + 1)],
            );
        }
    }
}

pub(crate) fn font(s: &Surface, family: &str, px: f32) -> FontId {
    let fam = if s.art.segoe || family == ICONS {
        FontFamily::Name(family.into())
    } else {
        FontFamily::Proportional
    };
    FontId::new(px * s.s, fam)
}

/// Width of `text` at `px` (canvas units).
pub fn measure(s: &Surface, text: &str, px: f32) -> f32 {
    s.p.layout_no_wrap(text.to_string(), font(s, TEXT, px), Color32::PLACEHOLDER).size().x / s.s
}

/// ui.h text_mid: a line of text whose line box is centred on `cy`, from `x`.
pub fn text_mid(s: &Surface, px: f32, x: f32, cy: f32, col: Color32, text: &str) {
    let g = s.p.layout_no_wrap(text.to_string(), font(s, TEXT, px), col);
    let h = g.size().y;
    let p = at(s, Pos2::new(x, cy));
    s.p.galley(Pos2::new(p.x, p.y - h / 2.0), g, col);
}

/// ui.h text_fit: the same, cut with "..." to fit `max_w` (CSS text-overflow: ellipsis).
pub fn text_fit(s: &Surface, px: f32, x: f32, cy: f32, max_w: f32, col: Color32, text: &str) {
    if measure(s, text, px) <= max_w {
        return text_mid(s, px, x, cy, col, text);
    }
    let mut t: Vec<char> = text.chars().collect();
    while !t.is_empty() && measure(s, &format!("{}...", t.iter().collect::<String>()), px) > max_w {
        t.pop();
    }
    text_mid(s, px, x, cy, col, &format!("{}...", t.iter().collect::<String>()));
}

/// ui.h row_text: a row's text as the 360's rows draw it on the light panel, over a light copy (EMBOSS) two thirds of a unit down and right.
/// `u`: canvas units per 360 unit.
#[allow(clippy::too_many_arguments)]
pub fn row_text(s: &Surface, px: f32, x: f32, cy: f32, max_w: f32, col: Color32, text: &str, u: f32, op: f32) {
    text_fit(s, px, x + 0.667 * u, cy + 0.667 * u, max_w, alpha(x360::EMBOSS, op), text);
    text_fit(s, px, x, cy, max_w, col, text);
}

/// ui.h icon_mid: a Material Icons glyph centred on (cx, cy).
pub fn icon_mid(s: &Surface, px: f32, cx: f32, cy: f32, col: Color32, icon: u32) {
    if px < 1.0 {
        return;
    }
    let Some(ch) = char::from_u32(icon) else { return };
    let g = s.p.layout_no_wrap(ch.to_string(), font(s, ICONS, px), col);
    let p = at(s, Pos2::new(cx, cy));
    s.p.galley(p - g.size() / 2.0, g, col);
}

/// ui.h wrapped: text wrapped to `max_w` from (x, y), `lh` times its size apart, cut to `max_h` with an ellipsis on the last line that fits
/// (the Guide's box has no limit; the dash's boxes take a server's notice of any length) [reconstruction: the cut]. -> the height taken.
#[allow(clippy::too_many_arguments)]
pub fn wrapped(s: &Surface, v: &View, px: f32, lh: f32, x: f32, y: f32, max_w: f32, max_h: f32, col: Color32, text: &str) -> f32 {
    let lines = wrap_lines(s, text, px, max_w);
    let fit = ((max_h / (px * lh)).floor() as usize).max(1);
    let mut used = 0.0;
    for (i, line) in lines.iter().enumerate().take(fit) {
        let mut l = line.clone();
        if i + 1 == fit && lines.len() > fit {
            let mut t: Vec<char> = l.chars().collect();
            while !t.is_empty() && measure(s, &format!("{}...", t.iter().collect::<String>()), px) > max_w {
                t.pop();
            }
            l = format!("{}...", t.iter().collect::<String>().trim_end());
        }
        let p = v.pt(x, y + used + px * lh * 0.5);
        text_mid(s, v.sz(px), p.x, p.y, col, &l);
        used += px * lh;
    }
    used
}

/// The lines `text` breaks into at `max_w` (word wrap as ImGui's CalcWordWrapPosition: at spaces, a word longer than the line cut where it
/// must; a line break starts a new line).
pub fn wrap_lines(s: &Surface, text: &str, px: f32, max_w: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let trial = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if measure(s, &trial, px) <= max_w || line.is_empty() && word.is_empty() {
                line = trial;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // a word wider than the line
            let mut w = String::new();
            for c in word.chars() {
                w.push(c);
                if measure(s, &w, px) > max_w && w.chars().count() > 1 {
                    w.pop();
                    out.push(std::mem::take(&mut w));
                    w.push(c);
                }
            }
            line = w;
        }
        out.push(line);
    }
    out
}

/// ui.h badge with KEY_DISCS: the 360 legend's disc (its picture 18 units square, the disc 16.4 across in the key's colour, the letter
/// 10.7 high in 245 over a faint black copy two thirds of a unit down and right). `kw`: the picture's width in canvas units.
pub fn disc(s: &Surface, key: &str, ring: Rgba, x: f32, cy: f32, kw: f32, op: f32) {
    let u = kw / 18.0;
    s.p.circle_filled(at(s, Pos2::new(x + kw / 2.0, cy)), 8.2 * u * s.s, alpha(ring, op));
    let size = 10.667 * u;
    let w = measure(s, key, size);
    let lx = x + (kw - w) * 0.5;
    text_mid(
        s,
        size,
        lx + 0.667 * u,
        cy + 0.667 * u,
        Color32::from_rgba_unmultiplied(0, 0, 0, (30.0 * op) as u8),
        key,
    );
    text_mid(s, size, lx, cy, alpha(rgb(245, 245, 245), op), key);
}

/// ui.h hint_bar with KEY_DISCS: each disc's picture 18 square, its word 6.4 after it, 13.3 high, in 235, and the next disc 87.6 after
/// this one (a longer word pushes the rest along). x: the first key's left edge; cy: the line the keys and words centre on.
pub fn hint_bar(s: &Surface, v: &View, x: f32, cy: f32, hints: &[(&str, &str, Rgba)], op: f32) {
    let size = uu(13.333);
    let mut x = x;
    for (key, label, ring) in hints {
        let p = v.pt(x, cy);
        let kw = uu(18.0);
        disc(s, key, *ring, p.x, p.y, v.sz(kw), op);
        let lw = measure(s, label, size);
        let q = v.pt(x + kw + uu(6.4), cy);
        text_mid(s, v.sz(size), q.x, q.y, alpha(rgb(235, 235, 235), op), label);
        x += uu(87.6).max(kw + uu(6.4) + lw + uu(12.0));
    }
}

/// ui.h hint_bar without KEY_DISCS (the Guide's dark themes): each key the Guide's ringed circle (encore.rs badge) 16.4 across, 0.8 in
/// from its 18-unit place, its word after it.
pub fn hint_bar_rings(s: &Surface, v: &View, x: f32, cy: f32, hints: &[(&str, &str, Rgba)], op: f32) {
    let size = uu(13.333);
    let mut x = x;
    for (key, label, ring) in hints {
        let p = v.pt(x + uu(0.8), cy);
        crate::encore::badge_k(s, key, *ring, p.x, p.y, v.sz(uu(16.4)) / 20.0, op);
        let kw = uu(18.0);
        let lw = measure(s, label, size);
        let q = v.pt(x + kw + uu(6.4), cy);
        text_mid(s, v.sz(size), q.x, q.y, alpha(rgb(235, 235, 235), op), label);
        x += uu(87.6).max(kw + uu(6.4) + lw + uu(12.0));
    }
}

/// A closed path through `pts` (canvas units), filled (it is convex) and/or stroked.
pub fn path(s: &Surface, pts: &[Pos2], fill: Option<Color32>, stroke: Option<(f32, Color32)>) {
    let pts: Vec<Pos2> = pts.iter().map(|p| at(s, *p)).collect();
    if let Some(c) = fill {
        s.p.add(Shape::convex_polygon(pts.clone(), c, Stroke::NONE));
    }
    if let Some((w, c)) = stroke {
        s.p.add(Shape::closed_line(pts, Stroke::new(w * s.s, c)));
    }
}

/// ImGui PathArcTo: points on the arc round `c` of radius `r` from `a0` to `a1` (radians, clockwise on the screen), `n` segments.
pub fn arc(c: Pos2, r: f32, a0: f32, a1: f32, n: usize, out: &mut Vec<Pos2>) {
    for i in 0..=n {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        out.push(c + Vec2::new(a.cos(), a.sin()) * r);
    }
}

/// An open arc stroked (PathArcTo then PathStroke without closing).
#[allow(clippy::too_many_arguments)]
pub fn arc_stroke(s: &Surface, c: Pos2, r: f32, a0: f32, a1: f32, n: usize, w: f32, col: Color32) {
    let mut pts = Vec::new();
    arc(c, r, a0, a1, n, &mut pts);
    let pts: Vec<Pos2> = pts.iter().map(|p| at(s, *p)).collect();
    s.p.add(Shape::line(pts, Stroke::new(w * s.s, col)));
}

/// AddCircleFilled / AddCircle in canvas units.
pub fn circle_filled(s: &Surface, c: Pos2, r: f32, col: Color32) {
    s.p.circle_filled(at(s, c), r * s.s, col);
}
pub fn circle(s: &Surface, c: Pos2, r: f32, col: Color32, w: f32) {
    s.p.circle_stroke(at(s, c), r * s.s, Stroke::new(w * s.s, col));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_360s_units_are_one_and_a_half_canvas_units() {
        assert_eq!(ux(242.0), 363.0);
        assert_eq!(uu(28.0), 42.0);
        // uy then the View (zoom 1) lands on 1.5 times the 360's y
        let v = View { zoom: 1.0 };
        assert!((v.pt(ux(242.0), uy(60.0)).y - 90.0).abs() < 1e-4);
    }

    #[test]
    fn the_canvas_easing_runs_from_0_to_1_fast_then_slow() {
        assert_eq!(ease_guide(0.0), 0.0);
        assert_eq!(ease_guide(1.0), 1.0);
        assert!(ease_guide(0.25) > 0.75, "cubic-bezier(.1,.9,.2,1) is nearly there at a quarter");
        let mut t = Tween::default();
        t.set(0.0);
        t.go(2.0, 10.0, 0.14);
        assert_eq!(t.value(10.0), 0.0);
        assert_eq!(t.value(10.14), 2.0);
    }
}

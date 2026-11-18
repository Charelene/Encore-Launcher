//! The drawing helpers the Xbox One-style dash (xb1.rs, xb1_settings.rs) is drawn with: Trinculo54's, from the dash.rs of the Xbox One
//! dash's merge (origin/main c90fba3, 4bfb17b), kept as they were when the 360 dash they lived in was replaced by Encore's.

use std::path::PathBuf;

use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Mesh, Pos2, Rect, Stroke, Vec2};

const TEXT: Color32 = Color32::from_rgb(0xeb, 0xeb, 0xeb);

/// `family` at `px` design pixels on a surface scaled by `s`; egui's own font when Segoe UI was not `found`.
pub(crate) fn font(found: bool, family: &str, px: f32, s: f32) -> FontId {
    let fam = if found || family == "icons" {
        FontFamily::Name(family.into())
    } else {
        FontFamily::Proportional
    };
    FontId::new(px * s, fam)
}

/// `--screenshot`: on the third frame, save the picture to `path` and close.
pub(crate) fn screenshot_tick(ctx: &egui::Context, frames: &mut u32, path: Option<&PathBuf>) {
    let Some(path) = path.cloned() else { return };
    *frames += 1;
    if *frames == 3 {
        let c = ctx.clone();
        ctx.request_screenshot(move |image| {
            crate::dash::save_png(&path, &image);
            c.send_viewport_cmd(egui::ViewportCommand::Close);
            c.request_repaint();
        });
    } else if *frames < 3 {
        ctx.request_repaint();
    }
}

/// The hatched placeholder for missing art (135deg stripes, 14 px each), tagged with what belongs there.
pub(crate) fn hatch(p: &egui::Painter, r: Rect, s: f32, art: &str, tag: FontId, op: f32) {
    p.rect_filled(r, 0.0, Color32::from_rgb(0x1d, 0x1d, 0x1d).gamma_multiply(op));
    let hatch = p.with_clip_rect(r.intersect(p.clip_rect()));
    let step = 28.0 * s * std::f32::consts::SQRT_2;
    let mut x = r.left() - r.height();
    while x < r.right() {
        let a = Pos2::new(x, r.bottom());
        let b = Pos2::new(x + r.height(), r.top());
        hatch.line_segment([a, b], Stroke::new(14.0 * s, Color32::from_rgb(0x26, 0x26, 0x26).gamma_multiply(op)));
        x += step;
    }
    let label = p.layout_no_wrap(art.to_string(), tag, TEXT.gamma_multiply(op));
    let lr = Rect::from_min_size(r.min + Vec2::new(9.0, 9.0) * s, label.size() + Vec2::new(16.0, 8.0) * s);
    p.rect_filled(lr, 0.0, Color32::from_black_alpha(128).gamma_multiply(op));
    p.galley(lr.min + Vec2::new(8.0, 4.0) * s, label, TEXT);
}

/// A rectangle with corner colours [top-left, top-right, bottom-left, bottom-right].
pub(crate) fn quad(m: &mut Mesh, r: Rect, c: [Color32; 4]) {
    let i = m.vertices.len() as u32;
    m.colored_vertex(r.left_top(), c[0]);
    m.colored_vertex(r.right_top(), c[1]);
    m.colored_vertex(r.left_bottom(), c[2]);
    m.colored_vertex(r.right_bottom(), c[3]);
    m.add_triangle(i, i + 1, i + 2);
    m.add_triangle(i + 1, i + 3, i + 2);
}

pub(crate) fn shadow(p: &egui::Painter, r: Rect, blur: f32, alpha: f32) {
    p.add(
        egui::epaint::Shadow {
            offset: [0, 0],
            blur: blur as u8,
            spread: 0,
            color: Color32::from_black_alpha((alpha * 255.0) as u8),
        }
        .as_shape(r, 0.0),
    );
}

/// Text with the canvas's `text-shadow: 1px 1px 1px rgba(15,15,15,.5)`.
pub(crate) fn shadowed(p: &egui::Painter, pos: Pos2, align: Align2, text: &str, font: FontId, colour: Color32) {
    let shade = Color32::from_rgba_unmultiplied(15, 15, 15, (127.0 * colour.a() as f32 / 255.0) as u8);
    p.text(pos + Vec2::splat(1.0), align, text, font.clone(), shade);
    p.text(pos, align, text, font, colour);
}

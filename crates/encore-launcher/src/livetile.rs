//! skin.xur `btn_LiveTile` at any size, drawn as XB360_DASH draws the hub's tiles (hub_build.py): a resting fill top to bottom, the focus
//! fill from the top-left corner fading in over it, a gaussian shadow that falls on the tiles beside it at full strength and on the
//! backdrop at 70 of 255, the icon and caption tinted 235 with no shadow. The motion is `timeline::live_tile`'s (the 360's frames); what
//! is drawn at each frame is XB360_DASH's. `draw` places the icon where a board puts it; the hub's tiles (hub.rs `Hub::tile`) place theirs
//! by the hub's own rules and share the rest from here.

use crate::art::{Al, Face, R, Rgba, Surface, at, r, rgb};
use crate::theme::Theme;
use crate::timeline::live_tile as lt;

const LABEL_PT: f32 = 14.0;
const LABEL_INSET: f32 = 10.0;
const LABEL_BASELINE: f32 = 32.0;
const LABEL_BOX_H: f32 = 28.0;

/// hub_build.py SHADOW_*: the silhouette's alpha, its blur (a gaussian's sigma, canvas units), how far it is pulled inside the tile before
/// blurring, and how much of it the backdrop takes (of what a neighbouring tile takes).
const SHADOW_ALPHA: f32 = 185.0 / 255.0;
const SHADOW_BLUR: f32 = 13.0;
const SHADOW_INSET: f32 = 3.0;
const SHADOW_BACKDROP: f32 = 70.0 / 255.0;
/// hub_build.py SHADOW_GROUT: a receiver grows by this to close the gap between two tiles.
pub const GROUT: f32 = 3.0;
/// btn_LiveTile's `Shadow` opacity once focused (0.4) and `imgCornerHighlight`'s (0.44, 0.17 on a disabled tile): the motion's values over
/// these are how far a tile is into its focused look, XB360_DASH's focus weight.
const SHADOW_FOCUSED: f32 = 0.4;
const HIGHLIGHT_FOCUSED: f32 = 0.44;
const HIGHLIGHT_FOCUSED_DISABLED: f32 = 0.17;

/// Where a tile's icon sits on the resting tile: (left, top, size) from its top-left corner.
pub type Place = (f32, f32, f32);

/// The outer box of `rects` (hub_build.py bounds): a page's tile block, which a focused tile's shadow falls on at full strength.
pub fn bounds(rects: &[R]) -> R {
    let x0 = rects.iter().map(|a| a.x).fold(f32::MAX, f32::min);
    let y0 = rects.iter().map(|a| a.y).fold(f32::MAX, f32::min);
    let x1 = rects.iter().map(|a| a.x + a.w).fold(f32::MIN, f32::max);
    let y1 = rects.iter().map(|a| a.y + a.h).fold(f32::MIN, f32::max);
    r(x0, y0, x1 - x0, y1 - y0)
}

/// How far a tile is into its focused look (0..1) from its highlight.
pub fn lit(v: [f32; 7], enabled: bool) -> f32 {
    let top = if enabled { HIGHLIGHT_FOCUSED } else { HIGHLIGHT_FOCUSED_DISABLED };
    (v[lt::I_HIGHLIGHT] / top).clamp(0.0, 1.0)
}

/// The shadow of `caster` (the tile at its drawn size), at the motion's shadow opacity `v_shadow`. `receivers`: the surfaces it falls on
/// at full strength, which must not overlap (a page's whole tile block is one); everywhere else it is the backdrop's share. Drawn before
/// the tile: the tile covers its own shadow, as hub_build.py's mask cuts it out.
pub fn shadow(s: &Surface, caster: R, receivers: &[R], v_shadow: f32, alpha: f32) {
    let k = (v_shadow / SHADOW_FOCUSED).clamp(0.0, 1.0) * alpha;
    if k <= 0.0 {
        return;
    }
    let sil = caster.grown(-SHADOW_INSET);
    let black = rgb(0, 0, 0);
    s.blurred(sil, SHADOW_BLUR, black, &|c| c * SHADOW_ALPHA * SHADOW_BACKDROP * k);
    // on a receiver, the rest of it over the backdrop's share: together they come to the full shadow
    for rc in receivers {
        s.clipped(*rc).blurred(sil, SHADOW_BLUR, black, &|c| {
            let full = c * SHADOW_ALPHA * k;
            let under = full * SHADOW_BACKDROP;
            if under >= 1.0 { 0.0 } else { (full - under) / (1.0 - under) }
        });
    }
}

/// The tile's fill in the theme's colours: the resting ramp, and the focus fill faded in over it (XB360_DASH's morph: the resting
/// gradient whole underneath, the focused one at the focus weight on top). -> the ink for its icon and caption.
pub fn fill(s: &Surface, th: &Theme, b: R, v: [f32; 7], enabled: bool, alpha: f32) -> Rgba {
    s.gradient(b, th.tile_rest, -90.0, alpha);
    match (enabled, th.tile_focus_disabled.is_empty()) {
        (false, false) => s.gradient(b, th.tile_focus_disabled, -45.0, alpha * lit(v, false)),
        _ => s.gradient(b, th.tile_focus, -45.0, alpha * lit(v, true)),
    }
    at(&[(0.0, th.ink), (1.0, th.ink_focus)], lit(v, true))
}

/// The 360's `figFlash` (235 grey, 150 -> 0 alpha down a fill 1.29 times the figure's height) at the motion's flash opacity. Xbox only.
pub fn flash(s: &Surface, th: &Theme, rest: R, v: [f32; 7], alpha: f32) {
    if !th.x360 {
        return;
    }
    let fs = v[lt::I_FLASH_SCALE];
    s.gradient(
        rest.scaled(fs, fs),
        &[(0.0, [235, 235, 235, 150]), (1.0, [235, 235, 235, (150.0 * (1.0 - 1.0 / 1.29167)) as u8])],
        -90.0,
        v[lt::I_FLASH] * alpha,
    );
}

/// The caption on a tile's bottom edge (hub_build.py TILE_LABEL_*: 14 pt, 10 in, its box 32 up from the bottom and resting on its bottom;
/// no shadow: LiveTile's slotDescription has no shadow bit).
pub fn caption(s: &Surface, b: R, k: f32, label: &str, ink: Rgba, alpha: f32) {
    let inset = LABEL_INSET * k;
    s.text(
        label,
        r(b.x + inset, b.y + b.h - LABEL_BASELINE * k, b.w - 2.0 * inset, LABEL_BOX_H * k),
        LABEL_PT * k,
        Face::Regular,
        ink,
        [0; 4],
        Al::Start,
        Al::End,
        alpha,
    );
}

/// One tile in btn_LiveTile's state `v`, its shadow falling on `receivers` (see `shadow`).
#[allow(clippy::too_many_arguments)]
pub fn draw(s: &Surface, th: &Theme, rest: R, icon: &str, place: Place, label: &str, v: [f32; 7], enabled: bool, receivers: &[R], alpha: f32) {
    let k = v[lt::I_SCALE];
    let box_ = rest.scaled(k, k);
    shadow(s, box_, receivers, v[lt::I_SHADOW], alpha);
    let ink = fill(s, th, box_, v, enabled, alpha);
    let ca = v[lt::I_CONTENT] * alpha;
    let (ix, iy, size) = place;
    s.image(icon, r(box_.x + ix * k, box_.y + iy * k, size * k, size * k), ink, ca);
    caption(s, box_, k, label, ink, ca);
    flash(s, th, rest, v, alpha);
}

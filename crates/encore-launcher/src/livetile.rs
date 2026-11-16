//! skin.xur `btn_LiveTile` at any size, its icon where a board puts it: the same fill, glass, shadow, flash and corner highlight as the
//! hub's tiles (hub.rs `Hub::tile`, which places its icon by the hub's own rules), in the state `timeline::live_tile::look` gives.

use crate::art::{Al, Face, R, Surface, r, rgb};
use crate::theme::Theme;
use crate::timeline::live_tile as lt;

const SHADOW_EDGE: f32 = 31.0;
const LABEL_PT: f32 = 14.0;
const LABEL_INSET: f32 = 10.0;
const LABEL_BASELINE: f32 = 32.0;
const LABEL_BOX_H: f32 = 28.0;

/// Where a tile's icon sits on the resting tile: (left, top, size) from its top-left corner.
pub type Place = (f32, f32, f32);

/// One tile in btn_LiveTile's state `v`.
#[allow(clippy::too_many_arguments)]
pub fn draw(s: &Surface, th: &Theme, rest: R, icon: &str, place: Place, label: &str, v: [f32; 7], alpha: f32) {
    let k = v[lt::I_SCALE];
    let box_ = rest.scaled(k, k);
    s.nine(
        "hubslotshadow.png",
        rest.grown(SHADOW_EDGE).scaled(k, k),
        SHADOW_EDGE,
        SHADOW_EDGE,
        SHADOW_EDGE,
        SHADOW_EDGE,
        false,
        rgb(0, 0, 0),
        v[lt::I_SHADOW] * alpha,
    );
    let lit = (v[lt::I_HIGHLIGHT] / 0.44).clamp(0.0, 1.0);
    if th.glass {
        s.fill(box_, th.tile, alpha);
        s.image("postcard_placeholder_Glass.png", box_, th.tile, alpha);
    } else {
        s.fill(box_, th.tile, alpha);
        if lit > 0.0 && !th.tile_focus.is_empty() {
            s.gradient(box_, th.tile_focus, -45.0, alpha * lit);
        }
    }
    let ink = if th.glass {
        th.ink
    } else {
        crate::art::at(&[(0.0, th.ink), (1.0, th.ink_focus)], lit)
    };
    let ca = v[lt::I_CONTENT] * alpha;
    let (ix, iy, size) = place;
    s.image(icon, r(box_.x + ix * k, box_.y + iy * k, size * k, size * k), ink, ca);
    let inset = LABEL_INSET * k;
    let shadow = if th.glass { [15, 15, 15, 127] } else { [0; 4] };
    s.text(
        label,
        r(
            box_.x + inset,
            box_.y + box_.h - LABEL_BASELINE * k,
            box_.w - 2.0 * inset,
            LABEL_BOX_H * k,
        ),
        LABEL_PT * k,
        Face::Regular,
        ink,
        shadow,
        Al::Start,
        Al::End,
        ca,
    );
    if th.glass {
        let fs = v[lt::I_FLASH_SCALE];
        s.gradient(
            rest.scaled(fs, fs),
            &[(0.0, [235, 235, 235, 150]), (1.0, [235, 235, 235, (150.0 * (1.0 - 1.0 / 1.29167)) as u8])],
            -90.0,
            v[lt::I_FLASH] * alpha,
        );
        let hs = v[lt::I_HIGHLIGHT_SCALE];
        s.image_cover(
            "focus_state_white.png",
            rest.scaled(hs, hs),
            rgb(255, 255, 255),
            v[lt::I_HIGHLIGHT] * alpha,
        );
    }
}

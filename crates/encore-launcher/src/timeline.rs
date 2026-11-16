//! XUI timelines: named frames (60 a second) and keyframed tracks, played the way a XuiVisual plays them. Every key in this file is
//! copied from the 360's own scenes (17559), printed by `xurdump xur`; the source of each table is named beside it. A key the file marks
//! `none` holds its value until the next key; every other key blends linearly into the next.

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

/// A segment between two named frames; `loop_from`: where it starts over once it reaches its end (FocusLoop), if it loops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub from: f32,
    pub to: f32,
    pub loop_from: Option<f32>,
}

pub const fn seg(from: f32, to: f32) -> Seg {
    Seg { from, to, loop_from: None }
}

/// Plays one segment at a time over `N` tracks. Switching segments part-way does not snap: the values the old one had reached fade into
/// the new segment's own over its length.
#[derive(Clone, Debug)]
pub struct Player<const N: usize> {
    pub seg: Seg,
    pub frame: f32,
    carry: [f32; N],
}

impl<const N: usize> Player<N> {
    /// Parked at the end of `seg`.
    pub fn at_rest(seg: Seg) -> Player<N> {
        Player {
            seg,
            frame: seg.to,
            carry: [0.0; N],
        }
    }

    /// Starts `seg` from wherever the values are now.
    pub fn play(&mut self, seg: Seg, tracks: &[Track; N]) {
        let now = self.values(tracks);
        self.carry = std::array::from_fn(|i| now[i] - sample(tracks[i], seg.from));
        self.seg = seg;
        self.frame = seg.from;
    }

    pub fn done(&self) -> bool {
        self.seg.loop_from.is_none() && self.frame >= self.seg.to
    }

    /// Advances `dt` seconds; true while it is still moving.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.done() {
            return false;
        }
        self.frame += dt * FPS;
        if self.frame >= self.seg.to {
            match self.seg.loop_from {
                Some(l) if self.seg.to > l => {
                    self.frame = l + (self.frame - l) % (self.seg.to - l);
                    self.carry = [0.0; N];
                }
                _ => self.frame = self.seg.to,
            }
        }
        true
    }

    pub fn values(&self, tracks: &[Track; N]) -> [f32; N] {
        let span = (self.seg.to - self.seg.from).max(1.0);
        let left = (1.0 - (self.frame - self.seg.from) / span).clamp(0.0, 1.0);
        std::array::from_fn(|i| sample(tracks[i], self.frame) + self.carry[i] * left)
    }
}

/// skin.xur (dash, xzp17) `btn_LiveTile`: every hub tile.
pub mod live_tile {
    use super::{Seg, Track, l, n, seg};

    pub const NORMAL: Seg = seg(0.0, 1.0);
    pub const INIT_FOCUS: Seg = seg(2.0, 18.0);
    pub const FOCUS: Seg = seg(19.0, 35.0);
    pub const PRESS: Seg = seg(36.0, 55.0);
    pub const KILL_FOCUS: Seg = seg(56.0, 70.0);
    pub const NORMAL_DISABLE: Seg = seg(71.0, 72.0);
    pub const FOCUS_DISABLE: Seg = seg(73.0, 89.0);
    pub const PRESS_DISABLE: Seg = seg(90.0, 105.0);
    pub const KILL_FOCUS_DISABLE: Seg = seg(106.0, 120.0);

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

/// skin.xur (dash, xzp17) `HubScene_TwistSelButton`: the selected page's name; its `glow` (twist_glow.png nine-grid) while the selector
/// has the focus.
pub mod twist_sel {
    use super::{Seg, Track, l, n, seg};

    pub const NORMAL: Seg = seg(1.0, 26.0);
    pub const FOCUS: Seg = Seg {
        from: 27.0,
        to: 288.0,
        loop_from: Some(109.0),
    };
    pub const KILL_FOCUS: Seg = seg(289.0, 298.0);
    pub const GLOW: Track = &[
        n(0.0, 0.0),
        l(26.0, 0.0),
        l(39.0, 0.9),
        n(90.0, 0.0),
        l(109.0, 0.0),
        l(198.0, 0.7),
        l(288.0, 0.0),
        l(289.0, 0.4),
        l(298.0, 0.0),
    ];
    pub const TRACKS: [Track; 1] = [GLOW];
}

/// skin.xur (dash, xzp17) `btn_1line_icon_1text`: a row of a settings list. Colours are carried by their green channel, which tells the
/// file's colours apart: text 109 = (101,109,114), 58 = (51,58,64), 235 = (235,235,235); the bar 138 = (0,138,0), 50 = (50,50,50),
/// 182 = (28,182,28); the icon 58 and 235 as the text.
pub mod list_row {
    use super::{Seg, Track, l, n, seg};

    pub const KILL_FOCUS: Seg = seg(0.0, 4.0);
    pub const NORMAL: Seg = seg(5.0, 6.0);
    pub const FOCUS: Seg = seg(7.0, 8.0);
    pub const NORMAL_DISABLE: Seg = seg(369.0, 370.0);
    pub const FOCUS_DISABLE: Seg = seg(371.0, 386.0);
    pub const PRESS: Seg = seg(387.0, 397.0);
    pub const PRESS_DISABLE: Seg = seg(398.0, 408.0);
    pub const INIT_FOCUS: Seg = seg(409.0, 419.0);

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

    /// The file Xaudio_Sound01 plays as each segment starts.
    pub fn sound(s: Seg) -> Option<&'static str> {
        match s {
            FOCUS | FOCUS_DISABLE => Some("xam/btn_Focus"),
            PRESS => Some("xam/btn_Select"),
            PRESS_DISABLE => Some("xam/btn_InactiveSelect"),
            _ => None,
        }
    }
}

/// skin.xur (dash, xzp17) `btn_Offline`: the button on the social page beside the tiles (its segments are btn_LiveTile's). Its
/// `_Background` (fill (0,138,0) times the glass) fades in behind it and it grows by 1.05 x 1.1 with its contents.
pub mod side_button {
    use super::{Track, l, n};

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
}

/// hubscene.xur (dash, xzp31) `HostScene`, timeline `Hub`: the hub arriving and leaving, about the screen's centre.
pub mod host_scene {
    use super::{Seg, Track, l, n, seg};

    pub const TRANS_TO: Seg = seg(1.0, 46.0);
    // TransFrom (47-75), TransBackTo (76-126) and TransBackFrom (127-156) are keyed below too; going between screens plays
    // XB360_DASH's transition instead (dash.rs Fade), as its C++ does.
    pub const OPACITY: Track = &[
        l(0.0, 0.0),
        n(1.0, 0.0),
        l(5.0, 0.0),
        l(46.0, 1.0),
        n(75.0, 0.0),
        l(84.0, 0.0),
        l(126.0, 1.0),
        l(156.0, 0.0),
    ];
    pub const SCALE: Track = &[
        l(0.0, 1.0),
        n(1.0, 0.8),
        l(5.0, 0.8),
        l(46.0, 1.0),
        n(75.0, 1.5),
        l(84.0, 1.5),
        l(126.0, 1.0),
        l(156.0, 0.7),
    ];
    pub const TRACKS: [Track; 2] = [OPACITY, SCALE];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_blend_or_hold_as_the_file_marks_them() {
        const T: Track = &[l(10.0, 0.0), n(20.0, 1.0), l(30.0, 0.0)];
        let t = T;
        assert_eq!(sample(t, 0.0), 0.0);
        assert_eq!(sample(t, 15.0), 0.5);
        assert_eq!(sample(t, 25.0), 1.0, "held until the next key");
        assert_eq!(sample(t, 30.0), 0.0);
    }

    #[test]
    fn focus_grows_a_tile_in_sixteen_frames() {
        let mut p = Player::<7>::at_rest(live_tile::NORMAL);
        p.play(live_tile::FOCUS, &live_tile::TRACKS);
        assert_eq!(p.values(&live_tile::TRACKS)[live_tile::I_SCALE], 1.0);
        for _ in 0..16 {
            p.tick(1.0 / 60.0);
        }
        let v = p.values(&live_tile::TRACKS);
        assert!((v[live_tile::I_SCALE] - 1.08).abs() < 1e-3 && (v[live_tile::I_SHADOW] - 0.4).abs() < 1e-3);
        assert!(p.done());
    }

    #[test]
    fn leaving_half_way_does_not_snap() {
        let mut p = Player::<7>::at_rest(live_tile::NORMAL);
        p.play(live_tile::FOCUS, &live_tile::TRACKS);
        for _ in 0..8 {
            p.tick(1.0 / 60.0);
        }
        let mid = p.values(&live_tile::TRACKS)[live_tile::I_SCALE];
        p.play(live_tile::KILL_FOCUS, &live_tile::TRACKS);
        assert!((p.values(&live_tile::TRACKS)[live_tile::I_SCALE] - mid).abs() < 1e-4);
        for _ in 0..14 {
            p.tick(1.0 / 60.0);
        }
        assert!((p.values(&live_tile::TRACKS)[live_tile::I_SCALE] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_resting_row_has_no_bar_and_a_focused_one_has() {
        let p = Player::<7>::at_rest(list_row::NORMAL);
        let v = p.values(&list_row::TRACKS);
        assert_eq!((v[0], v[2], v[6]), (58.0, 0.0, 1.0));
        let mut p = Player::<7>::at_rest(list_row::NORMAL);
        p.play(list_row::FOCUS, &list_row::TRACKS);
        p.tick(1.0);
        let v = p.values(&list_row::TRACKS);
        assert_eq!((v[0], v[2], v[6]), (235.0, 1.0, 0.0));
    }

    #[test]
    fn the_twist_glow_loops() {
        let mut p = Player::<1>::at_rest(twist_sel::NORMAL);
        p.play(twist_sel::FOCUS, &twist_sel::TRACKS);
        for _ in 0..1000 {
            p.tick(1.0 / 60.0);
        }
        assert!(p.frame >= 109.0 && p.frame < 288.0 && !p.done());
    }
}

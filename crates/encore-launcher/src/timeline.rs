//! XUI timelines: named frames (60 a second) and keyframed tracks, played the way a XuiVisual plays them. Every keyframe in this file is
//! copied from the 360's own scenes (17559), printed by `xurdump xur`; the source of each table is named beside it. Keys are linear
//! between frames, as the dumped keyframes carry no easing.

use crate::art::FPS;

/// A track: (frame, value), frames rising.
pub type Track = &'static [(f32, f32)];

/// The value of `t` at `frame`: linear between keys, held before the first and after the last.
pub fn sample(t: Track, frame: f32) -> f32 {
    let Some(&(f0, v0)) = t.first() else { return 0.0 };
    if frame <= f0 {
        return v0;
    }
    for w in t.windows(2) {
        let ((a, va), (b, vb)) = (w[0], w[1]);
        if frame <= b {
            return if b > a { va + (vb - va) * (frame - a) / (b - a) } else { vb };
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
    use super::{Seg, Track, seg};

    pub const NORMAL: Seg = seg(0.0, 1.0);
    pub const INIT_FOCUS: Seg = seg(2.0, 18.0);
    pub const FOCUS: Seg = seg(19.0, 35.0);
    pub const PRESS: Seg = seg(36.0, 55.0);
    pub const KILL_FOCUS: Seg = seg(56.0, 70.0);
    pub const NORMAL_DISABLE: Seg = seg(71.0, 72.0);
    pub const FOCUS_DISABLE: Seg = seg(73.0, 89.0);
    pub const PRESS_DISABLE: Seg = seg(90.0, 105.0);
    pub const KILL_FOCUS_DISABLE: Seg = seg(106.0, 120.0);

    /// `_slotGroup` (icon and caption) and `Background` Scale
    pub const SCALE: Track = &[
        (0.0, 1.0),
        (2.0, 1.0),
        (18.0, 1.08),
        (19.0, 1.0),
        (35.0, 1.08),
        (43.0, 1.0),
        (55.0, 1.08),
        (70.0, 1.0),
        (120.0, 1.0),
    ];
    /// `_slotGroup` Opacity
    pub const CONTENT: Track = &[(0.0, 1.0), (70.0, 1.0), (71.0, 0.3), (105.0, 0.3), (120.0, 1.0)];
    /// `Shadow` (hubslotshadow.png nine-grid, black) Opacity
    pub const SHADOW: Track = &[
        (0.0, 0.0),
        (2.0, 0.0),
        (18.0, 0.4),
        (19.0, 0.0),
        (35.0, 0.4),
        (43.0, 0.1),
        (55.0, 0.4),
        (70.0, 0.0),
        (73.0, 0.0),
        (89.0, 0.1),
        (94.0, 0.05),
        (105.0, 0.1),
        (120.0, 0.0),
    ];
    /// `figFlash` Opacity
    pub const FLASH: Track = &[
        (0.0, 0.0),
        (2.0, 0.0),
        (9.0, 0.08),
        (18.0, 0.0),
        (19.0, 0.0),
        (26.0, 0.08),
        (35.0, 0.0),
        (43.0, 0.08),
        (55.0, 0.0),
        (62.0, 0.08),
        (70.0, 0.0),
        (73.0, 0.0),
        (81.0, 0.08),
        (89.0, 0.0),
        (94.0, 0.08),
        (105.0, 0.0),
        (120.0, 0.0),
    ];
    /// `imgCornerHighlight` (focus_state_white.png) Opacity
    pub const HIGHLIGHT: Track = &[
        (0.0, 0.0),
        (9.0, 0.0),
        (18.0, 0.44),
        (19.0, 0.0),
        (26.0, 0.0),
        (35.0, 0.44),
        (43.0, 0.0),
        (55.0, 0.44),
        (70.0, 0.0),
        (73.0, 0.0),
        (89.0, 0.17),
        (94.0, 0.0),
        (105.0, 0.17),
        (120.0, 0.0),
    ];
    /// `imgCornerHighlight` Scale
    pub const HIGHLIGHT_SCALE: Track = &[
        (0.0, 1.0),
        (2.0, 1.04),
        (9.0, 1.05),
        (18.0, 1.08),
        (19.0, 1.05),
        (26.0, 1.05),
        (35.0, 1.08),
        (43.0, 1.0),
        (55.0, 1.08),
        (70.0, 1.0),
        (120.0, 1.0),
    ];
    /// `figFlash` Scale
    pub const FLASH_SCALE: Track = &[
        (0.0, 1.0),
        (2.0, 1.0),
        (9.0, 1.05),
        (18.0, 1.08),
        (19.0, 1.0),
        (26.0, 1.05),
        (35.0, 1.08),
        (43.0, 1.0),
        (55.0, 1.08),
        (62.0, 1.02),
        (70.0, 1.0),
        (120.0, 1.0),
    ];

    pub const TRACKS: [Track; 7] = [SCALE, CONTENT, SHADOW, FLASH, HIGHLIGHT, HIGHLIGHT_SCALE, FLASH_SCALE];
    pub const I_SCALE: usize = 0;
    pub const I_CONTENT: usize = 1;
    pub const I_SHADOW: usize = 2;
    pub const I_FLASH: usize = 3;
    pub const I_HIGHLIGHT: usize = 4;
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
    use super::{Seg, Track, seg};

    pub const NORMAL: Seg = seg(1.0, 26.0);
    pub const FOCUS: Seg = Seg {
        from: 27.0,
        to: 288.0,
        loop_from: Some(109.0),
    };
    pub const KILL_FOCUS: Seg = seg(289.0, 298.0);
    pub const GLOW: Track = &[
        (0.0, 0.0),
        (26.0, 0.0),
        (39.0, 0.9),
        (90.0, 0.0),
        (109.0, 0.0),
        (198.0, 0.7),
        (288.0, 0.0),
        (289.0, 0.4),
        (298.0, 0.0),
    ];
    pub const TRACKS: [Track; 1] = [GLOW];
}

/// hubscene.xur (dash, xzp31) `HostScene`, timeline `Hub`: the hub arriving and leaving, about the screen's centre.
#[allow(dead_code)] // TransFrom and the way back play when the screens behind the tiles open
pub mod host_scene {
    use super::{Seg, Track, seg};

    pub const TRANS_TO: Seg = seg(1.0, 46.0);
    pub const TRANS_FROM: Seg = seg(47.0, 75.0);
    pub const TRANS_BACK_TO: Seg = seg(76.0, 126.0);
    pub const TRANS_BACK_FROM: Seg = seg(127.0, 156.0);
    pub const OPACITY: Track = &[
        (0.0, 0.0),
        (1.0, 0.0),
        (5.0, 0.0),
        (46.0, 1.0),
        (75.0, 0.0),
        (84.0, 0.0),
        (126.0, 1.0),
        (156.0, 0.0),
    ];
    pub const SCALE: Track = &[
        (0.0, 1.0),
        (1.0, 0.8),
        (5.0, 0.8),
        (46.0, 1.0),
        (75.0, 1.5),
        (84.0, 1.5),
        (126.0, 1.0),
        (156.0, 0.7),
    ];
    pub const TRACKS: [Track; 2] = [OPACITY, SCALE];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_is_linear_between_keys_and_held_outside() {
        let t: Track = &[(10.0, 0.0), (20.0, 1.0)];
        assert_eq!(sample(t, 0.0), 0.0);
        assert_eq!(sample(t, 15.0), 0.5);
        assert_eq!(sample(t, 30.0), 1.0);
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
    fn the_twist_glow_loops() {
        let mut p = Player::<1>::at_rest(twist_sel::NORMAL);
        p.play(twist_sel::FOCUS, &twist_sel::TRACKS);
        for _ in 0..1000 {
            p.tick(1.0 / 60.0);
        }
        assert!(p.frame >= 109.0 && p.frame < 288.0 && !p.done());
    }
}

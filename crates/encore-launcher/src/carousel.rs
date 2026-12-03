//! A carousel in a hub panel, as the dash's CarouselSlotScene.xur (dash, xzp10) moves one. Its `Images` group has two timelines:
//! RightToLeft (frames 1-62: the next picture slides in from the right while the shown one leaves to the left, ImagesGridPanel Param0
//! 25 -> 0 linearly over frames 1 to 61) and LeftToRight (frames 63-124: the previous picture slides in from the left, Param0 0 -> 25
//! over 63 to 123), eased out as a 360 recording shows (see `at`); the new title shows from a slide's first frame. Up to ten markers (ctl_CarouselMarker) sit 5 units under the slot,
//! 12 apart. On its own it turns forward; the right stick turns it either way. How long a picture stays is not in the files: the user
//! chose 8 seconds. It runs on real time (`tick` takes the seconds that really passed), not on frames drawn: an idle dash draws few.

use crate::art::FPS;

/// Seconds a picture stays before the next slides in (the user's choice).
pub const HOLD: f32 = 8.0;
/// Both slides move over 60 frames (1 -> 61, 63 -> 123) of a 62-frame timeline.
const SLIDE_MOVE: f32 = 60.0;
const SLIDE_LEN: f32 = 62.0;
/// At most this many markers (Marker1..Marker10).
pub const MARKERS: usize = 10;
/// ctl_CarouselMarker (skin.xur): a marker becomes the current one by Normal (frames 1 -> 25) and stops being it by NormalDisable
/// (frames 25 -> 40), both keyed linearly.
const MARKER_IN: f32 = 24.0;
const MARKER_OUT: f32 = 15.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Slide {
    /// Frames since the timeline's start (0..62).
    frame: f32,
    /// RightToLeft (the next picture) or LeftToRight (the previous one).
    forward: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Carousel {
    /// The pictures, by art name (`art:splash-<game>`).
    pub items: Vec<String>,
    cur: usize,
    hold: f32,
    slide: Option<Slide>,
}

impl Carousel {
    pub fn new(items: Vec<String>) -> Carousel {
        Carousel {
            items,
            ..Carousel::default()
        }
    }

    /// New pictures; the shown one stays when it is still there.
    pub fn set_items(&mut self, items: Vec<String>) {
        if items == self.items {
            return;
        }
        let keep = self.items.get(self.cur).and_then(|c| items.iter().position(|i| i == c));
        *self = Carousel::new(items);
        self.cur = keep.unwrap_or(0);
    }

    /// Shows picture `i` (wrapped round) at once, its hold starting.
    pub fn show(&mut self, i: usize) {
        self.cur = i % self.items.len().max(1);
        self.slide = None;
        self.hold = 0.0;
    }

    fn after(&self, forward: bool) -> usize {
        let n = self.items.len().max(1);
        if forward { (self.cur + 1) % n } else { (self.cur + n - 1) % n }
    }

    /// The picture coming in while a slide plays (the shown one otherwise).
    pub fn incoming(&self) -> usize {
        self.slide.map_or(self.cur, |s| self.after(s.forward))
    }

    /// The picture the slot stands for: the incoming one from the moment its slide starts (its title shows from frame 1).
    pub fn shown(&self) -> usize {
        self.incoming()
    }

    /// The picture leaving (or staying) and where the pictures are: how far the leaving one has moved, -1..1 of the slot's width (to the
    /// left is negative). The incoming one sits one width behind it on the other side.
    pub fn at(&self) -> (usize, f32) {
        match self.slide {
            None => (self.cur, 0.0),
            Some(s) => {
                let u = ((s.frame - 1.0) / SLIDE_MOVE).clamp(0.0, 1.0);
                // the shape of a 360 recording (youtube HWaLixLK_5Q at 0:47.6, stepped frame by frame): full speed at once, slowing to a stop,
                // its per-frame movement falling 24, 19, 12, 11, 9, 7, 5, 4 px: a quartic ease-out. The file keys it linearly.
                let p = 1.0 - (1.0 - u).powi(4);
                (self.cur, if s.forward { -p } else { p })
            }
        }
    }

    /// How far marker `i` has the current picture's look: 1 for the shown picture's, 0 for the others. A slide hands it over from its
    /// first frame: the incoming picture's marker takes it over MARKER_IN frames while the leaving one's gives it up over MARKER_OUT.
    pub fn marker(&self, i: usize) -> f32 {
        match self.slide {
            None => f32::from(u8::from(i == self.cur)),
            Some(s) if i == self.after(s.forward) => (s.frame / MARKER_IN).min(1.0),
            Some(s) if i == self.cur => 1.0 - (s.frame / MARKER_OUT).min(1.0),
            Some(_) => 0.0,
        }
    }

    /// How far marker `i`'s picture is through its hold, 0..1: the shown one's time so far, a full one for the picture leaving, none for
    /// the rest (the Encore theme's markers fill with it).
    pub fn progress(&self, i: usize) -> f32 {
        match self.slide {
            None if i == self.cur => (self.hold / HOLD).clamp(0.0, 1.0),
            Some(_) if i == self.cur => 1.0,
            _ => 0.0,
        }
    }

    /// The slide playing: true for RightToLeft (the next picture), false for LeftToRight.
    pub fn direction(&self) -> Option<bool> {
        self.slide.map(|s| s.forward)
    }

    /// Turns by hand (the right stick): the next or the previous picture slides in now. Not while a slide plays.
    pub fn turn(&mut self, forward: bool) -> bool {
        if self.items.len() < 2 || self.slide.is_some() {
            return false;
        }
        self.slide = Some(Slide { frame: 0.0, forward });
        true
    }

    /// Advances `secs` real seconds; true while a slide plays.
    pub fn tick(&mut self, secs: f32) -> bool {
        if self.items.len() < 2 {
            return false;
        }
        match &mut self.slide {
            Some(s) => {
                s.frame += secs * FPS;
                if s.frame >= SLIDE_LEN {
                    let forward = s.forward;
                    self.cur = self.after(forward);
                    self.slide = None;
                    self.hold = 0.0;
                }
                true
            }
            None => {
                self.hold += secs;
                if self.hold >= HOLD {
                    self.slide = Some(Slide { frame: 0.0, forward: true });
                    return true;
                }
                false
            }
        }
    }

    /// Seconds until the next slide starts (None: it never will, or one is playing).
    pub fn wait(&self) -> Option<f32> {
        (self.items.len() > 1 && self.slide.is_none()).then(|| (HOLD - self.hold).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> Carousel {
        Carousel::new(vec!["a".into(), "b".into(), "c".into()])
    }

    #[test]
    fn a_picture_stays_eight_real_seconds_then_the_next_slides_in_over_the_files_frames() {
        let mut c = three();
        // one long tick, as an idle dash gives: 7.99 s pass, nothing moves
        assert!(!c.tick(HOLD - 0.01));
        assert_eq!((c.shown(), c.at()), (0, (0, 0.0)));
        // the hold ends: RightToLeft starts and the slot stands for the next picture at once
        assert!(c.tick(0.01));
        assert_eq!(c.shown(), 1);
        // frame 31, half way through frames 1..61: a quartic ease-out has covered 1 - 0.5^4 = 15/16 of the width
        c.tick(31.0 / FPS);
        let (leaving, moved) = c.at();
        assert_eq!(leaving, 0);
        assert!((moved + 0.9375).abs() < 1e-3, "moved {moved}");
        // past frame 62 the next picture is the shown one and the hold starts again
        c.tick(32.0 / FPS);
        assert!(!c.direction().is_some());
        assert_eq!(c.shown(), 1);
        assert!((c.wait().unwrap() - HOLD).abs() < 1e-3);
    }

    #[test]
    fn the_right_stick_turns_it_back_with_left_to_right() {
        let mut c = three();
        assert!(c.turn(false));
        assert_eq!(c.shown(), 2, "the last picture comes in from the left");
        c.tick(31.0 / FPS);
        let (_, moved) = c.at();
        assert!((moved - 0.9375).abs() < 1e-3, "the leaving picture goes right: {moved}");
        assert!(!c.turn(true), "no second turn while a slide plays");
        c.tick(32.0 / FPS);
        assert_eq!(c.shown(), 2);
    }

    #[test]
    fn the_last_picture_is_followed_by_the_first() {
        let mut c = three();
        for _ in 0..3 {
            c.tick(HOLD);
            c.tick(SLIDE_LEN / FPS);
        }
        assert_eq!(c.shown(), 0);
    }

    #[test]
    fn the_shown_pictures_marker_is_the_current_one_and_a_slide_hands_it_over_at_the_skins_pace() {
        let mut c = three();
        assert_eq!([c.marker(0), c.marker(1), c.marker(2)], [1.0, 0.0, 0.0]);
        c.tick(HOLD);
        // 7.5 frames in: Normal (24 frames) is 7.5/24 done on the incoming marker, NormalDisable (15 frames) half done on the leaving one
        c.tick(7.5 / FPS);
        let (incoming, leaving) = (c.marker(1), c.marker(0));
        assert!((incoming - 7.5 / 24.0).abs() < 1e-3, "incoming {incoming}");
        assert!((leaving - 0.5).abs() < 1e-3, "leaving {leaving}");
        assert_eq!(c.marker(2), 0.0);
        // past 24 frames the hand-over is complete although the slide still plays
        c.tick(17.0 / FPS);
        assert!(c.direction().is_some());
        assert_eq!([c.marker(0), c.marker(1), c.marker(2)], [0.0, 1.0, 0.0]);
    }

    #[test]
    fn one_picture_never_moves() {
        let mut c = Carousel::new(vec!["a".into()]);
        assert!(!c.tick(60.0));
        assert!(!c.turn(true));
        assert_eq!(c.wait(), None);
    }

    #[test]
    fn new_pictures_keep_the_shown_one_when_it_is_still_there() {
        let mut c = three();
        c.tick(HOLD);
        c.tick(SLIDE_LEN / FPS);
        c.set_items(vec!["x".into(), "b".into()]);
        assert_eq!(c.items[c.shown()], "b");
        c.set_items(vec!["y".into()]);
        assert_eq!(c.shown(), 0);
    }
}

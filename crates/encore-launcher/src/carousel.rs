//! A carousel in a hub panel, as the dash's CarouselSlotScene.xur (dash, xzp10) moves one: the next picture slides in from the right
//! while the shown one slides out to the left, linearly over frames 1 to 61 of its 62-frame RightToLeft timeline (ImagesGridPanel
//! Param0 25 -> 0), and the next title shows from the slide's first frame. Up to ten markers (ctl_CarouselMarker) sit 5 units under the
//! slot, 12 apart. How long a picture stays is not in the files: the user chose 8 seconds.

use crate::art::FPS;

/// Seconds a picture stays before the next slides in (the user's choice).
pub const HOLD: f32 = 8.0;
/// CarouselSlotScene: the slide runs from frame 1 to 61; the timeline ends at 62.
const SLIDE_FROM: f32 = 1.0;
const SLIDE_TO: f32 = 61.0;
const SLIDE_END: f32 = 62.0;
/// At most this many markers (Marker1..Marker10).
pub const MARKERS: usize = 10;

#[derive(Clone, Debug, Default)]
pub struct Carousel {
    /// The pictures, by art name (`art:splash-<game>`).
    pub items: Vec<String>,
    cur: usize,
    hold: f32,
    /// Frames into a slide, while one plays.
    slide: Option<f32>,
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

    /// The picture after the shown one.
    pub fn next(&self) -> usize {
        if self.items.is_empty() { 0 } else { (self.cur + 1) % self.items.len() }
    }

    /// The picture the slot stands for: the next one from the moment its slide starts (its title shows from frame 1).
    pub fn shown(&self) -> usize {
        if self.slide.is_some() { self.next() } else { self.cur }
    }

    /// The picture leaving (or staying), and how far the pictures have moved left, 0..1 of the slot's width.
    pub fn at(&self) -> (usize, f32) {
        let f = self.slide.unwrap_or(0.0);
        (self.cur, ((f - SLIDE_FROM) / (SLIDE_TO - SLIDE_FROM)).clamp(0.0, 1.0))
    }

    pub fn sliding(&self) -> bool {
        self.slide.is_some()
    }

    /// Advances `dt` seconds; true while a slide plays.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.items.len() < 2 {
            return false;
        }
        match &mut self.slide {
            Some(f) => {
                *f += dt * FPS;
                if *f >= SLIDE_END {
                    self.cur = self.next();
                    self.slide = None;
                    self.hold = 0.0;
                }
                true
            }
            None => {
                self.hold += dt;
                if self.hold >= HOLD {
                    self.slide = Some(0.0);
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
    fn a_picture_stays_eight_seconds_then_the_next_slides_in_over_the_files_frames() {
        let mut c = three();
        // just short of the hold: nothing moves
        assert!(!c.tick(HOLD - 0.01));
        assert_eq!((c.shown(), c.at()), (0, (0, 0.0)));
        // the hold ends: the slide starts and the slot stands for the next picture at once
        assert!(c.tick(0.01));
        assert!(c.sliding());
        assert_eq!(c.shown(), 1);
        // half way through frames 1..61 (frame 31): half the width
        c.tick(31.0 / FPS);
        let (leaving, moved) = c.at();
        assert_eq!(leaving, 0);
        assert!((moved - 0.5).abs() < 1e-3, "moved {moved}");
        // past frame 62: the next picture is the shown one and the hold starts again
        c.tick(32.0 / FPS);
        assert!(!c.sliding());
        assert_eq!(c.shown(), 1);
        assert!((c.wait().unwrap() - HOLD).abs() < 1e-3);
    }

    #[test]
    fn the_last_picture_is_followed_by_the_first() {
        let mut c = three();
        for _ in 0..3 {
            c.tick(HOLD);
            c.tick(SLIDE_END / FPS);
        }
        assert_eq!(c.shown(), 0);
    }

    #[test]
    fn one_picture_never_moves() {
        let mut c = Carousel::new(vec!["a".into()]);
        assert!(!c.tick(60.0));
        assert_eq!(c.wait(), None);
        assert_eq!(c.shown(), 0);
    }

    #[test]
    fn new_pictures_keep_the_shown_one_when_it_is_still_there() {
        let mut c = three();
        c.tick(HOLD);
        c.tick(SLIDE_END / FPS);
        c.set_items(vec!["x".into(), "b".into()]);
        assert_eq!(c.items[c.shown()], "b");
        c.set_items(vec!["y".into()]);
        assert_eq!(c.shown(), 0);
    }
}

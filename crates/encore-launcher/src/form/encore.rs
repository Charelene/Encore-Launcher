//! A list in the Encore theme (canvas board 17, "Encore theme: Settings"): the FH2MP Guide's page frame (862 wide from x 205, its header
//! with the title, the player's picture and the clock), under it one list 511 high in PANEL, its rows 56 high from 4 down, each with its
//! picture on the left, its value in MUTED on the right and a chevron where it opens a list of its own, the accent's bar on the focused
//! one. A list of choices and an On / Off pair mark the one in use with the Guide's radio glyph, as the board's Theme list does.
//!
//! The rows, their order and what they do are the 360 layout's (form.rs); only the drawing and the pointer's geometry are this file's.
//! The list scrolls as the 360's does, nine rows to its window. My additions (the board has neither): the focused row's note, or what
//! the screen just did, as two lines under the legend; and the Guide's scroll marks at the legend line's right end.

use super::{Form, Kind, ROW_H as ROW_360, VISIBLE};
use crate::art::{R, Surface, r};
use crate::encore::{self, FRAME, Lead, Row};
use crate::theme::Theme;

const LIST_TOP: f32 = 96.0;
const LIST_H: f32 = 511.0;
const PAD_TOP: f32 = 4.0;
const ROW_H: f32 = 56.0;
/// The legend's line: 10 under the list, its 19 px line box centred on it.
pub const LEGEND: (f32, f32) = (FRAME.x + 27.0, LIST_TOP + LIST_H + 10.0 + 13.0);
/// The note's first line, under the legend (mine).
const NOTE_Y: f32 = LEGEND.1 + 22.0;

const RADIO_ON: u32 = 0xe837;
const RADIO_OFF: u32 = 0xe836;
const CHEVRON: u32 = 0xe5cc;
const MORE_UP: u32 = 0xe5ce;
const MORE_DOWN: u32 = 0xe5cf;

impl Form {
    /// The rows' window: the list under its 4-unit pad, nine rows.
    fn encore_window(&self) -> R {
        r(FRAME.x, LIST_TOP + PAD_TOP, FRAME.w, VISIBLE as f32 * ROW_H)
    }

    /// Row `i` where it is drawn now: the 360 layout's scroll, which counts its own 47-unit rows, at this list's 56.
    fn encore_row(&self, i: usize) -> R {
        let scrolled = self.scroll / ROW_360 * ROW_H;
        r(FRAME.x, LIST_TOP + PAD_TOP + i as f32 * ROW_H - scrolled, FRAME.w, ROW_H)
    }

    pub(super) fn encore_hit(&self, x: f32, y: f32) -> Option<usize> {
        if !self.encore_window().contains(x, y) {
            return None;
        }
        (0..self.rows.len()).find(|&i| self.encore_row(i).contains(x, y))
    }

    /// Whether row `i` is the one in use: the chosen radio, or in a list of choices the one the setting names.
    fn in_use(&self, i: usize) -> bool {
        let row = &self.rows[i];
        if self.kind == Kind::Radio {
            return row.checked;
        }
        self.tag.starts_with("choice:") && self.setting.as_deref() == Some(row.label.as_str())
    }

    pub(super) fn draw_encore(&self, s: &Surface, th: &Theme, op: f32) {
        if op <= 0.0 {
            return;
        }
        let g = &th.guide;
        encore::header(s, FRAME, &self.title, 408.0, &crate::art::worn_picture(), op);
        s.fill(r(FRAME.x, LIST_TOP, FRAME.w, LIST_H), g.n.panel, op);
        let clip = s.p.clip_rect().intersect(s.rect(self.encore_window()));
        let list = Surface {
            p: s.p.with_clip_rect(clip),
            origin: s.origin,
            s: s.s,
            art: s.art,
            ctx: s.ctx.clone(),
        };
        let choices = self.kind == Kind::Radio || self.tag.starts_with("choice:");
        // a list that is not settings (news, notices) shows each item's text under the legend, not on its row
        let values = !self.current.is_empty();
        if self.focus < self.rows.len() {
            encore::bar(&list, g, self.encore_row(self.focus), op);
        }
        for i in self.shown() {
            let row = &self.rows[i];
            let lead = if choices {
                Lead::Glyph(if self.in_use(i) { RADIO_ON } else { RADIO_OFF })
            } else {
                match &row.icon {
                    Some(name) => Lead::Picture(name, row.tint),
                    None => Lead::None,
                }
            };
            let value = if values { row.value.as_deref().unwrap_or("") } else { "" };
            let it = Row {
                label: &row.label,
                value,
                lead,
                trail: row.more.then_some(CHEVRON),
                trail_c: None,
                enabled: row.enabled,
            };
            encore::row(&list, g, self.encore_row(i), &encore::LIST, &it, i == self.focus, op);
        }
        let (up, down) = self.scroll_marks();
        let (right, cy) = (FRAME.x + FRAME.w - 14.0, LEGEND.1);
        let col = crate::guideui::alpha(g.n.muted3, op);
        if down {
            crate::guideui::icon_mid(s, 28.0, right, cy, col, MORE_DOWN);
        }
        if up {
            crate::guideui::icon_mid(s, 28.0, right - 28.0, cy, col, MORE_UP);
        }
        let focused = self.rows.get(self.focus);
        let note = focused
            .and_then(|row| row.note.as_ref())
            .or(self.message.as_ref())
            .or(self.body.as_ref())
            .or_else(|| focused.and_then(|row| row.value.as_ref()).filter(|_| !values));
        if let Some(note) = note {
            encore::para(s, 18.0, FRAME.x + 27.0, NOTE_Y, FRAME.w - 54.0, 2, g.n.muted, note, op);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Row as FormRow;
    use super::*;

    fn list(n: usize, tag: &str) -> Form {
        let rows = (0..n).map(|i| FormRow::new(i.to_string(), format!("Row {i}"))).collect();
        let f = Form::new(tag, "List", rows, "Current Setting", 0);
        f.drawn_encore.set(true);
        f
    }

    /// Board 17: rows 56 high from 4 under the list's top (y 96), nine to the window; the pointer finds them there once drawn so.
    #[test]
    fn the_pointer_finds_board_17s_rows_and_follows_the_scroll() {
        let mut f = list(12, "preferences");
        assert_eq!(f.hit(300.0, 100.0 + 10.0), Some(0));
        assert_eq!(f.hit(300.0, 100.0 + 56.0 + 10.0), Some(1));
        assert_eq!(f.hit(300.0, 98.0), None, "the pad above the rows");
        assert_eq!(f.hit(150.0, 120.0), None, "left of the frame");
        assert_eq!(f.encore_legend(), Some(LEGEND));
        // down to the last row: the window scrolls three rows, as the 360's list does
        for _ in 0..11 {
            f.step(true);
        }
        f.snap();
        assert_eq!(f.focus, 11);
        assert_eq!(f.hit(300.0, 100.0 + 8.0 * 56.0 + 10.0), Some(11));
        assert_eq!(f.hit(300.0, 100.0 + 10.0), Some(3));
    }

    #[test]
    fn a_list_of_choices_marks_the_one_in_use() {
        let mut f = list(3, "choice:theme");
        f.setting = Some("Row 2".into());
        assert_eq!((0..3).map(|i| f.in_use(i)).collect::<Vec<_>>(), [false, false, true]);
        let mut radio = list(2, "toggle:sounds").kind(Kind::Radio);
        radio.rows[0].checked = true;
        assert!(radio.in_use(0) && !radio.in_use(1));
        assert!(!list(2, "preferences").in_use(0), "a list of settings marks nothing");
    }
}

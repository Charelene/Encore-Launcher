//! The Lobbies screen in the Encore look (canvas board 28, on board 15's frame: the FH2MP Guide's Community page): the Guide's page frame
//! with the screen's name, under it the tab strip 42 high with its one tab, Lobbies, across all of it (its icon, name and count, as
//! community.cpp draw_community draws a page with one tab), then the list 469 high in PANEL, its rows 46 high: the lobby's glyph square,
//! its mode, the state glyph, its map or what it is doing and, on the right, how full it is. The rows and their words are lobbies.rs's
//! (lobbies/lobby.rs); only the drawing and the pointer's geometry are this file's. A lobby is board 27 (lobby.rs draw_encore_lobby).

use encore_core::i18n::FluentValue;

use super::Lobbies;
use crate::art::{Al, Surface, r, rgb};
use crate::encore::{self, FRAME, WHITE};
use crate::guideui as gui;
use crate::theme::Theme;

pub(super) const TABS_Y: f32 = 96.0;
const TABS_H: f32 = 42.0;
const LIST_Y: f32 = TABS_Y + TABS_H;
const LIST_H: f32 = 469.0;
const ROW_H: f32 = 46.0;
/// Rows the list shows whole.
pub const ROWS: usize = (LIST_H / ROW_H) as usize;
/// The legend's line: 10 under the list, its 19 px line box centred on it.
const LEGEND: (f32, f32) = (FRAME.x + 27.0, LIST_Y + LIST_H + 10.0 + 13.0);
/// Board 27's lobby (board 16's card): its tabs 56 high, its body 455 high under them, two columns of 431, rows 50 high from 4 down.
pub(super) const CARD_TABS_H: f32 = 56.0;
pub(super) const CARD_Y: f32 = TABS_Y + CARD_TABS_H;
pub(super) const CARD_H: f32 = 455.0;
pub(super) const CARD_COL: f32 = 431.0;
pub(super) const CARD_ROW: f32 = 50.0;
pub(super) const CARD_LEGEND: (f32, f32) = (FRAME.x + 27.0, CARD_Y + CARD_H + 10.0 + 13.0);

const I_SCHEDULE: u32 = 0xe8b5;
const I_FLAG: u32 = 0xe153;
const I_GROUP: u32 = 0xe7ef;
const I_BLOCK: u32 = 0xe14b;
/// A state glyph at rest (the board's #e8e9eb).
const QUIET: crate::art::Rgba = rgb(0xe8, 0xe9, 0xeb);

/// A row as the board draws it: the three lines and the state glyph, and whether it is lit (a spot held there, or room in it).
struct Line {
    text: [String; 3],
    glyph: u32,
    on: bool,
}

impl Lobbies {
    /// The tab's count (the board's "2 open"): the lobbies open.
    pub(super) fn count(&self) -> (String, i64) {
        let n = self.rooms().len() as i64;
        (self.words.strings.tr_args("lobbies-open", &[("count", FluentValue::from(n))]), n)
    }

    fn lines(&self) -> Vec<Line> {
        let hold = self.lobbies.as_ref().and_then(|l| l.hold.as_ref());
        self.rooms()
            .iter()
            .map(|room| {
                let held = self.hold_left().is_some() && hold.is_some_and(|h| h.id == room.id);
                Line {
                    text: self.lobby_lines(room),
                    glyph: if held {
                        I_SCHEDULE
                    } else if room.full() {
                        I_BLOCK
                    } else {
                        I_GROUP
                    },
                    on: held || !room.full(),
                }
            })
            .collect()
    }

    pub(super) fn encore_hit(&self, x: f32, y: f32) -> Option<usize> {
        let list = r(FRAME.x, LIST_Y, FRAME.w, ROWS as f32 * ROW_H);
        if !list.contains(x, y) {
            return None;
        }
        let i = self.top + ((y - LIST_Y) / ROW_H) as usize;
        (i < self.rooms().len()).then_some(i)
    }

    pub(super) fn draw_encore(&self, s: &Surface, th: &Theme, op: f32) {
        if op <= 0.0 {
            return;
        }
        let g = &th.guide;
        encore::header(s, FRAME, &self.words.title, 408.0, &crate::art::player_picture(self.gamerpic), op);
        // the tab strip: its one tab across all of it, drawn as the chosen tab is (its icon and name 27 in, 14 apart)
        let cy = TABS_Y + TABS_H / 2.0;
        s.fill(r(FRAME.x, TABS_Y, FRAME.w, TABS_H), g.n.panel, op);
        gui::icon_mid(s, 28.0, FRAME.x + 27.0 + 14.0, cy, gui::alpha(WHITE, op), I_FLAG);
        let words = if self.waiting() {
            self.words.title.clone()
        } else {
            format!("{} ({})", self.words.title, self.count().0)
        };
        encore::text(
            s,
            22.0,
            FRAME.x + 27.0 + 28.0 + 14.0,
            cy,
            FRAME.w - 27.0 - 42.0 - 14.0,
            Al::Start,
            WHITE,
            &words,
            op,
        );
        // the list
        s.fill(r(FRAME.x, LIST_Y, FRAME.w, LIST_H), g.n.panel, op);
        let lines = self.lines();
        if self.waiting() {
            // in the middle of the list
            encore::spinner(s, FRAME.x + FRAME.w / 2.0, LIST_Y + LIST_H / 2.0, 28.0, self.lobbies_age, g.n.muted, op);
        } else if lines.is_empty() {
            let why = self.lobbies_why.as_deref().unwrap_or(&self.words.no_lobbies);
            encore::text(
                s,
                22.0,
                FRAME.x + 27.0,
                LIST_Y + ROW_H / 2.0,
                FRAME.w - 54.0,
                Al::Start,
                g.n.muted,
                why,
                op,
            );
        }
        for (i, l) in lines.iter().enumerate().skip(self.top).take(ROWS) {
            let y = LIST_Y + (i - self.top) as f32 * ROW_H;
            self.encore_row(s, th, y, l, i == self.focus, op);
        }
        // the legend (no LB RB: there is one tab), and the scroll marks at its right end
        let keys: Vec<(&str, String)> = self
            .legend()
            .into_iter()
            .map(|(k, w)| {
                let key = match k {
                    'A' => "A",
                    'B' => "B",
                    _ => "Y",
                };
                (key, w)
            })
            .collect();
        encore::legend(s, g, &keys, LEGEND.0, LEGEND.1, op);
        let col = gui::alpha(g.n.muted3, op);
        let right = FRAME.x + FRAME.w - 14.0;
        if self.top + ROWS < lines.len() {
            gui::icon_mid(s, 28.0, right, LEGEND.1, col, 0xe5cf);
        }
        if self.top > 0 {
            gui::icon_mid(s, 28.0, right - 28.0, LEGEND.1, col, 0xe5ce);
        }
    }

    /// One row (board 15): 12 in, the glyph square 36 square; the mode 14 after it in 330; the state glyph 30 after that; the map or what
    /// the lobby is doing 40 after the glyph; how full it is on the right, 19 px, 22 in from the edge.
    fn encore_row(&self, s: &Surface, th: &Theme, y: f32, l: &Line, lit: bool, op: f32) {
        let g = &th.guide;
        let a = r(FRAME.x, y, FRAME.w, ROW_H);
        if lit {
            encore::bar(s, g, a, op);
        } else {
            s.fill(r(a.x, a.y + a.h - 1.0, a.w, 1.0), g.n.line, op);
        }
        let cy = y + (ROW_H - 1.0) / 2.0;
        let fg = if lit {
            g.ink
        } else if l.on {
            WHITE
        } else {
            g.n.muted
        };
        let meta = if lit { g.ink } else { g.n.muted };
        let pr = r(a.x + 12.0, cy - 18.0, 36.0, 36.0);
        s.fill(pr, g.n.tab, op);
        gui::icon_mid(s, 28.0, pr.x + 18.0, cy, gui::alpha(WHITE, op), I_FLAG);
        let name_x = pr.x + 36.0 + 14.0;
        encore::text(s, 22.0, name_x, cy, 330.0 - 14.0, Al::Start, fg, &l.text[0], op);
        let glyph_x = pr.x + 36.0 + 330.0 + 30.0;
        let gc = if lit {
            g.ink
        } else if l.on {
            g.bright
        } else {
            QUIET
        };
        gui::icon_mid(s, 26.0, glyph_x + 13.0, cy, gui::alpha(gc, op), l.glyph);
        let right = a.x + a.w - 22.0;
        let mw = if l.text[2].is_empty() {
            0.0
        } else {
            encore::text(s, 19.0, right, cy, 200.0, Al::End, meta, &l.text[2], op) + 16.0
        };
        let status_x = glyph_x + 26.0 + 40.0;
        encore::text(s, 22.0, status_x, cy, (right - mw - status_x).max(0.0), Al::Start, fg, &l.text[1], op);
    }
}

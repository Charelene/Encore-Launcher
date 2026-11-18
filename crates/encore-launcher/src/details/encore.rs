//! Game Details in the Encore theme (canvas board 18, "Encore theme: Game Details (overview, options, saves, setup)"): the Guide's page
//! frame with the game's name, the Community tab strip with one tab per page (the chosen one 388 wide with its icon and name, the others
//! sharing the rest with their icon), then one panel 469 high: the page's rows 50 high under the accent's bar, each with its value and
//! its icon on the right; on the overview the rows take the left half and the right holds the game's card (its name and state on the
//! accent, the facts under it) over the pane with the players online.
//!
//! The pages, their items and what they do are details.rs's; this file draws them and finds them under the pointer. A save list and its
//! three actions are one list here (the board's Saves page), walked straight down. The Achievements page has no board yet and keeps the
//! 360 layout. My additions (the board has neither): the saves' empty line under the legend, and a part's needed version beside the
//! installed one on Setup ("24 · needs 25" is the board's).

use super::{Details, OptKey, Page, Target};
use crate::art::{Al, R, Rgba, Surface, r, rgb};
use crate::encore::{self, FRAME, Lead, Row, WHITE};
use crate::guideui as gui;
use crate::theme::Theme;

const TABS_Y: f32 = 96.0;
const TABS_H: f32 = 42.0;
const TAB_ON_W: f32 = 388.0;
const BODY_Y: f32 = TABS_Y + TABS_H;
const BODY_H: f32 = 469.0;
const ROW_H: f32 = 50.0;
const HALF: f32 = 431.0;
/// Rows the panel shows whole.
const ROWS: usize = ((BODY_H - 4.0) / ROW_H) as usize;
/// The legend's line: 10 under the panel, its 19 px line box centred on it.
pub const LEGEND: (f32, f32) = (FRAME.x + 27.0, BODY_Y + BODY_H + 10.0 + 13.0);
const NOTE_Y: f32 = LEGEND.1 + 22.0;

/// Board 18's rows: 23 px words, the value 19 px, the icon 26 in a 28 box, 14 apart.
const SIZES: encore::Sizes = encore::Sizes {
    label: 23.0,
    lead: 0.0,
    trail: 28.0,
    icon: 26.0,
    value: 19.0,
    gap: 14.0,
};

/// The board's red for a part that is not right (its #ff6b6b).
const BAD: Rgba = rgb(0xff, 0x6b, 0x6b);

const I_PLAY: u32 = 0xe037;
const I_WIFI_OFF: u32 = 0xe648;
const I_PUBLIC: u32 = 0xe80b;
const I_REDEEM: u32 = 0xe8b1;
const I_CHEVRON: u32 = 0xe5cc;
const I_PERSON: u32 = 0xe7fd;
const I_SAVE: u32 = 0xe161;
const I_DOWNLOAD: u32 = 0xe2c4;
const I_UPLOAD: u32 = 0xe2c6;
const I_HISTORY: u32 = 0xe889;
const I_OK: u32 = 0xe86c;
const I_ERROR: u32 = 0xe000;
const I_BUILD: u32 = 0xe869;
const I_LOCK: u32 = 0xe897;
const I_BOX_ON: u32 = 0xe834;
const I_BOX_OFF: u32 = 0xe835;
const I_GROUP: u32 = 0xe7ef;

/// A page's tab icon (the board's sports_esports, tune, save, build; the trophy and extension for FH2's two more).
fn tab_icon(p: Page) -> u32 {
    match p {
        Page::Overview => 0xea28,
        Page::Achievements => gui::I_TROPHY,
        Page::Mods => 0xe87b,
        Page::Options => 0xe429,
        Page::Saves => I_SAVE,
        Page::Setup => I_BUILD,
    }
}

/// A page's name as a tab says it: the 360's twist writes them in lower case, the Guide's tabs start with a capital (Unicode's, so any
/// language that has one).
fn capital(name: &str) -> String {
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// One drawn row: what it is (None: a line of the setup table, only looked at), its words, value, icon and the icon's colour.
struct Line {
    target: Option<Target>,
    label: String,
    value: String,
    icon: Option<u32>,
    icon_c: Option<Rgba>,
    enabled: bool,
}

impl Details {
    /// Whether this page is drawn in the Encore theme's layout (all but the achievements, which have no board yet).
    pub(super) fn encore_page(&self, th: &Theme) -> bool {
        th.encore && self.pages[self.page] != Page::Achievements
    }

    /// The tabs' boxes: the chosen one 388 wide, the others sharing the rest.
    fn encore_tabs(&self) -> Vec<R> {
        let n = self.pages.len();
        let other = if n > 1 { (FRAME.w - TAB_ON_W) / (n - 1) as f32 } else { 0.0 };
        let mut x = FRAME.x;
        (0..n)
            .map(|i| {
                let w = if i == self.page { TAB_ON_W } else { other };
                let a = r(x, TABS_Y, w, TABS_H);
                x += w;
                a
            })
            .collect()
    }

    /// The page's rows in order, as board 18 lists them.
    fn encore_lines(&self, bright: Rgba) -> Vec<Line> {
        let line = |target: Option<Target>, label: &str, value: &str, icon: Option<u32>, icon_c: Option<Rgba>, enabled: bool| Line {
            target,
            label: label.to_string(),
            value: value.to_string(),
            icon,
            icon_c,
            enabled,
        };
        match self.pages[self.page] {
            Page::Overview => self
                .tiles
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let icon = match t.act {
                        Some(super::Act::Play) => I_PLAY,
                        Some(super::Act::Offline) => I_WIFI_OFF,
                        Some(super::Act::Link(_)) if t.label == "Patreon" => I_REDEEM,
                        Some(super::Act::Link(_)) => I_PUBLIC,
                        _ => I_CHEVRON,
                    };
                    line(Some(Target::Tile(i)), &t.label, "", Some(icon), Some(WHITE), t.enabled)
                })
                .collect(),
            Page::Options => self
                .opts
                .iter()
                .enumerate()
                .map(|(i, o)| line(Some(Target::Opt(i)), &o.label, &o.by, Some(I_CHEVRON), None, true))
                .collect(),
            Page::Mods => self
                .mods
                .iter()
                .enumerate()
                .map(|(i, o)| {
                    let (icon, c) = match o.key {
                        OptKey::Required => (I_LOCK, None),
                        _ if o.on => (I_BOX_ON, Some(bright)),
                        _ => (I_BOX_OFF, Some(WHITE)),
                    };
                    let value = if o.key == OptKey::Required {
                        format!("{} · {}", self.required, o.by)
                    } else {
                        o.by.clone()
                    };
                    line(Some(Target::Mod(i)), &o.label, &value, Some(icon), c, true)
                })
                .collect(),
            Page::Saves => {
                let mut v: Vec<Line> = self
                    .saves
                    .iter()
                    .enumerate()
                    .map(|(i, sv)| {
                        let icon = if sv.mine { I_PERSON } else { I_SAVE };
                        line(Some(Target::Save(i)), &sv.name, &sv.sub, Some(icon), Some(WHITE), true)
                    })
                    .collect();
                for (i, t) in self.save_tiles.iter().enumerate() {
                    let icon = match t.act {
                        Some(super::Act::ImportSave) => I_DOWNLOAD,
                        Some(super::Act::ExportSave) => I_UPLOAD,
                        _ => I_HISTORY,
                    };
                    v.push(line(Some(Target::SaveTile(i)), &t.label, "", Some(icon), Some(WHITE), t.enabled));
                }
                v
            }
            Page::Setup => {
                let mut v: Vec<Line> = match &self.report {
                    Some(rep) => super::setup_rows(&rep.lines)
                        .into_iter()
                        .zip(&self.setup_values)
                        .map(|(l, value)| {
                            let (icon, c) = match l.3 {
                                Some(true) => (Some(I_OK), Some(bright)),
                                Some(false) => (Some(I_ERROR), Some(BAD)),
                                None => (None, None),
                            };
                            line(None, &l.0, value, icon, c, true)
                        })
                        .collect(),
                    None => Vec::new(),
                };
                v.push(line(
                    Some(Target::Repair),
                    &self.repair_label,
                    "",
                    Some(I_BUILD),
                    Some(WHITE),
                    !self.repairing,
                ));
                v
            }
            Page::Achievements => Vec::new(),
        }
    }

    /// The rows' width: the overview's left half, else the whole panel.
    fn encore_rows_w(&self) -> f32 {
        if self.pages[self.page] == Page::Overview { HALF } else { FRAME.w }
    }

    /// The first row in view: the list scrolls only as far as keeps the focused row inside its nine.
    fn encore_top(&self, lines: &[Line]) -> usize {
        let at = lines.iter().position(|l| l.target == Some(self.current())).unwrap_or(0);
        (at + 1).saturating_sub(ROWS)
    }

    /// The pointer: a tab (1000 + page) or a row's target.
    pub(super) fn encore_hit(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(i) = self.encore_tabs().iter().position(|t| t.contains(x, y)) {
            return Some(1000 + i);
        }
        let top = BODY_Y + 4.0;
        if !r(FRAME.x, top, self.encore_rows_w(), BODY_H - 4.0).contains(x, y) {
            return None;
        }
        let lines = self.encore_lines(WHITE);
        let i = self.encore_top(&lines) + ((y - top) / ROW_H) as usize;
        lines.get(i).and_then(|l| l.target).map(Target::id)
    }

    /// Up and down on the Saves page walk the saves and then their three actions as one list (board 18), stopping at its ends.
    pub(super) fn encore_saves_step(&mut self, down: bool) {
        let all: Vec<Target> = (0..self.saves.len())
            .map(Target::Save)
            .chain((0..self.save_tiles.len()).map(Target::SaveTile))
            .collect();
        let at = all.iter().position(|t| *t == self.current()).unwrap_or(0);
        let to = if down {
            (at + 1).min(all.len().saturating_sub(1))
        } else {
            at.saturating_sub(1)
        };
        if let Some(t) = all.get(to) {
            self.move_to(*t);
        }
    }

    pub(super) fn draw_encore(&self, s: &Surface, th: &Theme, op: f32) {
        let g = &th.guide;
        encore::header(s, FRAME, self.game.name(), 408.0, &crate::art::player_picture(self.gamerpic), op);
        // the tab strip
        let cy = TABS_Y + TABS_H / 2.0;
        for (i, a) in self.encore_tabs().into_iter().enumerate() {
            let on = i == self.page;
            s.fill(a, if on { g.n.panel } else { g.n.tab }, op);
            let fg = if on { WHITE } else { g.n.tab_text };
            let icon = tab_icon(self.pages[i]);
            if on {
                gui::icon_mid(s, 28.0, a.x + 27.0 + 14.0, cy, gui::alpha(fg, op), icon);
                encore::text(
                    s,
                    22.0,
                    a.x + 27.0 + 42.0,
                    cy,
                    a.w - 27.0 - 42.0 - 14.0,
                    Al::Start,
                    fg,
                    &capital(&self.names[i]),
                    op,
                );
            } else {
                gui::icon_mid(s, 28.0, a.x + a.w / 2.0, cy, gui::alpha(fg, op), icon);
            }
        }
        // the rows
        s.fill(r(FRAME.x, BODY_Y, FRAME.w, BODY_H), g.n.panel, op);
        let w = self.encore_rows_w();
        let current = self.current();
        let lines = self.encore_lines(g.bright);
        let first = self.encore_top(&lines);
        for (i, l) in lines.iter().enumerate().skip(first).take(ROWS) {
            let a = r(FRAME.x, BODY_Y + 4.0 + (i - first) as f32 * ROW_H, w, ROW_H);
            let lit = l.target == Some(current);
            if lit {
                encore::bar(s, g, a, op);
            }
            let row = Row {
                label: &l.label,
                value: &l.value,
                lead: Lead::None,
                trail: l.icon,
                trail_c: l.icon_c,
                enabled: l.enabled,
            };
            encore::row(s, g, a, &SIZES, &row, lit, op);
        }
        // the Guide's scroll marks at the legend line's right end
        let col = gui::alpha(g.n.muted3, op);
        let right = FRAME.x + FRAME.w - 14.0;
        if first + ROWS < lines.len() {
            gui::icon_mid(s, 28.0, right, LEGEND.1, col, 0xe5cf);
        }
        if first > 0 {
            gui::icon_mid(s, 28.0, right - 28.0, LEGEND.1, col, 0xe5ce);
        }
        if self.pages[self.page] == Page::Overview {
            self.draw_encore_card(s, th, op);
        }
        if self.pages[self.page] == Page::Saves && self.saves.is_empty() {
            encore::para(s, 18.0, FRAME.x + 27.0, NOTE_Y, FRAME.w - 54.0, 2, g.n.muted, &self.no_saves, op);
        }
    }

    /// The overview's right half: the game's card on RAISED (its title bar on the accent: the name and the state, Ready or Needs
    /// Repair, or what Play or Repair is doing; the facts under it, their values in MUTED) over the pane with the players online.
    fn draw_encore_card(&self, s: &Surface, th: &Theme, op: f32) {
        let g = &th.guide;
        let (x, w) = (FRAME.x + HALF + 14.0, HALF - 28.0);
        let y = BODY_Y + 14.0;
        let fact_step = 21.0 * 4.0 / 3.0 + 6.0;
        let facts_h = 20.0 + self.facts.len() as f32 * fact_step - 6.0;
        s.fill(r(x, y, w, 46.0 + facts_h), g.n.raised, op);
        s.fill(r(x, y, w, 46.0), g.accent, op);
        // the state on the right of the title bar
        let state = self
            .busy
            .as_ref()
            .or(self.install.as_ref())
            .cloned()
            .or_else(|| self.state.as_ref().map(|s| s.1.clone()));
        let mut right = x + w - 16.0;
        if let Some(st) = &state {
            let sw = encore::text(s, 19.0, right, y + 23.0, w * 0.45, Al::End, g.ink, st, op);
            right -= sw + 8.0;
            let ok = self.busy.is_none() && self.install.is_none() && self.report.as_ref().is_some_and(|r| r.ready());
            let icon = match (&self.busy, &self.install, &self.report) {
                (None, None, Some(_)) if ok => I_OK,
                (None, None, Some(_)) => I_ERROR,
                _ => I_BUILD,
            };
            gui::icon_mid(s, 26.0, right - 13.0, y + 23.0, gui::alpha(g.ink, op), icon);
            right -= 26.0 + 12.0;
        }
        let name_r = r(x + 16.0, y, (right - x - 16.0).max(0.0), 46.0);
        s.text(
            self.game.name(),
            name_r,
            18.75,
            crate::art::Face::Bold,
            g.ink,
            [0; 4],
            Al::Start,
            Al::Center,
            op,
        );
        let mut fy = y + 46.0 + 10.0 + 14.0;
        for (_, k, v) in &self.facts {
            let kw = encore::text(s, 21.0, x + 16.0, fy, w - 32.0, Al::Start, WHITE, k, op);
            encore::text(s, 21.0, x + w - 16.0, fy, (w - 32.0 - kw - 12.0).max(0.0), Al::End, g.n.muted, v, op);
            fy += fact_step;
        }
        // the pane, its line at the foot
        let top = y + 46.0 + facts_h + 14.0;
        s.fill(r(x, top, w, BODY_Y + BODY_H - 14.0 - top), g.n.pane, op);
        if !self.pane.is_empty() {
            let py = BODY_Y + BODY_H - 14.0 - 16.0 - 15.0;
            gui::icon_mid(s, 24.0, x + 20.0 + 12.0, py, gui::alpha(g.bright, op), I_GROUP);
            encore::text(s, 22.0, x + 20.0 + 32.0, py, w - 72.0, Al::Start, WHITE, &self.pane, op);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Act, Game, Report};
    use super::*;
    use crate::pad::PadEvent;
    use encore_core::i18n::Strings;

    fn encore(page: Page) -> Details {
        let strings = Strings::new("en-US");
        let d = Details::new(Game::Fh3, &strings, true, "", 0, page);
        d.drawn_encore.set(true);
        d
    }

    /// Board 18: the tabs from y 96 (the chosen one 388 wide), the rows 50 high from 4 under the panel's top at 138; the overview's in
    /// the left half, the others across the panel.
    #[test]
    fn the_pointer_finds_board_18s_tabs_and_rows() {
        let d = encore(Page::Overview);
        assert_eq!(d.hit(300.0, 110.0), Some(1000), "the chosen tab");
        assert_eq!(d.hit(205.0 + 388.0 + 10.0, 110.0), Some(1001), "Options, after it");
        assert_eq!(d.hit(300.0, 142.0 + 10.0), Some(Target::Tile(0).id()));
        assert_eq!(d.hit(300.0, 142.0 + 50.0 + 10.0), Some(Target::Tile(1).id()));
        assert_eq!(d.hit(800.0, 142.0 + 10.0), None, "the game's card");
        let d = encore(Page::Options);
        assert_eq!(d.hit(800.0, 142.0 + 50.0 + 10.0), Some(Target::Opt(1).id()));
        assert_eq!(d.encore_legend(), Some(LEGEND));
    }

    #[test]
    fn a_row_acts_at_once_and_the_saves_are_one_list() {
        let mut d = encore(Page::Overview);
        d.pad(PadEvent::A);
        assert!(matches!(d.activated, Some(Act::Play)), "no press to wait for");
        let mut d = encore(Page::Saves);
        // the saves this home has, then the three actions: walked straight down, stopping at the end
        let n = d.saves.len();
        let mut seen = vec![d.current()];
        for _ in 0..n + 4 {
            d.pad(PadEvent::Down);
            if seen.last() != Some(&d.current()) {
                seen.push(d.current());
            }
        }
        let want: Vec<Target> = (0..n).map(Target::Save).chain((0..3).map(Target::SaveTile)).collect();
        assert_eq!(seen, want);
        d.pad(PadEvent::Up);
        assert_eq!(d.current(), Target::SaveTile(1));
        let first = (n + 2).saturating_sub(ROWS);
        assert_eq!(d.hit(300.0, 142.0 + (n + 1 - first) as f32 * 50.0 + 10.0), Some(Target::SaveTile(1).id()));
    }

    #[test]
    fn setup_says_what_is_there_and_what_it_needs() {
        let strings = Strings::new("en-US");
        let mut d = encore(Page::Setup);
        let line = |p: &str, have: &str, need: &str, ok: Option<bool>| (p.to_string(), have.to_string(), need.to_string(), ok);
        d.set_report(
            Report {
                lines: vec![
                    line("FH3MP shim", "24", "25", Some(false)),
                    line("Azimuth folder", "not chosen", "choose it in Settings", Some(false)),
                    line("Forza Horizon 3", "1.0.125.0", "", Some(true)),
                ],
                reachable: true,
                players: Some(23),
            },
            &strings,
        );
        assert_eq!(d.setup_values, ["24 · needs 25", "not chosen · choose it in Settings", "1.0.125.0"]);
        assert_eq!(d.pane, "23 online");
        // the table's lines are only looked at: the pointer finds Repair alone
        assert_eq!(d.hit(300.0, 142.0 + 10.0), None);
        assert_eq!(d.hit(300.0, 142.0 + 3.0 * 50.0 + 10.0), Some(Target::Repair.id()));
        assert_eq!(capital("overview"), "Overview");
    }
}

//! Friends, Messages and Lobbies in the Encore theme (canvas board 15, "Encore theme: Friends, Messages, Lobbies (the FH2MP Guide's
//! Community)"): the Guide's page frame with the tab's name, under it the Community tab strip 42 high (the chosen tab 388 wide with its
//! icon, name and count, the others 237 with their icon and count), then the list 469 high in PANEL, its rows 46 high: the player's
//! picture 36 square, the name, the presence glyph, what they are doing and, on the right, the game or when they were last here. The
//! rows, their order and words are social.rs's (the Guide's community.cpp); only the drawing and the pointer's geometry are this file's.
//! A player's card is board 16 (draw_encore_card); a conversation and the keyboard keep social.rs's look until their Encore boards are
//! built.

use encore_core::community::{Chat, Presence};
use encore_core::i18n::FluentValue;

use super::{FRIENDS, Kind, LOBBIES, MESSAGES, Pic, Social, socialnet};
use crate::art::{Al, Face, Surface, r, rgb};
use crate::encore::{self, FRAME, WHITE};
use crate::guideui as gui;
use crate::theme::Theme;

pub(super) const TABS_Y: f32 = 96.0;
const TABS_H: f32 = 42.0;
const TAB_ON_W: f32 = 388.0;
const TAB_OFF_W: f32 = 237.0;
const LIST_Y: f32 = TABS_Y + TABS_H;
const LIST_H: f32 = 469.0;
const ROW_H: f32 = 46.0;
/// Rows the list shows whole.
pub const ROWS: usize = (LIST_H / ROW_H) as usize;
/// The legend's line: 10 under the list, its 19 px line box centred on it.
const LEGEND: (f32, f32) = (FRAME.x + 27.0, LIST_Y + LIST_H + 10.0 + 13.0);
/// Board 16's card: its tabs 56 high, its body 455 high under them, two columns of 431, rows 50 high from 4 down.
pub(super) const CARD_TABS_H: f32 = 56.0;
pub(super) const CARD_Y: f32 = TABS_Y + CARD_TABS_H;
pub(super) const CARD_H: f32 = 455.0;
pub(super) const CARD_COL: f32 = 431.0;
pub(super) const CARD_ROW: f32 = 50.0;
pub(super) const CARD_LEGEND: (f32, f32) = (FRAME.x + 27.0, CARD_Y + CARD_H + 10.0 + 13.0);

const I_PERSON: u32 = 0xe7fd;
const I_PERSON_ADD: u32 = 0xe7fe;
const I_SCHEDULE: u32 = 0xe8b5;
const I_MAIL: u32 = 0xe158;
const I_DRAFTS: u32 = 0xe151;
const I_FLAG: u32 = 0xe153;
const I_GROUPS: u32 = 0xf233;
const I_GROUP: u32 = 0xe7ef;
const I_BLOCK: u32 = 0xe14b;
/// A presence glyph at rest, not online (the board's #e8e9eb).
const QUIET: crate::art::Rgba = rgb(0xe8, 0xe9, 0xeb);

/// A row as the board draws it: the picture, the three lines and the presence glyph, and whether it is lit (online, asking, unread).
struct Line {
    pic: Pic,
    text: [String; 3],
    glyph: u32,
    on: bool,
}

impl Social {
    /// The tabs' counts (the board's "3 online", "2 new", "0"): friends online, unread messages, lobbies open.
    pub(super) fn counts(&self) -> [(String, i64); 3] {
        let d = self.data.as_ref();
        let tr = |id: &str, n: i64| self.words.strings.tr_args(id, &[("count", FluentValue::from(n))]);
        let online = d.map_or(0, |d| d.online() as i64);
        let unread = d.map_or(0, |d| d.unread());
        [
            (tr("friends-online", online), online),
            (tr("messages-new", unread), unread),
            (tr("lobbies-open", self.rooms().len() as i64), self.rooms().len() as i64),
        ]
    }

    fn lines(&self) -> Vec<Line> {
        let now = crate::screens::unix_now();
        match self.tab {
            FRIENDS => self
                .friends()
                .iter()
                .map(|(c, k)| Line {
                    pic: Pic::Player(Box::new(c.clone())),
                    text: self.friend_lines(c, *k, now),
                    glyph: match k {
                        Kind::Incoming => I_PERSON_ADD,
                        Kind::Outgoing => I_SCHEDULE,
                        _ => I_PERSON,
                    },
                    on: *k == Kind::Incoming || (*k != Kind::Outgoing && c.state != Presence::Offline),
                })
                .collect(),
            MESSAGES => self
                .chats()
                .iter()
                .map(|c: &Chat| Line {
                    pic: self.chat_pic(c),
                    text: self.chat_lines(c),
                    glyph: if c.unread > 0 { I_MAIL } else { I_DRAFTS },
                    on: c.unread > 0,
                })
                .collect(),
            _ => self
                .rooms()
                .iter()
                .map(|room| {
                    let held = self.hold_left().is_some() && self.lobbies.as_ref().and_then(|l| l.hold.as_ref()).is_some_and(|h| h.id == room.id);
                    Line {
                        pic: Pic::Glyph("xam/ico_32x_lobby.png"),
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
                .collect(),
        }
    }

    pub(super) fn encore_hit(&self, x: f32, y: f32) -> Option<usize> {
        let list = r(FRAME.x, LIST_Y, FRAME.w, ROWS as f32 * ROW_H);
        if !list.contains(x, y) {
            return None;
        }
        let i = self.top[self.tab] + ((y - LIST_Y) / ROW_H) as usize;
        (i < self.rows_len(self.tab)).then_some(i)
    }

    pub(super) fn draw_encore(&self, s: &Surface, th: &Theme, op: f32) {
        if op <= 0.0 {
            return;
        }
        let g = &th.guide;
        let t = self.tab;
        encore::header(s, FRAME, &self.words.tabs[t], 408.0, &crate::art::player_picture(self.gamerpic), op);
        // the tab strip
        let counts = self.counts();
        let mut x = FRAME.x;
        for (i, icon) in [I_PERSON, I_MAIL, I_FLAG].into_iter().enumerate() {
            let on = i == t;
            let w = if on { TAB_ON_W } else { TAB_OFF_W };
            s.fill(r(x, TABS_Y, w, TABS_H), if on { g.n.panel } else { g.n.tab }, op);
            let cy = TABS_Y + TABS_H / 2.0;
            let fg = if on { WHITE } else { g.n.tab_text };
            if on {
                gui::icon_mid(s, 28.0, x + 27.0 + 14.0, cy, gui::alpha(fg, op), icon);
                let words = format!("{} ({})", self.words.tabs[i], counts[i].0);
                encore::text(s, 22.0, x + 27.0 + 28.0 + 14.0, cy, w - 27.0 - 42.0 - 14.0, Al::Start, fg, &words, op);
            } else {
                let n = counts[i].1.to_string();
                let tw = gui::measure(s, &n, 22.0);
                let left = x + (w - (28.0 + 14.0 + tw)) / 2.0;
                gui::icon_mid(s, 28.0, left + 14.0, cy, gui::alpha(fg, op), icon);
                encore::text(s, 22.0, left + 28.0 + 14.0, cy, tw + 1.0, Al::Start, fg, &n, op);
            }
            x += w;
        }
        // the list
        s.fill(r(FRAME.x, LIST_Y, FRAME.w, LIST_H), g.n.panel, op);
        let empty = |text: &str| {
            encore::text(
                s,
                22.0,
                FRAME.x + 27.0,
                LIST_Y + ROW_H / 2.0,
                FRAME.w - 54.0,
                Al::Start,
                g.n.muted,
                text,
                op,
            );
        };
        let lines = self.lines();
        if t == LOBBIES {
            if lines.is_empty() {
                empty(self.lobbies_why.as_deref().unwrap_or(&self.words.no_lobbies));
            }
        } else if self.data.is_none() {
            empty(self.why.as_deref().unwrap_or(&self.words.loading));
        } else if lines.is_empty() {
            empty(if t == FRIENDS { &self.words.no_friends } else { &self.words.no_chats });
        }
        let top = self.top[t];
        for (i, l) in lines.iter().enumerate().skip(top).take(ROWS) {
            let y = LIST_Y + (i - top) as f32 * ROW_H;
            self.encore_row(s, th, y, l, i == self.focus[t], op);
        }
        // the legend, and the scroll marks at its right end
        let key = |k: char| match k {
            'A' => "A",
            'B' => "B",
            'X' => "X",
            _ => "Y",
        };
        let mut keys: Vec<(&str, String)> = self.legend().into_iter().map(|(k, w)| (key(k), w)).collect();
        keys.push(("LBRB", self.words.switch.clone()));
        encore::legend(s, g, &keys, LEGEND.0, LEGEND.1, op);
        let col = gui::alpha(g.n.muted3, op);
        let right = FRAME.x + FRAME.w - 14.0;
        if top + ROWS < lines.len() {
            gui::icon_mid(s, 28.0, right, LEGEND.1, col, 0xe5cf);
        }
        if top > 0 {
            gui::icon_mid(s, 28.0, right - 28.0, LEGEND.1, col, 0xe5ce);
        }
    }

    /// One row (board 15): 12 in, the picture 36 square; the name 14 after it in 330; the presence glyph 30 after that; the status 40
    /// after the glyph; the game or the time on the right, 19 px, 22 in from the edge.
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
        match &l.pic {
            Pic::Player(c) => {
                let name = if c.xuid != 0 && c.xuid == self.my_xuid() {
                    crate::art::player_picture(self.gamerpic)
                } else {
                    socialnet::picture_name(self.dev, c).unwrap_or_else(|| crate::art::stock_picture((c.xuid % 13) as u32))
                };
                s.fill(pr, g.n.tab, op);
                s.photo(&name, pr, op);
            }
            Pic::Glyph(name) => {
                s.fill(pr, g.n.tab, op);
                let icon = if name.contains("lobby") { I_FLAG } else { I_GROUPS };
                gui::icon_mid(s, 28.0, pr.x + 18.0, cy, gui::alpha(WHITE, op), icon);
            }
        }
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

    pub(super) fn encore_card_hit(&self, x: f32, y: f32) -> Option<usize> {
        let n = self.card_rows().len();
        let top = CARD_Y + 4.0;
        r(FRAME.x, top, CARD_COL, n as f32 * CARD_ROW)
            .contains(x, y)
            .then(|| ((y - top) / CARD_ROW) as usize)
    }

    /// A player's card (canvas board 16, "Encore theme: a player's card (the FH2MP Guide's Profile)"): the Guide's frame with their
    /// gamertag, the Gamer Profile and Personal Profile tabs 56 high, then on the left the rows for what they are to you (social.rs
    /// card_opts) 50 high, and on the right the gamer card (its title bar in the player's own Guide colour with the name and level, the
    /// picture 112 square beside the club and Gamerscore) over the pane with where they are, what they play and their presence, or their
    /// personal texts.
    pub(super) fn draw_encore_card(&self, s: &Surface, th: &Theme, cv: &super::CardView, op: f32) {
        let Some((c, kind)) = self.card_now() else { return };
        if op <= 0.0 {
            return;
        }
        let g = &th.guide;
        let w = &self.words;
        encore::header(s, FRAME, &c.gamertag, 408.0, &crate::art::player_picture(self.gamerpic), op);
        for t in 0..2 {
            let on = t == cv.tab;
            let x = FRAME.x + t as f32 * CARD_COL;
            s.fill(r(x, TABS_Y, CARD_COL, CARD_TABS_H), if on { g.n.panel } else { g.n.tab }, op);
            let (fg, h, tx) = if on {
                (WHITE, Al::Start, x + 30.0)
            } else {
                (g.n.tab_text, Al::Center, x + CARD_COL / 2.0)
            };
            encore::text(s, 24.0, tx, TABS_Y + CARD_TABS_H / 2.0, CARD_COL - 60.0, h, fg, &w.card_tabs[t], op);
        }
        s.fill(r(FRAME.x, CARD_Y, FRAME.w, CARD_H), g.n.panel, op);
        // the rows
        let me = self.data.as_ref().map(|d| d.me.clone()).unwrap_or_default();
        let sizes = encore::Sizes {
            label: 23.0,
            lead: 0.0,
            trail: 0.0,
            icon: 0.0,
            value: 19.0,
            gap: 14.0,
        };
        for (i, (opt, on)) in super::card_opts(&c, kind, cv.tab, &me).iter().enumerate() {
            let a = r(FRAME.x, CARD_Y + 4.0 + i as f32 * CARD_ROW, CARD_COL, CARD_ROW);
            let lit = *on && i == cv.focus[cv.tab];
            if lit {
                encore::bar(s, g, a, op);
            }
            let label = w.strings.tr(opt.word());
            let row = encore::Row {
                label: &label,
                value: "",
                lead: encore::Lead::None,
                trail: None,
                trail_c: None,
                enabled: *on,
            };
            encore::row(s, g, a, &sizes, &row, lit, op);
        }
        // the gamer card: its title bar in the player's own colour
        let (cx, cy0, cw) = (FRAME.x + CARD_COL + 14.0, CARD_Y + 14.0, CARD_COL - 28.0);
        let theirs = crate::theme::Guide::of(&c.theme);
        s.fill(r(cx, cy0, cw, 46.0 + 112.0), g.n.raised, op);
        s.fill(r(cx, cy0, cw, 46.0), theirs.accent, op);
        let mut right = cx + cw - 14.0;
        if c.level > 0 {
            let lv = c.level.to_string();
            let lw = s.measure(&lv, 24.0, Face::Bold);
            s.text(
                &lv,
                r(right - lw, cy0, lw, 46.0),
                24.0,
                Face::Bold,
                theirs.ink,
                [0; 4],
                Al::End,
                Al::Center,
                op,
            );
            right -= lw + 12.0;
            let tw = s.measure("LVL", 9.75, Face::Bold);
            s.text(
                "LVL",
                r(right - tw, cy0, tw, 46.0),
                9.75,
                Face::Bold,
                theirs.ink,
                [0; 4],
                Al::End,
                Al::Center,
                0.85 * op,
            );
            right -= tw + 12.0;
        }
        let name_r = r(cx + 16.0, cy0, (right - cx - 16.0).max(0.0), 46.0);
        s.text(&c.gamertag, name_r, 18.75, Face::Bold, theirs.ink, [0; 4], Al::Start, Al::Center, op);
        let pic = r(cx, cy0 + 46.0, 112.0, 112.0);
        let name = socialnet::picture_name(self.dev, &c).unwrap_or_else(|| crate::art::stock_picture((c.xuid % 13) as u32));
        s.fill(pic, g.n.tab, op);
        s.photo(&name, pic, op);
        let club = match c.club_tag() {
            "" => "-".to_string(),
            t => t.to_string(),
        };
        let mut facts = vec![(w.club.clone(), club)];
        if let Some(gs) = c.gamerscore {
            facts.push((w.gamerscore.clone(), gs.to_string()));
        }
        if cv.tab == 0 && !c.name.is_empty() {
            facts.push((w.name.clone(), c.name.clone()));
        }
        let (fx, fr) = (pic.x + 112.0 + 16.0, cx + cw - 16.0);
        let step = 21.0 * 4.0 / 3.0 + 4.0;
        let mut fy = pic.y + (112.0 - step * facts.len() as f32 + 4.0) / 2.0 + 14.0;
        for (k, v) in &facts {
            let kw = encore::text(s, 21.0, fx, fy, fr - fx, Al::Start, WHITE, k, op);
            encore::text(s, 21.0, fr, fy, (fr - fx - kw - 12.0).max(0.0), Al::End, WHITE, v, op);
            fy += step;
        }
        // the pane under it
        let top = pic.y + 112.0 + 14.0;
        let pane = r(cx, top, cw, CARD_Y + CARD_H - 14.0 - top);
        s.fill(pane, g.n.pane, op);
        let (px, pw) = (pane.x + 20.0, pane.w - 40.0);
        let clip = s.clipped(pane);
        if cv.tab == 0 {
            let mut y = pane.y + 16.0;
            if !c.location.is_empty() {
                encore::text(&clip, 22.0, px, y + 15.0, pw, Al::Start, WHITE, &c.location, op);
                y += 30.0 + 16.0;
            }
            if c.state == Presence::Playing {
                clip.p
                    .circle_filled(clip.pos(px + 26.0, y + 26.0), 26.0 * clip.s, crate::art::colour(g.accent, op));
                gui::icon_mid(&clip, 30.0, px + 26.0, y + 26.0, gui::alpha(g.ink, op), gui::I_CAR);
                let (game, place) = match c.lobby.as_ref().map(|l| l.kind.as_str()) {
                    Some("freeroam") => (encore_fh2::NAME.to_string(), w.freeroam.clone()),
                    Some("roadtrip") => (encore_fh2::NAME.to_string(), w.roadtrip.clone()),
                    _ => (w.playing.clone(), String::new()),
                };
                encore::text(&clip, 21.0, px + 66.0, y + 14.0, pw - 66.0, Al::Start, WHITE, &game, op);
                encore::text(&clip, 17.0, px + 66.0, y + 39.0, pw - 66.0, Al::Start, g.n.muted, &place, op);
            }
            // presence, at the pane's foot
            let mut pres = match (c.state, c.last_seen_ago) {
                (Presence::Offline, Some(secs)) => w.strings.tr_args(
                    "presence-last-online",
                    &[(
                        "ago",
                        FluentValue::from(encore_core::home::ago(&serde_json::json!(1_000_000.0 - secs as f64), 1_000_000.0)),
                    )],
                ),
                (Presence::Offline, None) => w.offline.clone(),
                _ => w.online.clone(),
            };
            match kind {
                Kind::Incoming => pres = format!("{pres} · {}", w.wants),
                Kind::Outgoing => pres = format!("{pres} · {}", w.request_sent),
                _ => {}
            }
            let py = pane.y + pane.h - 16.0 - 15.0;
            let pc = if c.state == Presence::Offline { QUIET } else { g.bright };
            gui::icon_mid(&clip, 24.0, px + 12.0, py, gui::alpha(pc, op), I_PERSON);
            encore::text(&clip, 22.0, px + 32.0, py, pw - 32.0, Al::Start, WHITE, &pres, op);
        } else {
            // a 15 px label over 19 px text, the 360's words when there is none (profile_side)
            let vals = [&c.motto, &c.name, &c.location, &c.bio];
            let mut y = pane.y + 16.0;
            for (i, val) in vals.into_iter().enumerate() {
                encore::text(&clip, 15.0, px, y + 10.0, pw, Al::Start, g.n.muted, &w.texts[i], op);
                y += 20.0;
                let (text, col) = if val.is_empty() { (&w.none[i], g.n.muted) } else { (val, WHITE) };
                let n = encore::para(&clip, 19.0, px, y, pw, 3, col, text, op);
                y += n as f32 * 19.0 * 4.0 / 3.0 + 10.0;
            }
        }
        let keys: Vec<(&str, String)> = vec![("A", w.select.clone()), ("B", w.back.clone()), ("LBRB", w.switch.clone())];
        encore::legend(s, g, &keys, CARD_LEGEND.0, CARD_LEGEND.1, op);
    }
}

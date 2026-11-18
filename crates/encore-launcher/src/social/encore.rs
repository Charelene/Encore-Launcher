//! Friends, Messages and Lobbies in the Encore theme (canvas board 15, "Encore theme: Friends, Messages, Lobbies (the FH2MP Guide's
//! Community)"): the Guide's page frame with the tab's name, under it the Community tab strip 42 high (the chosen tab 388 wide with its
//! icon, name and count, the others 237 with their icon and count), then the list 469 high in PANEL, its rows 46 high: the player's
//! picture 36 square, the name, the presence glyph, what they are doing and, on the right, the game or when they were last here. The
//! rows, their order and words are social.rs's (the Guide's community.cpp); only the drawing and the pointer's geometry are this file's.
//! A conversation, a player's card and the keyboard keep social.rs's look until their Encore boards are built.

use encore_core::community::{Chat, Presence};
use encore_core::i18n::FluentValue;

use super::{FRIENDS, Kind, LOBBIES, MESSAGES, Pic, Social, socialnet};
use crate::art::{Al, Surface, r, rgb};
use crate::encore::{self, FRAME, WHITE};
use crate::guideui as gui;
use crate::theme::Theme;

const TABS_Y: f32 = 96.0;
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

const I_PERSON: u32 = 0xe7fd;
const I_PERSON_ADD: u32 = 0xe7fe;
const I_SCHEDULE: u32 = 0xe8b5;
const I_MAIL: u32 = 0xe158;
const I_DRAFTS: u32 = 0xe151;
const I_FLAG: u32 = 0xe153;
const I_GROUPS: u32 = 0xf233;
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
    fn counts(&self) -> [(String, i64); 3] {
        let d = self.data.as_ref();
        let tr = |id: &str, n: i64| self.words.strings.tr_args(id, &[("count", FluentValue::from(n))]);
        let online = d.map_or(0, |d| d.online() as i64);
        let unread = d.map_or(0, |d| d.unread());
        [
            (tr("friends-online", online), online),
            (tr("messages-new", unread), unread),
            ("0".into(), 0),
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
            _ => Vec::new(),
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
            empty(&self.words.no_lobbies);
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
            Pic::Glyph(_) => {
                s.fill(pr, g.n.tab, op);
                gui::icon_mid(s, 28.0, pr.x + 18.0, cy, gui::alpha(WHITE, op), I_GROUPS);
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
}

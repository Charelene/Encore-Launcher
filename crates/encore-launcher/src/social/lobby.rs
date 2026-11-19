//! The Lobbies tab and a lobby on the Friends, Messages and Lobbies page: the lobbies of the game the page is for, and a seat held in one
//! for five minutes, as the FH2MP launcher's lobby browser has it (launcher/fh2mp_launcher/ui/community.py LobbiesDialog,
//! ReservationDialog). Forza Horizon 3's are its Online Free Roam and Online Adventure lobbies as the FH3MP server lists them
//! (encore_core::lobbies), each on its map; Forza Horizon 2's are its Online Free Roam and Online Road Trip lobbies as the FH2MP server
//! lists them (encore_core::fh2mp_lobbies), each with what it is doing in the server's words (a Road Trip's event of 4) and named by its
//! id's first eight characters, as the FH2MP launcher names them ("Lobby fbece95a"). Drawn as canvas board 28 (the list) and board 27 (a
//! lobby: board 16's two-tab card, with Hold a Spot and Play on its first tab and the players on its second); in the Xbox 360 theme's
//! layout the list is the HUD's rows and a lobby is the HUD's card (board 13's layout) with the same words.

use encore_core::community::Card;
use encore_core::i18n::FluentValue;
use encore_core::lobbies::{Hold, Lobbies, Member, Room};

use super::{CARD_OPTS, LOBBIES, OPT_H, PANE_B, Social, TAB_H, TAB_SOUND, TAB_Y, Words, encore as enc, rule_of, switch_keys, tab_ink};
use crate::art::{Al, Face, Surface, r, rgb};
use crate::details::Game;
use crate::encore::{self, FRAME, WHITE};
use crate::guideui as gui;
use crate::hud;
use crate::socialnet::Cmd;
use crate::theme::Theme;

/// A lobby open on the page: which, its tab (Lobby, Players) and the focus on each.
pub(super) struct LobbyView {
    pub id: String,
    pub tab: usize,
    pub focus: [usize; 2],
}

/// A row of a lobby.
#[derive(Clone, Debug, PartialEq)]
pub enum LobbyRow {
    /// Hold a spot in this lobby.
    Hold,
    /// Let the held spot go.
    Release,
    Play,
    /// The player at this place of the lobby's list.
    Player(usize),
}

/// The word of a game's lobby kind (FH3's Online Adventure is FH2's Online Road Trip: ui/community.py MODES).
fn mode_id(game: Game, kind: &str) -> &'static str {
    match (kind, game) {
        ("roadtrip", Game::Fh2) => "lobby-mode-roadtrip-fh2",
        ("roadtrip", Game::Fh3) => "lobby-mode-roadtrip",
        _ => "lobby-mode-freeroam",
    }
}

fn mode(w: &Words, game: Game, kind: &str) -> String {
    w.strings.tr(mode_id(game, kind))
}

/// A lobby's name as the FH2MP launcher writes it: its id's first eight characters.
fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

fn map_word(w: &Words, map: &str) -> String {
    match map {
        "mainland" => w.strings.tr("lobby-map-mainland"),
        "blizzard" => w.strings.tr("lobby-map-blizzard"),
        "hotwheels" => w.strings.tr("lobby-map-hotwheels"),
        _ => "-".into(),
    }
}

/// `m:ss`.
pub fn clock(secs: i64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl Social {
    /// The server's lobbies.
    pub fn set_lobbies(&mut self, l: Lobbies) {
        self.lobbies = Some(l);
        self.lobbies_why = None;
        self.lobbies_age = 0.0;
        let n = self.rooms().len();
        self.focus[LOBBIES] = self.focus[LOBBIES].min(n.saturating_sub(1));
        self.top[LOBBIES] = self.top[LOBBIES].min(self.focus[LOBBIES]);
        // a lobby that is gone (or a new one this player let go) closes
        if self.lobby.as_ref().is_some_and(|v| self.room(&v.id).is_none()) {
            self.lobby = None;
        }
        if let Some(v) = &mut self.lobby {
            let rows = if v.tab == 0 {
                2
            } else {
                self.lobbies.as_ref().and_then(|l| l.room(&v.id)).map_or(0, |r| r.members.len())
            };
            v.focus[v.tab] = v.focus[v.tab].min(rows.saturating_sub(1));
        }
    }

    /// The lobbies could not be read.
    pub fn set_lobbies_off(&mut self, why: String) {
        self.lobbies = None;
        self.lobbies_why = Some(why);
        self.lobby = None;
    }

    /// Asks the community thread to read this page's game's lobbies while this tab is the one in view.
    pub(super) fn watch(&mut self) {
        let want = self.tab == LOBBIES && self.hud.target() != crate::hud::Blade::Closed;
        if want != self.watching {
            self.watching = want;
            self.cmds.push(Cmd::WatchLobbies(want.then_some(self.game)));
        }
    }

    /// The game whose lobbies the page lists.
    pub fn lobby_game(&self) -> Game {
        self.game
    }

    pub(super) fn rooms(&self) -> Vec<Room> {
        self.lobbies.as_ref().map(|l| l.rooms.clone()).unwrap_or_default()
    }

    pub(super) fn room_kind(&self, id: &str) -> Option<String> {
        self.room(id).map(|r| r.kind)
    }

    fn room(&self, id: &str) -> Option<Room> {
        self.lobbies.as_ref().and_then(|l| l.room(id)).cloned()
    }

    pub(super) fn room_now(&self) -> Option<Room> {
        self.room(&self.lobby.as_ref()?.id)
    }

    fn hold(&self) -> Option<&Hold> {
        self.lobbies.as_ref().and_then(|l| l.hold.as_ref())
    }

    /// Seconds left of the held spot, on the server's clock as it last answered.
    pub(super) fn hold_left(&self) -> Option<i64> {
        let (l, h) = (self.lobbies.as_ref()?, self.hold()?);
        Some((h.remaining(l.time) - self.lobbies_age as i64).max(0))
    }

    fn held_here(&self, room: &Room) -> bool {
        self.hold().is_some_and(|h| h.id == room.id)
    }

    /// A lobby's three lines: its mode, its map (or "Your new lobby"), and on the right how full it is, or the time left of the spot held
    /// in it. FH2's has what it is doing in its map's place, a Road Trip's with its event (ui/community.py writes "Racing · Event 3 of
    /// 4"); the event goes first here, so that a long stage ("Voting for a destination") is what the row's width cuts, not the event.
    pub(super) fn lobby_lines(&self, room: &Room) -> [String; 3] {
        let w = &self.words;
        let status = if room.pending {
            w.strings.tr("lobby-yours")
        } else if self.game == Game::Fh3 {
            map_word(w, &room.map)
        } else if room.event > 0 {
            w.strings.tr_args(
                "lobby-status-event",
                &[
                    ("status", FluentValue::from(room.status.clone())),
                    ("event", FluentValue::from(room.event)),
                    ("events", FluentValue::from(room.events)),
                ],
            )
        } else if room.status.is_empty() {
            "-".into()
        } else {
            room.status.clone()
        };
        let meta = match (self.held_here(room), self.hold_left()) {
            (true, Some(left)) => clock(left),
            _ if room.full() => w.strings.tr("lobby-full"),
            _ => w.strings.tr_args(
                "lobby-count",
                &[
                    ("players", FluentValue::from(room.occupied)),
                    ("capacity", FluentValue::from(room.capacity)),
                ],
            ),
        };
        [mode(w, self.game, &room.kind), status, meta]
    }

    /// The rows of the open lobby: on its first tab, Hold a Spot (or Let the Spot Go) and Play; on its second, its players. -> (row, it
    /// can be chosen).
    pub(super) fn lobby_rows(&self) -> Vec<(LobbyRow, bool)> {
        let (Some(v), Some(room)) = (&self.lobby, self.room_now()) else {
            return vec![];
        };
        if v.tab == 1 {
            return (0..room.members.len()).map(|i| (LobbyRow::Player(i), true)).collect();
        }
        let held = self.held_here(&room);
        vec![
            if held {
                (LobbyRow::Release, true)
            } else {
                (LobbyRow::Hold, !room.full())
            },
            (LobbyRow::Play, true),
        ]
    }

    /// A on a lobby of the list.
    pub(super) fn open_lobby(&mut self) {
        let Some(room) = self.rooms().get(self.focus[LOBBIES]).cloned() else {
            return;
        };
        self.sounds.push(hud::SELECT.into());
        self.lobby = Some(LobbyView {
            id: room.id,
            tab: 0,
            focus: [0; 2],
        });
    }

    /// Y on the list: which kind of lobby, in this page's game's words (the dash raises the box; `lobby_answer` is what its buttons mean).
    pub(super) fn new_lobby_ask(&mut self) {
        self.sounds.push(hud::SELECT.into());
        self.ask = Some(super::Ask {
            tag: format!("new-lobby:{}", self.game.id()),
            title: self.words.strings.tr("new-lobby-title"),
            text: self.words.strings.tr("new-lobby-text"),
            buttons: vec![mode_id(self.game, "freeroam"), mode_id(self.game, "roadtrip"), "button-cancel"],
        });
    }

    /// The new-lobby box's button (its tag names the game): the command it stands for.
    pub fn lobby_answer(tag: &str, button: usize) -> Option<Cmd> {
        let g = Game::from_id(tag.strip_prefix("new-lobby:")?);
        match button {
            0 => Some(Cmd::HoldNew(g, "freeroam".into())),
            1 => Some(Cmd::HoldNew(g, "roadtrip".into())),
            _ => None,
        }
    }

    /// An action on the seat came back. -> whether the page answered it (a refusal is the dash's box).
    pub(super) fn hold_done(&mut self, kind: Option<String>, r: &Result<(), String>) -> bool {
        if r.is_err() {
            return false;
        }
        if let Some(kind) = kind {
            let m = mode(&self.words, self.game, &kind);
            self.note = Some(self.words.strings.tr_args("spot-held-note", &[("mode", FluentValue::from(m))]));
        }
        true
    }

    pub(super) fn lobby_pad(&mut self, e: crate::pad::PadEvent) {
        use crate::pad::PadEvent;
        let rows = self.lobby_rows();
        let Some(v) = &mut self.lobby else { return };
        match e {
            PadEvent::Lb | PadEvent::Left | PadEvent::Rb | PadEvent::Right => {
                let t = usize::from(matches!(e, PadEvent::Rb | PadEvent::Right));
                if t != v.tab {
                    v.tab = t;
                    self.sounds.push(TAB_SOUND.into());
                    let now = self.lobby_rows();
                    if let Some(v) = &mut self.lobby
                        && now.get(v.focus[t]).is_none_or(|o| !o.1)
                    {
                        v.focus[t] = now.iter().position(|o| o.1).unwrap_or(0);
                    }
                }
            }
            PadEvent::Up | PadEvent::Down => {
                let f = v.focus[v.tab];
                let next = if e == PadEvent::Up {
                    (0..f).rev().find(|&i| rows[i].1)
                } else {
                    (f + 1..rows.len()).find(|&i| rows[i].1)
                };
                if let Some(i) = next {
                    v.focus[v.tab] = i;
                    self.sounds.push(hud::FOCUS.into());
                }
            }
            PadEvent::A => {
                let Some((row, on)) = rows.get(v.focus[v.tab]).cloned() else { return };
                if !on {
                    self.sounds.push(hud::INACTIVE_SELECT.into());
                    return;
                }
                self.sounds.push(hud::SELECT.into());
                self.lobby_act(row);
            }
            _ => {}
        }
    }

    fn lobby_act(&mut self, row: LobbyRow) {
        let Some(room) = self.room_now() else { return };
        match row {
            LobbyRow::Hold => self.cmds.push(Cmd::HoldLobby(self.game, room.id)),
            LobbyRow::Release => self.cmds.push(Cmd::CancelHold(self.game)),
            LobbyRow::Play => self.play = true,
            // a player's own card, as the Friends list opens it: what the server's lists say they are to this player (ui/community.py
            // show_players: Add friend for anyone else who is not a friend yet)
            LobbyRow::Player(i) => {
                if let Some(m) = room.members.get(i) {
                    let c = self.member_card(m);
                    if self.guide_cards && self.game == Game::Fh2 {
                        self.profile = Some(c.xuid);
                    } else {
                        self.open_card(c);
                    }
                }
            }
        }
    }

    /// A player of a lobby as the server's lists have them, else the card the lobby came with (the FH2MP server's), else their xuid and
    /// gamertag (the FH3MP server's).
    fn member_card(&self, m: &Member) -> Card {
        self.known(m.xuid).or_else(|| m.card.clone()).unwrap_or(Card {
            xuid: m.xuid,
            gamertag: m.gamertag.clone(),
            ..Default::default()
        })
    }

    pub(super) fn lobby_row_word(&self, row: &LobbyRow, room: &Room) -> String {
        let w = &self.words;
        match row {
            LobbyRow::Hold => w.strings.tr("row-hold-spot"),
            LobbyRow::Release => w.strings.tr("row-release-spot"),
            LobbyRow::Play => w
                .strings
                .tr_args("row-play-game", &[("game", FluentValue::from(self.game.name().to_string()))]),
            LobbyRow::Player(i) => room
                .members
                .get(*i)
                .map(|m| {
                    if m.gamertag.is_empty() {
                        crate::account::xuid_hex(m.xuid)
                    } else {
                        m.gamertag.clone()
                    }
                })
                .unwrap_or_default(),
        }
    }

    /// The picture of a player of a lobby: theirs from the server when this PC has it, else a stock one.
    fn member_picture(&self, m: &Member) -> String {
        if m.xuid != 0 && m.xuid == self.my_xuid() {
            return crate::art::player_picture(self.gamerpic);
        }
        crate::socialnet::picture_name(self.dev, &self.member_card(m)).unwrap_or_else(|| crate::art::stock_picture((m.xuid % 13) as u32))
    }

    /// The facts beside the lobby's glyph: FH3's map, FH2's name (the FH2MP launcher's "Lobby fbece95a"), then the players and the spots
    /// held.
    pub(super) fn lobby_facts(&self, room: &Room) -> Vec<(String, String)> {
        let w = &self.words;
        let held = i64::from(self.held_here(room)).max(room.held.min(1));
        let first = match self.game {
            Game::Fh2 => (w.strings.tr("fact-lobby"), short_id(&room.id)),
            Game::Fh3 => (
                w.strings.tr("fact-map"),
                if room.pending { "-".to_string() } else { map_word(w, &room.map) },
            ),
        };
        let count = w.strings.tr_args(
            "lobby-count",
            &[
                ("players", FluentValue::from(room.players)),
                ("capacity", FluentValue::from(room.capacity)),
            ],
        );
        vec![
            first,
            (w.strings.tr("fact-players"), count),
            (w.strings.tr("fact-spots-held"), held.to_string()),
        ]
    }

    fn lobby_tab_names(&self, room: &Room) -> [String; 2] {
        let w = &self.words;
        let players = if room.members.is_empty() {
            w.strings.tr("lobby-tab-players")
        } else {
            w.strings
                .tr_args("lobby-tab-players-count", &[("count", FluentValue::from(room.members.len() as i64))])
        };
        [w.strings.tr("lobby-tab-lobby"), players]
    }

    // ---- the Encore theme's layout (board 27)

    pub(super) fn encore_lobby_hit(&self, x: f32, y: f32) -> Option<usize> {
        let n = self.lobby_rows().len();
        let top = enc::CARD_Y + 4.0;
        r(FRAME.x, top, enc::CARD_COL, n as f32 * enc::CARD_ROW)
            .contains(x, y)
            .then(|| ((y - top) / enc::CARD_ROW) as usize)
    }

    /// A lobby (canvas board 27, "Encore theme: a lobby (board 16's card: Hold a Spot, its players)"): board 16's frame and two tabs, on
    /// the left the rows 50 high, on the right a raised box with the lobby's name and how many are in it over its facts, and the pane with
    /// the first players and, at its foot, the time left of the spot held.
    pub(super) fn draw_encore_lobby(&self, s: &Surface, th: &Theme, v: &LobbyView, op: f32) {
        let Some(room) = self.room_now() else { return };
        if op <= 0.0 {
            return;
        }
        let g = &th.guide;
        let w = &self.words;
        encore::header(
            s,
            FRAME,
            &mode(w, self.game, &room.kind),
            408.0,
            &crate::art::player_picture(self.gamerpic),
            op,
        );
        let names = self.lobby_tab_names(&room);
        for (t, name) in names.iter().enumerate() {
            let on = t == v.tab;
            let x = FRAME.x + t as f32 * enc::CARD_COL;
            s.fill(
                r(x, enc::TABS_Y, enc::CARD_COL, enc::CARD_TABS_H),
                if on { g.n.panel } else { g.n.tab },
                op,
            );
            let (fg, h, tx) = if on {
                (WHITE, Al::Start, x + 30.0)
            } else {
                (g.n.tab_text, Al::Center, x + enc::CARD_COL / 2.0)
            };
            encore::text(s, 24.0, tx, enc::TABS_Y + enc::CARD_TABS_H / 2.0, enc::CARD_COL - 60.0, h, fg, name, op);
        }
        s.fill(r(FRAME.x, enc::CARD_Y, FRAME.w, enc::CARD_H), g.n.panel, op);
        let rows = self.lobby_rows();
        let sizes = encore::Sizes {
            label: 23.0,
            trail: 0.0,
            icon: 0.0,
            value: 19.0,
            gap: 14.0,
        };
        for (i, (row, on)) in rows.iter().enumerate() {
            let a = r(FRAME.x, enc::CARD_Y + 4.0 + i as f32 * enc::CARD_ROW, enc::CARD_COL, enc::CARD_ROW);
            let lit = *on && i == v.focus[v.tab];
            if lit {
                encore::bar(s, g, a, op);
            }
            let label = self.lobby_row_word(row, &room);
            if let LobbyRow::Player(n) = row {
                let cy = a.y + (a.h - 1.0) / 2.0;
                let m = room.members.get(*n).cloned().unwrap_or_default();
                let xuid = m.xuid;
                let pic = r(a.x + 12.0, cy - 18.0, 36.0, 36.0);
                s.fill(pic, g.n.tab, op);
                s.photo(&self.member_picture(&m), pic, op);
                s.fill(r(a.x, a.y + a.h - 1.0, a.w, 1.0), if lit { g.dark } else { g.n.line }, op);
                let fg = if lit { g.ink } else { WHITE };
                let friend = self.known(xuid).is_some() && xuid != self.my_xuid();
                if friend {
                    gui::icon_mid(s, 24.0, a.x + a.w - 34.0, cy, gui::alpha(if lit { g.ink } else { g.bright }, op), 0xe7fd);
                }
                encore::text(
                    s,
                    23.0,
                    pic.x + 36.0 + 14.0,
                    cy,
                    a.w - 36.0 - 14.0 - 12.0 - 60.0,
                    Al::Start,
                    fg,
                    &label,
                    op,
                );
                continue;
            }
            let item = encore::Row {
                label: &label,
                value: "",
                trail: None,
                trail_c: None,
                enabled: *on,
            };
            encore::row(s, g, a, &sizes, &item, lit, op);
        }
        // the raised box: the title bar in this theme's accent, the count, the glyph square beside the facts
        let (cx, cy0, cw) = (FRAME.x + enc::CARD_COL + 14.0, enc::CARD_Y + 14.0, enc::CARD_COL - 28.0);
        s.fill(r(cx, cy0, cw, 46.0 + 112.0), g.n.raised, op);
        s.fill(r(cx, cy0, cw, 46.0), g.accent, op);
        let count = format!("{} / {}", room.occupied, room.capacity);
        let cw_text = s.measure(&count, 24.0, Face::Bold);
        s.text(
            &count,
            r(cx + cw - 14.0 - cw_text, cy0, cw_text, 46.0),
            24.0,
            Face::Bold,
            g.ink,
            [0; 4],
            Al::End,
            Al::Center,
            op,
        );
        s.text(
            &mode(w, self.game, &room.kind),
            r(cx + 16.0, cy0, (cw - 32.0 - cw_text).max(0.0), 46.0),
            18.75,
            Face::Bold,
            g.ink,
            [0; 4],
            Al::Start,
            Al::Center,
            op,
        );
        let tile = r(cx, cy0 + 46.0, 112.0, 112.0);
        s.fill(tile, g.dark, op);
        gui::icon_mid(s, 72.0, tile.x + 56.0, tile.y + 56.0, gui::alpha(g.accent, op), 0xe153);
        let (fx, fr) = (tile.x + 112.0 + 16.0, cx + cw - 16.0);
        let step = 21.0 * 4.0 / 3.0 + 4.0;
        let facts = self.lobby_facts(&room);
        let mut fy = tile.y + (112.0 - step * facts.len() as f32 + 4.0) / 2.0 + 14.0;
        for (k, val) in &facts {
            let kw = encore::text(s, 21.0, fx, fy, fr - fx, Al::Start, WHITE, k, op);
            encore::text(s, 21.0, fr, fy, (fr - fx - kw - 12.0).max(0.0), Al::End, WHITE, val, op);
            fy += step;
        }
        // the pane: who is in it, and the spot held
        let top = tile.y + 112.0 + 14.0;
        let pane = r(cx, top, cw, enc::CARD_Y + enc::CARD_H - 14.0 - top);
        s.fill(pane, g.n.pane, op);
        let clip = s.clipped(pane);
        let (px, pw) = (pane.x + 20.0, pane.w - 40.0);
        let mut y = pane.y + 12.0;
        for m in room.members.iter().take(4) {
            let pic = r(px, y + 4.0, 32.0, 32.0);
            clip.fill(pic, g.n.tab, op);
            clip.photo(&self.member_picture(m), pic, op);
            let name = if m.gamertag.is_empty() {
                crate::account::xuid_hex(m.xuid)
            } else {
                m.gamertag.clone()
            };
            encore::text(
                &clip,
                21.0,
                px + 32.0 + 14.0,
                y + 20.0,
                pw - 32.0 - 14.0 - 36.0,
                Al::Start,
                WHITE,
                &name,
                op,
            );
            if self.known(m.xuid).is_some() && m.xuid != self.my_xuid() {
                gui::icon_mid(&clip, 22.0, px + pw - 11.0, y + 20.0, gui::alpha(g.bright, op), 0xe7fd);
            }
            y += 40.0;
        }
        if room.members.len() > 4 {
            encore::text(
                &clip,
                19.0,
                px + 46.0,
                y + 15.0,
                pw - 46.0,
                Al::Start,
                g.n.muted,
                &format!("+{}", room.members.len() - 4),
                op,
            );
        }
        if let (true, Some(left)) = (self.held_here(&room), self.hold_left()) {
            let fy = pane.y + pane.h - 16.0 - 18.0;
            gui::icon_mid(&clip, 26.0, px + 13.0, fy, gui::alpha(g.bright, op), 0xe8b5);
            encore::text(
                &clip,
                22.0,
                px + 36.0,
                fy,
                pw - 36.0 - 90.0,
                Al::Start,
                WHITE,
                &w.strings.tr("spot-held"),
                op,
            );
            encore::text(&clip, 32.0, px + pw, fy, 90.0, Al::End, WHITE, &clock(left), op);
        }
        let keys: Vec<(&str, String)> = vec![("A", w.select.clone()), ("B", w.back.clone()), ("LBRB", w.switch.clone())];
        encore::legend(s, g, &keys, enc::CARD_LEGEND.0, enc::CARD_LEGEND.1, op);
    }

    // ---- the Xbox 360 theme's layout (the HUD's card, board 13's frame)

    /// A lobby in the HUD's page frame: its two tabs, the rows on the left, and on the right the band with the lobby's title bar and facts over
    /// the pane with its players and the time left.
    pub(super) fn draw_lobby(&self, s: &Surface, th: &Theme, v: &LobbyView, a: f32) {
        let Some(room) = self.room_now() else { return };
        let white = rgb(255, 255, 255);
        let names = self.lobby_tab_names(&room);
        for (t, name) in names.iter().enumerate() {
            let on = t == v.tab;
            let box_ = r(208.0 + 430.5 * t as f32, TAB_Y, 430.5, TAB_H);
            match (th.x360, on) {
                (true, true) => s.nine_scaled("xam/TabOn.png", box_, [5.0, 6.0, 5.0, 6.0], 1.5, true, white, a),
                (true, false) => s.nine_scaled("xam/TabOff8.png", box_, [5.0, 5.0, 5.0, 8.0], 1.5, true, white, a),
                (false, true) => s.gradient(box_, th.form_panel, -90.0, a),
                (false, false) => s.gradient(box_, th.form_shader, -90.0, a),
            }
            let (ink, h, tx, tw) = if on {
                (tab_ink(th), Al::Start, box_.x + 19.5, 380.0)
            } else {
                (white, Al::Center, box_.x, 415.5)
            };
            s.text(name, r(tx, TAB_Y, tw, 34.5), 18.0, Face::Regular, ink, [0; 4], h, Al::Center, a);
        }
        let panel = r(CARD_OPTS.x, CARD_OPTS.y, CARD_OPTS.w, PANE_B - CARD_OPTS.y);
        if th.x360 {
            s.gradient(panel, &[(0.0, rgb(232, 235, 235)), (1.0, rgb(201, 207, 209))], -90.0, a);
        } else {
            s.gradient(panel, th.form_panel, -90.0, a);
        }
        let rule = rule_of(th);
        for (i, (row, on)) in self.lobby_rows().iter().enumerate() {
            let y = CARD_OPTS.y + OPT_H * i as f32;
            let focused = *on && i == v.focus[v.tab];
            if focused {
                s.fill(r(CARD_OPTS.x, y, CARD_OPTS.w, OPT_H), th.form_bar, a);
            } else {
                s.fill(r(CARD_OPTS.x, y + OPT_H - 1.0, CARD_OPTS.w, 1.0), rule, a);
            }
            let ink = match (*on, focused) {
                (_, true) => th.form_ink_focus,
                (true, false) => tab_ink(th),
                (false, false) => {
                    if th.x360 {
                        rgb(150, 156, 160)
                    } else {
                        th.form_ink_dim
                    }
                }
            };
            s.text(
                &self.lobby_row_word(row, &room),
                r(CARD_OPTS.x + 27.0, y, CARD_OPTS.w - 40.0, OPT_H),
                18.0,
                Face::Regular,
                ink,
                [0; 4],
                Al::Start,
                Al::Center,
                a,
            );
        }
        let pane = r(638.5, CARD_OPTS.y, 430.5, PANE_B - CARD_OPTS.y);
        let band = r(638.5, CARD_OPTS.y, 430.5, 154.5);
        let card = r(652.0, 151.5, 405.0, 127.5);
        if th.x360 {
            s.gradient(pane, &[(0.0, rgb(151, 157, 161)), (1.0, rgb(105, 110, 115))], -90.0, a);
            s.gradient(band, &[(0.0, rgb(215, 218, 221)), (1.0, rgb(175, 179, 184))], -90.0, a);
            s.fill(card, rgb(240, 242, 243), a);
        } else {
            s.gradient(pane, th.form_shader, -90.0, a);
            s.gradient(band, th.form_panel, -90.0, a);
            s.gradient(card, th.form_shader, -90.0, a);
        }
        s.fill(r(card.x, card.y, card.w, 36.0), th.form_bar, a);
        let bar_ink = th.form_ink_focus;
        let count = format!("{} / {}", room.occupied, room.capacity);
        let cwid = s.measure(&count, 18.0, Face::Bold);
        s.text(
            &count,
            r(card.x + card.w - 13.5 - cwid, card.y, cwid, 36.0),
            18.0,
            Face::Bold,
            bar_ink,
            [0; 4],
            Al::End,
            Al::Center,
            a,
        );
        s.text(
            &mode(&self.words, self.game, &room.kind),
            r(card.x + 13.5, card.y, card.w - 40.0 - cwid, 36.0),
            18.0,
            Face::Regular,
            bar_ink,
            [0; 4],
            Al::Start,
            Al::Center,
            a,
        );
        let tile = r(card.x, card.y + 36.0, 91.5, 91.5);
        s.fill(tile, if th.x360 { rgb(154, 160, 166) } else { th.form_panel[0].1 }, a);
        s.image("xam/ico_32x_lobby.png", r(tile.x + 15.75, tile.y + 15.75, 60.0, 60.0), white, a);
        let fact_ink = tab_ink(th);
        for (i, (k, val)) in self.lobby_facts(&room).iter().enumerate() {
            let fr = r(card.x + 105.0, card.y + 40.0 + 27.0 * i as f32, 286.5, 27.0);
            s.text(k, fr, 18.0, Face::Regular, fact_ink, [0; 4], Al::Start, Al::Center, a);
            s.text(val, fr, 18.0, Face::Regular, fact_ink, [0; 4], Al::End, Al::Center, a);
        }
        let side = if th.x360 { rgb(235, 235, 235) } else { th.form_meta };
        let area = r(662.5, band.y + band.h, 382.5, PANE_B - band.y - band.h);
        let clip = s.clipped(area);
        for (i, m) in room.members.iter().take(4).enumerate() {
            let y = area.y + 12.0 + 44.0 * i as f32;
            let pic = r(area.x, y, 36.0, 36.0);
            clip.fill(pic, rgb(154, 160, 166), a);
            clip.photo(&self.member_picture(m), pic, a);
            let name = if m.gamertag.is_empty() {
                crate::account::xuid_hex(m.xuid)
            } else {
                m.gamertag.clone()
            };
            clip.text(
                &name,
                r(area.x + 50.0, y, 320.0, 36.0),
                16.5,
                Face::Regular,
                side,
                [0; 4],
                Al::Start,
                Al::Center,
                a,
            );
        }
        if let (true, Some(left)) = (self.held_here(&room), self.hold_left()) {
            let y = area.y + area.h - 13.5 - 36.0;
            clip.text(
                &self.words.strings.tr("spot-held"),
                r(area.x + 32.0, y, 250.0, 36.0),
                16.5,
                Face::Regular,
                side,
                [0; 4],
                Al::Start,
                Al::Center,
                a,
            );
            clip.text(
                &clock(left),
                r(area.x + 282.0, y, 100.0, 36.0),
                24.0,
                Face::Bold,
                side,
                [0; 4],
                Al::End,
                Al::Center,
                a,
            );
        }
        switch_keys(s, &self.words.switch, a);
    }
}

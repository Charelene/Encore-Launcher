//! Lobbies: the launcher's own screen of a game's lobbies (lobbies/lobby.rs: Forza Horizon 3's on the FH3MP server, Forza Horizon 2's on
//! the FH2MP server), a lobby's view (Hold a Spot or Let the Spot Go, Play, its players) and Y for a new lobby. The Lobbies tile opens
//! the Guide's Lobbies page over the dash (dash/guide.rs, guide/src/lobbies.cpp); this screen is what it opens only where the Guide did
//! not start, and `--screen lobbies` draws it.
//!
//! Two looks. The Xbox 360 look is the HUD's Full blade over the hub, in canvas board 10's frame (hudbkgnd + QuickLaunch); the Encore look
//! is a page of the dash's own (lobbies/encore.rs, boards 28 and 27) that comes and goes with the dash's screen change. In both the tab
//! strip holds its one tab, Lobbies, across its whole width: the Guide's rule for a page with one tab (guide/src/community.cpp
//! draw_community: Messages, "behind a blade of its own, has the page to itself").
//!
//! Places and sizes are the canvas board's, in the dash's 1280 x 720 units: QuickLaunch.xur's tab scene and hudbkgnd.xur's legend at 1.5.

use encore_core::community::{Card, Snapshot};
use encore_core::i18n::Strings;
use encore_core::lobbies as data;

use crate::art::{Al, Face, R, Rgba, Surface, r, rgb};
use crate::details::Game;
use crate::guideui::{DIM, ease_guide};
use crate::hud::{self, Blade, Hud};
use crate::pad::PadEvent;
use crate::socialnet::{Act, Cmd};
use crate::theme::Theme;

mod encore;
mod lobby;

const TAB_Y: f32 = 91.5;
const TAB_H: f32 = 46.5;
const TAB_ICON: f32 = 31.5;
/// The one tab: the strip's whole width (QuickLaunch.xur's three tabs at 1.5, +1 x, run from 208 to 1069), its icon and name where the
/// scene's first tab has them when it is the chosen one (frame 0). The width is the Guide's one-tab rule applied to the HUD's strip.
const TAB: R = r(208.0, TAB_Y, 861.0, TAB_H);
const TAB_ICON_AT: (f32, f32) = (235.0, 97.5);
const TAB_TEXT_X: f32 = 281.5;
/// The list (board 10): its rows from (206.5, 148.5), 861 wide, 415.5 down.
const LIST: R = r(206.5, 148.5, 861.0, 415.5);
/// A row is 69 high and lies 1.5 over the one before it (its top rule on the other's bottom rule).
const ROW_H: f32 = 69.0;
const ROW_STEP: f32 = 67.5;
/// A lobby (board 13's card frame): its rows from the tabs' foot, 430.5 wide, 42 high (the Guide's option_list), and its panes down to 597.
const CARD_OPTS: R = r(208.0, 138.0, 430.5, 459.0);
const OPT_H: f32 = 42.0;
const PANE_B: f32 = 597.0;
/// The blade: hudbkgnd's Blade_Center on the Full state (hud.rs), as the canvas places it.
const OPEN_SECONDS: f32 = 0.26;
/// A lobby's tabs: tab_Switch (the canvas's sounds note).
const TAB_SOUND: &str = "xam/tab_Switch";
const LOBBY_GLYPH: &str = "xam/ico_32x_lobby.png";

/// The words the screen draws, read once.
struct Words {
    title: String,
    select: String,
    back: String,
    switch: String,
    no_lobbies: String,
    strings: Strings,
}

impl Words {
    fn new(s: &Strings) -> Words {
        let t = |id: &str| s.tr(id);
        Words {
            title: t("tile-lobbies"),
            select: t("button-select"),
            back: t("button-back"),
            switch: t("button-switch"),
            no_lobbies: t("lobbies-none"),
            strings: Strings::new(s.locale),
        }
    }
}

/// A message box the screen wants up (the dash raises it, dash/flow.rs, and sends the answer back as a command).
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub tag: String,
    pub title: String,
    pub text: String,
    pub buttons: Vec<&'static str>,
}

pub struct Lobbies {
    dev: bool,
    hud: Hud,
    focus: usize,
    top: usize,
    /// The community as socialnet.rs last read it: which of a lobby's players this player knows, and this player.
    data: Option<Snapshot>,
    words: Words,
    gamerpic: u32,
    /// The time of day in the header, as the dash last set it.
    pub clock: String,
    pub sounds: Vec<String>,
    /// What the dash sends to socialnet.rs.
    pub cmds: Vec<Cmd>,
    pub ask: Option<Ask>,
    /// A notification for the dash (an action that went through).
    pub note: Option<String>,
    opened_t: f32,
    closing_t: Option<f32>,
    /// Drawn in the Encore look (lobbies/encore.rs, boards 28 and 27): a page of the dash's own, not the HUD's blade over the hub.
    pub encore: bool,
    /// The game whose lobbies the screen lists: Home's when its Lobbies tile opened it, else the selected game.
    game: Game,
    /// That game's lobbies as its server last listed them (lobbies/lobby.rs), why there are none, and the seconds since.
    lobbies: Option<data::Lobbies>,
    lobbies_why: Option<String>,
    lobbies_age: f32,
    /// A lobby open, and whether the community thread was asked to read the lobbies.
    lobby: Option<lobby::LobbyView>,
    watching: bool,
    /// Play was chosen in a lobby: the dash starts the game.
    pub play: bool,
    /// A lobby's player was chosen: their card, which the dash opens in the Guide (dash/guide.rs).
    pub profile: Option<u64>,
}

impl Lobbies {
    /// The screen listing `game`'s lobbies.
    pub fn new(dev: bool, strings: &Strings, game: Game, gamerpic: u32, data: Option<Snapshot>) -> Lobbies {
        let mut hud = Hud::new();
        hud.go(Blade::Full);
        let mut s = Lobbies {
            dev,
            hud,
            focus: 0,
            top: 0,
            data,
            words: Words::new(strings),
            gamerpic,
            clock: String::new(),
            sounds: vec![],
            cmds: vec![Cmd::Open(true)],
            ask: None,
            note: None,
            opened_t: 0.0,
            closing_t: None,
            encore: false,
            game,
            lobbies: None,
            lobbies_why: None,
            lobbies_age: 0.0,
            lobby: None,
            watching: false,
            play: false,
            profile: None,
        };
        s.sounds.append(&mut s.hud.sounds);
        s.watch();
        s
    }

    /// The community as socialnet.rs last read it.
    pub fn set_data(&mut self, data: Option<Snapshot>) {
        self.data = data;
    }

    /// An action on the held spot came back. -> whether the screen answered it itself (a refusal is the dash's box).
    pub fn done(&mut self, act: &Act, r: &Result<(), String>) -> bool {
        let kind = match act {
            Act::Hold(what) if matches!(what.as_str(), "freeroam" | "roadtrip") => Some(what.clone()),
            Act::Hold(what) => self.room_kind(what),
            Act::CancelHold => None,
        };
        self.hold_done(kind, r)
    }

    /// A player as the server's lists have them: a friend, or a request either way.
    fn known(&self, xuid: u64) -> Option<Card> {
        let d = self.data.as_ref()?;
        d.friends.iter().chain(&d.incoming).chain(&d.outgoing).find(|c| c.xuid == xuid).cloned()
    }

    fn my_xuid(&self) -> u64 {
        self.data.as_ref().map_or(0, |d| d.me.xuid)
    }

    /// The screen drawn settled (screenshots): the blade open, the dim in.
    pub fn settle(&mut self) {
        self.hud = Hud::settled(Blade::Full);
        self.opened_t = OPEN_SECONDS;
        self.sounds.clear();
    }

    /// The screen has gone: the Encore look at once (the dash's screen change takes the page out), the HUD's once its blade has closed.
    pub fn closed(&self) -> bool {
        if self.encore { self.closing_t.is_some() } else { self.hud.shut() }
    }

    fn close(&mut self) {
        self.hud.go(Blade::Closed);
        self.closing_t.get_or_insert(0.0);
        self.cmds.push(Cmd::Open(false));
        self.watch();
        self.sounds.append(&mut self.hud.sounds);
    }

    /// B: the lobby goes, else the screen closes.
    pub fn back(&mut self) {
        if self.hud.target() == Blade::Closed {
            return;
        }
        self.sounds.push(hud::BACK.into());
        if self.lobby.is_some() {
            self.lobby = None;
        } else {
            self.close();
        }
    }

    pub fn pad(&mut self, e: PadEvent) {
        if self.hud.target() == Blade::Closed {
            return;
        }
        if self.lobby.is_some() {
            return self.lobby_pad(e);
        }
        match e {
            PadEvent::Up | PadEvent::Down => {
                let n = self.rooms().len();
                if n == 0 {
                    return;
                }
                let to = if e == PadEvent::Up {
                    self.focus.saturating_sub(1)
                } else {
                    (self.focus + 1).min(n - 1)
                };
                if to != self.focus {
                    let rows = self.list_rows();
                    self.focus = to;
                    scroll(&mut self.top, to, rows);
                    self.sounds.push(hud::FOCUS.into());
                }
            }
            PadEvent::A => self.open_lobby(),
            PadEvent::Y => self.new_lobby_ask(),
            // one tab: LB and RB have nowhere to go
            _ => {}
        }
    }

    /// Rows the list shows whole: the HUD's six, or the Encore look's ten.
    fn list_rows(&self) -> usize {
        if self.encore { encore::ROWS } else { visible(LIST) }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.lobbies_age += dt;
        let moving = self.hud.tick(dt) || self.opened_t < OPEN_SECONDS || self.waiting();
        self.opened_t = (self.opened_t + dt).min(OPEN_SECONDS);
        if let Some(t) = &mut self.closing_t {
            *t += dt;
        }
        self.sounds.append(&mut self.hud.sounds);
        moving
    }

    /// The legend (hudbkgnd.xur Legend): A Select, B Back, and on the list Y New Lobby.
    pub fn legend(&self) -> Vec<(char, String)> {
        let w = &self.words;
        let mut l = vec![('A', w.select.clone()), ('B', w.back.clone())];
        if self.lobby.is_none() {
            l.push(('Y', w.strings.tr("button-new-lobby")));
        }
        l
    }

    /// The row under (x, y): its index in the list in view, or among the open lobby's rows.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        match (&self.lobby, self.encore) {
            (Some(_), true) => self.encore_lobby_hit(x, y),
            (Some(_), false) => {
                let n = self.lobby_rows().len();
                (CARD_OPTS.contains(x, y) && y < CARD_OPTS.y + OPT_H * n as f32).then(|| ((y - CARD_OPTS.y) / OPT_H) as usize)
            }
            (None, true) => self.encore_hit(x, y),
            (None, false) => {
                if !LIST.contains(x, y) {
                    return None;
                }
                let i = self.top + ((y - LIST.y) / ROW_STEP) as usize;
                (i < self.rooms().len()).then_some(i)
            }
        }
    }

    pub fn hover(&mut self, i: usize) {
        let on = self.lobby_rows().get(i).is_some_and(|o| o.1);
        let changed = match &mut self.lobby {
            Some(v) if on => std::mem::replace(&mut v.focus[v.tab], i) != i,
            Some(_) => false,
            None => std::mem::replace(&mut self.focus, i) != i,
        };
        if changed {
            self.sounds.push(hud::FOCUS.into());
        }
    }

    pub fn click(&mut self, i: usize) {
        let focus = match &self.lobby {
            Some(v) => v.focus[v.tab],
            None => self.focus,
        };
        if i == focus {
            self.pad(PadEvent::A);
        }
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        // the Encore look is a page as every other: the dash's screen change brings it in and takes it out (Screen::overlay)
        if self.encore {
            return match &self.lobby {
                Some(v) => self.draw_encore_lobby(s, th, v, alpha),
                None => self.draw_encore(s, th, alpha),
            };
        }
        // the Guide's dim behind the blade (guide.cpp Guide::draw), in as it opens and out as it closes
        let open = ease_guide(self.opened_t / OPEN_SECONDS);
        let shut = self.closing_t.map_or(0.0, |t| ease_guide(t / OPEN_SECONDS));
        s.fill(s.visible(), [0, 0, 0, DIM], open * (1.0 - shut) * alpha);
        self.hud.draw(&hud::surface(s), th, alpha);
        let a = self.hud.content() * alpha;
        if a <= 0.0 {
            return;
        }
        let title = match self.room_now() {
            Some(room) if self.lobby.is_some() => self.lobby_lines(&room)[0].clone(),
            _ => self.words.title.clone(),
        };
        // the header over the blade: the screen's name, the player's picture, the time
        s.text(
            &title,
            r(235.0, 54.0, 370.0, 37.5),
            18.0,
            Face::Regular,
            [255, 255, 255, 235],
            [0; 4],
            Al::Start,
            Al::Center,
            a,
        );
        s.image(
            &crate::art::player_picture(self.gamerpic),
            r(616.0, 36.0, 48.0, 48.0),
            rgb(255, 255, 255),
            a,
        );
        s.text(
            &self.clock,
            r(875.5, 52.5, 165.0, 39.0),
            16.5,
            Face::Regular,
            rgb(235, 235, 235),
            [0; 4],
            Al::End,
            Al::Center,
            a,
        );
        match &self.lobby {
            Some(v) => self.draw_lobby(s, th, v, a),
            None => {
                self.draw_tab(s, th, a);
                self.draw_list(s, th, a);
            }
        }
        hud::legend_packed(&hud::surface(s), self.hud.legend_at(), &self.legend(), th.encore, a);
    }

    /// The tab strip with its one tab: QuickLaunch.xur's chosen tab across the whole strip, with no neighbour to shade.
    fn draw_tab(&self, s: &Surface, th: &Theme, a: f32) {
        if th.x360 {
            s.nine_scaled("xam/TabOn.png", TAB, [5.0, 6.0, 5.0, 6.0], 1.5, true, rgb(255, 255, 255), a);
        } else {
            // another theme: the blade's own fill, as the Guide's themes draw a chosen tab (community.cpp draw_profile: panel_fill on)
            s.gradient(TAB, th.form_panel, -90.0, a);
        }
        let ink = tab_ink(th);
        s.image(LOBBY_GLYPH, r(TAB_ICON_AT.0, TAB_ICON_AT.1, TAB_ICON, TAB_ICON), ink, a);
        s.text(
            &self.words.title,
            r(TAB_TEXT_X, 97.5, 378.0, 31.5),
            18.0,
            Face::Regular,
            ink,
            [0; 4],
            Al::Start,
            Al::Center,
            a,
        );
    }

    fn draw_list(&self, s: &Surface, th: &Theme, a: f32) {
        let rooms = self.rooms();
        if self.waiting() {
            // in the middle of the list, as large as a row's glyph square
            crate::encore::spinner(s, LIST.x + LIST.w / 2.0, LIST.y + LIST.h / 2.0, 30.0, self.lobbies_age, row_ink(th), a);
            return;
        }
        if rooms.is_empty() {
            s.text(
                self.lobbies_why.as_deref().unwrap_or(&self.words.no_lobbies),
                r(LIST.x + 27.0, LIST.y, LIST.w - 54.0, ROW_H),
                16.5,
                Face::Regular,
                row_ink(th),
                [0; 4],
                Al::Start,
                Al::Center,
                a,
            );
            return;
        }
        let clip = s.clipped(LIST);
        let n = visible(LIST);
        for (i, room) in rooms.iter().enumerate().skip(self.top).take(n + 1) {
            let y = LIST.y + (i - self.top) as f32 * ROW_STEP;
            self.row(&clip, th, y, &self.lobby_lines(room), i == self.focus, a);
        }
        more_marks(s, th, self.top, n, rooms.len(), LIST, a);
    }

    /// One row (board 10's list item): the lobby's glyph on its grey square 60 square at (9, 3), the mode 18 pt from 76.5, the second line
    /// 16.5 pt under it, the third right-aligned to 804; the focused row in the theme's bar.
    fn row(&self, s: &Surface, th: &Theme, y: f32, l: &[String; 3], focused: bool, a: f32) {
        let (x, w) = (LIST.x, LIST.w);
        let rule = rule_of(th);
        if focused {
            s.fill(r(x, y, w, ROW_H), th.form_bar, a);
        } else {
            s.fill(r(x, y, w, 1.5), rule, a);
            s.fill(r(x, y + ROW_H - 1.5, w, 1.5), rule, a);
        }
        let pr = r(x + 9.0, y + 3.0, 60.0, 60.0);
        s.fill(pr, rgb(170, 176, 181), a);
        s.image(LOBBY_GLYPH, r(pr.x + 9.0, pr.y + 9.0, 42.0, 42.0), rgb(255, 255, 255), a);
        let ink = if focused { th.form_ink_focus } else { row_ink(th) };
        s.text(
            &l[0],
            r(x + 76.5, y - 1.5, 440.0, 39.0),
            18.0,
            Face::Regular,
            ink,
            [0; 4],
            Al::Start,
            Al::Center,
            a,
        );
        s.text(
            &l[1],
            r(x + 76.5, y + 28.5, 440.0, 39.0),
            16.5,
            Face::Regular,
            ink,
            [0; 4],
            Al::Start,
            Al::Center,
            a,
        );
        s.text(
            &l[2],
            r(x + 526.5, y - 3.0, 277.5, 70.5),
            18.0,
            Face::Regular,
            ink,
            [0; 4],
            Al::End,
            Al::Center,
            a,
        );
    }
}

/// A lobby's LB and RB keys and Switch after the HUD legend (canvas board 13: hudbkgnd's legend has no shoulder buttons; the Guide's
/// hint_bar draws them as keys).
fn switch_keys(s: &Surface, switch: &str, a: f32) {
    let (x0, y) = (233.5, 622.5);
    for (k, x) in [("LB", 262.5), ("RB", 309.5)] {
        let key = r(x0 + x, y + 1.5, 40.0, 27.0);
        s.fill(key, rgb(110, 116, 122), a);
        s.text(k, key, 12.0, Face::Bold, rgb(245, 245, 245), [0; 4], Al::Center, Al::Center, a);
    }
    s.text(
        switch,
        r(x0 + 309.5 + 40.0 + 9.0, y, 200.0, 27.0),
        15.0,
        Face::Regular,
        rgb(235, 235, 235),
        [15, 15, 15, 128],
        Al::Start,
        Al::Center,
        a,
    );
}

/// Rows that fit in `list`.
fn visible(list: R) -> usize {
    ((list.h - 1.5) / ROW_STEP) as usize
}

/// Keeps row `i` in view of `n` rows from `top`.
fn scroll(top: &mut usize, i: usize, n: usize) {
    if i < *top {
        *top = i;
    } else if i >= *top + n {
        *top = i + 1 - n;
    }
}

/// The signs that a list goes on above or below what is in view: the Guide's scroll marks as form.rs draws them (ui.h scroll_marks:
/// Material Icons expand_less / expand_more, 28 high), at the list's right under its last row.
fn more_marks(s: &Surface, th: &Theme, top: usize, n: usize, len: usize, list: R, a: f32) {
    let (right, cy) = (list.x + list.w - 14.0, list.y + list.h + 14.0);
    let col = crate::art::colour(row_ink(th), a);
    if top + n < len {
        crate::guideui::icon_mid(s, 28.0 * s.s, right - 14.0, cy, col, 0xe5cf);
    }
    if top > 0 {
        crate::guideui::icon_mid(s, 28.0 * s.s, right - 42.0, cy, col, 0xe5ce);
    }
}

fn tab_ink(th: &Theme) -> Rgba {
    hud::ink(th, rgb(51, 58, 64))
}

fn row_ink(th: &Theme) -> Rgba {
    hud::ink(th, rgb(101, 109, 114))
}

fn rule_of(th: &Theme) -> Rgba {
    if th.x360 { [51, 58, 64, 38] } else { th.form_rule }
}

#[cfg(test)]
mod tests {
    use super::lobby::LobbyRow;
    use super::*;
    use encore_core::community::Presence;

    fn card(x: u64, tag: &str, state: Presence) -> Card {
        Card {
            xuid: x,
            gamertag: tag.into(),
            state,
            ..Default::default()
        }
    }

    fn strings() -> Strings {
        Strings::new("en-US")
    }

    /// The community the lobbies are drawn with: this player and a friend.
    fn snapshot() -> Snapshot {
        Snapshot {
            me: card(1, "Me", Presence::Online),
            friends: vec![card(3, "Amy", Presence::Online)],
            ..Default::default()
        }
    }

    #[test]
    fn every_word_the_screen_reads_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        for id in [
            "tile-lobbies",
            "button-select",
            "button-back",
            "button-switch",
            "lobbies-none",
            "lobbies-open",
            "lobby-mode-freeroam",
            "lobby-mode-roadtrip",
            "lobby-mode-roadtrip-fh2",
            "lobby-status-event",
            "fact-lobby",
            "lobby-map-mainland",
            "lobby-map-blizzard",
            "lobby-map-hotwheels",
            "lobby-yours",
            "lobby-full",
            "lobby-count",
            "lobby-tab-lobby",
            "lobby-tab-players",
            "lobby-tab-players-count",
            "row-hold-spot",
            "row-release-spot",
            "row-play-game",
            "fact-map",
            "fact-players",
            "fact-spots-held",
            "spot-held",
            "spot-held-note",
            "button-new-lobby",
            "new-lobby-title",
            "new-lobby-text",
            "lobbies-off",
        ] {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }

    #[test]
    fn a_long_list_scrolls_to_keep_the_focus_in_view() {
        let mut top = 0;
        scroll(&mut top, 7, 6);
        assert_eq!(top, 2);
        scroll(&mut top, 1, 6);
        assert_eq!(top, 1);
        assert_eq!(visible(LIST), 6);
    }

    // ---- Forza Horizon 3's lobbies (lobbies/lobby.rs; FH3MP /fh3mp/v1/lobbies)

    fn room(id: &str, kind: &str, map: &str, players: i64, occupied: i64) -> data::Room {
        data::Room {
            id: id.into(),
            kind: kind.into(),
            map: map.into(),
            players,
            held: occupied - players,
            occupied,
            capacity: 12,
            members: (0..players)
                .map(|i| data::Member {
                    xuid: if i == 0 { 3 } else { 100 + i as u64 },
                    gamertag: if i == 0 { "Amy".into() } else { format!("p{i}") },
                    card: None,
                })
                .collect(),
            ..Default::default()
        }
    }

    fn lobbies(rooms: Vec<data::Room>, hold: Option<data::Hold>) -> data::Lobbies {
        data::Lobbies { rooms, hold, time: 1_000 }
    }

    fn held(id: &str) -> Option<data::Hold> {
        Some(data::Hold {
            id: id.into(),
            kind: "freeroam".into(),
            expires_at: 1_300,
            ..Default::default()
        })
    }

    fn lobby_page() -> Lobbies {
        let mut s = Lobbies::new(false, &strings(), Game::Fh3, 0, Some(snapshot()));
        s.settle();
        s.set_lobbies(lobbies(
            vec![
                room("a", "freeroam", "mainland", 5, 5),
                room("b", "roadtrip", "hotwheels", 12, 12),
                room("c", "freeroam", "blizzard", 2, 2),
            ],
            None,
        ));
        s.cmds.clear();
        s
    }

    /// The lobbies are read while the screen is open and not otherwise (the FH2MP launcher's lobby browser polled while open); with one
    /// tab, LB and RB change nothing.
    #[test]
    fn the_lobbies_are_read_while_the_screen_is_open() {
        let mut s = Lobbies::new(false, &strings(), Game::Fh3, 0, Some(snapshot()));
        assert_eq!(s.cmds, [Cmd::Open(true), Cmd::WatchLobbies(Some(Game::Fh3))]);
        s.cmds.clear();
        s.settle();
        for e in [PadEvent::Lb, PadEvent::Rb, PadEvent::Left, PadEvent::Right] {
            s.pad(e);
        }
        assert!(s.cmds.is_empty() && s.sounds.is_empty(), "LB and RB have nowhere to go");
        s.back();
        assert_eq!(s.cmds, [Cmd::Open(false), Cmd::WatchLobbies(None)], "closing the screen stops it");
    }

    /// The Xbox 360 look is the HUD's blade over the hub; the Encore look a page of the dash's own, which the dash takes out with its
    /// screen change as soon as B closes it (the HUD's waits for its blade to close).
    #[test]
    fn the_encore_look_is_a_page_and_the_360_look_the_huds_blade() {
        let hud = Lobbies::new(false, &strings(), Game::Fh3, 0, None);
        let mut page = Lobbies::new(false, &strings(), Game::Fh3, 0, None);
        page.encore = true;
        let (mut hud, mut page) = (
            crate::screen::Screen::Lobbies(Box::new(hud)),
            crate::screen::Screen::Lobbies(Box::new(page)),
        );
        assert!(hud.overlay() && !page.overlay());
        for sc in [&mut hud, &mut page] {
            assert!(sc.hud_back(), "B is the screen's: it closes itself");
        }
        let closed = |sc: &crate::screen::Screen| matches!(sc, crate::screen::Screen::Lobbies(p) if p.closed());
        assert!(closed(&page) && !closed(&hud));
    }

    /// A lobby's three lines: its mode, its map, and how full it is (the held spot's time left in the lobby it is held in; Full when it is).
    #[test]
    fn a_lobbys_row_says_its_mode_its_map_and_how_full() {
        let mut s = lobby_page();
        let rooms = s.rooms();
        assert_eq!(s.lobby_lines(&rooms[0]), ["Online Free Roam", "Australia", "5 of 12"]);
        assert_eq!(s.lobby_lines(&rooms[1]), ["Online Adventure", "Hot Wheels", "Full"]);
        assert_eq!(s.lobby_lines(&rooms[2])[1], "Blizzard Mountain");
        s.set_lobbies(lobbies(rooms.clone(), held("a")));
        assert_eq!(s.lobby_lines(&rooms[0])[2], "5:00", "the spot held counts down in place of the numbers");
        s.tick(100.0);
        assert_eq!(s.lobby_lines(&rooms[0])[2], "3:20");
        s.tick(1000.0);
        assert_eq!(s.lobby_lines(&rooms[0])[2], "0:00");
    }

    /// A opens the lobby, A on Hold a Spot asks the server for a seat in it; once held the row is Let the Spot Go; a full lobby cannot be held.
    #[test]
    fn a_lobby_opens_and_a_spot_is_held_and_let_go() {
        let mut s = lobby_page();
        s.pad(PadEvent::A);
        assert!(s.lobby.is_some());
        assert_eq!(s.lobby_rows(), [(LobbyRow::Hold, true), (LobbyRow::Play, true)]);
        s.pad(PadEvent::A);
        assert_eq!(s.cmds, [Cmd::HoldLobby(Game::Fh3, "a".into())]);
        s.cmds.clear();
        s.set_lobbies(lobbies(s.rooms(), held("a")));
        assert_eq!(s.lobby_rows()[0], (LobbyRow::Release, true));
        s.pad(PadEvent::A);
        assert_eq!(s.cmds, [Cmd::CancelHold(Game::Fh3)]);
        // the server says yes: a note says what to do next
        assert!(s.done(&Act::Hold("a".into()), &Ok(())));
        assert_eq!(
            s.note.as_deref(),
            Some("A spot is held for 5 minutes. Press Play, then enter the game's Online Free Roam.")
        );
        assert!(
            !s.done(&Act::Hold("a".into()), &Err("This lobby is full.".into())),
            "a refusal is the dash's box"
        );
        // a full lobby
        s.back();
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        assert_eq!(s.lobby_rows()[0], (LobbyRow::Hold, false));
        s.cmds.clear();
        s.pad(PadEvent::A);
        assert!(s.cmds.is_empty(), "Hold a Spot is greyed in a full lobby");
    }

    /// Play, in a lobby, is for the dash to start Forza Horizon 3; its Players tab's player is for the dash to open their card in the
    /// Guide; B goes back one step at a time.
    #[test]
    fn play_and_the_players_tab_and_back_in_a_lobby() {
        let mut s = lobby_page();
        s.pad(PadEvent::A);
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        assert!(s.play);
        s.pad(PadEvent::Rb);
        assert_eq!(s.lobby_rows().len(), 5, "its players");
        s.pad(PadEvent::A);
        assert_eq!(s.profile, Some(3), "Amy's card, in the Guide");
        assert!(s.lobby.is_some(), "the lobby stays under the Guide");
        s.back();
        assert!(s.lobby.is_none() && s.hud.target() != Blade::Closed);
        s.back();
        assert!(s.hud.target() == Blade::Closed);
    }

    /// Y asks which kind of lobby: Free Roam, Online Adventure or Cancel (ui/community.py ReservationDialog).
    #[test]
    fn y_asks_for_a_new_lobby_and_the_answer_holds_one() {
        let mut s = lobby_page();
        assert!(s.legend().contains(&('Y', "New Lobby".to_string())));
        s.pad(PadEvent::Y);
        let ask = s.ask.take().expect("a box");
        assert_eq!(
            (ask.tag.as_str(), ask.buttons.as_slice()),
            (
                "new-lobby:fh3",
                ["lobby-mode-freeroam", "lobby-mode-roadtrip", "button-cancel"].as_slice()
            )
        );
        assert_eq!(Lobbies::lobby_answer(&ask.tag, 0), Some(Cmd::HoldNew(Game::Fh3, "freeroam".into())));
        assert_eq!(Lobbies::lobby_answer(&ask.tag, 1), Some(Cmd::HoldNew(Game::Fh3, "roadtrip".into())));
        assert_eq!(Lobbies::lobby_answer(&ask.tag, 2), None);
        assert_eq!(Lobbies::lobby_answer("logs:fh3", 0), None, "only the new-lobby box");
    }

    /// A lobby that is gone closes; a server without lobbies says so; the tab counts the open ones.
    #[test]
    fn a_vanished_lobby_closes_and_a_server_without_lobbies_says_so() {
        let mut s = lobby_page();
        s.pad(PadEvent::A);
        s.set_lobbies(lobbies(vec![room("b", "roadtrip", "hotwheels", 12, 12)], None));
        assert!(s.lobby.is_none(), "lobby a is gone");
        assert_eq!(s.count(), ("1 open".to_string(), 1));
        s.set_lobbies_off("This server has no lobbies.".into());
        assert!(s.rooms().is_empty());
        assert_eq!(s.lobbies_why.as_deref(), Some("This server has no lobbies."));
    }

    /// Board 28 (the Encore look): the list is ten rows of 46 from y 138 under the tab strip, and it scrolls by those ten; a lobby (board
    /// 27) has its rows 50 high from 4 under its 56-high tabs, in the left column.
    #[test]
    fn the_encore_list_is_ten_rows_of_46_under_the_tab() {
        let mut p = lobby_page();
        p.encore = true;
        let many: Vec<data::Room> = (0..14).map(|i| room(&format!("r{i}"), "freeroam", "mainland", 2, 2)).collect();
        p.set_lobbies(lobbies(many, None));
        assert_eq!(p.list_rows(), 10);
        assert_eq!(p.hit(300.0, 138.0 + 10.0), Some(0));
        assert_eq!(p.hit(300.0, 138.0 + 46.0 + 10.0), Some(1));
        assert_eq!(p.hit(300.0, 120.0), None, "the tab strip");
        for _ in 0..14 {
            p.pad(PadEvent::Down);
        }
        assert_eq!((p.focus, p.top), (13, 4));
        assert_eq!(p.hit(300.0, 138.0 + 9.0 * 46.0 + 10.0), Some(13));
        p.pad(PadEvent::A);
        assert!(p.lobby.is_some());
        assert_eq!(p.hit(300.0, 152.0 + 4.0 + 10.0), Some(0));
        assert_eq!(p.hit(700.0, 152.0 + 4.0 + 10.0), None, "the lobby's box column");
    }

    // ---- Forza Horizon 2's lobbies (lobbies/lobby.rs; FH2MP /v1/community/lobbies, ui/community.py LobbiesDialog)

    /// A lobby as the FH2MP server lists it: what it is doing (game/hub.go lobbyStatus), a Road Trip's event of 4, each player's card.
    fn fh2_room(id: &str, kind: &str, status: &str, event: i64, who: &[(u64, &str)], held: i64) -> data::Room {
        data::Room {
            id: id.into(),
            kind: kind.into(),
            status: status.into(),
            event,
            events: if event > 0 { 4 } else { 0 },
            players: who.len() as i64,
            held,
            occupied: who.len() as i64 + held,
            capacity: 12,
            members: who
                .iter()
                .map(|&(xuid, tag)| data::Member {
                    xuid,
                    gamertag: tag.into(),
                    card: Some(Card {
                        xuid,
                        gamertag: tag.into(),
                        level: 30,
                        state: Presence::Playing,
                        ..Default::default()
                    }),
                })
                .collect(),
            ..Default::default()
        }
    }

    const FREE: &str = "fbece95a-1c2d-4e5f-8a9b-0c1d2e3f4a5b";
    const TRIP: &str = "77aa3c10-0000-4000-8000-000000000001";

    fn fh2_page() -> Lobbies {
        let mut s = Lobbies::new(false, &strings(), Game::Fh2, 0, Some(snapshot()));
        s.settle();
        s.set_lobbies(lobbies(
            vec![
                fh2_room(FREE, "freeroam", "Free roaming", 0, &[(3, "Amy"), (40, "Stranger"), (1, "Me")], 0),
                fh2_room(TRIP, "roadtrip", "Voting for a destination", 2, &[(41, "Racer")], 11),
            ],
            None,
        ));
        s.cmds.clear();
        s
    }

    /// The screen opened for Forza Horizon 2 reads FH2's lobbies; their rows say Online Free Roam and Online Road Trip (ui/community.py
    /// MODES), what each is doing with a Road Trip's event first ("Event 2 of 4: Voting for a destination": the row's width cuts the
    /// stage, not the event), and how full; this player's own new lobby is theirs, its time left counting down.
    #[test]
    fn fh2s_lobbies_are_its_servers_in_the_fh2mp_launchers_words() {
        let s = Lobbies::new(false, &strings(), Game::Fh2, 0, Some(snapshot()));
        assert_eq!(s.cmds, [Cmd::Open(true), Cmd::WatchLobbies(Some(Game::Fh2))]);
        let mut s = fh2_page();
        let rooms = s.rooms();
        assert_eq!(s.lobby_lines(&rooms[0]), ["Online Free Roam", "Free roaming", "3 of 12"]);
        // a Storm Island lobby is the same mode on the island's map; the server's words name the island (game/hub.go lobbyStatus)
        let mut isle = fh2_room("isle0001", "roadtrip", "Racing on Storm Island", 1, &[(42, "Islander")], 0);
        isle.map = encore_core::fh2mp_lobbies::MAP_STORM_ISLAND.into();
        assert_eq!(
            s.lobby_lines(&isle),
            ["Online Road Trip", "Event 1 of 4: Racing on Storm Island", "1 of 12"]
        );
        assert_eq!(
            s.lobby_lines(&rooms[1]),
            ["Online Road Trip", "Event 2 of 4: Voting for a destination", "Full"]
        );
        let mut mine = fh2_room(
            "00000000-0000-4000-8000-000000000009",
            "roadtrip",
            "Waiting for your matchmaking request",
            0,
            &[],
            1,
        );
        mine.pending = true;
        let hold = data::Hold {
            id: mine.id.clone(),
            kind: "roadtrip".into(),
            new: true,
            expires_at: 1_300,
            ..Default::default()
        };
        s.set_lobbies(lobbies(vec![mine.clone()], Some(hold)));
        assert_eq!(s.lobby_lines(&mine), ["Online Road Trip", "Your new lobby", "5:00"]);
        s.tick(28.0);
        assert_eq!(s.lobby_lines(&mine)[2], "4:32");
    }

    /// An FH2 lobby is named by its id's first eight characters (ui/community.py "Lobby fbece95a"); Hold a Spot and Let the Spot Go go to
    /// FH2's server; the note says to enter the mode in the game; Play is Forza Horizon 2's.
    #[test]
    fn an_fh2_lobby_holds_a_spot_on_fh2s_server_and_plays_fh2() {
        let mut s = fh2_page();
        s.pad(PadEvent::A);
        let room = s.room_now().expect("open");
        assert_eq!(
            s.lobby_facts(&room),
            [
                ("Lobby".to_string(), "fbece95a".to_string()),
                ("Players".into(), "3 of 12".into()),
                ("Spots held".into(), "0".into())
            ]
        );
        assert_eq!(s.lobby_row_word(&LobbyRow::Play, &room), "Play Forza Horizon 2");
        s.pad(PadEvent::A);
        assert_eq!(s.cmds, [Cmd::HoldLobby(Game::Fh2, FREE.into())]);
        s.cmds.clear();
        assert!(s.done(&Act::Hold(FREE.into()), &Ok(())));
        assert_eq!(
            s.note.as_deref(),
            Some("A spot is held for 5 minutes. Press Play, then enter the game's Online Free Roam.")
        );
        s.set_lobbies(lobbies(s.rooms(), held(FREE)));
        assert_eq!(s.lobby_rows()[0], (LobbyRow::Release, true));
        s.pad(PadEvent::A);
        assert_eq!(s.cmds, [Cmd::CancelHold(Game::Fh2)]);
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        assert!(s.play && s.lobby_game() == Game::Fh2, "the dash starts Forza Horizon 2");
        assert!(s.done(&Act::Hold("roadtrip".into()), &Ok(())));
        assert_eq!(
            s.note.as_deref(),
            Some("A spot is held for 5 minutes. Press Play, then enter the game's Online Road Trip.")
        );
    }

    /// An FH2 lobby's players each open their card in the Guide: a friend, anyone else, this player.
    #[test]
    fn fh2_lobby_players_open_their_cards_in_the_guide() {
        let mut s = fh2_page();
        s.pad(PadEvent::A);
        s.pad(PadEvent::Rb);
        assert_eq!(s.lobby_rows().len(), 3);
        for x in [3, 40, 1] {
            s.pad(PadEvent::A);
            assert_eq!(s.profile.take(), Some(x));
            s.pad(PadEvent::Down);
        }
    }

    /// Y on FH2's lobbies asks for an Online Free Roam or an Online Road Trip (ui/community.py ReservationDialog), held on FH2's server.
    #[test]
    fn y_on_fh2s_lobbies_asks_for_a_free_roam_or_a_road_trip() {
        let mut s = fh2_page();
        s.pad(PadEvent::Y);
        let ask = s.ask.take().expect("a box");
        assert_eq!(
            (ask.tag.as_str(), ask.buttons.as_slice()),
            (
                "new-lobby:fh2",
                ["lobby-mode-freeroam", "lobby-mode-roadtrip-fh2", "button-cancel"].as_slice()
            )
        );
        assert_eq!(Lobbies::lobby_answer(&ask.tag, 0), Some(Cmd::HoldNew(Game::Fh2, "freeroam".into())));
        assert_eq!(Lobbies::lobby_answer(&ask.tag, 1), Some(Cmd::HoldNew(Game::Fh2, "roadtrip".into())));
    }
}

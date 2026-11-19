//! Friends, Messages and Lobbies: the Guide's three-tab page on the HUD's Full blade, as Encore's canvas draws it (board 10, "Guide:
//! Friends, Messages, Lobbies (hudbkgnd + QuickLaunch)"); a conversation (board 11); and the Guide's keyboard (keyboard.rs) to reply or to
//! ask someone to be a friend. The lists' order and their words are the Guide's (guide/src/community.cpp friend_rows, status_words,
//! Trinculo54's) and the FH2MP launcher's (ui/community.py); the data comes from socialnet.rs.
//!
//! Places and sizes are the canvas board's, in the dash's 1280 x 720 units: QuickLaunch.xur's tab scene and hudbkgnd.xur's legend at 1.5.

use encore_core::community::{Card, Chat, Message, Presence, Snapshot};
use encore_core::i18n::{FluentValue, Strings};
use encore_core::lobbies::Lobbies;

use crate::art::{Al, Face, R, Rgba, Surface, r, rgb};
use crate::details::Game;
use crate::guideui::{DIM, ease_guide};
use crate::hud::{self, Blade, Hud};
use crate::keyboard::{Keyboard, Names, Purpose};
use crate::pad::PadEvent;
use crate::socialnet::{self, Act, Cmd};
use crate::theme::Theme;

mod encore;
mod lobby;

pub const FRIENDS: usize = 0;
pub const MESSAGES: usize = 1;
pub const LOBBIES: usize = 2;

/// QuickLaunch.xur's tab scene in its three states (its frames 0, 7 and 23) at 1.5 (+1 x), as the canvas measures it: each tab's x and
/// width, its icon's place, the chosen tab's text, and the shadows the chosen tab's neighbours cast (x, falling to the right).
struct TabState {
    x: [f32; 3],
    w: [f32; 3],
    ix: [f32; 3],
    iy: [f32; 3],
    tx: f32,
    shadows: &'static [(f32, bool)],
}

const STATES: [TabState; 3] = [
    TabState {
        x: [208.0, 664.0, 866.5],
        w: [456.0, 202.5, 202.5],
        ix: [235.0, 748.3, 953.5],
        iy: [99.0, 97.5, 97.5],
        tx: 281.5,
        shadows: &[(664.0, true), (866.5, true)],
    },
    TabState {
        x: [208.0, 410.5, 866.5],
        w: [202.5, 456.0, 202.5],
        ix: [295.0, 437.5, 953.5],
        iy: [99.0, 97.5, 97.5],
        tx: 484.0,
        shadows: &[(385.0, false), (866.5, true)],
    },
    TabState {
        x: [208.0, 410.5, 613.0],
        w: [202.5, 202.5, 456.0],
        ix: [295.0, 501.0, 640.0],
        iy: [99.0, 97.5, 97.5],
        tx: 686.5,
        shadows: &[(587.5, false)],
    },
];
const TAB_ICONS: [&str; 3] = ["xam/ico_32x_Buddies.png", "xam/ico_32x_Mail.png", "xam/ico_32x_lobby.png"];
const TAB_Y: f32 = 91.5;
const TAB_H: f32 = 46.5;
const TAB_ICON: f32 = 31.5;
/// The tab list (board 10): its rows from (206.5, 148.5), 861 wide, 415.5 down; a conversation's (board 11) from 105, 483 down.
const LIST: R = r(206.5, 148.5, 861.0, 415.5);
const CHAT_LIST: R = r(206.5, 105.0, 861.0, 483.0);
/// A row is 69 high and lies 1.5 over the one before it (its top rule on the other's bottom rule).
const ROW_H: f32 = 69.0;
const ROW_STEP: f32 = 67.5;
/// A card (board 13): its rows from the tabs' foot, 430.5 wide, 42 high (the Guide's option_list), and its panes down to 597.
const CARD_OPTS: R = r(208.0, 138.0, 430.5, 459.0);
const OPT_H: f32 = 42.0;
const PANE_B: f32 = 597.0;
/// The blade: hudbkgnd's Blade_Center on the Full state (hud.rs), as the canvas places it.
const OPEN_SECONDS: f32 = 0.26;
/// Sub-page tabs: tab_Switch (the canvas's sounds note).
const TAB_SOUND: &str = "xam/tab_Switch";

/// What a row of the Friends tab is to this player (community.cpp Relation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// They asked this player to be friends.
    Incoming,
    Friend,
    /// This player asked them.
    Outgoing,
    /// Neither: someone met in a conversation (community.cpp Relation::Stranger).
    Player,
}

/// A row of a player's card (community.cpp profile_options, without the game's Invite and Join: the launcher has no game to invite
/// into; with the FH2MP launcher's Copy ID and club invite, ui/community.py 507-596, 603-713).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opt {
    Message,
    ClubInvite,
    CopyId,
    Remove,
    Accept,
    Decline,
    Cancel,
    Request,
    Bio,
}

impl Opt {
    fn word(self) -> &'static str {
        match self {
            Opt::Message => "row-send-message",
            Opt::ClubInvite => "row-invite-to-club",
            Opt::CopyId => "row-copy-player-id",
            Opt::Remove => "row-remove-friend",
            Opt::Accept => "row-accept-request",
            Opt::Decline => "row-decline-request",
            Opt::Cancel => "row-cancel-request",
            Opt::Request => "row-send-request",
            Opt::Bio => "row-view-bio",
        }
    }
}

/// The card's rows for a player who is `kind` to this one, on its Gamer Profile (0) or Personal Profile (1) tab: (row, it can be
/// chosen now). A row that does not apply is left out, one that cannot work now is greyed (community.cpp profile_options).
pub fn card_opts(c: &Card, kind: Kind, tab: usize, me: &Card) -> Vec<(Opt, bool)> {
    if tab == 1 {
        return vec![(Opt::Bio, !c.bio.is_empty())];
    }
    let club = encore_core::community::can_invite_to_club(me) && c.club.is_none();
    match kind {
        Kind::Friend => {
            let mut o = vec![(Opt::Message, true)];
            if club {
                o.push((Opt::ClubInvite, true));
            }
            o.extend([(Opt::CopyId, true), (Opt::Remove, true)]);
            o
        }
        Kind::Incoming => vec![(Opt::Accept, true), (Opt::Decline, true), (Opt::CopyId, true)],
        Kind::Outgoing => vec![(Opt::Cancel, true), (Opt::CopyId, true)],
        // this player in a lobby's list: no request to themselves (ui/community.py show_players)
        Kind::Player if c.xuid != 0 && c.xuid == me.xuid => vec![(Opt::CopyId, true)],
        Kind::Player => vec![(Opt::Request, true), (Opt::Message, false), (Opt::CopyId, true)],
    }
}

/// The Friends tab's players (community.cpp friend_rows): who asked to be a friend, friends in a game, friends online, requests this
/// player sent, friends offline; by gamertag within each.
pub fn friend_rows(s: &Snapshot) -> Vec<(Card, Kind)> {
    let mut out: Vec<(Card, Kind)> = s
        .incoming
        .iter()
        .map(|c| (c.clone(), Kind::Incoming))
        .chain(s.friends.iter().map(|c| (c.clone(), Kind::Friend)))
        .chain(s.outgoing.iter().map(|c| (c.clone(), Kind::Outgoing)))
        .collect();
    let rank = |(c, k): &(Card, Kind)| match (k, c.state) {
        (Kind::Incoming, _) => 0,
        (Kind::Outgoing, _) => 3,
        (_, Presence::Playing) => 1,
        (_, Presence::Online) => 2,
        (_, Presence::Offline) => 4,
    };
    out.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.0.gamertag.to_lowercase().cmp(&b.0.gamertag.to_lowercase()))
    });
    out
}

/// The words the screen draws, read once.
struct Words {
    tabs: [String; 3],
    select: String,
    back: String,
    add_friend: String,
    reply: String,
    request: String,
    request_sent: String,
    online: String,
    offline: String,
    playing: String,
    freeroam: String,
    roadtrip: String,
    you: String,
    no_friends: String,
    no_chats: String,
    no_lobbies: String,
    no_messages: String,
    loading: String,
    switch: String,
    card_tabs: [String; 2],
    club: String,
    gamerscore: String,
    name: String,
    wants: String,
    texts: [String; 4],
    none: [String; 4],
    strings: Strings,
}

impl Words {
    fn new(s: &Strings) -> Words {
        let t = |id: &str| s.tr(id);
        Words {
            tabs: [t("tile-friends"), t("tile-messages"), t("tile-lobbies")],
            select: t("button-select"),
            back: t("button-back"),
            add_friend: t("button-add-friend"),
            reply: t("button-reply"),
            request: t("friend-request"),
            request_sent: t("friend-request-sent"),
            online: t("presence-online"),
            offline: t("presence-offline"),
            playing: t("presence-playing"),
            freeroam: t("lobby-in-freeroam"),
            roadtrip: t("lobby-on-roadtrip"),
            you: t("chat-you"),
            no_friends: t("friends-none"),
            no_chats: t("chats-none"),
            no_lobbies: t("lobbies-none"),
            no_messages: t("chat-empty"),
            loading: t("social-loading"),
            switch: t("button-switch"),
            card_tabs: [t("card-gamer-profile"), t("card-personal-profile")],
            club: t("fact-club"),
            gamerscore: t("fact-gamerscore"),
            name: t("row-real-name"),
            wants: t("wants-to-be-friend"),
            texts: [t("row-motto"), t("row-real-name"), t("row-location"), t("row-bio")],
            none: [t("profile-no-motto"), t("profile-no-name"), t("profile-no-location"), t("profile-no-bio")],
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

/// A conversation open on the screen.
struct ChatView {
    chat: Chat,
    msgs: Vec<Message>,
    loaded: bool,
    focus: usize,
    top: usize,
}

/// A player's card open on the screen (canvas board 13; community.cpp draw_profile): the player as first seen (the server's lists
/// update them while the card is open), the tab, the focus on each tab.
struct CardView {
    first: Card,
    tab: usize,
    focus: [usize; 2],
}

#[derive(Clone, Debug, PartialEq)]
enum Typing {
    AddFriend,
    Reply(String),
}

pub struct Social {
    dev: bool,
    hud: Hud,
    pub tab: usize,
    focus: [usize; 3],
    top: [usize; 3],
    data: Option<Snapshot>,
    /// Why there is nothing to show (no account, the server's words).
    why: Option<String>,
    chat: Option<ChatView>,
    card: Option<CardView>,
    keys: Option<(Box<Keyboard>, Typing)>,
    /// Text for the clipboard (Copy Player ID).
    pub copy: Option<String>,
    words: Words,
    names: Names,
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
    /// Drawn in the Encore theme's layout (social/encore.rs, board 15): a page of its own, not over the hub.
    pub encore: bool,
    /// The game whose lobbies the Lobbies tab lists: Home's when its Lobbies tile opened the page, else the selected game.
    game: Game,
    /// That game's lobbies as its server last listed them (social/lobby.rs), why there are none, and the seconds since.
    lobbies: Option<Lobbies>,
    lobbies_why: Option<String>,
    lobbies_age: f32,
    /// A lobby open, and whether the community thread was asked to read the lobbies.
    lobby: Option<lobby::LobbyView>,
    watching: bool,
    /// Play was chosen in a lobby: the dash starts the game.
    pub play: bool,
    /// Forza Horizon 2's players' cards are the Guide's (the Guide over the dash, dash/guide.rs): a player chosen in a lobby is asked
    /// of the dash (`profile`) instead of opening this page's card.
    pub guide_cards: bool,
    pub profile: Option<u64>,
}

impl Social {
    /// The page on `tab`, its Lobbies tab listing `game`'s lobbies.
    pub fn new(dev: bool, strings: &Strings, tab: usize, game: Game, gamerpic: u32, data: Option<Snapshot>, why: Option<String>) -> Social {
        let mut hud = Hud::new();
        hud.go(Blade::Full);
        let mut s = Social {
            dev,
            hud,
            tab: tab.min(LOBBIES),
            focus: [0; 3],
            top: [0; 3],
            data,
            why,
            chat: None,
            card: None,
            keys: None,
            copy: None,
            words: Words::new(strings),
            names: Names::translated(&|id: &str| strings.tr(id)),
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
            guide_cards: false,
            profile: None,
        };
        s.sounds.append(&mut s.hud.sounds);
        s.watch();
        s
    }

    /// The community as socialnet.rs last read it.
    pub fn set_data(&mut self, data: Option<Snapshot>, why: Option<String>) {
        self.data = data;
        self.why = why;
        for t in 0..3 {
            let n = self.rows_len(t);
            self.focus[t] = self.focus[t].min(n.saturating_sub(1));
            self.top[t] = self.top[t].min(self.focus[t]);
        }
        // the open conversation is read again when someone wrote in it since
        if let (Some(c), Some(d)) = (&mut self.chat, &self.data)
            && let Some(now) = d.chats.iter().find(|x| x.id == c.chat.id)
            && now.last_incoming > c.chat.last_incoming
        {
            c.chat = now.clone();
            self.cmds.push(Cmd::LoadChat(now.id.clone()));
        }
    }

    /// A conversation's messages came.
    pub fn chat_loaded(&mut self, id: &str, msgs: Vec<Message>) {
        let me = self.my_xuid();
        let Some(c) = self.chat.as_mut().filter(|c| c.chat.id == id) else {
            return;
        };
        let was_end = !c.loaded || c.focus + 1 >= c.msgs.len();
        c.msgs = msgs;
        c.loaded = true;
        // the newest is in view, as the conversation opens (and stays there while it is followed)
        if was_end {
            c.focus = c.msgs.len().saturating_sub(1);
            c.top = c.focus.saturating_sub(visible(CHAT_LIST) - 1);
        }
        if let Some(last) = c.msgs.iter().filter(|m| m.sender != me).map(|m| m.id).max()
            && c.chat.unread > 0
        {
            c.chat.unread = 0;
            self.cmds.push(Cmd::MarkRead(c.chat.id.clone(), last));
        }
    }

    /// An action the screen asked for came back.
    /// -> whether the page answered it itself (its keyboard's actions, and a club invite's note); else a refusal is the dash's box.
    pub fn done(&mut self, act: &Act, r: &Result<(), String>) -> bool {
        match act {
            Act::Hold(what) => {
                let kind = if matches!(what.as_str(), "freeroam" | "roadtrip") {
                    Some(what.clone())
                } else {
                    self.room_kind(what)
                };
                return self.hold_done(kind, r);
            }
            Act::CancelHold => return self.hold_done(None, r),
            _ => {}
        }
        if let (Act::ClubInvite(x), Ok(())) = (act, r) {
            let name = self.known(x.parse().unwrap_or(0)).map(|c| c.gamertag).unwrap_or_else(|| x.clone());
            self.note = Some(self.words.strings.tr_args("club-invite-sent", &[("gamertag", FluentValue::from(name))]));
            return true;
        }
        let ours = match (&self.keys, act) {
            (Some((_, Typing::AddFriend)), Act::AddFriend(_)) => true,
            (Some((_, Typing::Reply(c))), Act::Send(s)) => c == s,
            _ => false,
        };
        if !ours {
            return false;
        }
        match r {
            Ok(()) => {
                if let Act::AddFriend(p) = act {
                    self.note = Some(
                        self.words
                            .strings
                            .tr_args("friend-request-sent-to", &[("gamertag", FluentValue::from(p.clone()))]),
                    );
                }
                self.keys = None;
            }
            Err(why) => {
                if let Some((k, _)) = &mut self.keys {
                    k.refused(why.clone());
                    k.returned();
                    self.sounds.push(hud::INACTIVE_SELECT.into());
                }
            }
        }
        true
    }

    /// A player as the server's lists have them now, and what they are to this player (Player when they are in none of the lists).
    fn relation(&self, xuid: u64) -> Option<(Card, Kind)> {
        let d = self.data.as_ref()?;
        let find = |l: &[Card]| l.iter().find(|c| c.xuid == xuid).cloned();
        find(&d.friends)
            .map(|c| (c, Kind::Friend))
            .or_else(|| find(&d.incoming).map(|c| (c, Kind::Incoming)))
            .or_else(|| find(&d.outgoing).map(|c| (c, Kind::Outgoing)))
    }

    fn known(&self, xuid: u64) -> Option<Card> {
        self.relation(xuid)
            .map(|r| r.0)
            .or_else(|| self.card.as_ref().filter(|c| c.first.xuid == xuid).map(|c| c.first.clone()))
    }

    /// The open card's player, as they are now, with what they are to this player.
    fn card_now(&self) -> Option<(Card, Kind)> {
        let cv = self.card.as_ref()?;
        Some(self.relation(cv.first.xuid).unwrap_or((cv.first.clone(), Kind::Player)))
    }

    fn card_rows(&self) -> Vec<(Opt, bool)> {
        let (Some(cv), Some((c, k))) = (self.card.as_ref(), self.card_now()) else {
            return vec![];
        };
        let me = self.data.as_ref().map(|d| d.me.clone()).unwrap_or_default();
        card_opts(&c, k, cv.tab, &me)
    }

    /// Opens `c`'s card on its Gamer Profile, the focus on the first row that can be chosen.
    fn open_card(&mut self, c: Card) {
        self.card = Some(CardView {
            first: c,
            tab: 0,
            focus: [0; 2],
        });
        self.card_focus_first();
    }

    fn card_focus_first(&mut self) {
        let first = self.card_rows().iter().position(|o| o.1).unwrap_or(0);
        if let Some(cv) = &mut self.card {
            cv.focus[cv.tab] = first;
        }
    }

    /// This player's gamertag as the community knows it.
    pub fn my_tag(&self) -> String {
        self.data.as_ref().map(|d| d.me.gamertag.clone()).unwrap_or_default()
    }

    fn my_xuid(&self) -> u64 {
        self.data.as_ref().map_or(0, |d| d.me.xuid)
    }

    fn friends(&self) -> Vec<(Card, Kind)> {
        self.data.as_ref().map(friend_rows).unwrap_or_default()
    }

    fn chats(&self) -> Vec<Chat> {
        self.data.as_ref().map(|d| d.chats.clone()).unwrap_or_default()
    }

    fn rows_len(&self, tab: usize) -> usize {
        match tab {
            FRIENDS => self.friends().len(),
            MESSAGES => self.chats().len(),
            _ => self.rooms().len(),
        }
    }

    /// The page drawn settled (screenshots): the blade open, the dim in.
    pub fn settle(&mut self) {
        self.hud = Hud::settled(Blade::Full);
        self.opened_t = OPEN_SECONDS;
        self.sounds.clear();
    }

    pub fn closed(&self) -> bool {
        self.hud.shut()
    }

    fn close(&mut self) {
        self.hud.go(Blade::Closed);
        self.closing_t.get_or_insert(0.0);
        self.cmds.push(Cmd::Open(false));
        self.watch();
        self.sounds.append(&mut self.hud.sounds);
    }

    /// The keyboard has the keys: the dash sends typed text here.
    pub fn typing(&self) -> bool {
        self.keys.is_some() && self.hud.target() != Blade::Closed
    }

    pub fn type_text(&mut self, t: &str) {
        if let Some((k, _)) = &mut self.keys {
            k.type_text(t);
        }
    }

    pub fn backspace(&mut self) {
        if let Some((k, _)) = &mut self.keys {
            k.backspace();
        }
    }

    pub fn enter(&mut self) {
        if let Some((k, _)) = &mut self.keys {
            k.enter();
        }
    }

    /// B: the keyboard goes, else the conversation, else the card, else the page closes.
    pub fn back(&mut self) {
        if self.hud.target() == Blade::Closed {
            return;
        }
        self.sounds.push(hud::BACK.into());
        if self.keys.is_some() {
            self.keys = None;
        } else if self.chat.is_some() {
            self.chat = None;
        } else if self.card.is_some() {
            self.card = None;
        } else if self.lobby.is_some() {
            self.lobby = None;
        } else {
            self.close();
        }
    }

    fn keyboard(&self, title: String, purpose: Purpose) -> Box<Keyboard> {
        let mut k = Keyboard::new(title, purpose, false, self.names.clone());
        k.gamerpic = self.gamerpic;
        if purpose == Purpose::Text {
            // community.go checkMessage: 1 to 2000 characters
            k = k.with_max(2000);
        }
        Box::new(k)
    }

    /// Opens the conversation `chat` (and reads it).
    fn open_chat(&mut self, chat: Chat) {
        self.cmds.push(Cmd::LoadChat(chat.id.clone()));
        self.chat = Some(ChatView {
            chat,
            msgs: vec![],
            loaded: false,
            focus: 0,
            top: 0,
        });
    }

    pub fn pad(&mut self, e: PadEvent) {
        if self.hud.target() == Blade::Closed {
            return;
        }
        if let Some((k, _)) = &mut self.keys {
            k.pad(e);
            return;
        }
        if let Some(c) = &mut self.chat {
            let n = c.msgs.len();
            match e {
                PadEvent::Up | PadEvent::Down if n > 0 => {
                    let to = if e == PadEvent::Up {
                        c.focus.saturating_sub(1)
                    } else {
                        (c.focus + 1).min(n - 1)
                    };
                    if to != c.focus {
                        c.focus = to;
                        scroll(&mut c.top, to, visible(CHAT_LIST));
                        self.sounds.push(hud::FOCUS.into());
                    }
                }
                PadEvent::A if n > 0 => {
                    let m = &c.msgs[c.focus];
                    self.sounds.push(hud::SELECT.into());
                    self.ask = Some(Ask {
                        tag: "message".into(),
                        title: m.gamertag.clone(),
                        text: m.body.clone(),
                        buttons: vec!["button-ok"],
                    });
                }
                PadEvent::Y => {
                    let (title, id) = (c.chat.title.clone(), c.chat.id.clone());
                    self.sounds.push(hud::SELECT.into());
                    let k = self.keyboard(title, Purpose::Text);
                    self.keys = Some((k, Typing::Reply(id)));
                }
                _ => {}
            }
            return;
        }
        if self.card.is_some() {
            return self.card_pad(e);
        }
        if self.lobby.is_some() {
            return self.lobby_pad(e);
        }
        match e {
            PadEvent::Lb | PadEvent::Left if self.tab > 0 => self.switch(self.tab - 1),
            PadEvent::Rb | PadEvent::Right if self.tab < LOBBIES => self.switch(self.tab + 1),
            PadEvent::Up | PadEvent::Down => {
                let (t, n) = (self.tab, self.rows_len(self.tab));
                if n == 0 {
                    return;
                }
                let to = if e == PadEvent::Up {
                    self.focus[t].saturating_sub(1)
                } else {
                    (self.focus[t] + 1).min(n - 1)
                };
                if to != self.focus[t] {
                    let rows = self.list_rows();
                    self.focus[t] = to;
                    scroll(&mut self.top[t], to, rows);
                    self.sounds.push(hud::FOCUS.into());
                }
            }
            PadEvent::A => self.press(),
            PadEvent::Y if self.tab == LOBBIES => self.new_lobby_ask(),
            PadEvent::Y if self.tab == FRIENDS => {
                self.sounds.push(hud::SELECT.into());
                let k = self.keyboard(self.words.add_friend.clone(), Purpose::Gamertag);
                self.keys = Some((k, Typing::AddFriend));
            }
            _ => {}
        }
    }

    /// Rows the list shows whole: the HUD's six, or the Encore theme's ten.
    fn list_rows(&self) -> usize {
        if self.encore { encore::ROWS } else { visible(LIST) }
    }

    fn switch(&mut self, t: usize) {
        self.tab = t;
        self.sounds.push(TAB_SOUND.into());
        self.watch();
    }

    /// The card's pad (community.cpp handle_profile): LB / RB (and left / right) between its two tabs, up and down over the rows that
    /// can be chosen, A on one.
    fn card_pad(&mut self, e: PadEvent) {
        let rows = self.card_rows();
        let Some(cv) = &mut self.card else { return };
        match e {
            PadEvent::Lb | PadEvent::Left | PadEvent::Rb | PadEvent::Right => {
                let t = if matches!(e, PadEvent::Lb | PadEvent::Left) { 0 } else { 1 };
                if t != cv.tab {
                    cv.tab = t;
                    self.sounds.push(TAB_SOUND.into());
                    // the row kept when it can still be chosen, else the first that can (handle_profile)
                    let now = self.card_rows();
                    if let Some(cv) = &mut self.card
                        && now.get(cv.focus[t]).is_none_or(|o| !o.1)
                    {
                        cv.focus[t] = now.iter().position(|o| o.1).unwrap_or(0);
                    }
                }
            }
            PadEvent::Up | PadEvent::Down => {
                let f = cv.focus[cv.tab];
                let next = if e == PadEvent::Up {
                    (0..f).rev().find(|&i| rows[i].1)
                } else {
                    (f + 1..rows.len()).find(|&i| rows[i].1)
                };
                if let Some(i) = next {
                    cv.focus[cv.tab] = i;
                    self.sounds.push(hud::FOCUS.into());
                }
            }
            PadEvent::A => {
                let Some(&(opt, on)) = rows.get(cv.focus[cv.tab]) else { return };
                if !on {
                    self.sounds.push(hud::INACTIVE_SELECT.into());
                    return;
                }
                self.sounds.push(hud::SELECT.into());
                self.card_act(opt);
            }
            _ => {}
        }
    }

    /// A row of the card chosen (community.cpp handle_profile; the FH2MP launcher's Copy ID and club invite).
    fn card_act(&mut self, opt: Opt) {
        let Some((c, _)) = self.card_now() else { return };
        let x = c.xuid;
        match opt {
            Opt::Message => {
                let id = x.to_string();
                let chat = self.chats().into_iter().find(|ch| ch.id == id).unwrap_or(Chat {
                    id,
                    title: c.gamertag.clone(),
                    ..Default::default()
                });
                self.open_chat(chat);
            }
            Opt::ClubInvite => self.cmds.push(Cmd::ClubInvite(x.to_string())),
            Opt::CopyId => {
                self.copy = Some(crate::account::xuid_hex(x));
                self.note = Some(self.words.strings.tr("player-id-copied"));
            }
            // removing a friend asks first (ui/community.py 716-741)
            Opt::Remove => {
                self.ask = Some(Ask {
                    tag: format!("remove-friend:{x}"),
                    title: c.gamertag.clone(),
                    text: self
                        .words
                        .strings
                        .tr_args("remove-friend-question", &[("gamertag", FluentValue::from(c.gamertag.clone()))]),
                    buttons: vec!["button-yes", "button-no"],
                })
            }
            Opt::Accept => self.cmds.push(Cmd::Accept(x)),
            Opt::Decline | Opt::Cancel => self.cmds.push(Cmd::Decline(x)),
            Opt::Request => self.cmds.push(Cmd::AddFriend(x.to_string())),
            Opt::Bio => {
                self.ask = Some(Ask {
                    tag: "message".into(),
                    title: c.gamertag.clone(),
                    text: c.bio.clone(),
                    buttons: vec!["button-back"],
                })
            }
        }
    }

    /// A on the focused row (community.cpp handle_community): a player opens their card, a conversation opens.
    fn press(&mut self) {
        let t = self.tab;
        match t {
            FRIENDS => {
                let Some((c, _)) = self.friends().get(self.focus[t]).cloned() else {
                    return;
                };
                self.sounds.push(hud::SELECT.into());
                self.open_card(c);
            }
            MESSAGES => {
                let Some(chat) = self.chats().get(self.focus[t]).cloned() else { return };
                self.sounds.push(hud::SELECT.into());
                self.open_chat(chat);
            }
            _ => self.open_lobby(),
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.lobbies_age += dt;
        let mut moving = self.hud.tick(dt) || self.opened_t < OPEN_SECONDS;
        self.opened_t = (self.opened_t + dt).min(OPEN_SECONDS);
        if let Some(t) = &mut self.closing_t {
            *t += dt;
        }
        self.sounds.append(&mut self.hud.sounds);
        let mut sent = None;
        if let Some((k, typing)) = &mut self.keys {
            moving |= k.tick(dt);
            self.sounds.append(&mut k.sounds);
            if std::mem::take(&mut k.submitted) {
                let text = k.text().trim().to_string();
                if text.is_empty() {
                    k.refused(String::new());
                } else {
                    k.busy = true;
                    sent = Some((text, typing.clone()));
                }
            }
        }
        if let Some((text, typing)) = sent {
            self.cmds.push(match typing {
                Typing::AddFriend => Cmd::AddFriend(text),
                Typing::Reply(chat) => Cmd::Send(chat, text),
            });
        }
        moving
    }

    /// The legend (hudbkgnd.xur Legend): A Select, B Back, and Y for what the page adds.
    pub fn legend(&self) -> Vec<(char, String)> {
        let w = &self.words;
        let mut l = vec![('A', w.select.clone()), ('B', w.back.clone())];
        if self.chat.is_some() {
            l.push(('Y', w.reply.clone()));
        } else if self.card.is_none() && self.lobby.is_none() && self.tab == FRIENDS {
            l.push(('Y', w.add_friend.clone()));
        } else if self.card.is_none() && self.lobby.is_none() && self.tab == LOBBIES {
            l.push(('Y', w.strings.tr("button-new-lobby")));
        }
        l
    }

    /// The row under (x, y): its index in the list in view, or among the card's rows.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if let Some((k, _)) = &self.keys {
            return k.hit(x, y);
        }
        if self.encore && self.chat.is_none() && self.card.is_none() && self.lobby.is_some() {
            return self.encore_lobby_hit(x, y);
        }
        if self.chat.is_none() && self.card.is_none() && self.lobby.is_some() {
            let n = self.lobby_rows().len();
            return (CARD_OPTS.contains(x, y) && y < CARD_OPTS.y + OPT_H * n as f32).then(|| ((y - CARD_OPTS.y) / OPT_H) as usize);
        }
        if self.encore && self.chat.is_none() {
            return if self.card.is_some() {
                self.encore_card_hit(x, y)
            } else {
                self.encore_hit(x, y)
            };
        }
        if self.chat.is_none() && self.card.is_some() {
            let n = self.card_rows().len();
            return (CARD_OPTS.contains(x, y) && y < CARD_OPTS.y + OPT_H * n as f32).then(|| ((y - CARD_OPTS.y) / OPT_H) as usize);
        }
        let (list, top, n) = match &self.chat {
            Some(c) => (CHAT_LIST, c.top, c.msgs.len()),
            None => (LIST, self.top[self.tab], self.rows_len(self.tab)),
        };
        if !list.contains(x, y) {
            return None;
        }
        let i = top + ((y - list.y) / ROW_STEP) as usize;
        (i < n).then_some(i)
    }

    pub fn hover(&mut self, i: usize) {
        if let Some((k, _)) = &mut self.keys {
            return k.hover(i);
        }
        let in_lobby = self.chat.is_none() && self.card.is_none() && self.lobby.is_some();
        let lobby_on = in_lobby && self.lobby_rows().get(i).is_some_and(|o| o.1);
        let on_card = self.chat.is_none() && self.card.is_some();
        let enabled = on_card && self.card_rows().get(i).is_some_and(|o| o.1);
        let changed = match (&mut self.chat, &mut self.card) {
            (None, None) if in_lobby => match &mut self.lobby {
                Some(v) if lobby_on => std::mem::replace(&mut v.focus[v.tab], i) != i,
                _ => false,
            },
            (Some(c), _) => std::mem::replace(&mut c.focus, i) != i,
            (None, Some(cv)) if enabled => std::mem::replace(&mut cv.focus[cv.tab], i) != i,
            (None, Some(_)) => false,
            (None, None) => std::mem::replace(&mut self.focus[self.tab], i) != i,
        };
        if changed {
            self.sounds.push(hud::FOCUS.into());
        }
    }

    pub fn click(&mut self, i: usize) {
        if let Some((k, _)) = &mut self.keys {
            return k.click(i);
        }
        let focus = match (&self.chat, &self.card, &self.lobby) {
            (Some(c), _, _) => c.focus,
            (None, Some(cv), _) => cv.focus[cv.tab],
            (None, None, Some(v)) => v.focus[v.tab],
            (None, None, None) => self.focus[self.tab],
        };
        if i == focus {
            self.pad(PadEvent::A);
        }
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        // the Guide's dim behind it (guide.cpp Guide::draw), in as the page opens and out as it closes
        let open = ease_guide(self.opened_t / OPEN_SECONDS);
        let shut = self.closing_t.map_or(0.0, |t| ease_guide(t / OPEN_SECONDS));
        if self.encore && self.keys.is_none() && self.chat.is_none() {
            // guide.cpp Guide::draw: the dim over what is behind, then the frame growing from 0.92 as it fades in
            let k = open * (1.0 - shut);
            s.fill(s.visible(), [0, 0, 0, DIM], k * alpha);
            let (s, op) = (&s.zoomed(0.92 + 0.08 * k), k * alpha);
            return match (&self.card, &self.lobby) {
                (Some(cv), _) => self.draw_encore_card(s, th, cv, op),
                (None, Some(v)) => self.draw_encore_lobby(s, th, v, op),
                (None, None) => self.draw_encore(s, th, op),
            };
        }
        s.fill(s.visible(), [0, 0, 0, DIM], open * (1.0 - shut) * alpha);
        if let Some((k, _)) = &self.keys {
            k.draw(s, th, open * (1.0 - shut) * alpha, 1.0);
            return;
        }
        self.hud.draw(&hud::surface(s), th, alpha);
        let a = self.hud.content() * alpha;
        if a <= 0.0 {
            return;
        }
        let title = match (&self.chat, self.card_now()) {
            (Some(c), _) => c.chat.title.clone(),
            (None, Some((c, _))) => c.gamertag,
            (None, None) => match self.room_now() {
                Some(room) if self.lobby.is_some() => self.lobby_lines(&room)[0].clone(),
                _ => self.words.tabs[self.tab].clone(),
            },
        };
        // the header over the blade: the page's name, the player's picture, the time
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
        match (&self.chat, &self.card) {
            (Some(c), _) => self.draw_chat(s, th, c, a),
            (None, Some(cv)) => self.draw_card(s, th, cv, a),
            (None, None) if self.lobby.is_some() => {
                if let Some(v) = &self.lobby {
                    self.draw_lobby(s, th, v, a);
                }
            }
            (None, None) => {
                self.draw_tabs(s, th, a);
                self.draw_list(s, th, a);
            }
        }
        hud::legend_packed(&hud::surface(s), self.hud.legend_at(), &self.legend(), th.encore, a);
        if self.chat.is_none() && self.card.is_some() {
            switch_keys(s, &self.words.switch, a);
        }
    }

    /// A player's card (canvas board 13; community.cpp draw_profile and profile_side, in the Guide's page frame): two tabs, the rows on
    /// the left, and on the right the gamer card on its band (gamercard.xur at 1.5) over the pane with what they play and their presence,
    /// or their personal texts.
    fn draw_card(&self, s: &Surface, th: &Theme, cv: &CardView, a: f32) {
        let Some((c, kind)) = self.card_now() else { return };
        let white = rgb(255, 255, 255);
        let x360 = th.x360;
        // the tabs: 430.5 each; the chosen one the panel, its neighbour under its shadow (draw_profile, tab_shadow)
        for t in 0..2 {
            let on = t == cv.tab;
            let box_ = r(208.0 + 430.5 * t as f32, TAB_Y, 430.5, TAB_H);
            match (x360, on) {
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
            s.text(
                &self.words.card_tabs[t],
                r(tx, TAB_Y, tw, 28.5 + 6.0),
                18.0,
                Face::Regular,
                ink,
                [0; 4],
                h,
                Al::Center,
                a,
            );
        }
        let (d, t) = ([15, 15, 15, 120], [15, 15, 15, 0]);
        if cv.tab == 0 {
            s.gradient(r(638.5, TAB_Y, 25.5, 43.5), &[(0.0, d), (0.482, d), (0.909, t), (1.0, t)], 0.0, 0.8 * a);
        } else {
            s.gradient(r(613.0, TAB_Y, 25.5, 43.5), &[(0.0, t), (0.091, t), (0.518, d), (1.0, d)], 0.0, 0.8 * a);
        }
        // the rows: 42 high from the tabs' foot, their text 18 pt 27 in (option_list)
        let panel = r(CARD_OPTS.x, CARD_OPTS.y, CARD_OPTS.w, PANE_B - CARD_OPTS.y);
        if x360 {
            s.gradient(panel, &[(0.0, rgb(232, 235, 235)), (1.0, rgb(201, 207, 209))], -90.0, a);
        } else {
            s.gradient(panel, th.form_panel, -90.0, a);
        }
        let me = self.data.as_ref().map(|d| d.me.clone()).unwrap_or_default();
        let rows = card_opts(&c, kind, cv.tab, &me);
        let rule = rule_of(th);
        for (i, (opt, on)) in rows.iter().enumerate() {
            let y = CARD_OPTS.y + OPT_H * i as f32;
            let focused = *on && i == cv.focus[cv.tab];
            if focused {
                s.fill(r(CARD_OPTS.x, y, CARD_OPTS.w, OPT_H), th.form_bar, a);
            } else {
                s.fill(r(CARD_OPTS.x, y + OPT_H - 1.0, CARD_OPTS.w, 1.0), rule, a);
            }
            let ink = match (*on, focused) {
                (_, true) => th.form_ink_focus,
                (true, false) => tab_ink(th),
                (false, false) => {
                    if x360 {
                        rgb(150, 156, 160)
                    } else {
                        th.form_ink_dim
                    }
                }
            };
            let label = self.words.strings.tr(opt.word());
            s.text(
                &label,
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
        // the pane, its band, and the gamer card on the band (gamercard.xur: 270 x 85, its title bar 24, the picture 61, facts from 70 in,
        // 18 apart, all at 1.5)
        let pane = r(638.5, CARD_OPTS.y, 430.5, PANE_B - CARD_OPTS.y);
        let band = r(638.5, CARD_OPTS.y, 430.5, 154.5);
        let card = r(652.0, 151.5, 405.0, 127.5);
        if x360 {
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
        let mut name_w = card.w - 27.0;
        if c.level > 0 {
            let lv = c.level.to_string();
            let lw = s.measure(&lv, 20.0, Face::Bold);
            let right = card.x + card.w - 13.5;
            s.text(
                &lv,
                r(right - lw, card.y, lw, 36.0),
                20.0,
                Face::Bold,
                bar_ink,
                [0; 4],
                Al::End,
                Al::Center,
                a,
            );
            let tw = s.measure("LVL", 9.0, Face::Bold);
            s.text(
                "LVL",
                r(right - lw - 10.0 - tw, card.y, tw, 36.0),
                9.0,
                Face::Bold,
                bar_ink,
                [0; 4],
                Al::End,
                Al::Center,
                0.85 * a,
            );
            name_w -= lw + 10.0 + tw + 12.0;
        }
        s.text(
            &c.gamertag,
            r(card.x + 13.5, card.y, name_w, 36.0),
            18.0,
            Face::Regular,
            bar_ink,
            [0; 4],
            Al::Start,
            Al::Center,
            a,
        );
        let pic = r(card.x, card.y + 36.0, 91.5, 91.5);
        let name = socialnet::picture_name(self.dev, &c).unwrap_or_else(|| crate::art::stock_picture((c.xuid % 13) as u32));
        s.fill(pic, rgb(154, 160, 166), a);
        s.photo(&name, pic, a);
        let fact_ink = tab_ink(th);
        let club = match c.club_tag() {
            "" => "-".to_string(),
            t => t.to_string(),
        };
        let mut facts = vec![(self.words.club.clone(), club)];
        if let Some(g) = c.gamerscore {
            facts.push((self.words.gamerscore.clone(), g.to_string()));
        }
        if cv.tab == 0 && !c.name.is_empty() {
            facts.push((self.words.name.clone(), c.name.clone()));
        }
        for (i, (k, v)) in facts.iter().enumerate() {
            let fr = r(card.x + 105.0, card.y + 36.0 + 27.0 * i as f32, 286.5, 27.0);
            s.text(k, fr, 18.0, Face::Regular, fact_ink, [0; 4], Al::Start, Al::Center, a);
            s.text(v, fr, 18.0, Face::Regular, fact_ink, [0; 4], Al::End, Al::Center, a);
        }
        // under the band: what they play and their presence, or the personal texts (profile_side)
        let (side, muted) = if x360 {
            (rgb(235, 235, 235), rgb(205, 210, 214))
        } else {
            (th.form_meta, th.form_ink_dim)
        };
        let area = r(662.5, band.y + band.h, 382.5, PANE_B - band.y - band.h);
        let clip = s.clipped(area);
        if cv.tab == 0 {
            if c.state == Presence::Playing {
                let y = area.y + 16.0;
                dot(&clip, area.x + 26.0, y + 26.0, 26.0, th.form_bar, a);
                crate::guideui::icon_mid(
                    &clip,
                    30.0 * s.s,
                    area.x + 26.0,
                    y + 26.0,
                    crate::art::colour(bar_ink, a),
                    crate::guideui::I_CAR,
                );
                let (game, place) = match c.lobby.as_ref().map(|l| l.kind.as_str()) {
                    Some("freeroam") => (encore_fh2::NAME.to_string(), self.words.freeroam.clone()),
                    Some("roadtrip") => (encore_fh2::NAME.to_string(), self.words.roadtrip.clone()),
                    _ => (self.words.playing.clone(), String::new()),
                };
                clip.text(
                    &game,
                    r(area.x + 66.0, y, area.w - 66.0, 28.0),
                    15.75,
                    Face::Regular,
                    side,
                    [0; 4],
                    Al::Start,
                    Al::Center,
                    a,
                );
                clip.text(
                    &place,
                    r(area.x + 66.0, y + 28.0, area.w - 66.0, 24.0),
                    12.75,
                    Face::Regular,
                    muted,
                    [0; 4],
                    Al::Start,
                    Al::Center,
                    a,
                );
            }
            // presence, at the pane's foot
            let mut pres = match (c.state, c.last_seen_ago) {
                (Presence::Offline, Some(secs)) => self.words.strings.tr_args(
                    "presence-last-online",
                    &[(
                        "ago",
                        FluentValue::from(encore_core::home::ago(&serde_json::json!(1_000_000.0 - secs as f64), 1_000_000.0)),
                    )],
                ),
                (Presence::Offline, None) => self.words.offline.clone(),
                _ => self.words.online.clone(),
            };
            match kind {
                Kind::Incoming => pres = format!("{pres} · {}", self.words.wants),
                Kind::Outgoing => pres = format!("{pres} · {}", self.words.request_sent),
                _ => {}
            }
            let py = area.y + area.h - 13.5 - 30.0;
            let pcol = if c.state == Presence::Offline { muted } else { side };
            crate::guideui::icon_mid(
                &clip,
                24.0 * s.s,
                area.x + 12.0,
                py + 15.0,
                crate::art::colour(pcol, a),
                crate::guideui::I_PERSON,
            );
            clip.text(
                &pres,
                r(area.x + 32.0, py, area.w - 32.0, 30.0),
                16.5,
                Face::Regular,
                side,
                [0; 4],
                Al::Start,
                Al::Center,
                a,
            );
        } else {
            // a 15-unit label over 19-unit text, the 360's words when there is none (profile_side)
            let vals = [&c.motto, &c.name, &c.location, &c.bio];
            let mut y = area.y + 14.0;
            for (i, val) in vals.into_iter().enumerate() {
                clip.text(
                    &self.words.texts[i],
                    r(area.x, y, area.w, 20.0),
                    11.25,
                    Face::Regular,
                    muted,
                    [0; 4],
                    Al::Start,
                    Al::Center,
                    a,
                );
                y += 20.0;
                let (text, col) = if val.is_empty() { (&self.words.none[i], muted) } else { (val, side) };
                let lines = hud::wrap(text, area.w, &|t| s.measure(t, 14.25, Face::Regular));
                for l in &lines {
                    clip.text(
                        l,
                        r(area.x, y, area.w, 23.75),
                        14.25,
                        Face::Regular,
                        col,
                        [0; 4],
                        Al::Start,
                        Al::Center,
                        a,
                    );
                    y += 23.75;
                }
                y += 8.0;
            }
        }
    }

    fn draw_tabs(&self, s: &Surface, th: &Theme, a: f32) {
        let st = &STATES[self.tab];
        let white = rgb(255, 255, 255);
        for i in 0..3 {
            let on = i == self.tab;
            let box_ = r(st.x[i], TAB_Y, st.w[i], TAB_H);
            match (th.x360, on) {
                (true, true) => s.nine_scaled("xam/TabOn.png", box_, [5.0, 6.0, 5.0, 6.0], 1.5, true, white, a),
                (true, false) => s.nine_scaled("xam/TabOff8.png", box_, [5.0, 5.0, 5.0, 8.0], 1.5, true, white, a),
                // another theme: the 360's light tab pictures would leave the theme's light ink unreadable, so the chosen tab is the
                // blade itself and the others the description panel's darker fill, as the Guide's themes draw its tab strips
                // (community.cpp draw_profile: panel_fill on, TAB off) (my mapping of the canvas's FH2MP theme)
                (false, true) => s.gradient(box_, th.form_panel, -90.0, a),
                (false, false) => s.gradient(box_, th.form_shader, -90.0, a),
            }
        }
        for &(x, right) in st.shadows {
            // linear-gradient(to right|left, rgba(15,15,15,0.47) 48.2%, transparent 90.9%)
            let (d, t) = ([15, 15, 15, 120], [15, 15, 15, 0]);
            let stops = if right {
                [(0.0, d), (0.482, d), (0.909, t), (1.0, t)]
            } else {
                [(0.0, t), (0.091, t), (0.518, d), (1.0, d)]
            };
            s.gradient(r(x, TAB_Y, 25.5, 43.5), &stops, 0.0, 0.8 * a);
        }
        let ink = tab_ink(th);
        for (i, icon) in TAB_ICONS.iter().enumerate() {
            let on = i == self.tab;
            s.image(icon, r(st.ix[i], st.iy[i], TAB_ICON, TAB_ICON), if on { ink } else { white }, a);
        }
        s.text(
            &self.words.tabs[self.tab],
            r(st.tx, 97.5, 378.0, 31.5),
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
        let t = self.tab;
        let empty = |text: &str| {
            s.text(
                text,
                r(LIST.x + 27.0, LIST.y, LIST.w - 54.0, ROW_H),
                16.5,
                Face::Regular,
                row_ink(th),
                [0; 4],
                Al::Start,
                Al::Center,
                a,
            );
        };
        if t == LOBBIES {
            let rooms = self.rooms();
            if rooms.is_empty() {
                return empty(self.lobbies_why.as_deref().unwrap_or(&self.words.no_lobbies));
            }
            let clip = s.clipped(LIST);
            let (top, n) = (self.top[t], visible(LIST));
            for (i, room) in rooms.iter().enumerate().skip(top).take(n + 1) {
                let y = LIST.y + (i - top) as f32 * ROW_STEP;
                let pic = Pic::Glyph("xam/ico_32x_lobby.png");
                self.row(&clip, th, LIST.x, y, &pic, &self.lobby_lines(room), i == self.focus[t], 440.0, a);
            }
            return more_marks(s, th, top, n, rooms.len(), LIST, a);
        }
        if self.data.is_none() {
            return empty(self.why.as_deref().unwrap_or(&self.words.loading));
        }
        let now = crate::screens::unix_now();
        let lines: Vec<(Pic, [String; 3])> = match t {
            FRIENDS => self
                .friends()
                .iter()
                .map(|(c, k)| (Pic::Player(Box::new(c.clone())), self.friend_lines(c, *k, now)))
                .collect(),
            _ => self.chats().iter().map(|c| (self.chat_pic(c), self.chat_lines(c))).collect(),
        };
        if lines.is_empty() {
            return empty(if t == FRIENDS { &self.words.no_friends } else { &self.words.no_chats });
        }
        let clip = s.clipped(LIST);
        let (top, n) = (self.top[t], visible(LIST));
        for (i, (pic, l)) in lines.iter().enumerate().skip(top).take(n + 1) {
            let y = LIST.y + (i - top) as f32 * ROW_STEP;
            self.row(&clip, th, LIST.x, y, pic, l, i == self.focus[t], 440.0, a);
        }
        more_marks(s, th, top, n, lines.len(), LIST, a);
    }

    fn draw_chat(&self, s: &Surface, th: &Theme, c: &ChatView, a: f32) {
        if !c.loaded || c.msgs.is_empty() {
            let text = if c.loaded { &self.words.no_messages } else { &self.words.loading };
            s.text(
                text,
                r(CHAT_LIST.x + 27.0, CHAT_LIST.y, 600.0, ROW_H),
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
        let me = self.my_xuid();
        let clip = s.clipped(CHAT_LIST);
        let n = visible(CHAT_LIST);
        let now = crate::screens::unix_now();
        for (i, m) in c.msgs.iter().enumerate().skip(c.top).take(n + 1) {
            let y = CHAT_LIST.y + (i - c.top) as f32 * ROW_STEP;
            let who = if m.sender == me { self.words.you.clone() } else { m.gamertag.clone() };
            let card = self.card_of(m.sender).unwrap_or(Card {
                xuid: m.sender,
                gamertag: m.gamertag.clone(),
                ..Default::default()
            });
            let l = [who, m.body.replace('\n', " "), when(m.created, now)];
            self.row(&clip, th, CHAT_LIST.x, y, &Pic::Player(Box::new(card)), &l, i == c.focus, 640.0, a);
        }
        more_marks(s, th, c.top, n, c.msgs.len(), CHAT_LIST, a);
    }

    fn card_of(&self, xuid: u64) -> Option<Card> {
        let d = self.data.as_ref()?;
        std::iter::once(&d.me).chain(&d.friends).find(|c| c.xuid == xuid).cloned()
    }

    fn chat_pic(&self, c: &Chat) -> Pic {
        if c.is_club() {
            return Pic::Glyph("xam/ico_32x_Buddies.png");
        }
        let x: u64 = c.id.parse().unwrap_or(0);
        Pic::Player(Box::new(self.card_of(x).unwrap_or(Card {
            xuid: x,
            ..Default::default()
        })))
    }

    /// A friend's row (community.cpp player_row, status_words; the canvas board's three lines): the gamertag, what they are doing or
    /// what the request is, and at the right the game they play or when they were last here.
    fn friend_lines(&self, c: &Card, k: Kind, now: f64) -> [String; 3] {
        let w = &self.words;
        let (l2, l3) = match (k, c.state) {
            (Kind::Incoming, _) => (w.request.clone(), String::new()),
            (Kind::Outgoing, _) => (w.request_sent.clone(), String::new()),
            (_, Presence::Playing) => match c.lobby.as_ref().map(|l| l.kind.as_str()) {
                Some("freeroam") => (w.freeroam.clone(), encore_fh2::NAME.to_string()),
                Some("roadtrip") => (w.roadtrip.clone(), encore_fh2::NAME.to_string()),
                _ => (w.playing.clone(), String::new()),
            },
            (_, Presence::Online) => (w.online.clone(), String::new()),
            (_, Presence::Offline) => (
                w.offline.clone(),
                c.last_seen_ago
                    .map(|s| encore_core::home::ago(&serde_json::json!(now - s as f64), now))
                    .unwrap_or_default(),
            ),
        };
        let name = match c.club_tag() {
            "" => c.gamertag.clone(),
            tag => format!("{} [{tag}]", c.gamertag),
        };
        [name, l2, l3]
    }

    /// A conversation's row (the canvas board's Messages tab): its title, its last line, and how many are new.
    fn chat_lines(&self, c: &Chat) -> [String; 3] {
        let new = if c.unread > 0 {
            self.words.strings.tr_args("chat-unread", &[("count", FluentValue::from(c.unread))])
        } else {
            String::new()
        };
        [c.title.clone(), c.last.replace('\n', " "), new]
    }

    /// One row (board 10's list item): the picture 60 square at (9, 3), the name 18 pt from 76.5, the second line 16.5 pt under it, the
    /// third right-aligned to 804; the focused row in the theme's bar.
    #[allow(clippy::too_many_arguments)]
    fn row(&self, s: &Surface, th: &Theme, x: f32, y: f32, pic: &Pic, l: &[String; 3], focused: bool, second_w: f32, a: f32) {
        let w = LIST.w;
        let rule = rule_of(th);
        if focused {
            s.fill(r(x, y, w, ROW_H), th.form_bar, a);
        } else {
            s.fill(r(x, y, w, 1.5), rule, a);
            s.fill(r(x, y + ROW_H - 1.5, w, 1.5), rule, a);
        }
        let pr = r(x + 9.0, y + 3.0, 60.0, 60.0);
        match pic {
            Pic::Player(c) => {
                // this player: the picture the dash wears (theirs from the server, or the stock one chosen); others: theirs, else a stock one
                let name = if c.xuid != 0 && c.xuid == self.my_xuid() {
                    crate::art::player_picture(self.gamerpic)
                } else {
                    socialnet::picture_name(self.dev, c).unwrap_or_else(|| crate::art::stock_picture((c.xuid % 13) as u32))
                };
                s.fill(pr, rgb(154, 160, 166), a);
                s.photo(&name, pr, a);
            }
            Pic::Glyph(g) => {
                s.fill(pr, rgb(170, 176, 181), a);
                s.image(g, r(pr.x + 9.0, pr.y + 9.0, 42.0, 42.0), rgb(255, 255, 255), a);
            }
        }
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
            r(x + 76.5, y + 28.5, second_w, 39.0),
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

/// What a row shows at its left.
enum Pic {
    Player(Box<Card>),
    /// A white icon on the grey square (the club's conversation).
    Glyph(&'static str),
}

/// A filled circle (the card's playing mark: profile_side's accent circle).
fn dot(s: &Surface, cx: f32, cy: f32, rad: f32, c: Rgba, a: f32) {
    s.p.circle_filled(s.pos(cx, cy), rad * s.s, crate::art::colour(c, a));
}

/// The card's LB and RB keys and Switch after the HUD legend (canvas board 13: hudbkgnd's legend has no shoulder buttons; the Guide's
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

/// A message's time: the time of day today, else the day (the canvas's "17:40", "Yesterday" become the player's clock's words).
fn when(created: f64, now: f64) -> String {
    use chrono::TimeZone;
    let (Some(t), Some(n)) = (
        chrono::Local.timestamp_opt(created as i64, 0).single(),
        chrono::Local.timestamp_opt(now as i64, 0).single(),
    ) else {
        return String::new();
    };
    if t.date_naive() == n.date_naive() {
        t.format("%-I:%M %p").to_string()
    } else {
        t.format("%-m/%-d").to_string()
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
    use encore_core::community::Lobby;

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

    fn snapshot() -> Snapshot {
        Snapshot {
            me: card(1, "Me", Presence::Online),
            friends: vec![
                card(2, "zed", Presence::Offline),
                card(3, "Amy", Presence::Online),
                card(4, "bob", Presence::Playing),
            ],
            incoming: vec![card(5, "Asker", Presence::Offline)],
            outgoing: vec![card(6, "Asked", Presence::Online)],
            chats: vec![
                Chat {
                    id: "club".into(),
                    title: "[FOX] Fox Racing".into(),
                    last: "hi".into(),
                    unread: 2,
                    last_incoming: 9,
                },
                Chat {
                    id: "3".into(),
                    title: "Amy".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    /// community.cpp friend_rows: who asked first, then playing, online, the requests sent, offline.
    #[test]
    fn friends_are_listed_in_the_guides_order() {
        let order: Vec<(String, Kind)> = friend_rows(&snapshot()).into_iter().map(|(c, k)| (c.gamertag, k)).collect();
        assert_eq!(
            order,
            [
                ("Asker".to_string(), Kind::Incoming),
                ("bob".to_string(), Kind::Friend),
                ("Amy".to_string(), Kind::Friend),
                ("Asked".to_string(), Kind::Outgoing),
                ("zed".to_string(), Kind::Friend),
            ]
        );
    }

    #[test]
    fn every_word_the_screen_reads_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        for id in [
            "tile-friends",
            "tile-messages",
            "tile-lobbies",
            "button-add-friend",
            "button-reply",
            "friend-request",
            "friend-request-sent",
            "presence-online",
            "presence-offline",
            "presence-playing",
            "lobby-in-freeroam",
            "lobby-on-roadtrip",
            "chat-you",
            "friends-none",
            "chats-none",
            "lobbies-none",
            "chat-empty",
            "social-loading",
            "friend-request-from",
            "friend-request-sent-to",
            "chat-unread",
            "button-accept",
            "button-decline",
            "button-cancel-request",
            "card-gamer-profile",
            "card-personal-profile",
            "row-send-message",
            "row-invite-to-club",
            "row-copy-player-id",
            "row-remove-friend",
            "row-accept-request",
            "row-decline-request",
            "row-cancel-request",
            "row-send-request",
            "row-view-bio",
            "fact-club",
            "fact-gamerscore",
            "wants-to-be-friend",
            "presence-last-online",
            "profile-no-motto",
            "profile-no-name",
            "profile-no-location",
            "profile-no-bio",
            "remove-friend-question",
            "club-invite-sent",
            "player-id-copied",
            "button-switch",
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

    /// A friend's three lines: in a lobby, the lobby and the game; offline, how long ago; a club's tag beside the name.
    #[test]
    fn a_friends_row_says_what_they_are_doing() {
        let s = Social::new(false, &strings(), FRIENDS, Game::Fh3, 0, Some(snapshot()), None);
        let mut c = card(4, "bob", Presence::Playing);
        c.lobby = Some(Lobby {
            kind: "freeroam".into(),
            ..Default::default()
        });
        assert_eq!(
            s.friend_lines(&c, Kind::Friend, 0.0),
            ["bob".to_string(), "In Free Roam".into(), encore_fh2::NAME.into()]
        );
        let mut off = card(2, "zed", Presence::Offline);
        off.last_seen_ago = Some(7200);
        off.club = Some(encore_core::community::Club {
            tag: "FOX".into(),
            ..Default::default()
        });
        assert_eq!(
            s.friend_lines(&off, Kind::Friend, 1_000_000.0),
            ["zed [FOX]".to_string(), "Offline".into(), "2 h ago".into()]
        );
        assert_eq!(s.friend_lines(&off, Kind::Incoming, 0.0)[1], "Friend Request");
    }

    /// Tabs move with LB / RB and play tab_Switch; Y on Friends opens the keyboard, whose text goes out as a friend request; a refusal
    /// comes back on the keyboard, a request that went through closes it with a note.
    #[test]
    fn tabs_switch_and_add_friend_goes_out_and_comes_back() {
        let mut s = Social::new(false, &strings(), FRIENDS, Game::Fh3, 0, Some(snapshot()), None);
        assert_eq!(s.cmds, [Cmd::Open(true)], "the community is read at once as the page opens");
        s.cmds.clear();
        s.pad(PadEvent::Rb);
        assert_eq!(s.tab, MESSAGES);
        assert!(s.sounds.contains(&TAB_SOUND.to_string()));
        s.pad(PadEvent::Lb);
        s.pad(PadEvent::Y);
        assert!(s.typing());
        s.type_text("Maplefox");
        s.enter();
        s.tick(0.0);
        assert_eq!(s.cmds, [Cmd::AddFriend("Maplefox".into())]);
        s.done(&Act::AddFriend("Maplefox".into()), &Err("No player has that gamertag or ID.".into()));
        assert!(s.typing(), "refused: the keyboard stays with why");
        s.done(&Act::AddFriend("Maplefox".into()), &Ok(()));
        assert!(!s.typing());
        assert_eq!(s.note.as_deref(), Some("Friend request sent to Maplefox."));
    }

    /// A on a request asks what to do with it; A on a friend opens your conversation, read at once; a reply goes to that conversation;
    /// the newest message is in view and what was unread is marked read up to it.
    #[test]
    fn a_friend_opens_your_conversation_and_a_reply_goes_to_it() {
        let mut s = Social::new(false, &strings(), FRIENDS, Game::Fh3, 0, Some(snapshot()), None);
        s.cmds.clear();
        s.pad(PadEvent::Down);
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        assert_eq!(s.card_now().map(|c| c.0.gamertag), Some("Amy".into()), "A opens Amy's card");
        s.pad(PadEvent::A);
        assert_eq!(s.cmds, [Cmd::LoadChat("3".into())], "Send Message: Amy's conversation");
        s.cmds.clear();
        let m = |id, sender| Message {
            id,
            sender,
            gamertag: "Amy".into(),
            body: "hi".into(),
            created: 0.0,
        };
        s.chat_loaded("3", vec![m(1, 3), m(2, 1), m(3, 3)]);
        assert_eq!(s.chat.as_ref().unwrap().focus, 2, "the newest in view");
        s.pad(PadEvent::Y);
        s.type_text("on my way");
        s.enter();
        s.tick(0.0);
        assert_eq!(s.cmds, [Cmd::Send("3".into(), "on my way".into())]);
        s.back();
        s.back();
        assert!(s.chat.is_none() && s.card.is_some(), "B from the conversation comes back to the card");
        s.back();
        assert!(s.card.is_none() && !s.closed());
    }

    fn club(role: &str) -> Option<encore_core::community::Club> {
        Some(encore_core::community::Club {
            tag: "FOX".into(),
            role: role.into(),
            ..Default::default()
        })
    }

    /// community.cpp profile_options in the launcher: a row per what the player is to you; Invite to Club only for a leader or co-leader
    /// asking someone in no club; the Personal Profile's View Bio greyed without a bio.
    #[test]
    fn a_cards_rows_follow_what_the_player_is_to_you() {
        let words = |o: Vec<(Opt, bool)>| o;
        let (mut me, them) = (card(1, "Me", Presence::Online), card(2, "Them", Presence::Online));
        assert_eq!(
            words(card_opts(&them, Kind::Friend, 0, &me)),
            [(Opt::Message, true), (Opt::CopyId, true), (Opt::Remove, true)]
        );
        me.club = club("coleader");
        assert_eq!(card_opts(&them, Kind::Friend, 0, &me)[1], (Opt::ClubInvite, true));
        let mut clubbed = them.clone();
        clubbed.club = club("member");
        assert!(
            !card_opts(&clubbed, Kind::Friend, 0, &me).iter().any(|o| o.0 == Opt::ClubInvite),
            "already in a club"
        );
        me.club = club("member");
        assert!(
            !card_opts(&them, Kind::Friend, 0, &me).iter().any(|o| o.0 == Opt::ClubInvite),
            "a member invites no one"
        );
        assert_eq!(card_opts(&them, Kind::Incoming, 0, &me)[..2], [(Opt::Accept, true), (Opt::Decline, true)]);
        assert_eq!(card_opts(&them, Kind::Outgoing, 0, &me)[0], (Opt::Cancel, true));
        assert_eq!(card_opts(&them, Kind::Player, 0, &me)[..2], [(Opt::Request, true), (Opt::Message, false)]);
        assert_eq!(card_opts(&them, Kind::Friend, 1, &me), [(Opt::Bio, false)]);
    }

    /// Accept on a request's card asks the server; once its lists say they are a friend, the same card shows a friend's rows. Copy
    /// Player ID copies 0x...; Remove Friend asks first; RB goes to the Personal Profile.
    #[test]
    fn a_card_acts_and_follows_the_servers_lists() {
        let mut s = Social::new(false, &strings(), FRIENDS, Game::Fh3, 0, Some(snapshot()), None);
        s.pad(PadEvent::A);
        assert_eq!(s.card_now().map(|c| c.1), Some(Kind::Incoming), "Asker's request");
        s.cmds.clear();
        s.pad(PadEvent::A);
        assert_eq!(s.cmds, [Cmd::Accept(5)]);
        let mut now = snapshot();
        let asker = now.incoming.remove(0);
        now.friends.push(asker);
        s.set_data(Some(now), None);
        assert_eq!(s.card_now().map(|c| c.1), Some(Kind::Friend));
        assert_eq!(s.card_rows()[0].0, Opt::Message);
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        assert_eq!(s.copy.as_deref(), Some("0x5"));
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        assert_eq!(s.ask.as_ref().map(|a| a.tag.as_str()), Some("remove-friend:5"));
        s.pad(PadEvent::Rb);
        assert_eq!(s.card.as_ref().map(|c| c.tab), Some(1));
        assert!(s.sounds.contains(&TAB_SOUND.to_string()));
    }

    /// Opening the club's conversation marks it read up to the newest message someone else wrote.
    #[test]
    fn an_unread_conversation_is_marked_read_when_it_is_read() {
        let mut s = Social::new(false, &strings(), MESSAGES, Game::Fh3, 0, Some(snapshot()), None);
        s.cmds.clear();
        s.pad(PadEvent::A);
        assert_eq!(s.cmds, [Cmd::LoadChat("club".into())]);
        s.cmds.clear();
        let m = |id, sender| Message {
            id,
            sender,
            ..Default::default()
        };
        s.chat_loaded("club", vec![m(8, 2), m(9, 2), m(10, 1)]);
        assert_eq!(s.cmds, [Cmd::MarkRead("club".into(), 9)]);
    }

    #[test]
    fn a_long_list_scrolls_to_keep_the_focus_in_view() {
        let mut top = 0;
        scroll(&mut top, 7, 6);
        assert_eq!(top, 2);
        scroll(&mut top, 1, 6);
        assert_eq!(top, 1);
        assert_eq!((visible(LIST), visible(CHAT_LIST)), (6, 7));
    }

    /// Board 15 (the Encore theme): the list is ten rows of 46 from y 138 under the tab strip, and it scrolls by those ten.
    #[test]
    fn the_encore_list_is_ten_rows_of_46_under_the_tabs() {
        let s = strings();
        let mut data = snapshot();
        for i in 0..14u64 {
            data.friends.push(card(100 + i, &format!("p{i:02}"), Presence::Offline));
        }
        let mut p = Social::new(false, &s, FRIENDS, Game::Fh3, 0, Some(data), None);
        p.encore = true;
        assert_eq!(p.list_rows(), 10);
        assert_eq!(p.hit(300.0, 138.0 + 10.0), Some(0));
        assert_eq!(p.hit(300.0, 138.0 + 46.0 + 10.0), Some(1));
        assert_eq!(p.hit(300.0, 120.0), None, "the tab strip");
        let n = p.rows_len(FRIENDS);
        for _ in 0..n {
            p.pad(PadEvent::Down);
        }
        assert_eq!((p.focus[FRIENDS], p.top[FRIENDS]), (n - 1, n - 10));
        assert_eq!(p.hit(300.0, 138.0 + 9.0 * 46.0 + 10.0), Some(n - 1));
        // a card (board 16): its rows 50 high from 4 under its 56-high tabs, in the left column
        p.pad(PadEvent::A);
        assert!(p.card.is_some());
        assert_eq!(p.hit(300.0, 152.0 + 4.0 + 10.0), Some(0));
        assert_eq!(p.hit(700.0, 152.0 + 4.0 + 10.0), None, "the gamer card's column");
    }

    // ---- Lobbies (social/lobby.rs; FH3MP /fh3mp/v1/lobbies)

    fn room(id: &str, kind: &str, map: &str, players: i64, occupied: i64) -> encore_core::lobbies::Room {
        encore_core::lobbies::Room {
            id: id.into(),
            kind: kind.into(),
            map: map.into(),
            players,
            held: occupied - players,
            occupied,
            capacity: 12,
            members: (0..players)
                .map(|i| encore_core::lobbies::Member {
                    xuid: if i == 0 { 3 } else { 100 + i as u64 },
                    gamertag: if i == 0 { "Amy".into() } else { format!("p{i}") },
                    card: None,
                })
                .collect(),
            ..Default::default()
        }
    }

    fn lobbies(rooms: Vec<encore_core::lobbies::Room>, hold: Option<encore_core::lobbies::Hold>) -> Lobbies {
        Lobbies { rooms, hold, time: 1_000 }
    }

    fn held(id: &str) -> Option<encore_core::lobbies::Hold> {
        Some(encore_core::lobbies::Hold {
            id: id.into(),
            kind: "freeroam".into(),
            expires_at: 1_300,
            ..Default::default()
        })
    }

    fn lobby_page() -> Social {
        let mut s = Social::new(false, &strings(), LOBBIES, Game::Fh3, 0, Some(snapshot()), None);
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

    /// The lobbies are read while the Lobbies tab is in view and not otherwise (the FH2MP launcher's lobby browser polled while open).
    #[test]
    fn the_lobbies_are_read_only_while_their_tab_is_in_view() {
        let mut s = Social::new(false, &strings(), LOBBIES, Game::Fh3, 0, Some(snapshot()), None);
        assert_eq!(s.cmds, [Cmd::Open(true), Cmd::WatchLobbies(Some(Game::Fh3))], "opened on Lobbies");
        s.cmds.clear();
        s.pad(PadEvent::Lb);
        assert_eq!(s.cmds, [Cmd::WatchLobbies(None)]);
        s.cmds.clear();
        s.pad(PadEvent::Rb);
        assert_eq!(s.cmds, [Cmd::WatchLobbies(Some(Game::Fh3))]);
        s.cmds.clear();
        s.back();
        assert_eq!(s.cmds, [Cmd::Open(false), Cmd::WatchLobbies(None)], "closing the page stops it");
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

    /// Play, in a lobby, is for the dash to start Forza Horizon 3; its Players tab opens a player's card; B goes back one step at a time.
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
        let c = s.card_now().map(|c| c.0.gamertag);
        assert_eq!(c.as_deref(), Some("Amy"), "the first player is a friend: their card");
        s.back();
        assert!(s.card.is_none() && s.lobby.is_some());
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
        assert_eq!(Social::lobby_answer(&ask.tag, 0), Some(Cmd::HoldNew(Game::Fh3, "freeroam".into())));
        assert_eq!(Social::lobby_answer(&ask.tag, 1), Some(Cmd::HoldNew(Game::Fh3, "roadtrip".into())));
        assert_eq!(Social::lobby_answer(&ask.tag, 2), None);
        assert_eq!(Social::lobby_answer("remove-friend:5", 0), None, "only the new-lobby box");
    }

    /// A lobby that is gone closes; a server without lobbies says so; the tab counts the open ones.
    #[test]
    fn a_vanished_lobby_closes_and_a_server_without_lobbies_says_so() {
        let mut s = lobby_page();
        s.pad(PadEvent::A);
        s.set_lobbies(lobbies(vec![room("b", "roadtrip", "hotwheels", 12, 12)], None));
        assert!(s.lobby.is_none(), "lobby a is gone");
        assert_eq!(s.counts()[2], ("1 open".to_string(), 1));
        s.set_lobbies_off("This server has no lobbies.".into());
        assert!(s.rooms().is_empty());
        assert_eq!(s.lobbies_why.as_deref(), Some("This server has no lobbies."));
    }

    // ---- Forza Horizon 2's lobbies (social/lobby.rs; FH2MP /v1/community/lobbies, ui/community.py LobbiesDialog)

    /// A lobby as the FH2MP server lists it: what it is doing (game/hub.go lobbyStatus), a Road Trip's event of 4, each player's card.
    fn fh2_room(id: &str, kind: &str, status: &str, event: i64, who: &[(u64, &str)], held: i64) -> encore_core::lobbies::Room {
        encore_core::lobbies::Room {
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
                .map(|&(xuid, tag)| encore_core::lobbies::Member {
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

    fn fh2_page() -> Social {
        let mut s = Social::new(false, &strings(), LOBBIES, Game::Fh2, 0, Some(snapshot()), None);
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

    /// The page opened for Forza Horizon 2 reads FH2's lobbies; their rows say Online Free Roam and Online Road Trip (ui/community.py
    /// MODES), what each is doing with a Road Trip's event first ("Event 2 of 4 · Voting for a destination": the row's width cuts the
    /// stage, not the event), and how full; this player's own new lobby is theirs, its time left counting down.
    #[test]
    fn fh2s_lobbies_are_its_servers_in_the_fh2mp_launchers_words() {
        let s = Social::new(false, &strings(), LOBBIES, Game::Fh2, 0, Some(snapshot()), None);
        assert_eq!(s.cmds, [Cmd::Open(true), Cmd::WatchLobbies(Some(Game::Fh2))]);
        let mut s = fh2_page();
        let rooms = s.rooms();
        assert_eq!(s.lobby_lines(&rooms[0]), ["Online Free Roam", "Free roaming", "3 of 12"]);
        assert_eq!(
            s.lobby_lines(&rooms[1]),
            ["Online Road Trip", "Event 2 of 4 · Voting for a destination", "Full"]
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
        let hold = encore_core::lobbies::Hold {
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

    /// An FH2 lobby's players open the cards the server sent with them: a friend's as a friend, anyone else's with Send Friend Request
    /// (ui/community.py show_players: Add friend), this player's own without one.
    #[test]
    fn fh2_lobby_players_open_their_cards_from_the_server() {
        let mut s = fh2_page();
        s.pad(PadEvent::A);
        s.pad(PadEvent::Rb);
        assert_eq!(s.lobby_rows().len(), 3);
        s.pad(PadEvent::A);
        assert_eq!(s.card_now().map(|c| (c.0.gamertag, c.1)), Some(("Amy".into(), Kind::Friend)));
        s.back();
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        let (c, k) = s.card_now().expect("a card");
        assert_eq!((c.gamertag.as_str(), c.level, k), ("Stranger", 30, Kind::Player), "the server's card");
        assert_eq!(s.card_rows()[0], (Opt::Request, true));
        s.back();
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        assert_eq!(s.card_now().map(|c| c.0.xuid), Some(1));
        assert_eq!(s.card_rows(), [(Opt::CopyId, true)], "no request to oneself");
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
        assert_eq!(Social::lobby_answer(&ask.tag, 0), Some(Cmd::HoldNew(Game::Fh2, "freeroam".into())));
        assert_eq!(Social::lobby_answer(&ask.tag, 1), Some(Cmd::HoldNew(Game::Fh2, "roadtrip".into())));
    }
}

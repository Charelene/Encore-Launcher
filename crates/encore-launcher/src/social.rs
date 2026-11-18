//! Friends, Messages and Lobbies: the Guide's three-tab page on the HUD's Full blade, as Encore's canvas draws it (board 10, "Guide:
//! Friends, Messages, Lobbies (hudbkgnd + QuickLaunch)"); a conversation (board 11); and the Guide's keyboard (keyboard.rs) to reply or to
//! ask someone to be a friend. The lists' order and their words are the Guide's (guide/src/community.cpp friend_rows, status_words,
//! Trinculo54's) and the FH2MP launcher's (ui/community.py); the data comes from socialnet.rs.
//!
//! Places and sizes are the canvas board's, in the dash's 1280 x 720 units: QuickLaunch.xur's tab scene and hudbkgnd.xur's legend at 1.5.

use encore_core::community::{Card, Chat, Message, Presence, Snapshot};
use encore_core::i18n::{FluentValue, Strings};

use crate::art::{Al, Face, R, Rgba, Surface, r, rgb};
use crate::guideui::{DIM, ease_guide};
use crate::hud::{self, Blade, Hud};
use crate::keyboard::{Keyboard, Names, Purpose};
use crate::pad::PadEvent;
use crate::socialnet::{self, Act, Cmd};
use crate::theme::Theme;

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
    keys: Option<(Box<Keyboard>, Typing)>,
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
}

impl Social {
    pub fn new(dev: bool, strings: &Strings, tab: usize, gamerpic: u32, data: Option<Snapshot>, why: Option<String>) -> Social {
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
            keys: None,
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
        };
        s.sounds.append(&mut s.hud.sounds);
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
    pub fn done(&mut self, act: &Act, r: &Result<(), String>) {
        let ours = match (&self.keys, act) {
            (Some((_, Typing::AddFriend)), Act::AddFriend(_)) => true,
            (Some((_, Typing::Reply(c))), Act::Send(s)) => c == s,
            _ => false,
        };
        if !ours {
            return;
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
            _ => 0,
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

    /// B: the keyboard goes, else the conversation, else the page closes.
    pub fn back(&mut self) {
        if self.hud.target() == Blade::Closed {
            return;
        }
        self.sounds.push(hud::BACK.into());
        if self.keys.is_some() {
            self.keys = None;
        } else if self.chat.is_some() {
            self.chat = None;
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
                    self.focus[t] = to;
                    scroll(&mut self.top[t], to, visible(LIST));
                    self.sounds.push(hud::FOCUS.into());
                }
            }
            PadEvent::A => self.press(),
            PadEvent::Y if self.tab == FRIENDS => {
                self.sounds.push(hud::SELECT.into());
                let k = self.keyboard(self.words.add_friend.clone(), Purpose::Gamertag);
                self.keys = Some((k, Typing::AddFriend));
            }
            _ => {}
        }
    }

    fn switch(&mut self, t: usize) {
        self.tab = t;
        self.sounds.push(TAB_SOUND.into());
    }

    /// A on the focused row (community.cpp handle_community; the player's card comes with canvas board 13): a request asks what to do
    /// with it, a friend opens your conversation, a conversation opens.
    fn press(&mut self) {
        let t = self.tab;
        match t {
            FRIENDS => {
                let Some((c, kind)) = self.friends().get(self.focus[t]).cloned() else {
                    return;
                };
                self.sounds.push(hud::SELECT.into());
                let tr = |id: &str| self.words.strings.tr_args(id, &[("gamertag", FluentValue::from(c.gamertag.clone()))]);
                match kind {
                    Kind::Incoming => {
                        self.ask = Some(Ask {
                            tag: format!("friend-request:{}", c.xuid),
                            title: c.gamertag.clone(),
                            text: tr("friend-request-from"),
                            buttons: vec!["button-accept", "button-decline", "button-cancel"],
                        })
                    }
                    Kind::Outgoing => {
                        self.ask = Some(Ask {
                            tag: format!("friend-sent:{}", c.xuid),
                            title: c.gamertag.clone(),
                            text: tr("friend-request-sent-to"),
                            buttons: vec!["button-cancel-request", "button-back"],
                        })
                    }
                    Kind::Friend => {
                        let id = c.xuid.to_string();
                        let chat = self.chats().into_iter().find(|x| x.id == id).unwrap_or(Chat {
                            id,
                            title: c.gamertag.clone(),
                            ..Default::default()
                        });
                        self.open_chat(chat);
                    }
                }
            }
            MESSAGES => {
                let Some(chat) = self.chats().get(self.focus[t]).cloned() else { return };
                self.sounds.push(hud::SELECT.into());
                self.open_chat(chat);
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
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
        } else if self.tab == FRIENDS {
            l.push(('Y', w.add_friend.clone()));
        }
        l
    }

    /// The row under (x, y): its index in the list in view.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if let Some((k, _)) = &self.keys {
            return k.hit(x, y);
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
        let changed = match &mut self.chat {
            Some(c) => std::mem::replace(&mut c.focus, i) != i,
            None => std::mem::replace(&mut self.focus[self.tab], i) != i,
        };
        if changed {
            self.sounds.push(hud::FOCUS.into());
        }
    }

    pub fn click(&mut self, i: usize) {
        if let Some((k, _)) = &mut self.keys {
            return k.click(i);
        }
        let focus = self.chat.as_ref().map_or(self.focus[self.tab], |c| c.focus);
        if i == focus {
            self.pad(PadEvent::A);
        }
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        // the Guide's dim behind it (guide.cpp Guide::draw), in as the page opens and out as it closes
        let open = ease_guide(self.opened_t / OPEN_SECONDS);
        let shut = self.closing_t.map_or(0.0, |t| ease_guide(t / OPEN_SECONDS));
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
        let title = match &self.chat {
            Some(c) => c.chat.title.clone(),
            None => self.words.tabs[self.tab].clone(),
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
        match &self.chat {
            Some(c) => self.draw_chat(s, th, c, a),
            None => {
                self.draw_tabs(s, th, a);
                self.draw_list(s, th, a);
            }
        }
        hud::legend_packed(&hud::surface(s), self.hud.legend_at(), &self.legend(), a);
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
            return empty(&self.words.no_lobbies);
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
        ] {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }

    /// A friend's three lines: in a lobby, the lobby and the game; offline, how long ago; a club's tag beside the name.
    #[test]
    fn a_friends_row_says_what_they_are_doing() {
        let s = Social::new(false, &strings(), FRIENDS, 0, Some(snapshot()), None);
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
        let mut s = Social::new(false, &strings(), FRIENDS, 0, Some(snapshot()), None);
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
        let mut s = Social::new(false, &strings(), FRIENDS, 0, Some(snapshot()), None);
        s.cmds.clear();
        s.pad(PadEvent::A);
        assert_eq!(s.ask.as_ref().map(|a| a.tag.as_str()), Some("friend-request:5"));
        s.pad(PadEvent::Down);
        s.pad(PadEvent::Down);
        s.pad(PadEvent::A);
        assert_eq!(s.cmds, [Cmd::LoadChat("3".into())], "Amy's conversation");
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
        assert!(s.chat.is_none() && !s.closed());
    }

    /// Opening the club's conversation marks it read up to the newest message someone else wrote.
    #[test]
    fn an_unread_conversation_is_marked_read_when_it_is_read() {
        let mut s = Social::new(false, &strings(), MESSAGES, 0, Some(snapshot()), None);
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
}

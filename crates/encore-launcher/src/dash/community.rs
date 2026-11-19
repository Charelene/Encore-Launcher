//! The dash's side of Friends, Messages and Lobbies (social.rs): the community thread (socialnet.rs) started with the dash, its reports
//! handed to the page when one is open, the page's commands sent to it, the boxes it asks for raised, and the Guide's notifications for
//! what arrives (net.cpp: a friend request, a message; nothing on the first read, which holds what was there before Encore started).

use std::collections::{HashMap, HashSet};

use eframe::egui;
use encore_core::community::Snapshot;
use encore_core::i18n::FluentValue;

use super::Dash;
use crate::details::Game;
use crate::guideui as gui;
use crate::screen::Screen;
use crate::social::{self, Social};
use crate::socialnet::{self, Cmd, Event};
use crate::toast::ToastKind;

#[derive(Default)]
pub struct State {
    /// The community thread; the Guide over the dash takes its chat link from it (dash/guide.rs).
    pub(super) net: Option<socialnet::Net>,
    /// The community as last read, and why there is none.
    pub data: Option<Snapshot>,
    pub why: Option<String>,
    /// What the notifications have told already (net.cpp seen_requests, the last message told per conversation).
    told_requests: HashSet<u64>,
    told_messages: HashMap<String, i64>,
    read_once: bool,
}

impl Dash {
    /// The community thread, from the dash's start (with the in-game Guide's chat link, chatlink.rs).
    pub(super) fn start_community(&mut self, ctx: &egui::Context) {
        let wake = ctx.clone();
        self.community.net = Some(socialnet::start(self.dev, move || wake.request_repaint()));
    }

    /// Where the chat link listens and its secret, while it does: Forza Horizon 2's Play hands them to the Guide.
    pub(super) fn chat_link(&self) -> Option<encore_core::link_wire::Discovery> {
        self.community.net.as_ref().and_then(socialnet::Net::chat_link)
    }

    /// The Friends (`tab` social::FRIENDS), Messages or Lobbies page over what is open, its Lobbies tab with the selected game's lobbies
    /// (the Social page's tiles).
    pub(super) fn open_social(&mut self, tab: usize) {
        self.open_social_for(tab, self.selected);
    }

    /// The Lobbies page of game `g` (Home's Lobbies tile: the game Home shows).
    pub(super) fn open_lobbies(&mut self, g: Game) {
        self.open_social_for(social::LOBBIES, g);
    }

    fn open_social_for(&mut self, tab: usize, g: Game) {
        if self.stack.iter().any(|s| matches!(s, Screen::Social(_))) {
            return;
        }
        let mut page = Social::new(
            self.dev,
            &self.strings,
            tab,
            g,
            self.gamerpic,
            self.community.data.clone(),
            self.community.why.clone(),
        );
        page.encore = self.theme.guide_social();
        page.guide_cards = self.guide_hosts();
        self.open(Screen::Social(Box::new(page)));
    }

    fn social_page(&mut self) -> Option<&mut Social> {
        self.stack.iter_mut().find_map(|s| match s {
            Screen::Social(p) => Some(p.as_mut()),
            _ => None,
        })
    }

    /// One read of the FH3MP server's lobbies (FH3's Game Details counts them).
    pub(super) fn read_lobbies_once(&self) {
        if let Some(net) = &self.community.net {
            net.send(Cmd::ReadLobbies(Game::Fh3));
        }
    }

    /// One frame: what the thread reported, what the page asked. -> whether something is on its way (the page waits for it).
    pub(super) fn community_logic(&mut self, ctx: &egui::Context) -> bool {
        let events: Vec<Event> = self.community.net.as_ref().map(|n| n.rx.try_iter().collect()).unwrap_or_default();
        for e in events {
            match e {
                Event::Snapshot(s) => {
                    self.notify_new(&s);
                    self.community.data = Some(*s);
                    self.community.why = None;
                    let (d, w) = (self.community.data.clone(), None);
                    if let Some(p) = self.social_page() {
                        p.set_data(d, w);
                    }
                }
                Event::Unavailable(why) => {
                    tracing::info!(target: "social", why = %why, "social.unavailable");
                    self.community.why = Some(why.clone());
                    let d = self.community.data.clone();
                    if let Some(p) = self.social_page() {
                        p.set_data(d, Some(why));
                    }
                }
                Event::Chat(id, msgs) => {
                    if let Some(p) = self.social_page() {
                        p.chat_loaded(&id, msgs);
                    }
                }
                Event::Done(act, r) => {
                    let taken = self.social_page().is_some_and(|p| p.done(&act, &r));
                    // an action from the card (accept, decline, remove): only a refusal is worth a word
                    if !taken && let Err(why) = r {
                        let b = self.message("refused", self.strings.tr("tile-friends"), why, &["button-ok"]);
                        self.flow.raise(b);
                    }
                }
                // a game's lobbies: FH3's Game Details counts its own (FH2's come with /v1/community), the page takes its game's
                Event::Lobbies(g, l) => {
                    if g == Game::Fh3 {
                        self.details_lobbies(Some(l.rooms.len()));
                    }
                    if let Some(p) = self.social_page().filter(|p| p.lobby_game() == g) {
                        p.set_lobbies(*l);
                    }
                }
                Event::LobbiesUnavailable(g, why) => {
                    tracing::info!(target: "social", game = g.id(), why = %why, "social.lobbies_unavailable");
                    if g == Game::Fh3 {
                        self.details_lobbies(None);
                    }
                    if let Some(p) = self.social_page().filter(|p| p.lobby_game() == g) {
                        p.set_lobbies_off(why);
                    }
                }
                Event::Picture(_) => {}
                // MTProto chat P3: a friend's chat device changed, so their end-to-end DMs start again
                // (the Guide over the dash says it itself: the chat link's NOTICE 3 reaches whichever Guide holds the link)
                Event::NewPc(_) if self.guide_hosts() => {}
                Event::NewPc(tag) => {
                    let text = self.strings.tr_args("chat-new-pc", &[("gamertag", FluentValue::from(tag))]);
                    self.flow
                        .toasts
                        .push(ToastKind::Info, self.strings.tr("tile-messages"), text, gui::I_PERSON_ADD);
                }
            }
        }
        let clock = chrono::Local::now().format("%-I:%M %p").to_string();
        let (mut cmds, mut ask, mut note, mut closed, mut play, mut profile) = (vec![], None, None, false, None, None);
        if let Some(p) = self.social_page() {
            p.clock = clock;
            cmds = std::mem::take(&mut p.cmds);
            ask = p.ask.take();
            note = p.note.take();
            closed = p.closed();
            play = std::mem::take(&mut p.play).then(|| p.lobby_game());
            profile = p.profile.take();
            if let Some(t) = p.copy.take() {
                ctx.copy_text(t);
            }
        }
        if let Some(net) = &self.community.net {
            for c in cmds {
                net.send(c);
            }
        }
        if let Some(a) = ask {
            let b = self.message(&a.tag, a.title, a.text, &a.buttons);
            self.flow.raise(b);
        }
        if let Some(n) = note {
            self.flow
                .toasts
                .push(ToastKind::Info, self.strings.tr("tile-friends"), n, gui::I_PERSON_ADD);
        }
        if let Some(g) = play {
            self.start_play_from_lobby(g, ctx);
        }
        // a Forza Horizon 2 lobby's player: their card in the Guide (dash/guide.rs)
        if let Some(x) = profile {
            self.guide_open(super::guide::Open::Profile(x));
        }
        if closed {
            self.stack.retain(|s| !matches!(s, Screen::Social(_)));
            self.rebuild_top();
        }
        false
    }

    /// Play, chosen in a lobby: that lobby's game, which becomes the selected one, started as Play Game starts it; the spot held waits on
    /// the server for the game's next search of its kind (FH2: "Press PLAY, then enter Online Free Roam", ui/community.py).
    pub(super) fn start_play_from_lobby(&mut self, g: Game, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        self.select(g);
        self.begin_play(g, false, false, ctx);
    }

    /// A box the page raised was answered (dash/flow.rs answered): Yes to removing a friend (ui/community.py 716-741), the kind of a new
    /// lobby (its tag names the game).
    pub(super) fn community_answer(&mut self, tag: &str, button: usize) {
        if tag.starts_with("new-lobby:") {
            if let (Some(c), Some(net)) = (Social::lobby_answer(tag, button), &self.community.net) {
                net.send(c);
            }
            return;
        }
        if let Some(x) = tag.strip_prefix("remove-friend:").and_then(|x| x.parse().ok())
            && button == 0
            && let Some(net) = &self.community.net
        {
            net.send(Cmd::Remove(x));
        }
    }

    /// The Guide's notifications for what is new since the last read (net.cpp: GotRequest, GotText; nothing on the first read).
    fn notify_new(&mut self, s: &Snapshot) {
        // the Guide over the dash tells these itself, as the game's Guide does (dash/guide.rs): the dash's would be the same twice
        let first = !self.community.read_once || self.guide_hosts();
        self.community.read_once = true;
        for c in &s.incoming {
            if self.community.told_requests.insert(c.xuid) && !first {
                let text = self
                    .strings
                    .tr_args("friend-request-from", &[("gamertag", FluentValue::from(c.gamertag.clone()))]);
                self.flow.toasts.push(ToastKind::Info, c.gamertag.clone(), text, gui::I_PERSON_ADD);
            }
        }
        for c in &s.chats {
            let told = self
                .community
                .told_messages
                .insert(c.id.clone(), c.last_incoming)
                .unwrap_or(c.last_incoming);
            if !first && c.last_incoming > told && c.unread > 0 {
                self.flow.toasts.push(ToastKind::Info, c.title.clone(), c.last.clone(), gui::I_MAIL);
            }
        }
    }
}

/// The tabs the hub's tiles open.
pub fn tab_of(tile: &str) -> Option<usize> {
    match tile {
        "friends" => Some(social::FRIENDS),
        "messages" => Some(social::MESSAGES),
        _ => None,
    }
}

impl Dash {
    /// `--screen friends`, `messages`, `chat`, `card`, `card-personal`, `lobbies`, `lobby`, `lobby-players`, `lobby-held` and
    /// `fh2-lobbies`, `fh2-lobby`, `fh2-lobby-players`, `fh2-lobby-held` (screenshots): the page over sample players, the names the canvas
    /// uses.
    pub(super) fn demo_social(&mut self, name: &str) {
        use encore_core::community::{Card, Chat, Lobby, Message, Presence};
        let card = |x: u64, tag: &str, state: Presence| Card {
            xuid: 0x0009_0000_0000_0000 + x,
            gamertag: tag.into(),
            state,
            level: 12,
            ..Default::default()
        };
        let mut wolf = card(2, "Pixelwolf21378", Presence::Playing);
        wolf.level = 31;
        wolf.gamerscore = Some(450);
        wolf.motto = "Sunset runs only".into();
        wolf.location = "Byron Bay".into();
        wolf.club = Some(encore_core::community::Club {
            tag: "FOX".into(),
            name: "Fox Racing".into(),
            role: "member".into(),
            ..Default::default()
        });
        wolf.lobby = Some(Lobby {
            kind: "freeroam".into(),
            ..Default::default()
        });
        let mut away = card(5, "Ridgeline07", Presence::Offline);
        away.last_seen_ago = Some(3 * 3600);
        let s = Snapshot {
            me: card(1, &self.gamertag, Presence::Online),
            friends: vec![wolf, card(3, "Maplefox21378", Presence::Online), away],
            incoming: vec![card(4, "Coastline88", Presence::Online)],
            outgoing: vec![card(6, "Harbourlight", Presence::Offline)],
            chats: vec![
                Chat {
                    id: "club".into(),
                    title: "[FOX] Fox Racing".into(),
                    last: "Maplefox21378: meet at the festival at 8".into(),
                    unread: 2,
                    last_incoming: 41,
                },
                Chat {
                    id: (0x0009_0000_0000_0003u64).to_string(),
                    title: "Maplefox21378".into(),
                    last: "see you on the coast road".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        self.community.data = Some(s);
        // `lobbies`, `lobby`, `lobby-players`, `lobby-held`: Forza Horizon 3's lobbies (the FH3MP server's); with `fh2-` in front, Forza
        // Horizon 2's (the FH2MP server's) in the same states
        let (fh2, name) = match name.strip_prefix("fh2-") {
            Some(n) => (true, n),
            None => (false, name),
        };
        let friends = name == "friends" || name.starts_with("card");
        if name.starts_with("lobb") {
            self.open_lobbies(if fh2 { Game::Fh2 } else { Game::Fh3 });
        } else {
            self.open_social(if friends { social::FRIENDS } else { social::MESSAGES });
        }
        let now = crate::screens::unix_now();
        if let Some(p) = self.social_page() {
            p.settle();
            p.clock = chrono::Local::now().format("%-I:%M %p").to_string();
            if name.starts_with("card") {
                p.pad(crate::pad::PadEvent::Down);
                p.pad(crate::pad::PadEvent::A);
                if name == "card-personal" {
                    p.pad(crate::pad::PadEvent::Rb);
                }
                p.sounds.clear();
            }
            if name.starts_with("lobb") {
                use encore_core::lobbies::{Hold, Lobbies, Member, Room};
                // a lobby: FH3's on its map; FH2's with what it is doing (game/hub.go lobbyStatus) and each player's card
                let room = |id: &str, kind: &str, place: &str, event: i64, who: &[&str], held: i64| Room {
                    id: id.into(),
                    kind: kind.into(),
                    map: if fh2 { String::new() } else { place.into() },
                    status: if fh2 { place.into() } else { String::new() },
                    event,
                    events: if event > 0 { 4 } else { 0 },
                    players: who.len() as i64,
                    held,
                    occupied: who.len() as i64 + held,
                    capacity: 12,
                    members: who
                        .iter()
                        .enumerate()
                        .map(|(i, g)| {
                            let xuid = if *g == "Maplefox21378" {
                                0x0009_0000_0000_0003
                            } else {
                                0x0009_0000_0000_1000 + i as u64
                            };
                            Member {
                                xuid,
                                gamertag: g.to_string(),
                                card: fh2.then(|| Card {
                                    xuid,
                                    gamertag: g.to_string(),
                                    level: 8 + 5 * i as i64,
                                    state: Presence::Playing,
                                    ..Default::default()
                                }),
                            }
                        })
                        .collect(),
                    pending: false,
                };
                let many: Vec<String> = (0..12).map(|i| format!("Driver{i}")).collect();
                let many: Vec<&str> = many.iter().map(String::as_str).collect();
                let ids: [&str; 4] = if fh2 {
                    [
                        "fbece95a-1c2d-4e5f-8a9b-0c1d2e3f4a5b",
                        "3c7e2a91-5b4d-4c6e-9f8a-7b6c5d4e3f2a",
                        "a41f9d02-8e7c-4b6a-9d5c-4e3f2a1b0c9d",
                        "d8b3e6c4-2f1a-4e9d-8c7b-6a5f4e3d2c1b",
                    ]
                } else {
                    ["a", "b", "c", "d"]
                };
                let places: [(&str, i64); 4] = if fh2 {
                    [("Free roaming", 0), ("Free roaming", 0), ("Voting for a destination", 1), ("Racing", 3)]
                } else {
                    [("mainland", 0), ("blizzard", 0), ("mainland", 0), ("hotwheels", 0)]
                };
                let hold = (name == "lobby-held").then(|| Hold {
                    id: ids[0].into(),
                    kind: "freeroam".into(),
                    expires_at: 1_272,
                    ..Default::default()
                });
                p.set_lobbies(Lobbies {
                    rooms: vec![
                        room(
                            ids[0],
                            "freeroam",
                            places[0].0,
                            places[0].1,
                            &["Maplefox21378", "Pixelwolf21378", "Coastline88", "Ridgeline07", "Harbourlight"],
                            i64::from(hold.is_some()),
                        ),
                        room(ids[1], "freeroam", places[1].0, places[1].1, &["Pixelwolf21378", "Coastline88"], 0),
                        room(
                            ids[2],
                            "roadtrip",
                            places[2].0,
                            places[2].1,
                            &["Ridgeline07", "Harbourlight", "Driver1", "Driver2", "Driver3", "Driver4", "Driver5"],
                            0,
                        ),
                        room(ids[3], "roadtrip", places[3].0, places[3].1, &many, 0),
                    ],
                    hold,
                    time: 1_000,
                });
                if name != "lobbies" {
                    p.pad(crate::pad::PadEvent::A);
                }
                if name == "lobby-players" {
                    p.pad(crate::pad::PadEvent::Rb);
                }
                p.sounds.clear();
            }
            if name == "chat" {
                p.pad(crate::pad::PadEvent::Down);
                p.pad(crate::pad::PadEvent::A);
                let m = |id: i64, x: u64, tag: &str, body: &str, ago: f64| Message {
                    id,
                    sender: 0x0009_0000_0000_0000 + x,
                    gamertag: tag.into(),
                    body: body.into(),
                    created: now - ago,
                };
                let me = p.my_tag();
                p.chat_loaded(
                    &(0x0009_0000_0000_0003u64).to_string(),
                    vec![
                        m(30, 3, "Maplefox21378", "are you on tonight?", 90_000.0),
                        m(31, 1, &me, "after dinner", 89_000.0),
                        m(40, 3, "Maplefox21378", "see you on the coast road", 600.0),
                    ],
                );
            }
        }
    }
}

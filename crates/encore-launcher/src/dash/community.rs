//! The dash's side of the community: the community thread (socialnet.rs) started with the dash, whose chat link the Guide over the dash
//! talks over (dash/guide.rs), and the Lobbies screen (lobbies.rs): the thread's reports handed to it while it is open, its commands sent
//! to the thread, the boxes it asks for raised, a lobby's player's card opened in the Guide.

use eframe::egui;
use encore_core::community::Snapshot;

use super::{Dash, Fade};
use crate::details::Game;
use crate::guideui as gui;
use crate::lobbies::Lobbies;
use crate::screen::Screen;
use crate::socialnet::{self, Cmd, Event};
use crate::toast::ToastKind;

#[derive(Default)]
pub struct State {
    /// The community thread; the Guide over the dash takes its chat link from it (dash/guide.rs).
    pub(super) net: Option<socialnet::Net>,
    /// The community as last read: the Lobbies screen marks the players this player knows in a lobby.
    pub data: Option<Snapshot>,
    /// The Guide's Lobbies shows Forza Horizon 3's tab: its lobbies are watched for it (dash/guide.rs).
    pub(super) guide_fh3: bool,
    /// A seat of Forza Horizon 3's the Guide asked for (dash/guide.rs), its answer due to the Guide: (let go, a new lobby).
    pub(super) guide_ask: Option<(bool, bool)>,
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

    /// The Lobbies screen of game `g` over what is open (Home's Lobbies tile: the game Home shows; the Social page's: the selected game).
    pub(super) fn open_lobbies(&mut self, g: Game) {
        if self.stack.iter().any(|s| matches!(s, Screen::Lobbies(_))) {
            return;
        }
        let mut page = Lobbies::new(self.dev, &self.strings, g, self.gamerpic, self.community.data.clone());
        page.encore = self.theme.encore_lobbies();
        self.open(Screen::Lobbies(Box::new(page)));
    }

    fn lobbies_page(&mut self) -> Option<&mut Lobbies> {
        self.stack.iter_mut().find_map(|s| match s {
            Screen::Lobbies(p) => Some(p.as_mut()),
            _ => None,
        })
    }

    /// One read of the FH3MP server's lobbies (FH3's Game Details counts them).
    pub(super) fn read_lobbies_once(&self) {
        if let Some(net) = &self.community.net {
            net.send(Cmd::ReadLobbies(Game::Fh3));
        }
    }

    /// One frame: what the thread reported, what the screen asked. -> whether something is on its way (the screen waits for it).
    pub(super) fn community_logic(&mut self, ctx: &egui::Context) -> bool {
        let events: Vec<Event> = self.community.net.as_ref().map(|n| n.rx.try_iter().collect()).unwrap_or_default();
        for e in events {
            match e {
                Event::Snapshot(s) => {
                    self.hub.status = Some(crate::hub::Status::of(&s));
                    self.community.data = Some(*s);
                    let d = self.community.data.clone();
                    if let Some(p) = self.lobbies_page() {
                        p.set_data(d);
                    }
                }
                Event::Unavailable(why) => tracing::info!(target: "social", why = %why, "social.unavailable"),
                Event::Done(_, r) if self.community.guide_ask.is_some() => {
                    let (cancel, new_lobby) = self.community.guide_ask.take().unwrap_or_default();
                    self.guide_fh3_done(r.as_ref().map(|_| ()).map_err(String::as_str), cancel, new_lobby);
                }
                Event::Done(act, r) => {
                    let taken = self.lobbies_page().is_some_and(|p| p.done(&act, &r));
                    // a spot held or let go: only a refusal is worth a word
                    if !taken && let Err(why) = r {
                        let b = self.message("refused", self.strings.tr("tile-lobbies"), why, &["button-ok"]);
                        self.flow.raise(b);
                    }
                }
                // a game's lobbies: FH3's Game Details counts its own (FH2's come with /v1/community), the screen takes its game's
                Event::Lobbies(g, l) => {
                    if g == Game::Fh3 {
                        self.details_lobbies(Some(l.rooms.len()));
                        self.guide_fh3_lobbies(Ok(&l));
                    }
                    if let Some(p) = self.lobbies_page().filter(|p| p.lobby_game() == g) {
                        p.set_lobbies(*l);
                    }
                }
                Event::LobbiesUnavailable(g, why) => {
                    tracing::info!(target: "social", game = g.id(), why = %why, "social.lobbies_unavailable");
                    if g == Game::Fh3 {
                        self.details_lobbies(None);
                        self.guide_fh3_lobbies(Err(&why));
                    }
                    if let Some(p) = self.lobbies_page().filter(|p| p.lobby_game() == g) {
                        p.set_lobbies_off(why);
                    }
                }
                // the server does not offer lobbies: the screen's empty state says so, FH3's Game Details has no count
                Event::LobbiesOff(g) => {
                    if g == Game::Fh3 {
                        self.details_lobbies(None);
                    }
                    let why = self.strings.tr("lobbies-off");
                    if let Some(p) = self.lobbies_page().filter(|p| p.lobby_game() == g) {
                        p.set_lobbies_off(why);
                    }
                }
                Event::Picture(_) => {}
            }
        }
        let clock = chrono::Local::now().format("%-I:%M %p").to_string();
        let (mut cmds, mut ask, mut note, mut closed, mut play, mut profile) = (vec![], None, None, false, None, None);
        if let Some(p) = self.lobbies_page() {
            p.clock = clock;
            cmds = std::mem::take(&mut p.cmds);
            ask = p.ask.take();
            note = p.note.take();
            closed = p.closed();
            play = std::mem::take(&mut p.play).then(|| p.lobby_game());
            profile = p.profile.take();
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
            self.flow.toasts.push(ToastKind::Info, self.strings.tr("tile-lobbies"), n, gui::I_FLAG);
        }
        if let Some(g) = play {
            self.start_play_from_lobby(g, ctx);
        }
        // a lobby's player: their card in the Guide (dash/guide.rs); where there is no Guide yet, nothing
        if let Some(x) = profile {
            self.guide_open(super::guide::Open::Profile(x));
        }
        if closed && let Some(i) = self.stack.iter().position(|s| matches!(s, Screen::Lobbies(_))) {
            let page = self.stack.remove(i);
            // the Encore look's page goes as every page does (Dash::back): the screen under it comes back with the dash's screen change;
            // the HUD's blade has closed by itself
            if !page.overlay() && i == self.stack.len() {
                self.fade = Some(Fade {
                    t: 0.0,
                    leaving: Some(page),
                    forward: false,
                });
            }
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

    /// The Lobbies' Y box was answered (dash/flow.rs answered): the kind of a new lobby (its tag names the game).
    pub(super) fn new_lobby_answer(&mut self, tag: &str, button: usize) {
        if let (Some(c), Some(net)) = (Lobbies::lobby_answer(tag, button), &self.community.net) {
            net.send(c);
        }
    }
}

impl Dash {
    /// `--screen lobbies`, `lobby`, `lobby-players`, `lobby-held` and `fh2-lobbies`, `fh2-lobby`, `fh2-lobby-players`, `fh2-lobby-held`
    /// (screenshots): the Lobbies screen of Forza Horizon 3 (the FH3MP server's lobbies) or, with `fh2-` in front, Forza Horizon 2 (the
    /// FH2MP server's) in those states, over sample players, the names the canvas uses.
    pub(super) fn demo_lobbies(&mut self, name: &str) {
        use encore_core::community::{Card, Presence};
        use encore_core::lobbies::{Hold, Lobbies, Member, Room};
        let card = |x: u64, tag: &str| Card {
            xuid: 0x0009_0000_0000_0000 + x,
            gamertag: tag.into(),
            state: Presence::Online,
            level: 12,
            ..Default::default()
        };
        // this player and a friend, who is in the first lobby
        self.community.data = Some(Snapshot {
            me: card(1, &self.gamertag),
            friends: vec![card(3, "Maplefox21378")],
            ..Default::default()
        });
        let (fh2, name) = match name.strip_prefix("fh2-") {
            Some(n) => (true, n),
            None => (false, name),
        };
        self.open_lobbies(if fh2 { Game::Fh2 } else { Game::Fh3 });
        let Some(p) = self.lobbies_page() else { return };
        p.settle();
        p.clock = chrono::Local::now().format("%-I:%M %p").to_string();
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
}

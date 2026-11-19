//! The community on a thread of its own (the Guide's net.cpp worker, in the launcher): signed in with this PC's account key through the
//! launcher's shared session (encore_core::session: Play's sign-in once Play has signed in, never a sign-in of its own while a game runs),
//! it reads `/v1/community` every 30 s (every 5 s while a social screen is open, at once on a change), runs the player's actions, reads a
//! conversation when asked, and keeps the players' pictures in the cache (`<cache>/gamerpics/<xuid>-<version>.png`). The dash only takes
//! copies of what it reports.
//!
//! When this PC can reach a chat server (encore_core::realm: a pinned key, or FH2MP_CHAT_ADDR / FH2MP_CHAT_KEY), the thread also keeps the
//! account's chat session (encore_core::chat, MTProto; board item "MTProto chat P2"): while it is signed in, friends, their presence and
//! requests come from it as they change, over the community's last read (encore_core::mtbridge), and the club's conversation loads, posts
//! and marks read through it. Direct messages, the players in the game and lobby counts stay the community's until P3.
//!
//! The in-game Guide's chat (board item "MTProto chat P6", chatlink.rs) comes through this thread too: the link's commands arrive as
//! `Cmd::Guide`, and the Guide's open conversation is its own, apart from the dash's (`chat_open`): opened, posted to and marked read the
//! way the dash's is routed (`route`: end to end, the session's club, else the community's). The link is fed the conversation list
//! whenever the dash is, the Guide's open conversation as it changes, the end of each of its posts (the session's answer for a post over
//! the session), and a NOTICE for what arrives.
//!
//! The lobbies are each game's server's: Forza Horizon 2's the FH2MP server's own (encore_core::fh2mp_lobbies, through the community's
//! sign-in), Forza Horizon 3's the FH3MP server's (encore_core::lobbies, with the same token). Each lobby command names its game.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use encore_core::api::{Api, ApiError, friendly};
use encore_core::chat;
use encore_core::community::{Card, Community, Message, Snapshot};
use encore_core::identity::Identity;
use encore_core::link_wire::{self as wire, Discovery};
use encore_core::lobbies::{Lobbies, LobbyApi, LobbyServer};
use encore_core::mtbridge::{self, CLUB_CHAT};
use encore_core::session::{self, Ask, Sessions};
use encore_core::{keystore, paths};

use crate::chatlink::{self, Feed, GuideCmd};
use crate::details::Game;

/// How often the community is read (net.cpp: every 30 s while the Guide is closed, 5 s while it is open).
pub const EVERY: Duration = Duration::from_secs(30);
pub const EVERY_OPEN: Duration = Duration::from_secs(5);

/// What the dash asks.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// A social screen opened (true) or closed: the community is read more often while one is open, and at once on opening.
    Open(bool),
    AddFriend(String),
    Accept(u64),
    /// Declines their request, or cancels this player's own.
    Decline(u64),
    Remove(u64),
    /// Invites a player (an xuid in decimal) into this player's club.
    ClubInvite(String),
    /// Reads conversation `chat` (a friend's xuid, or "club").
    LoadChat(String),
    Send(String, String),
    MarkRead(String, i64),
    /// The Lobbies tab or a lobby is open for this game (None: neither is): its server's lobbies are read with every community read, and
    /// at once.
    WatchLobbies(Option<Game>),
    /// Reads a game's lobbies once (FH3's Game Details counts them, canvas A1-2).
    ReadLobbies(Game),
    /// Holds a seat in the lobby of the game with this id.
    HoldLobby(Game, String),
    /// Holds a seat in a new lobby of the game of this kind ("freeroam" or "roadtrip").
    HoldNew(Game, String),
    /// Lets the seat held on the game's server go.
    CancelHold(Game),
    /// The chat session has news (its own wake, not the dash's).
    Pump,
    /// What the in-game Guide asked over the chat link.
    Guide(GuideCmd),
}

/// What an action was, for the dash's answer to it.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    AddFriend(String),
    Accept(u64),
    Decline(u64),
    Remove(u64),
    /// Invites a player (an xuid in decimal) into this player's club.
    ClubInvite(String),
    Send(String),
    /// A seat held (in the lobby or the kind it names) or let go.
    Hold(String),
    CancelHold,
}

/// What the thread reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Snapshot(Box<Snapshot>),
    /// A conversation's messages, oldest first.
    Chat(String, Vec<Message>),
    /// An action's end: Ok, or the server's words.
    Done(Act, Result<(), String>),
    /// The community could not be read: no account on this PC, or the server's words.
    Unavailable(String),
    /// A player's picture is in the cache now.
    Picture(u64),
    /// A game's lobbies, as its server listed them.
    Lobbies(Game, Box<Lobbies>),
    /// A game's lobbies could not be read: the server's words.
    LobbiesUnavailable(Game, String),
    /// A friend's chat device changed (they are on a new PC): their end-to-end DMs start again (the gamertag).
    NewPc(String),
}

pub struct Net {
    tx: Sender<Cmd>,
    pub rx: Receiver<Event>,
    /// The in-game Guide's chat link, while it listens.
    link: Option<chatlink::Link>,
}

impl Net {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    /// Where the chat link listens and its secret, for the game's discovery file (FH2's Play).
    pub fn chat_link(&self) -> Option<Discovery> {
        self.link.as_ref().map(chatlink::Link::discovery)
    }
}

/// Where a player's picture of version `version` is kept.
pub fn picture_path(dev: bool, xuid: u64, version: f64) -> PathBuf {
    paths::cache_dir(dev).join("gamerpics").join(format!("{xuid:x}-{}.png", version as u64))
}

/// The name the dash draws a player's picture by: their own from the server when there is one in the cache, else None (the stock one).
pub fn picture_name(dev: bool, c: &Card) -> Option<String> {
    if c.gamerpic_version <= 0.0 {
        return None;
    }
    let p = picture_path(dev, c.xuid, c.gamerpic_version);
    p.is_file().then(|| format!("file:{}", p.display()))
}

/// Starts the thread and the chat link; `wake` asks the dash for a frame.
pub fn start(dev: bool, wake: impl Fn() + Send + 'static) -> Net {
    let (tx, crx) = channel();
    let (etx, rx) = channel();
    let pump = tx.clone();
    let guide = tx.clone();
    let link = match chatlink::start(move |g| {
        let _ = guide.send(Cmd::Guide(g));
    }) {
        Ok(l) => Some(l),
        Err(e) => {
            tracing::warn!(target: "chatlink", error = %e, "chatlink.not_listening");
            None
        }
    };
    let feeder = link.as_ref().map(chatlink::Link::feeder);
    std::thread::spawn(move || {
        let send = |e: Event| {
            let _ = etx.send(e);
            wake();
        };
        let mut w = Worker {
            dev,
            com: None,
            open: false,
            pics: HashMap::new(),
            watch_lobbies: None,
            lobby: None,
            pump,
            mt: None,
            mt_tried: None,
            rest: None,
            chat_open: None,
            link: feeder,
            guide: GuideSide::default(),
            sessions: session::global(),
            id: None,
            rig: None,
        };
        let mut next = Instant::now();
        loop {
            // the read's time, or sooner when a post of the Guide's is due an answer
            let due = w.guide.due().map_or(next, |d| d.min(next));
            let wait = due.saturating_duration_since(Instant::now());
            let cmd = match crx.recv_timeout(wait) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            w.overdue();
            let mut read_now = cmd.is_none() && Instant::now() >= next;
            if let Some(c) = cmd {
                if let Cmd::Open(o) = c {
                    w.open = o;
                    read_now = o;
                } else if let Cmd::WatchLobbies(on) = c {
                    w.watch_lobbies = on;
                    read_now = on.is_some();
                } else if c == Cmd::Pump {
                    w.pump(&send);
                } else if let Cmd::Guide(g) = c {
                    read_now = w.guide_cmd(g);
                } else {
                    read_now = w.run(c, &send);
                }
            }
            if read_now {
                w.read(&send);
                // net.cpp reads every 5 s while the Guide is open: here while it has a conversation open
                let open = w.open || w.guide.open.is_some();
                next = Instant::now() + if open { EVERY_OPEN } else { EVERY };
            } else if w.guide.open.is_some() {
                next = next.min(Instant::now() + EVERY_OPEN);
            }
        }
    });
    Net { tx, rx, link }
}

/// How long the Guide waits for the session's answer to a post before it is told what is known (a DM still kept to send: Ok).
const POST_WAIT: Duration = Duration::from_secs(25);
/// How long a post of the Guide's is remembered, so that a late refusal of it does not reach the dash.
const POST_KEEP: Duration = Duration::from_secs(300);

/// The in-game Guide's side (chatlink.rs): its own open conversation, apart from the dash's, and its posts through the session.
#[derive(Debug, Default)]
struct GuideSide {
    /// A Guide is welcomed; `generation` counts the Guides, so an earlier one's post is never answered to a later one.
    on: bool,
    generation: u32,
    open: Option<String>,
    /// The Guide's open conversation of the community's (REST) as the list had it when its messages were read (last incoming, last text,
    /// unread): read again when that changes.
    rest_seen: Option<(i64, String, i64)>,
    posted: Vec<Posted>,
    /// The newest incoming message per conversation since the Guide came (None: no read since): what is newer is a NOTICE.
    told: Option<HashMap<String, i64>>,
}

impl GuideSide {
    /// When the first post still waiting for the session's answer is due.
    fn due(&self) -> Option<Instant> {
        self.posted.iter().filter(|p| !p.answered).map(|p| p.at + POST_WAIT).min()
    }
}

/// A post of the Guide's through the chat session.
#[derive(Clone, Debug, PartialEq)]
struct Posted {
    request: u32,
    generation: u32,
    via: Via,
    at: Instant,
    /// SENT went to the Guide; kept to keep its late refusal from the dash.
    answered: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Via {
    /// The club's: the session's answer names no post, so its text tells it (the server keeps the text stripped).
    Club(String),
    Dm {
        user: i64,
        random_id: i64,
    },
}

/// How a conversation goes, the dash's and the Guide's alike.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    /// Through the chat session's club (this club's id).
    Club(i64),
    /// End to end with this friend (mtbridge::dm_user).
    Dm(i64),
    /// The community's (REST).
    Rest,
}

/// What one pump of the session means for the Guide.
#[derive(Debug, Default, PartialEq)]
struct Pumped {
    /// Its posts the session answered: the post and the answer.
    answered: Vec<(Posted, Result<(), String>)>,
    notices: Vec<Feed>,
    /// What is left for the dash (the Guide's own refusals taken out).
    dash: Vec<chat::Shown>,
}

fn notice(kind: u8, chat: String, title: String, text: String) -> Feed {
    Feed::Notice { kind, chat, title, text }
}

/// One pump of the session (`before` and `after` it, `shown` what it said) for the Guide: the answers to its posts (a refusal by the
/// post's text or random_id; a club post back from the server by its text; a DM sent or read, or kept while the friend's PC has not
/// accepted the secret chat yet), NOTICEs for the club posts and DMs that arrived and for a friend on a new PC.
fn for_guide(posted: &mut [Posted], before: &chat::State, after: &chat::State, shown: Vec<chat::Shown>) -> Pumped {
    let me = after.my_xuid();
    let mut out = Pumped::default();
    // an answer goes once; a later word on a post already answered is still the Guide's, not the dash's
    let answer = |p: &mut Posted, r: Result<(), String>, out: &mut Pumped| {
        if !p.answered {
            p.answered = true;
            out.answered.push((p.clone(), r));
        }
    };
    let mut dm_posts: Vec<(i64, usize)> = vec![];
    let mut club_posts = 0;
    for s in shown {
        let mine = match &s {
            chat::Shown::NotSent { text, why } => {
                let same = |p: &Posted| matches!(&p.via, Via::Club(t) if t.trim() == text.trim());
                let i = posted
                    .iter()
                    .position(|p| same(p) && !p.answered)
                    .or_else(|| posted.iter().position(same));
                i.map(|i| answer(&mut posted[i], Err(why.clone()), &mut out)).is_some()
            }
            chat::Shown::DmNotSent { random_id, why, .. } => posted
                .iter_mut()
                .find(|p| matches!(p.via, Via::Dm { random_id: r, .. } if r == *random_id))
                .map(|p| answer(p, Err(why.clone()), &mut out))
                .is_some(),
            chat::Shown::DmPost { user } => {
                match dm_posts.iter_mut().find(|(u, _)| u == user) {
                    Some((_, n)) => *n += 1,
                    None => dm_posts.push((*user, 1)),
                }
                false
            }
            chat::Shown::ClubPost { .. } => {
                club_posts += 1;
                false
            }
            chat::Shown::NewPc { user, gamertag } => {
                let text = format!("{gamertag} is on a new PC.");
                out.notices.push(notice(wire::NOTICE_NEW_PC, user.to_string(), gamertag.clone(), text));
                false
            }
            _ => false,
        };
        if !mine {
            out.dash.push(s);
        }
    }
    // the club's new posts: the Guide's own back from the server, the others' told
    let old: HashSet<i64> = before.club.iter().flat_map(|c| c.messages.iter().map(|m| m.id)).collect();
    let fresh: Vec<_> = after.club.iter().flat_map(|c| &c.messages).filter(|m| !old.contains(&m.id)).collect();
    for m in fresh.iter().filter(|m| chat::sender(m).id == me) {
        if let Some(p) = posted
            .iter_mut()
            .find(|p| !p.answered && matches!(&p.via, Via::Club(t) if t.trim() == m.text.trim()))
        {
            answer(p, Ok(()), &mut out);
        }
    }
    let others: Vec<_> = fresh.iter().filter(|m| chat::sender(m).id != me).collect();
    for m in &others[others.len().saturating_sub(club_posts)..] {
        let tag = chat::sender(m).gamertag.clone();
        out.notices.push(notice(wire::NOTICE_CLUB, CLUB_CHAT.into(), tag, m.text.clone()));
    }
    // the Guide's DMs the server took, or kept until the friend's PC accepts the secret chat
    for p in posted.iter_mut().filter(|p| !p.answered) {
        let Via::Dm { user, random_id } = p.via else { continue };
        let Some(d) = after.dm(user) else { continue };
        let Some(m) = d.messages.iter().chain(&d.last).find(|m| m.outgoing && m.random_id == random_id) else {
            continue;
        };
        let waits = m.state == chat::MsgState::Sending && d.link == chat::DmLink::Securing;
        if matches!(m.state, chat::MsgState::Sent | chat::MsgState::Read) || waits {
            answer(p, Ok(()), &mut out);
        }
    }
    // the DMs that arrived: the conversation's new messages from the friend, or its last when it is not open here
    for (user, n) in dm_posts {
        let Some(d) = after.dm(user) else { continue };
        let old: HashSet<i64> = before.dm(user).map(|b| b.messages.iter().map(|m| m.id).collect()).unwrap_or_default();
        let new: Vec<&chat::DmMessage> = d.messages.iter().filter(|m| !m.outgoing && !old.contains(&m.id)).collect();
        let told: Vec<&chat::DmMessage> = if new.is_empty() {
            d.last.iter().filter(|m| !m.outgoing).collect()
        } else {
            new[new.len().saturating_sub(n)..].to_vec()
        };
        for m in told {
            out.notices
                .push(notice(wire::NOTICE_DM, user.to_string(), d.gamertag.clone(), m.text.clone()));
        }
    }
    out
}

/// The Guide's posts the session has not answered in time (`POST_WAIT`): a DM still kept to send (the friend's PC has not answered; it
/// goes again after the next sign-in) is Ok, anything else is no answer. Posts past `POST_KEEP` are forgotten.
fn overdue(posted: &mut Vec<Posted>, st: Option<&chat::State>, now: Instant) -> Vec<(Posted, Result<(), String>)> {
    let mut out = vec![];
    for p in posted.iter_mut().filter(|p| !p.answered && now >= p.at + POST_WAIT) {
        let kept = match p.via {
            Via::Dm { user, random_id } => st.and_then(|s| s.dm(user)).is_some_and(|d| {
                d.messages
                    .iter()
                    .chain(&d.last)
                    .any(|m| m.random_id == random_id && m.state == chat::MsgState::Sending)
            }),
            Via::Club(_) => false,
        };
        p.answered = true;
        out.push((p.clone(), if kept { Ok(()) } else { Err("No answer from the chat server.".into()) }));
    }
    posted.retain(|p| now < p.at + POST_KEEP);
    out
}

struct Worker {
    dev: bool,
    com: Option<Community>,
    open: bool,
    /// The picture version fetched for each player (0: they have none).
    pics: HashMap<u64, f64>,
    /// The game whose lobbies the Lobbies tab or a lobby shows, while one is open.
    watch_lobbies: Option<Game>,
    /// The FH3MP server's lobbies, signed in with the community's token (rebuilt when that changes).
    lobby: Option<(String, LobbyApi)>,
    /// Its own wake for the chat session: a Pump into the thread's commands.
    pump: Sender<Cmd>,
    /// The chat session, once this PC has a chat server and an account; when it was last tried (it is tried again every minute).
    mt: Option<chat::Service>,
    mt_tried: Option<Instant>,
    /// The community's last read, which the session's lists lie over.
    rest: Option<Snapshot>,
    /// The conversation open on the screen, which the session's club posts go to.
    chat_open: Option<String>,
    /// The in-game Guide's chat link, fed what changes; the Guide's own conversation and posts.
    link: Option<chatlink::Feeder>,
    guide: GuideSide,
    /// The launcher's sessions (encore_core::session::global), which every sign-in goes through.
    sessions: &'static Sessions,
    /// The account key the community signed in with.
    id: Option<Identity>,
    /// A test's own server and key instead of the channel's server and this PC's key.
    rig: Option<(String, Identity)>,
}

impl Worker {
    /// The community's server: the channel's (a test's own).
    fn api(&self) -> Result<Api, String> {
        match &self.rig {
            Some((base, _)) => Api::new(base, false),
            None => Ok(Api::for_channel(self.dev)),
        }
    }

    /// The account key: this PC's, read again whenever the community has no sign-in (a test's own).
    fn identity(&mut self) -> Result<Identity, String> {
        if let Some((_, id)) = &self.rig {
            return Ok(id.clone());
        }
        if self.com.is_none() || self.id.is_none() {
            let (k, _) = keystore::load(self.dev)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No account key on this PC.".to_string())?;
            self.id = Some(Identity::from_key(k));
        }
        Ok(self.id.clone().expect("read"))
    }

    /// The community signed in with the launcher's shared session (encore_core::session): the kept sign-in, Play's once Play has signed
    /// in; with none kept, a sign-in of its own, only while no game runs (the server keeps one session per account: a sign-in would end
    /// the game's). -> why not.
    fn sign_in(&mut self) -> Result<&Community, String> {
        let id = self.identity()?;
        let mut api = self.api()?;
        let r = self
            .sessions
            .login(&mut api, &id, &crate::account::client(), Ask::Shared)
            .map_err(|e| friendly(&e))?;
        self.take(api, session::token_of(&r));
        Ok(self.com.as_ref().expect("signed in"))
    }

    /// The community on `token`, unless it is on it already.
    fn take(&mut self, api: Api, token: &str) {
        if self.com.as_ref().is_none_or(|c| c.token() != token) {
            tracing::info!(target: "social", "social.signed_in");
            self.com = Some(Community::new(api, token));
        }
    }

    /// A call with the community's token was refused as signed out (`e`): that token goes (the FH3MP lobbies' with it), and the shared
    /// session says what comes instead (session::after_refusal): Play's newer token; a new sign-in when the token expired, or when the
    /// session was ended here, while no game runs; else the refusal, in the player's words. Another refusal never signs in: the token may
    /// have been ended by another launcher's sign-in on this account, which a sign-in here would end in turn.
    fn refresh(&mut self, e: ApiError) -> Result<(), String> {
        let failed = self.com.take().map(|c| c.token().to_string()).unwrap_or_default();
        self.lobby = None;
        let id = self.identity()?;
        let mut api = self.api()?;
        let r = self
            .sessions
            .after_refusal(&mut api, &id, &crate::account::client(), &failed, e)
            .map_err(|e| friendly(&e))?;
        self.take(api, session::token_of(&r));
        Ok(())
    }

    /// Runs `f` signed in; once more when its token was refused as signed out and `refresh` has another.
    fn with<T>(&mut self, f: impl Fn(&Community) -> Result<T, ApiError>) -> Result<T, String> {
        for attempt in 0..2 {
            match f(self.sign_in()?) {
                Err(e) if session::signed_out(&e) && attempt == 0 => self.refresh(e)?,
                Err(e) if session::signed_out(&e) => break,
                r => return r.map_err(|e| friendly(&e)),
            }
        }
        Err("Signed out.".into())
    }

    /// An action. -> whether the community should be read again now (its lists changed).
    fn run(&mut self, c: Cmd, send: &impl Fn(Event)) -> bool {
        let (act, r) = match c {
            Cmd::Open(_) | Cmd::WatchLobbies(_) | Cmd::Pump | Cmd::Guide(_) => return false,
            Cmd::ReadLobbies(g) => {
                self.list_lobbies(g, send);
                return false;
            }
            Cmd::HoldLobby(g, id) => {
                let r = self.with_lobbies(g, |l| l.hold_lobby(&id)).map(|_| ());
                (Act::Hold(id), r)
            }
            Cmd::HoldNew(g, kind) => {
                let r = self.with_lobbies(g, |l| l.hold_new(&kind)).map(|_| ());
                (Act::Hold(kind), r)
            }
            Cmd::CancelHold(g) => (Act::CancelHold, self.with_lobbies(g, |l| l.cancel())),
            // the club's conversation through the session when it has the club; a friend's DM end to end (MTProto chat P3): opened (its
            // secret chat asked for when there is none), posted and marked read through the session, the sealed messages back through
            // `pump`; else the community's
            Cmd::LoadChat(chat) => {
                self.chat_open = Some(chat.clone());
                match self.route(&chat) {
                    Route::Club(club) => match self.mt_club().and_then(|(_, m)| m) {
                        Some(m) => send(Event::Chat(CLUB_CHAT.into(), m)),
                        None => self.mt_send(chat::Cmd::LoadClub { club, after: 0 }),
                    },
                    Route::Dm(user) => {
                        if let Some(m) = self.mt.as_ref().and_then(|m| mtbridge::dm_messages(&m.state, user)) {
                            send(Event::Chat(chat, m));
                        }
                        self.mt_send(chat::Cmd::OpenDm(user));
                    }
                    Route::Rest => match self.with(|com| com.messages(&chat, 0)) {
                        Ok(m) => send(Event::Chat(chat, m)),
                        Err(e) => tracing::warn!(target: "social", chat = %chat, error = %e, "social.chat_unread"),
                    },
                }
                return false;
            }
            Cmd::MarkRead(chat, id) => return self.mark_read(&chat, id),
            Cmd::Send(chat, text) => match self.route(&chat) {
                Route::Club(club) => {
                    self.mt_send(chat::Cmd::SendClub {
                        club,
                        random_id: chat::random_id(),
                        text,
                    });
                    (Act::Send(chat), Ok(()))
                }
                Route::Dm(user) => {
                    self.mt_send(chat::Cmd::SendDm {
                        user,
                        random_id: chat::random_id(),
                        text,
                    });
                    (Act::Send(chat), Ok(()))
                }
                Route::Rest => {
                    let r = self.with(|com| com.send(&chat, &text));
                    if r.is_ok()
                        && let Ok(m) = self.with(|com| com.messages(&chat, 0))
                    {
                        send(Event::Chat(chat.clone(), m));
                    }
                    (Act::Send(chat), r)
                }
            },
            Cmd::AddFriend(p) => (Act::AddFriend(p.clone()), self.with(|com| com.add_friend(&p))),
            Cmd::Accept(x) => (Act::Accept(x), self.with(|com| com.accept_friend(x))),
            Cmd::Decline(x) => (Act::Decline(x), self.with(|com| com.decline_friend(x))),
            Cmd::Remove(x) => (Act::Remove(x), self.with(|com| com.remove_friend(x))),
            Cmd::ClubInvite(p) => (Act::ClubInvite(p.clone()), self.with(|com| com.club_invite(&p))),
        };
        match &r {
            Ok(()) => tracing::info!(target: "social", act = ?act, "social.done"),
            Err(e) => tracing::warn!(target: "social", act = ?act, error = %e, "social.refused"),
        }
        send(Event::Done(act, r));
        true
    }

    /// Runs `f` on game `g`'s lobby server, signed in as the community is (once more as `with` does when its token was refused): FH2's
    /// is the FH2MP server itself, FH3's the FH3MP server, which takes the same token.
    fn with_lobbies<T>(&mut self, g: Game, f: impl Fn(&dyn LobbyServer) -> Result<T, ApiError>) -> Result<T, String> {
        for attempt in 0..2 {
            let r = match g {
                Game::Fh2 => {
                    let l = self.sign_in()?.lobbies();
                    f(&l)
                }
                Game::Fh3 => {
                    let token = self.sign_in()?.token().to_string();
                    if self.lobby.as_ref().is_none_or(|(t, _)| *t != token) {
                        let fh3 = crate::cli::fh3(self.dev, &[])?;
                        let api = Api::new(&fh3.server_base(), fh3.settings.allow_insecure)?;
                        self.lobby = Some((token.clone(), LobbyApi::new(api, token)));
                    }
                    f(&self.lobby.as_ref().expect("built").1)
                }
            };
            match r {
                Err(e) if session::signed_out(&e) && attempt == 0 => self.refresh(e)?,
                Err(e) if session::signed_out(&e) => break,
                r => return r.map_err(|e| friendly(&e)),
            }
        }
        Err("Signed out.".into())
    }

    /// Game `g`'s lobbies for the dash; the FH2MP server's come with each player's card, whose picture is fetched as a friend's is.
    fn list_lobbies(&mut self, g: Game, send: &impl Fn(Event)) {
        match self.with_lobbies(g, |l| l.list()) {
            Ok(l) => {
                let cards: Vec<Card> = l.rooms.iter().flat_map(|r| &r.members).filter_map(|m| m.card.clone()).collect();
                send(Event::Lobbies(g, Box::new(l)));
                self.pictures(&cards, send);
            }
            Err(e) => send(Event::LobbiesUnavailable(g, e)),
        }
    }

    /// The lobbies, while the Lobbies tab or a lobby is open.
    fn read_lobbies(&mut self, send: &impl Fn(Event)) {
        if let Some(g) = self.watch_lobbies {
            self.list_lobbies(g, send);
        }
    }

    fn read(&mut self, send: &impl Fn(Event)) {
        self.read_lobbies(send);
        self.start_mt();
        match self.with(|com| com.snapshot()) {
            Ok(s) => {
                self.rest = Some(s.clone());
                let s = self.shown(s);
                let cards: Vec<Card> = std::iter::once(&s.me)
                    .chain(&s.friends)
                    .chain(&s.incoming)
                    .chain(&s.outgoing)
                    .cloned()
                    .collect();
                self.feed_state(&s);
                send(Event::Snapshot(Box::new(s)));
                self.pictures(&cards, send);
                self.guide_after_read();
            }
            // the community did not answer, the chat session is signed in: its lists stand on their own (over the last read, if any)
            Err(e) if self.mt.as_ref().is_some_and(|m| mtbridge::online(&m.state)) => {
                tracing::info!(target: "social", error = %e, "social.unread_mt_on");
                let s = self.shown(self.rest.clone().unwrap_or_default());
                self.feed_state(&s);
                send(Event::Snapshot(Box::new(s)));
            }
            Err(e) => send(Event::Unavailable(e)),
        }
    }

    /// How conversation `chat` goes, the dash's and the Guide's alike: the club through the session when it has the club, a friend's DM
    /// end to end when it can be (mtbridge::dm_user), else the community's.
    fn route(&self, chat: &str) -> Route {
        if chat == CLUB_CHAT
            && let Some((club, _)) = self.mt_club()
        {
            return Route::Club(club);
        }
        match self.dm_user(chat) {
            Some(user) => Route::Dm(user),
            None => Route::Rest,
        }
    }

    /// Conversation `chat` is read up to `id`. -> whether the community should be read again now (its unread counts changed).
    fn mark_read(&mut self, chat: &str, id: i64) -> bool {
        match self.route(chat) {
            Route::Club(club) => {
                self.mt_send(chat::Cmd::ReadClub { club, max_id: id });
                false
            }
            Route::Dm(user) => {
                self.mt_send(chat::Cmd::ReadDm { user, max_id: id });
                false
            }
            Route::Rest => {
                if let Err(e) = self.with(|com| com.mark_read(chat, id)) {
                    tracing::warn!(target: "social", chat = %chat, error = %e, "social.read_mark_failed");
                }
                true
            }
        }
    }

    fn feed(&self, f: Feed) {
        if let Some(l) = &self.link {
            l.send(f);
        }
    }

    /// The account, the DMs' state and the conversation list as the dash's Messages page gets them (`s`), each conversation with how it
    /// goes, for the link.
    fn feed_state(&self, s: &Snapshot) {
        if self.link.is_none() {
            return;
        }
        let e2e = self.mt.as_ref().is_some_and(|m| mtbridge::dms_on(&m.state));
        let chats = s.chats.iter().map(|c| chatlink::chat_entry(c, self.dm_user(&c.id).is_some())).collect();
        self.feed(Feed::State { xuid: s.me.xuid, e2e, chats });
    }

    /// This player, as the community or else the session knows them.
    fn my_xuid(&self) -> u64 {
        match &self.rest {
            Some(r) if r.me.xuid != 0 => r.me.xuid,
            _ => self.mt.as_ref().map_or(0, |m| m.state.my_xuid() as u64),
        }
    }

    /// What the Guide asked. -> whether the community should be read again now.
    fn guide_cmd(&mut self, g: GuideCmd) -> bool {
        match g {
            GuideCmd::Hello => {
                let g = &mut self.guide;
                g.on = true;
                g.generation += 1;
                g.open = None;
                g.rest_seen = None;
                // what is new from now on: newer than the community's last read (none yet: the next read says what is there)
                g.told = self
                    .rest
                    .as_ref()
                    .map(|r| r.chats.iter().map(|c| (c.id.clone(), c.last_incoming)).collect());
                false
            }
            GuideCmd::Gone => {
                let g = &mut self.guide;
                g.on = false;
                g.open = None;
                g.rest_seen = None;
                g.told = None;
                false
            }
            GuideCmd::Open(chat) => {
                self.guide.open = Some(chat.clone());
                self.guide.rest_seen = None;
                self.guide_load(&chat);
                false
            }
            GuideCmd::Close => {
                self.guide.open = None;
                self.guide.rest_seen = None;
                false
            }
            GuideCmd::Send { request, chat, text } => self.guide_send(request, chat, text),
            GuideCmd::Read { chat, max_id } => self.mark_read(&chat, max_id),
        }
    }

    /// The Guide's open conversation as far as it is known now, routed as the dash's: the session's club (its history asked for when not
    /// loaded) or DM (opened, its secret chat asked for when there is none), else the community's read now.
    fn guide_load(&mut self, chat: &str) {
        let msgs = match self.route(chat) {
            Route::Club(club) => {
                let m = self.mt.as_ref().and_then(|m| chatlink::club_messages(&m.state));
                if m.is_none() {
                    self.mt_send(chat::Cmd::LoadClub { club, after: 0 });
                }
                m
            }
            Route::Dm(user) => {
                let m = self.mt.as_ref().and_then(|m| chatlink::dm_messages(&m.state, user));
                self.mt_send(chat::Cmd::OpenDm(user));
                m
            }
            Route::Rest => self.guide_rest(chat),
        };
        self.feed(Feed::Messages(chat.to_string(), msgs.unwrap_or_default()));
    }

    /// A conversation of the community's read for the Guide, with what the last read's list says of it.
    fn guide_rest(&mut self, chat: &str) -> Option<Vec<wire::Message>> {
        let entry = self
            .rest
            .as_ref()
            .and_then(|r| r.chats.iter().find(|c| c.id == chat))
            .cloned()
            .unwrap_or_default();
        let me = self.my_xuid();
        match self.with(|com| com.messages(chat, 0)) {
            Ok(m) => {
                self.guide.rest_seen = Some((entry.last_incoming, entry.last.clone(), entry.unread));
                Some(chatlink::rest_messages(&m, me, entry.unread))
            }
            Err(e) => {
                tracing::warn!(target: "social", chat = %chat, error = %e, "social.guide_chat_unread");
                None
            }
        }
    }

    /// A post of the Guide's, routed as the dash's. The community answers at once; a post through the session waits for the session's
    /// answer (`for_guide`, `overdue`). -> whether the community should be read again now.
    fn guide_send(&mut self, request: u32, chat: String, text: String) -> bool {
        let via = match self.route(&chat) {
            Route::Club(club) => {
                self.mt_send(chat::Cmd::SendClub {
                    club,
                    random_id: chat::random_id(),
                    text: text.clone(),
                });
                Via::Club(text)
            }
            Route::Dm(user) => {
                let random_id = chat::random_id();
                self.mt_send(chat::Cmd::SendDm { user, random_id, text });
                Via::Dm { user, random_id }
            }
            Route::Rest => {
                let r = self.with(|com| com.send(&chat, &text));
                match &r {
                    Ok(()) => tracing::info!(target: "social", request, chat = %chat, "social.guide_sent"),
                    Err(e) => tracing::warn!(target: "social", request, chat = %chat, error = %e, "social.guide_refused"),
                }
                self.feed(Feed::Sent(request, r.clone()));
                if r.is_ok()
                    && self.guide.open.as_deref() == Some(chat.as_str())
                    && let Some(m) = self.guide_rest(&chat)
                {
                    self.feed(Feed::Messages(chat, m));
                }
                return true;
            }
        };
        tracing::info!(target: "social", request, chat = %chat, "social.guide_posted");
        self.guide.posted.push(Posted {
            request,
            generation: self.guide.generation,
            via,
            at: Instant::now(),
            answered: false,
        });
        false
    }

    /// The ends of the Guide's posts, to the Guide that posted them (an earlier Guide's are dropped), and what arrived.
    fn guide_answers(&mut self, answered: Vec<(Posted, Result<(), String>)>, notices: Vec<Feed>) {
        for (p, r) in answered {
            match &r {
                Ok(()) => tracing::info!(target: "social", request = p.request, "social.guide_post_taken"),
                Err(e) => tracing::info!(target: "social", request = p.request, error = %e, "social.guide_post_refused"),
            }
            if self.guide.on && p.generation == self.guide.generation {
                self.feed(Feed::Sent(p.request, r));
            }
        }
        if self.guide.on {
            for n in notices {
                self.feed(n);
            }
        }
    }

    /// The Guide's posts the session has not answered in time.
    fn overdue(&mut self) {
        if self.guide.posted.is_empty() {
            return;
        }
        let st = self.mt.as_ref().map(|m| &m.state);
        let late = overdue(&mut self.guide.posted, st, Instant::now());
        self.guide_answers(late, vec![]);
    }

    /// After a read of the community, while a Guide is there: a NOTICE for each new message from someone else in the conversations the
    /// session does not carry (nothing on the first read since the Guide came), and its open conversation read again when it changed there.
    fn guide_after_read(&mut self) {
        if !self.guide.on {
            return;
        }
        let Some(rest) = self.rest.clone() else { return };
        let me = self.my_xuid();
        let first = self.guide.told.is_none();
        let mut told = self.guide.told.take().unwrap_or_default();
        for c in &rest.chats {
            let was = match told.insert(c.id.clone(), c.last_incoming) {
                Some(w) => w,
                None if first => continue,
                None => 0,
            };
            if c.last_incoming <= was || c.unread <= 0 || self.route(&c.id) != Route::Rest {
                continue;
            }
            let kind = if c.is_club() { wire::NOTICE_CLUB } else { wire::NOTICE_DM };
            match self.with(|com| com.messages(&c.id, was)) {
                Ok(msgs) => {
                    let new: Vec<&Message> = msgs.iter().filter(|m| m.sender != me && m.id > was).collect();
                    for m in &new[new.len().saturating_sub(c.unread as usize)..] {
                        self.feed(notice(kind, c.id.clone(), m.gamertag.clone(), m.body.clone()));
                    }
                }
                Err(e) => {
                    tracing::warn!(target: "social", chat = %c.id, error = %e, "social.guide_chat_unread");
                    self.feed(notice(kind, c.id.clone(), c.title.clone(), c.last.clone()));
                }
            }
        }
        self.guide.told = Some(told);
        if let Some(open) = self.guide.open.clone()
            && self.route(&open) == Route::Rest
        {
            let now = rest.chats.iter().find(|c| c.id == open).cloned().unwrap_or_default();
            if self.guide.rest_seen != Some((now.last_incoming, now.last.clone(), now.unread))
                && let Some(m) = self.guide_rest(&open)
            {
                self.feed(Feed::Messages(open, m));
            }
        }
    }

    /// After a pump, the Guide's open conversation as the dash's is followed: a DM's sealed messages as they change, the community's
    /// plaintext DMs when its secret chat turns out impossible; the club's through the session as they change.
    fn guide_pump(&mut self, before: &chat::State, st: &chat::State) {
        let Some(open) = self.guide.open.clone() else { return };
        if let Ok(user) = open.parse::<i64>() {
            let gone = |s: &chat::State| s.dm(user).is_some_and(|d| matches!(d.link, chat::DmLink::Unavailable(_)));
            if gone(st) && !gone(before) {
                if let Some(m) = self.guide_rest(&open) {
                    self.feed(Feed::Messages(open, m));
                }
            } else if mtbridge::dm_user(st, &open).is_some()
                && let Some(m) = chatlink::dm_messages(st, user)
                && chatlink::dm_messages(before, user).as_ref() != Some(&m)
            {
                self.feed(Feed::Messages(open, m));
            }
        } else if open == CLUB_CHAT
            && let Some(m) = chatlink::club_messages(st)
            && chatlink::club_messages(before).as_ref() != Some(&m)
        {
            self.feed(Feed::Messages(open, m));
        }
    }

    /// The chat session started once this PC has a chat server and an account (tried again a minute after it could not be).
    fn start_mt(&mut self) {
        if self.mt.is_some() || self.mt_tried.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            return;
        }
        self.mt_tried = Some(Instant::now());
        let pump = self.pump.clone();
        let wake: chat::Wake = std::sync::Arc::new(move || {
            let _ = pump.send(Cmd::Pump);
        });
        match chat::Service::start(self.dev, wake) {
            Ok(s) => {
                tracing::info!(target: "social", "social.mt_started");
                self.mt = Some(s);
            }
            Err(why) => tracing::info!(target: "social", why = ?why, "social.mt_off"),
        }
    }

    fn mt_send(&self, c: chat::Cmd) {
        if let Some(m) = &self.mt {
            m.send(c);
        }
    }

    /// The club the signed-in session has, with its messages once loaded.
    fn mt_club(&self) -> Option<(i64, Option<Vec<Message>>)> {
        let st = &self.mt.as_ref()?.state;
        let c = st.club.as_ref().filter(|_| mtbridge::online(st))?;
        Some((c.id, mtbridge::club_messages(st)))
    }

    /// What the screens get: the community's read with the signed-in session's lists over it.
    fn shown(&self, rest: Snapshot) -> Snapshot {
        match &self.mt {
            Some(m) => mtbridge::overlay(&rest, &m.state),
            None => rest,
        }
    }

    /// The friend whose DM conversation `chat` names, when it runs end to end over the session (mtbridge::dm_user).
    fn dm_user(&self, chat: &str) -> Option<i64> {
        mtbridge::dm_user(&self.mt.as_ref()?.state, chat)
    }

    /// The session reported: its lists go to the screens again when they changed, and the club's or a DM's conversation when it is open;
    /// a post the server refused is the send's refusal; a friend on a new PC is said once. The Guide gets the same through the link, its
    /// own posts' ends, and what arrived (`for_guide`).
    fn pump(&mut self, send: &impl Fn(Event)) {
        let Some(m) = &mut self.mt else { return };
        let before = m.state.clone();
        let shown = m.pump();
        let st = m.state.clone();
        let p = for_guide(&mut self.guide.posted, &before, &st, shown);
        self.guide_answers(p.answered, p.notices);
        for shown in p.dash {
            match shown {
                chat::Shown::NotSent { why, .. } => send(Event::Done(Act::Send(CLUB_CHAT.into()), Err(why))),
                chat::Shown::DmNotSent { user, why, .. } => send(Event::Done(Act::Send(user.to_string()), Err(why))),
                chat::Shown::NewPc { gamertag, .. } => send(Event::NewPc(gamertag)),
                chat::Shown::Error(e) | chat::Shown::Notice(e) => tracing::info!(target: "social", said = %e, "social.mt_said"),
                _ => {}
            }
        }
        if st == before {
            return;
        }
        if st.status != before.status {
            tracing::info!(target: "social", status = ?st.status, "social.mt_status");
        }
        if mtbridge::online(&st) || mtbridge::online(&before) {
            let rest = self.rest.clone().unwrap_or_default();
            let s = mtbridge::overlay(&rest, &st);
            self.feed_state(&s);
            send(Event::Snapshot(Box::new(s)));
        }
        self.guide_pump(&before, &st);
        // the DM open on the screen: its sealed messages as they change; when its secret chat turns out impossible (the friend has no chat
        // device yet), the community's plaintext DMs instead
        if let Some(open) = self.chat_open.clone()
            && let Ok(user) = open.parse::<i64>()
        {
            let gone = |s: &chat::State| s.dm(user).is_some_and(|d| matches!(d.link, chat::DmLink::Unavailable(_)));
            if gone(&st) && !gone(&before) {
                match self.with(|com| com.messages(&open, 0)) {
                    Ok(msgs) => send(Event::Chat(open.clone(), msgs)),
                    Err(e) => tracing::warn!(target: "social", chat = %open, error = %e, "social.chat_unread"),
                }
            } else if mtbridge::dm_user(&st, &open).is_some()
                && let Some(msgs) = mtbridge::dm_messages(&st, user)
                && mtbridge::dm_messages(&before, user).as_ref() != Some(&msgs)
            {
                send(Event::Chat(open, msgs));
            }
        }
        if self.chat_open.as_deref() == Some(CLUB_CHAT)
            && let Some(msgs) = mtbridge::club_messages(&st)
            && mtbridge::club_messages(&before).as_ref() != Some(&msgs)
        {
            send(Event::Chat(CLUB_CHAT.into(), msgs));
        }
    }

    /// The pictures of `cards` that changed since they were fetched (net.cpp: by gamerpicVersion).
    fn pictures(&mut self, cards: &[Card], send: &impl Fn(Event)) {
        for c in cards {
            if c.gamerpic_version <= 0.0 || self.pics.get(&c.xuid) == Some(&c.gamerpic_version) {
                continue;
            }
            let p = picture_path(self.dev, c.xuid, c.gamerpic_version);
            if !p.is_file() {
                let Ok(png) = self.with(|com| com.picture(c.xuid)) else { break };
                if !png.starts_with(b"\x89PNG") {
                    self.pics.insert(c.xuid, c.gamerpic_version);
                    continue;
                }
                if let Err(e) = paths::atomic_write(&p, &png, 0o644, false) {
                    tracing::warn!(target: "social", error = %e, "social.picture_not_kept");
                    continue;
                }
            }
            self.pics.insert(c.xuid, c.gamerpic_version);
            send(Event::Picture(c.xuid));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat::{Club, Dm, DmLink, DmMessage, MsgState, Shown, State, Status};
    use fh2mp_mtproto::tl::{enums, types};

    const ME: i64 = 1;
    const FOX: i64 = 2;

    fn post(id: i64, from: i64, text: &str) -> types::ClubMessage {
        types::ClubMessage {
            id,
            club_id: 5,
            sender: enums::User::User(types::User {
                id: from,
                gamertag: if from == ME { "Me".into() } else { "Pixelwolf".into() },
            }),
            text: text.into(),
            date: 1_700_000_000,
        }
    }

    fn dm(id: i64, random_id: i64, outgoing: bool, text: &str, state: MsgState) -> DmMessage {
        DmMessage {
            id,
            random_id,
            outgoing,
            text: text.into(),
            date: 1_700_000_000,
            state,
        }
    }

    fn signed_in(club: Vec<types::ClubMessage>, dms: Vec<DmMessage>, link: DmLink) -> State {
        State {
            status: Status::Online {
                xuid: ME,
                gamertag: "Me".into(),
            },
            club: Some(Club {
                id: 5,
                tag: "FOX".into(),
                name: "Foxes".into(),
                members: 4,
                messages: club,
                loaded: true,
                read_max: 0,
            }),
            dms: vec![Dm {
                user: FOX,
                gamertag: "DebugFox".into(),
                link,
                last: dms.last().cloned(),
                messages: dms,
                loaded: true,
                unread: 0,
            }],
            ..State::default()
        }
    }

    fn posted(request: u32, via: Via) -> Posted {
        Posted {
            request,
            generation: 1,
            via,
            at: Instant::now(),
            answered: false,
        }
    }

    fn answers(p: &Pumped) -> Vec<(u32, Result<(), String>)> {
        p.answered.iter().map(|(p, r)| (p.request, r.clone())).collect()
    }

    /// The Guide's posts through the session get the session's own answer: a club post refused by its text (stripped, as the server keeps
    /// it), one back from the server by its text, a DM the server took by its random_id; a DM still on its way waits. Its refusals are not
    /// the dash's; the dash's own still are, and a friend on a new PC is told to both.
    #[test]
    fn the_guides_posts_get_the_sessions_answer() {
        let mut p = vec![
            posted(1, Via::Club("on my way".into())),
            posted(2, Via::Dm { user: FOX, random_id: 77 }),
            posted(3, Via::Dm { user: FOX, random_id: 78 }),
            posted(4, Via::Club("nope ".into())),
        ];
        let before = signed_in(vec![post(10, FOX, "ready?")], vec![], DmLink::Ready);
        let after = signed_in(
            vec![post(10, FOX, "ready?"), post(11, ME, "on my way"), post(12, FOX, "see you")],
            vec![dm(1, 77, true, "hi", MsgState::Sent), dm(2, 78, true, "there", MsgState::Sending)],
            DmLink::Ready,
        );
        let refused = Shown::NotSent {
            text: " nope".into(),
            why: "Club chat needs club membership.".into(),
        };
        let dashs = Shown::NotSent {
            text: "the dash's".into(),
            why: "Too many requests, wait a minute.".into(),
        };
        let dashs_dm = Shown::DmNotSent {
            user: FOX,
            random_id: 99,
            text: "x".into(),
            why: "Messages are for friends.".into(),
        };
        let new_pc = Shown::NewPc {
            user: 3,
            gamertag: "Ridgeline".into(),
        };
        let shown = vec![Shown::ClubPost { club: 5 }, refused, dashs.clone(), dashs_dm.clone(), new_pc.clone()];
        let out = for_guide(&mut p, &before, &after, shown);
        assert_eq!(
            answers(&out),
            vec![(4, Err("Club chat needs club membership.".into())), (1, Ok(())), (2, Ok(()))]
        );
        assert_eq!(out.dash, vec![Shown::ClubPost { club: 5 }, dashs, dashs_dm, new_pc]);
        assert_eq!(
            out.notices,
            vec![
                notice(wire::NOTICE_NEW_PC, "3".into(), "Ridgeline".into(), "Ridgeline is on a new PC.".into()),
                notice(wire::NOTICE_CLUB, CLUB_CHAT.into(), "Pixelwolf".into(), "see you".into()),
            ]
        );
        assert!(!p[2].answered, "a DM on its way waits");

        // the DM refused later is the Guide's answer; a refusal of a post already answered is still not the dash's
        let late = vec![
            Shown::DmNotSent {
                user: FOX,
                random_id: 78,
                text: "there".into(),
                why: "Your friend's PC changed; try again.".into(),
            },
            Shown::DmNotSent {
                user: FOX,
                random_id: 77,
                text: "hi".into(),
                why: "x".into(),
            },
        ];
        let out = for_guide(&mut p, &after, &after, late);
        assert_eq!(answers(&out), vec![(3, Err("Your friend's PC changed; try again.".into()))]);
        assert!(out.dash.is_empty() && out.notices.is_empty());
    }

    /// A DM to a friend whose PC has not accepted the secret chat yet is kept on this PC until it does: the Guide's post is taken.
    #[test]
    fn a_dm_waiting_for_the_friends_pc_is_taken() {
        let mut p = vec![posted(5, Via::Dm { user: FOX, random_id: 7 })];
        let before = signed_in(vec![], vec![], DmLink::Securing);
        let after = signed_in(vec![], vec![dm(1, 7, true, "hi", MsgState::Sending)], DmLink::Securing);
        let out = for_guide(&mut p, &before, &after, vec![]);
        assert_eq!(answers(&out), vec![(5, Ok(()))]);
    }

    /// A DM that arrived is told with its text: the conversation's new messages from the friend when it is loaded, else its last; the
    /// club's history loading in the same pump tells only the pushed posts.
    #[test]
    fn what_arrived_is_told() {
        let before = signed_in(vec![], vec![dm(1, 1, true, "hi", MsgState::Read)], DmLink::Ready);
        let after = signed_in(
            (1..=30).map(|i| post(i, FOX, &format!("old {i}"))).collect(),
            vec![dm(1, 1, true, "hi", MsgState::Read), dm(2, 2, false, "echo: hi", MsgState::Unread)],
            DmLink::Ready,
        );
        let out = for_guide(&mut [], &before, &after, vec![Shown::DmPost { user: FOX }, Shown::ClubPost { club: 5 }]);
        assert_eq!(
            out.notices,
            vec![
                notice(wire::NOTICE_CLUB, CLUB_CHAT.into(), "Pixelwolf".into(), "old 30".into()),
                notice(wire::NOTICE_DM, FOX.to_string(), "DebugFox".into(), "echo: hi".into()),
            ]
        );
        let mut not_open = after.clone();
        not_open.dms[0].messages.clear();
        not_open.dms[0].loaded = false;
        let out = for_guide(&mut [], &not_open, &not_open, vec![Shown::DmPost { user: FOX }]);
        assert_eq!(
            out.notices,
            vec![notice(wire::NOTICE_DM, FOX.to_string(), "DebugFox".into(), "echo: hi".into())]
        );
    }

    /// Unanswered in time: a club post is no answer, a DM still kept to send is taken; a post long past is forgotten.
    #[test]
    fn posts_unanswered_in_time() {
        let st = signed_in(vec![], vec![dm(1, 7, true, "hi", MsgState::Sending)], DmLink::Ready);
        let mut p = vec![
            posted(1, Via::Club("x".into())),
            posted(2, Via::Dm { user: FOX, random_id: 7 }),
            posted(3, Via::Dm { user: FOX, random_id: 8 }),
        ];
        let start = p.iter().map(|p| p.at).max().unwrap();
        assert!(overdue(&mut p, Some(&st), start + Duration::from_secs(1)).is_empty());
        let late = overdue(&mut p, Some(&st), start + POST_WAIT);
        assert_eq!(
            late.iter().map(|(p, r)| (p.request, r.clone())).collect::<Vec<_>>(),
            vec![
                (1, Err("No answer from the chat server.".into())),
                (2, Ok(())),
                (3, Err("No answer from the chat server.".into()))
            ]
        );
        assert_eq!(p.len(), 3, "kept to keep a late refusal from the dash");
        assert!(overdue(&mut p, Some(&st), start + POST_KEEP).is_empty());
        assert!(p.is_empty());
    }

    /// What the fake server was asked: (method, path, the session token the call carried).
    type Seen = (String, String, String);

    /// A server on this PC that signs in as the FH2MP server does (a challenge, then `fh2.session-000<n>` for its n-th sign-in) and
    /// answers every other route with `answer(method, path, token)` -> (status, body). -> its address and what it was asked.
    fn server(answer: impl Fn(&str, &str, &str) -> (u16, String) + Send + 'static) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Seen>>>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            let mut n = 0;
            for c in l.incoming() {
                let Ok(mut c) = c else { return };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                if r.read_line(&mut line).is_err() {
                    continue;
                }
                let (mut len, mut token) = (0usize, String::new());
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                        break;
                    }
                    let (k, v) = h.split_once(':').map_or((h.as_str(), ""), |(k, v)| (k, v.trim()));
                    match k.to_ascii_lowercase().as_str() {
                        "content-length" => len = v.parse().unwrap_or(0),
                        "authorization" => token = v.trim_start_matches("Bearer ").to_string(),
                        _ => {}
                    }
                }
                let mut body = vec![0; len];
                let _ = r.read_exact(&mut body);
                let mut p = line.split_whitespace();
                let (m, path) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string());
                log.lock().unwrap().push((m.clone(), path.clone(), token.clone()));
                let (status, a) = match (m.as_str(), path.as_str()) {
                    ("POST", "/v1/auth/challenge") => (
                        200,
                        serde_json::json!({"challenge": encore_core::identity::b64u(&[7; 32]), "realm": "test"}).to_string(),
                    ),
                    ("POST", "/v1/auth/login") => {
                        n += 1;
                        let account = serde_json::json!({"xuid": 0x0009_0000_0000_0042u64, "gamertag": "Tester"});
                        (
                            200,
                            serde_json::json!({"token": format!("fh2.session-{n:04}"), "account": account}).to_string(),
                        )
                    }
                    _ => answer(&m, &path, &token),
                };
                let _ = write!(
                    c,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{a}",
                    a.len()
                );
            }
        });
        (base, seen)
    }

    const READ: &str = r#"{"me": {"xuid": 1, "gamertag": "Tester"}, "friends": []}"#;
    const LOBBIES: &str = r#"{"lobbies": [], "reservation": null}"#;

    fn key() -> Identity {
        Identity::from_seed(&[3; 32])
    }

    /// The community thread on the fake server, with its own sessions (no keyring, no settings, no real server).
    fn worker(base: &str) -> Worker {
        let (pump, _) = channel();
        Worker {
            dev: true,
            com: None,
            open: false,
            pics: HashMap::new(),
            watch_lobbies: None,
            lobby: None,
            pump,
            mt: None,
            mt_tried: None,
            rest: None,
            chat_open: None,
            link: None,
            guide: GuideSide::default(),
            sessions: Box::leak(Box::new(Sessions::new())),
            id: None,
            rig: Some((base.to_string(), key())),
        }
    }

    /// Play's sign-in on the same server and key, as Forza Horizon 2's and Forza Horizon 3's Play make it.
    fn play_signs_in(w: &Worker, base: &str) -> String {
        let r = w
            .sessions
            .login(&mut Api::new(base, false).unwrap(), &key(), "launcher/2.0.0 windows", Ask::Fresh);
        session::token_of(&r.unwrap()).to_string()
    }

    fn logins(seen: &std::sync::Mutex<Vec<Seen>>) -> usize {
        seen.lock().unwrap().iter().filter(|s| s.1 == "/v1/auth/login").count()
    }

    fn tokens_on(seen: &std::sync::Mutex<Vec<Seen>>, path: &str) -> Vec<String> {
        seen.lock().unwrap().iter().filter(|s| s.1 == path).map(|s| s.2.clone()).collect()
    }

    /// The bug: a friends refresh a few seconds after Play signed in again and ended the running game's session. Now the community takes
    /// Play's sign-in (the one the game holds), and the FH2MP lobbies the same token; nothing signs in after Play.
    #[test]
    fn a_friends_refresh_after_play_takes_plays_session() {
        let (base, seen) = server(|_, p, t| match (p, t) {
            (_, "fh2.session-0001") => (401, r#"{"error":"invalid_token","message":""}"#.into()),
            ("/v1/community/lobbies", _) => (200, LOBBIES.into()),
            _ => (200, READ.into()),
        });
        let mut w = worker(&base);
        assert_eq!(w.sign_in().unwrap().token(), "fh2.session-0001", "the community signed in before Play");
        let play = play_signs_in(&w, &base);
        let _run = w.sessions.game_started();
        for _ in 0..3 {
            assert!(w.with(|c| c.snapshot()).is_ok());
            assert!(w.with_lobbies(Game::Fh2, |l| l.list()).is_ok());
        }
        assert_eq!(logins(&seen), 2, "the community's own and Play's");
        assert_eq!(tokens_on(&seen, "/v1/community"), vec![play.clone(); 3]);
        assert_eq!(tokens_on(&seen, "/v1/community/lobbies"), vec![play; 3]);
    }

    /// An expired token signs in again only while no game runs (core.py community): while one runs the player reads the refusal.
    #[test]
    fn an_expired_token_signs_in_again_only_with_no_game_running() {
        let (base, seen) = server(|_, _, t| match t {
            "fh2.session-0001" => (401, r#"{"error":"token_expired","message":"the session expired"}"#.into()),
            _ => (200, READ.into()),
        });
        let mut w = worker(&base);
        let run = w.sessions.game_started();
        let _ = play_signs_in(&w, &base);
        for _ in 0..3 {
            assert_eq!(w.with(|c| c.snapshot()).unwrap_err(), "Session expired. Press Play.");
        }
        assert_eq!(logins(&seen), 1, "only Play's");
        drop(run);
        assert!(w.with(|c| c.snapshot()).is_ok());
        assert_eq!(logins(&seen), 2);
        assert_eq!(tokens_on(&seen, "/v1/community").last().map(String::as_str), Some("fh2.session-0002"));
    }

    /// Any other refusal of the token never signs in, with a game or without (test_community.py: a revoked token may be another
    /// launcher's sign-in on this account, which a sign-in here would end in turn): the player reads the server's word, as often as asked.
    #[test]
    fn a_revoked_token_never_signs_in() {
        let (base, seen) = server(|_, _, _| (401, r#"{"error":"invalid_token","message":""}"#.into()));
        let mut w = worker(&base);
        for running in [false, true] {
            let run = running.then(|| w.sessions.game_started());
            for _ in 0..15 {
                let e = w.with(|c| c.snapshot()).unwrap_err();
                assert_eq!(
                    e,
                    "Session ended. Close other launcher windows, then restart the game from this launcher."
                );
                assert_eq!(w.with_lobbies(Game::Fh2, |l| l.list()).unwrap_err(), e);
            }
            drop(run);
        }
        assert_eq!(logins(&seen), 1, "the first call's sign-in only");
    }

    /// While a game runs, with nothing kept, the community does not sign in: the old launcher's words, and the server is not asked.
    #[test]
    fn nothing_signs_in_while_a_game_runs() {
        let (base, seen) = server(|_, _, _| (200, READ.into()));
        let mut w = worker(&base);
        let run = w.sessions.game_started();
        assert_eq!(w.with(|c| c.snapshot()).unwrap_err(), session::GAME_RUNNING_TEXT);
        let done = std::cell::RefCell::new(vec![]);
        w.run(Cmd::AddFriend("Pixelwolf".into()), &|e| done.borrow_mut().push(e));
        let refused = Err(session::GAME_RUNNING_TEXT.to_string());
        assert_eq!(done.into_inner(), vec![Event::Done(Act::AddFriend("Pixelwolf".into()), refused)]);
        assert!(seen.lock().unwrap().is_empty(), "the server was not asked");
        drop(run);
        assert!(w.with(|c| c.snapshot()).is_ok());
        assert_eq!(logins(&seen), 1);
    }
}

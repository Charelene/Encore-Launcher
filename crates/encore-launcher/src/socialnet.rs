//! The community on a thread of its own (the Guide's net.cpp worker, in the launcher): signed in with this PC's account key, it reads
//! `/v1/community` every 30 s (every 5 s while a social screen is open, at once on a change), runs the player's actions, reads a
//! conversation when asked, and keeps the players' pictures in the cache (`<cache>/gamerpics/<xuid>-<version>.png`). The dash only takes
//! copies of what it reports.
//!
//! When this PC can reach a chat server (encore_core::realm: a pinned key, or FH2MP_CHAT_ADDR / FH2MP_CHAT_KEY), the thread also keeps the
//! account's chat session (encore_core::chat, MTProto; board item "MTProto chat P2"): while it is signed in, friends, their presence and
//! requests come from it as they change, over the community's last read (encore_core::mtbridge), and the club's conversation loads, posts
//! and marks read through it. Direct messages, the players in the game and lobby counts stay the community's until P3.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use encore_core::api::{Api, ApiError, friendly};
use encore_core::chat;
use encore_core::community::{Card, Community, Message, Snapshot};
use encore_core::identity::Identity;
use encore_core::lobbies::{Lobbies, LobbyApi};
use encore_core::mtbridge::{self, CLUB_CHAT};
use encore_core::{keystore, paths};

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
    /// The Lobbies tab or a lobby is open (true): the FH3MP server's lobbies are read with every community read, and at once.
    WatchLobbies(bool),
    /// Reads the lobbies once (FH3's Game Details counts them, canvas A1-2).
    ReadLobbies,
    /// Holds a seat in the lobby with this id.
    HoldLobby(String),
    /// Holds a seat in a new lobby of this kind ("freeroam" or "roadtrip").
    HoldNew(String),
    /// Lets the held seat go.
    CancelHold,
    /// The chat session has news (its own wake, not the dash's).
    Pump,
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
    /// The lobbies of Forza Horizon 3, as the server listed them.
    Lobbies(Box<Lobbies>),
    /// The lobbies could not be read: the server's words.
    LobbiesUnavailable(String),
    /// A friend's chat device changed (they are on a new PC): their end-to-end DMs start again (the gamertag).
    NewPc(String),
}

pub struct Net {
    tx: Sender<Cmd>,
    pub rx: Receiver<Event>,
}

impl Net {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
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

/// Starts the thread; `wake` asks the dash for a frame.
pub fn start(dev: bool, wake: impl Fn() + Send + 'static) -> Net {
    let (tx, crx) = channel();
    let (etx, rx) = channel();
    let pump = tx.clone();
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
            watch_lobbies: false,
            lobby: None,
            pump,
            mt: None,
            mt_tried: None,
            rest: None,
            chat_open: None,
        };
        let mut next = Instant::now();
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            let cmd = match crx.recv_timeout(wait) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let mut read_now = cmd.is_none();
            if let Some(c) = cmd {
                if let Cmd::Open(o) = c {
                    w.open = o;
                    read_now = o;
                } else if let Cmd::WatchLobbies(on) = c {
                    w.watch_lobbies = on;
                    read_now = on;
                } else if c == Cmd::Pump {
                    w.pump(&send);
                } else {
                    read_now = w.run(c, &send);
                }
            }
            if read_now {
                w.read(&send);
                next = Instant::now() + if w.open { EVERY_OPEN } else { EVERY };
            }
        }
    });
    Net { tx, rx }
}

struct Worker {
    dev: bool,
    com: Option<Community>,
    open: bool,
    /// The picture version fetched for each player (0: they have none).
    pics: HashMap<u64, f64>,
    watch_lobbies: bool,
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
}

/// A refusal that means the sign-in is no longer good (net.cpp: 401 drops the session).
fn signed_out(e: &ApiError) -> bool {
    e.status() == 401 || matches!(e.code(), "token_expired" | "invalid_token" | "not_signed_in")
}

impl Worker {
    /// Signs in with this PC's key when not signed in. -> why not.
    fn sign_in(&mut self) -> Result<&Community, String> {
        if self.com.is_none() {
            let (k, _) = keystore::load(self.dev)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No account key on this PC.".to_string())?;
            let mut api = Api::for_channel(self.dev);
            let r = api.login(&Identity::from_key(k), &crate::account::client()).map_err(|e| friendly(&e))?;
            let token = r["token"].as_str().unwrap_or("").to_string();
            tracing::info!(target: "social", "social.signed_in");
            self.com = Some(Community::new(api, token));
        }
        Ok(self.com.as_ref().expect("signed in"))
    }

    /// Runs `f` signed in, once more after a fresh sign-in when the old one has expired.
    fn with<T>(&mut self, f: impl Fn(&Community) -> Result<T, ApiError>) -> Result<T, String> {
        for _ in 0..2 {
            let c = self.sign_in()?;
            match f(c) {
                Err(e) if signed_out(&e) => self.com = None,
                r => return r.map_err(|e| friendly(&e)),
            }
        }
        Err("Signed out.".into())
    }

    /// An action. -> whether the community should be read again now (its lists changed).
    fn run(&mut self, c: Cmd, send: &impl Fn(Event)) -> bool {
        let (act, r) = match c {
            Cmd::Open(_) | Cmd::WatchLobbies(_) | Cmd::Pump => return false,
            Cmd::ReadLobbies => {
                match self.with_lobbies(|l| l.list()) {
                    Ok(l) => send(Event::Lobbies(Box::new(l))),
                    Err(e) => send(Event::LobbiesUnavailable(e)),
                }
                return false;
            }
            Cmd::HoldLobby(id) => {
                let r = self.with_lobbies(|l| l.hold_lobby(&id)).map(|_| ());
                (Act::Hold(id), r)
            }
            Cmd::HoldNew(kind) => {
                let r = self.with_lobbies(|l| l.hold_new(&kind)).map(|_| ());
                (Act::Hold(kind), r)
            }
            Cmd::CancelHold => (Act::CancelHold, self.with_lobbies(|l| l.cancel())),
            Cmd::LoadChat(chat) if chat == CLUB_CHAT && self.mt_club().is_some() => {
                self.chat_open = Some(chat);
                let (club, msgs) = self.mt_club().expect("checked");
                match msgs {
                    Some(m) => send(Event::Chat(CLUB_CHAT.into(), m)),
                    None => self.mt_send(chat::Cmd::LoadClub { club, after: 0 }),
                }
                return false;
            }
            Cmd::MarkRead(chat, id) if chat == CLUB_CHAT && self.mt_club().is_some() => {
                let (club, _) = self.mt_club().expect("checked");
                self.mt_send(chat::Cmd::ReadClub { club, max_id: id });
                return false;
            }
            Cmd::Send(chat, text) if chat == CLUB_CHAT && self.mt_club().is_some() => {
                let (club, _) = self.mt_club().expect("checked");
                self.mt_send(chat::Cmd::SendClub {
                    club,
                    random_id: chat::random_id(),
                    text,
                });
                (Act::Send(chat), Ok(()))
            }
            // a friend's DM, end to end (MTProto chat P3): opened (its secret chat asked for when there is none), posted and marked read
            // through the session; the sealed messages come back through `pump`
            Cmd::LoadChat(chat) if self.dm_user(&chat).is_some() => {
                let user = self.dm_user(&chat).expect("checked");
                self.chat_open = Some(chat.clone());
                if let Some(m) = self.mt.as_ref().and_then(|m| mtbridge::dm_messages(&m.state, user)) {
                    send(Event::Chat(chat, m));
                }
                self.mt_send(chat::Cmd::OpenDm(user));
                return false;
            }
            Cmd::MarkRead(chat, id) if self.dm_user(&chat).is_some() => {
                let user = self.dm_user(&chat).expect("checked");
                self.mt_send(chat::Cmd::ReadDm { user, max_id: id });
                return false;
            }
            Cmd::Send(chat, text) if self.dm_user(&chat).is_some() => {
                let user = self.dm_user(&chat).expect("checked");
                self.mt_send(chat::Cmd::SendDm {
                    user,
                    random_id: chat::random_id(),
                    text,
                });
                (Act::Send(chat), Ok(()))
            }
            Cmd::LoadChat(chat) => {
                self.chat_open = Some(chat.clone());
                match self.with(|com| com.messages(&chat, 0)) {
                    Ok(m) => send(Event::Chat(chat, m)),
                    Err(e) => tracing::warn!(target: "social", chat = %chat, error = %e, "social.chat_unread"),
                }
                return false;
            }
            Cmd::MarkRead(chat, id) => {
                if let Err(e) = self.with(|com| com.mark_read(&chat, id)) {
                    tracing::warn!(target: "social", chat = %chat, error = %e, "social.read_mark_failed");
                }
                return true;
            }
            Cmd::Send(chat, text) => {
                let r = self.with(|com| com.send(&chat, &text));
                if r.is_ok()
                    && let Ok(m) = self.with(|com| com.messages(&chat, 0))
                {
                    send(Event::Chat(chat.clone(), m));
                }
                (Act::Send(chat), r)
            }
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

    /// Runs `f` on the FH3MP server's lobbies, signed in as the community is (once more after a fresh sign-in when that has expired).
    fn with_lobbies<T>(&mut self, f: impl Fn(&LobbyApi) -> Result<T, ApiError>) -> Result<T, String> {
        for _ in 0..2 {
            let token = self.sign_in()?.token().to_string();
            if self.lobby.as_ref().is_none_or(|(t, _)| *t != token) {
                let fh3 = crate::cli::fh3(self.dev, &[])?;
                let api = Api::new(&fh3.server_base(), fh3.settings.allow_insecure)?;
                self.lobby = Some((token.clone(), LobbyApi::new(api, token)));
            }
            match f(&self.lobby.as_ref().expect("built").1) {
                Err(e) if signed_out(&e) => {
                    self.com = None;
                    self.lobby = None;
                }
                r => return r.map_err(|e| friendly(&e)),
            }
        }
        Err("Signed out.".into())
    }

    /// The lobbies, while the Lobbies tab or a lobby is open.
    fn read_lobbies(&mut self, send: &impl Fn(Event)) {
        if !self.watch_lobbies {
            return;
        }
        match self.with_lobbies(|l| l.list()) {
            Ok(l) => send(Event::Lobbies(Box::new(l))),
            Err(e) => send(Event::LobbiesUnavailable(e)),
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
                send(Event::Snapshot(Box::new(s)));
                self.pictures(&cards, send);
            }
            // the community did not answer, the chat session is signed in: its lists stand on their own (over the last read, if any)
            Err(e) if self.mt.as_ref().is_some_and(|m| mtbridge::online(&m.state)) => {
                tracing::info!(target: "social", error = %e, "social.unread_mt_on");
                let s = self.shown(self.rest.clone().unwrap_or_default());
                send(Event::Snapshot(Box::new(s)));
            }
            Err(e) => send(Event::Unavailable(e)),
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
    /// a post the server refused is the send's refusal; a friend on a new PC is said once.
    fn pump(&mut self, send: &impl Fn(Event)) {
        let Some(m) = &mut self.mt else { return };
        let before = m.state.clone();
        for shown in m.pump() {
            match shown {
                chat::Shown::NotSent { why, .. } => send(Event::Done(Act::Send(CLUB_CHAT.into()), Err(why))),
                chat::Shown::DmNotSent { user, why, .. } => send(Event::Done(Act::Send(user.to_string()), Err(why))),
                chat::Shown::NewPc { gamertag, .. } => send(Event::NewPc(gamertag)),
                chat::Shown::Error(e) | chat::Shown::Notice(e) => tracing::info!(target: "social", said = %e, "social.mt_said"),
                _ => {}
            }
        }
        if m.state == before {
            return;
        }
        if m.state.status != before.status {
            tracing::info!(target: "social", status = ?m.state.status, "social.mt_status");
        }
        let st = m.state.clone();
        if mtbridge::online(&st) || mtbridge::online(&before) {
            let rest = self.rest.clone().unwrap_or_default();
            send(Event::Snapshot(Box::new(mtbridge::overlay(&rest, &st))));
        }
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

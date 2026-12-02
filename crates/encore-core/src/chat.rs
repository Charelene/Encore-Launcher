//! The chat service: the account's chat session (MTProto on the service's own schema, `fh2mp-mtproto`) on a tokio runtime of its own, and
//! the chat as the screens show it (`State`: friends with presence, requests, the club and its messages). No drawing here: the window sends
//! `Cmd`s, calls `Service::pump` when woken and draws `Service::state`; what the window shows once (toasts, pictures) comes back from
//! `pump` as `Shown`. Carried from FH2MP's chat core (client/crates/fh2mp-chat net.rs and the state half of app.rs).
//!
//! End-to-end DMs (board item "MTProto chat P3", dm.rs): the `*Dm` commands, `State::dms` and `State::dm_device`; their manager runs on
//! the same runtime as its own task, and a session with DMs starts from the update sequence their history on this PC is current to.

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc as stdmpsc;
use std::time::Duration;

use fh2mp_mtproto::tl::{enums, functions, types};
use fh2mp_mtproto::{Account, Client, Config, Error, Event, start};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::dm::{ClientRpc, DmCmd, Manager};
pub use crate::dm::{DeviceState, DmEvent, DmLink, DmMessage, DmSetup};
pub use crate::dmstore::MsgState;
use crate::keystore::{ChatSecret, SecretPlace};

/// Called from the session's threads when there is something to pump (the window's repaint request).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What the window asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    RefreshFriends,
    AddFriend(String),
    Respond {
        user: i64,
        accept: bool,
    },
    RemoveFriend(i64),
    LoadClub {
        club: i64,
        after: i64,
    },
    SendClub {
        club: i64,
        random_id: i64,
        text: String,
    },
    ReadClub {
        club: i64,
        max_id: i64,
    },
    Gamerpic(i64),
    /// Sign in again after the server ended the session or refused it.
    Reconnect,
    /// End-to-end DMs (dm.rs): the conversation with a friend, its history from this PC and a secret chat requested when there is none.
    OpenDm(i64),
    /// A new DM; `random_id` names it in what follows (`State::dms`, `Shown::DmNotSent`).
    SendDm {
        user: i64,
        random_id: i64,
        text: String,
    },
    /// The player read the conversation up to `max_id` (`DmMessage::id`); the friend's PC gets a read receipt.
    ReadDm {
        user: i64,
        max_id: i64,
    },
    /// Reports a received DM (`DmMessage::id`) with a reason; the server checks its text against the sender's commitment.
    ReportDm {
        user: i64,
        id: i64,
        reason: String,
    },
    /// The DM conversation list again.
    ListDms,
}

impl Cmd {
    fn dm(&self) -> Option<DmCmd> {
        Some(match self.clone() {
            Cmd::OpenDm(u) => DmCmd::Open(u),
            Cmd::SendDm { user, random_id, text } => DmCmd::Send { user, random_id, text },
            Cmd::ReadDm { user, max_id } => DmCmd::Read { user, max_id },
            Cmd::ReportDm { user, id, reason } => DmCmd::Report { user, id, reason },
            Cmd::ListDms => DmCmd::List,
            _ => return None,
        })
    }
}

/// The session's state.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Connecting,
    Online { xuid: i64, gamertag: String },
    Reconnecting { why: String, retry_in: Duration },
    SignedOut { reason: String },
    Refused { why: String },
}

/// What the session reports.
#[derive(Debug)]
pub enum ChatEvent {
    Status(Status),
    Friends(types::friends::List),
    Presence {
        user: i64,
        presence: enums::Presence,
    },
    /// A page of club history; `fresh` = it replaces what is held (first load), else it follows the last message.
    ClubPage {
        club: i64,
        messages: Vec<types::ClubMessage>,
        read_max_id: i64,
        fresh: bool,
    },
    /// One new club message (pushed, or our own answered post).
    ClubMessage(types::ClubMessage),
    /// A post failed; the text goes back to the player.
    SendFailed {
        text: String,
        why: String,
    },
    Gamerpic {
        user: i64,
        version: i64,
        png: Vec<u8>,
    },
    Notice(String),
    Error(String),
    /// The end-to-end DMs' reports (dm.rs).
    Dm(DmEvent),
}

/// What the window shows once.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    Notice(String),
    Error(String),
    NotSent {
        text: String,
        why: String,
    },
    Gamerpic {
        user: i64,
        version: i64,
        png: Vec<u8>,
    },
    /// Someone else posted in the club.
    ClubPost {
        club: i64,
    },
    /// A friend sent a DM.
    DmPost {
        user: i64,
    },
    /// A DM could not go (it stays in the conversation as Failed); the text goes back to the player.
    DmNotSent {
        user: i64,
        random_id: i64,
        text: String,
        why: String,
    },
    /// "<gamertag> is on a new PC": the friend's chat device changed, the old secret chat was dropped and a new one starts.
    NewPc {
        user: i64,
        gamertag: String,
    },
    /// A reported DM was taken by the server.
    DmReported {
        user: i64,
        id: i64,
    },
}

/// What the DM task gets, in order.
enum DmInput {
    Client(Client),
    SignedIn { me: i64, realm: String, pts: i32 },
    Update(enums::Update),
    Applied(i32),
    Resync(i32),
    Friends(Vec<(i64, String)>),
    Cmd(DmCmd),
}

#[derive(Clone)]
struct Out {
    tx: stdmpsc::Sender<ChatEvent>,
    wake: Wake,
    /// The DM task, when this PC keeps DMs.
    dm: Option<mpsc::UnboundedSender<DmInput>>,
}

impl Out {
    fn send(&self, u: ChatEvent) {
        let _ = self.tx.send(u);
        (self.wake)();
    }

    fn dm(&self, i: DmInput) {
        if let Some(d) = &self.dm {
            let _ = d.send(i);
        }
    }

    fn dm_cmd(&self, c: DmCmd) {
        if self.dm.is_some() {
            self.dm(DmInput::Cmd(c));
        } else {
            self.send(ChatEvent::Error("Messages are not available on this PC.".into()));
        }
    }
}

/// The DM manager on the chat runtime: one input at a time, so a secret chat's numbers and keys never race; `saved` is the update
/// sequence the history is current to, which the next session starts from.
async fn dm_task(mut m: Manager, mut rx: mpsc::UnboundedReceiver<DmInput>, out: Out, saved: Arc<AtomicI32>) {
    let mut rpc: Option<ClientRpc> = None;
    while let Some(i) = rx.recv().await {
        match (i, &rpc) {
            (DmInput::Client(c), _) => rpc = Some(ClientRpc(c)),
            (DmInput::Friends(v), _) => m.friends(&v),
            (DmInput::Resync(p), _) => m.resync(p),
            (_, None) => {}
            (DmInput::SignedIn { me, realm, pts }, Some(r)) => m.signed_in(r, me, &realm, pts).await,
            (DmInput::Update(u), Some(r)) => m.update(r, u).await,
            (DmInput::Applied(p), Some(r)) => m.applied(r, p).await,
            (DmInput::Cmd(c), Some(r)) => m.command(r, c).await,
        }
        if let Some(p) = m.pts() {
            saved.store(p, Ordering::SeqCst);
        }
        for e in m.take() {
            out.send(ChatEvent::Dm(e));
        }
    }
}

/// Runs the session until the command channel ends. After a sign-out or a refusal it waits for `Cmd::Reconnect` (never by itself:
/// another PC may hold the session now).
pub async fn run(cfg: Config, account: Account, cmds: mpsc::UnboundedReceiver<Cmd>, tx: stdmpsc::Sender<ChatEvent>, wake: Wake) {
    run_with(cfg, account, None, cmds, tx, wake).await
}

/// `run` with this PC's DM parts: the DMs' manager runs beside the session, and every session starts from the update sequence the DM
/// history is current to (so sealed messages that came while the PC was off arrive with updates.getDifference).
pub async fn run_with(
    cfg: Config,
    account: Account,
    dm: Option<DmSetup>,
    mut cmds: mpsc::UnboundedReceiver<Cmd>,
    tx: stdmpsc::Sender<ChatEvent>,
    wake: Wake,
) {
    let mut out = Out { tx, wake, dm: None };
    let saved = Arc::new(AtomicI32::new(-1));
    if let Some(setup) = dm {
        match Manager::new(setup, account.key.clone(), account.device_id, crate::dm::system_clock()) {
            Ok(m) => {
                if let Some(p) = m.pts() {
                    saved.store(p, Ordering::SeqCst);
                }
                let (dtx, drx) = mpsc::unbounded_channel();
                tokio::spawn(dm_task(m, drx, out.clone(), saved.clone()));
                out.dm = Some(dtx);
            }
            Err(e) => {
                tracing::warn!(target: "chat", error = %e, "chat.dm_history_unreadable");
                out.send(ChatEvent::Dm(DmEvent::Device(DeviceState::Unavailable(format!(
                    "the messages kept on this PC cannot be read ({e})"
                )))));
            }
        }
    }
    loop {
        out.send(ChatEvent::Status(Status::Connecting));
        let from = Some(saved.load(Ordering::SeqCst)).filter(|p| *p >= 0 && out.dm.is_some());
        let (client, mut ev) = start(cfg.clone(), account.clone(), from);
        out.dm(DmInput::Client(client.clone()));
        let ended = loop {
            tokio::select! {
                e = ev.recv() => match e {
                    Some(Event::Connected { user, pts, realm }) => {
                        tracing::info!(target: "chat", xuid = %format!("{:#x}", user.id), "chat.signed_in");
                        out.dm(DmInput::SignedIn { me: user.id, realm, pts });
                        out.send(ChatEvent::Status(Status::Online { xuid: user.id, gamertag: user.gamertag }))
                    }
                    Some(Event::Update(u)) => update(&client, &out, u),
                    Some(Event::Applied { pts }) => out.dm(DmInput::Applied(pts)),
                    Some(Event::Resync { pts }) => {
                        out.dm(DmInput::Resync(pts));
                        spawn_cmd(&client, &out, Cmd::RefreshFriends)
                    }
                    Some(Event::Disconnected { why, retry_in }) => {
                        tracing::info!(target: "chat", why = %why, retry_in_s = retry_in.as_secs(), "chat.disconnected");
                        out.send(ChatEvent::Status(Status::Reconnecting { why, retry_in }))
                    }
                    Some(Event::SignedOut { reason }) => break Some(Status::SignedOut { reason }),
                    Some(Event::Refused { error }) => break Some(Status::Refused { why: refusal(&error) }),
                    None => break Some(Status::Refused { why: "the chat session ended".into() }),
                },
                c = cmds.recv() => match c {
                    Some(Cmd::Reconnect) => {}
                    Some(c) if c.dm().is_some() => out.dm_cmd(c.dm().expect("checked")),
                    Some(c) => spawn_cmd(&client, &out, c),
                    None => {
                        client.stop();
                        break None;
                    }
                },
            }
        };
        client.stop();
        let Some(status) = ended else { return };
        tracing::info!(target: "chat", status = ?status, then = "waits for a sign-in by the player", "chat.ended");
        out.send(ChatEvent::Status(status));
        loop {
            match cmds.recv().await {
                Some(Cmd::Reconnect) => break,
                // the DM history on this PC opens without a session
                Some(c) if c.dm().is_some() => out.dm_cmd(c.dm().expect("checked")),
                Some(_) => out.send(ChatEvent::Error("not signed in to the chat".into())),
                None => return,
            }
        }
    }
}

fn refusal(e: &Error) -> String {
    match e {
        Error::Rpc { message, .. } if message == "ACCOUNT_UNKNOWN" => "this account is not known on the chat server".into(),
        Error::Rpc { message, .. } if message == "ACCOUNT_BANNED" => "this account is banned".into(),
        Error::Rpc { message, .. } if message == "SIGNATURE_INVALID" => "the chat server did not accept this PC's account key".into(),
        other => other.to_string(),
    }
}

fn update(client: &Client, out: &Out, u: enums::Update) {
    match u {
        enums::Update::UserPresence(p) => out.send(ChatEvent::Presence {
            user: p.user_id,
            presence: p.presence,
        }),
        enums::Update::ClubMessage(m) => {
            let enums::ClubMessage::Message(m) = m.message;
            out.send(ChatEvent::ClubMessage(m));
        }
        enums::Update::Friends => spawn_cmd(client, out, Cmd::RefreshFriends),
        enums::Update::Notice(n) => out.send(ChatEvent::Notice(n.text)),
        enums::Update::LoggedOut(_) => {}
        // end-to-end DMs: the DM task, in order
        u @ (enums::Update::Encryption(_) | enums::Update::NewEncryptedMessage(_) | enums::Update::ChatDevice(_)) => out.dm(DmInput::Update(u)),
    }
}

const CALL_WAIT: Duration = Duration::from_secs(20);

fn spawn_cmd(client: &Client, out: &Out, c: Cmd) {
    let (client, out) = (client.clone(), out.clone());
    tokio::spawn(async move {
        if let Err(why) = run_cmd(&client, &out, c).await {
            out.send(ChatEvent::Error(why));
        }
    });
}

async fn call<R: fh2mp_mtproto::tl::RemoteCall>(client: &Client, req: &R) -> Result<R::Return, String> {
    match timeout(CALL_WAIT, client.invoke(req)).await {
        Ok(Ok(r)) => Ok(r),
        Ok(Err(Error::Rpc { message, .. })) => Err(friendly(&message)),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err(format!("no answer in {} s", CALL_WAIT.as_secs())),
    }
}

/// The server's error names in plain words.
pub fn friendly(code: &str) -> String {
    match code {
        "PLAYER_NOT_FOUND" => "No player has that gamertag or ID.",
        "SELF_REQUEST" => "That is your own account.",
        "ALREADY_FRIENDS" => "You are already friends.",
        "REQUEST_LIMIT" => "Cancel an outgoing request before sending another.",
        "REQUEST_GONE" => "This friend request is no longer available.",
        "CHAT_UNAVAILABLE" => "Club chat needs club membership.",
        "BAD_MESSAGE" => "Messages must contain 1–2000 characters.",
        "FLOOD_WAIT_60" => "Too many requests, wait a minute.",
        "USER_NOT_FRIEND" => "Messages are for friends.",
        "DEVICE_CHANGED" => "Your friend's PC changed; try again.",
        "DEVICE_NOT_REGISTERED" => "This PC is not set up for messages yet.",
        "MESSAGE_TOO_LONG" => "That message is too long.",
        "FRANKING_MISMATCH" => "The report did not match the message.",
        "ENCRYPTION_ID_INVALID" | "ENCRYPTION_DECLINED" => "That conversation was closed; send it again.",
        other => return format!("the chat server said {other}"),
    }
    .into()
}

async fn run_cmd(client: &Client, out: &Out, c: Cmd) -> Result<(), String> {
    match c {
        Cmd::RefreshFriends => {
            let enums::friends::List::List(l) = call(client, &functions::friends::Get {}).await?;
            let tags = l
                .friends
                .iter()
                .chain(&l.incoming)
                .chain(&l.outgoing)
                .map(|enums::Contact::Contact(c)| {
                    let u = user(c);
                    (u.id, u.gamertag.clone())
                })
                .collect();
            out.dm(DmInput::Friends(tags));
            out.send(ChatEvent::Friends(l));
        }
        Cmd::AddFriend(query) => {
            call(client, &functions::friends::Add { query }).await?;
            out.send(ChatEvent::Notice("Friend request sent.".into()));
        }
        Cmd::Respond { user, accept } => {
            if accept {
                call(client, &functions::friends::Accept { user_id: user }).await?;
            } else {
                call(client, &functions::friends::Decline { user_id: user }).await?;
            }
        }
        Cmd::RemoveFriend(user) => {
            call(client, &functions::friends::Remove { user_id: user }).await?;
        }
        Cmd::LoadClub { club, after } => {
            let enums::clubs::History::History(h) = call(
                client,
                &functions::clubs::GetHistory {
                    club_id: club,
                    after_id: after,
                    limit: 100,
                },
            )
            .await?;
            let messages = h.messages.into_iter().map(|enums::ClubMessage::Message(m)| m).collect();
            out.send(ChatEvent::ClubPage {
                club,
                messages,
                read_max_id: h.read_max_id,
                fresh: after == 0,
            });
        }
        Cmd::SendClub { club, random_id, text } => match call(
            client,
            &functions::clubs::SendMessage {
                club_id: club,
                random_id,
                text: text.clone(),
            },
        )
        .await
        {
            Ok(enums::ClubMessage::Message(m)) => out.send(ChatEvent::ClubMessage(m)),
            Err(why) => out.send(ChatEvent::SendFailed { text, why }),
        },
        Cmd::ReadClub { club, max_id } => {
            call(client, &functions::clubs::ReadHistory { club_id: club, max_id }).await?;
            // the read mark here as well, so the club's unread count drops at once (not only with the next history page)
            out.send(ChatEvent::ClubPage {
                club,
                messages: vec![],
                read_max_id: max_id,
                fresh: false,
            });
        }
        Cmd::Gamerpic(user) => {
            let enums::users::Gamerpic::Gamerpic(g) = call(client, &functions::users::GetGamerpic { user_id: user }).await?;
            out.send(ChatEvent::Gamerpic {
                user,
                version: g.version,
                png: g.png,
            });
        }
        // the session loop hands these to the DM task
        Cmd::Reconnect | Cmd::OpenDm(_) | Cmd::SendDm { .. } | Cmd::ReadDm { .. } | Cmd::ReportDm { .. } | Cmd::ListDms => {}
    }
    Ok(())
}

pub fn user(c: &types::Contact) -> &types::User {
    let enums::User::User(u) = &c.user;
    u
}

pub fn sender(m: &types::ClubMessage) -> &types::User {
    let enums::User::User(u) = &m.sender;
    u
}

fn club_of(c: &types::Contact) -> Option<&types::Club> {
    c.club.as_ref().map(|enums::Club::Club(cl)| cl)
}

/// Playing first, then online, then offline.
pub fn presence_rank(p: &enums::Presence) -> u8 {
    match p {
        enums::Presence::Playing(_) => 0,
        enums::Presence::Online => 1,
        enums::Presence::Offline => 2,
    }
}

/// A fresh id for a post (the server drops a repeated one).
pub fn random_id() -> i64 {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).expect("the system's random source");
    i64::from_le_bytes(b)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Club {
    pub id: i64,
    pub tag: String,
    pub name: String,
    pub members: i32,
    pub messages: Vec<types::ClubMessage>,
    pub loaded: bool,
    pub read_max: i64,
}

/// One DM conversation, as the screens show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dm {
    pub user: i64,
    /// The friend's gamertag (from the friend list, else as this PC last knew it).
    pub gamertag: String,
    /// The secret chat under it.
    pub link: DmLink,
    /// Once opened (`Cmd::OpenDm`): its newest messages, oldest first, with new ones added as they come.
    pub messages: Vec<DmMessage>,
    pub loaded: bool,
    pub last: Option<DmMessage>,
    /// Messages from the friend not read yet.
    pub unread: i64,
}

/// The chat as the screens show it.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub status: Status,
    pub me: Option<types::Contact>,
    /// Sorted: playing, online, offline, then by gamertag.
    pub friends: Vec<types::Contact>,
    pub incoming: Vec<types::Contact>,
    pub outgoing: Vec<types::Contact>,
    pub club: Option<Club>,
    /// Whether this PC can send and receive DMs.
    pub dm_device: DeviceState,
    /// The DM conversations, the most recent first.
    pub dms: Vec<Dm>,
}

impl Default for State {
    fn default() -> Self {
        State {
            status: Status::Connecting,
            me: None,
            friends: vec![],
            incoming: vec![],
            outgoing: vec![],
            club: None,
            dm_device: DeviceState::Unknown,
            dms: vec![],
        }
    }
}

impl State {
    pub fn my_xuid(&self) -> i64 {
        match &self.status {
            Status::Online { xuid, .. } => *xuid,
            _ => self.me.as_ref().map(|m| user(m).id).unwrap_or(0),
        }
    }

    pub fn friends_online(&self) -> usize {
        self.friends.iter().filter(|f| !matches!(f.presence, enums::Presence::Offline)).count()
    }

    /// The DM conversation with `user`, when there is one.
    pub fn dm(&self, user: i64) -> Option<&Dm> {
        self.dms.iter().find(|d| d.user == user)
    }

    /// DMs from friends not read yet, over every conversation.
    pub fn dm_unread(&self) -> i64 {
        self.dms.iter().map(|d| d.unread).sum()
    }

    fn gamertag(&self, x: i64) -> Option<String> {
        self.friends
            .iter()
            .chain(&self.incoming)
            .chain(&self.outgoing)
            .map(user)
            .find(|u| u.id == x)
            .map(|u| u.gamertag.clone())
    }

    fn dm_entry(&mut self, x: i64) -> &mut Dm {
        if let Some(i) = self.dms.iter().position(|d| d.user == x) {
            return &mut self.dms[i];
        }
        let gamertag = self.gamertag(x).unwrap_or_default();
        self.dms.push(Dm {
            user: x,
            gamertag,
            ..Dm::default()
        });
        self.dms.last_mut().expect("just pushed")
    }

    fn apply_dm(&mut self, ev: DmEvent) -> Option<Shown> {
        match ev {
            DmEvent::Device(d) => {
                self.dm_device = d;
                None
            }
            DmEvent::List(list) => {
                let mut old = std::mem::take(&mut self.dms);
                for s in list {
                    let mut d = match old.iter().position(|d| d.user == s.user) {
                        Some(i) => old.remove(i),
                        None => Dm {
                            user: s.user,
                            ..Dm::default()
                        },
                    };
                    d.gamertag = self.gamertag(s.user).unwrap_or(s.gamertag);
                    d.last = Some(s.last);
                    d.unread = s.unread;
                    self.dms.push(d);
                }
                // conversations opened without a message yet stay, after the others
                self.dms.extend(old);
                None
            }
            DmEvent::History { user: x, messages } => {
                let d = self.dm_entry(x);
                d.unread = messages.iter().filter(|m| !m.outgoing && m.state == MsgState::Unread).count() as i64;
                d.last = messages.last().cloned().or(d.last.take());
                d.messages = messages;
                d.loaded = true;
                None
            }
            DmEvent::Message { user: x, message, fresh } => {
                let d = self.dm_entry(x);
                if d.loaded {
                    match d.messages.iter_mut().find(|m| m.id == message.id) {
                        Some(m) => *m = message.clone(),
                        None => {
                            d.messages.push(message.clone());
                            d.messages.sort_by_key(|m| m.id);
                        }
                    }
                    d.unread = d.messages.iter().filter(|m| !m.outgoing && m.state == MsgState::Unread).count() as i64;
                } else if fresh {
                    d.unread += 1;
                }
                let newest = d.last.as_ref().is_none_or(|l| message.id >= l.id);
                if newest {
                    d.last = Some(message);
                    // the conversation moves to the top of the list
                    if let Some(i) = self.dms.iter().position(|d| d.user == x) {
                        let d = self.dms.remove(i);
                        self.dms.insert(0, d);
                    }
                }
                fresh.then_some(Shown::DmPost { user: x })
            }
            DmEvent::Link { user: x, link } => {
                self.dm_entry(x).link = link;
                None
            }
            DmEvent::NewPc { user: x } => {
                let gamertag = self.gamertag(x).or_else(|| self.dm(x).map(|d| d.gamertag.clone())).unwrap_or_default();
                Some(Shown::NewPc { user: x, gamertag })
            }
            DmEvent::NotSent {
                user: x,
                random_id,
                text,
                why,
            } => Some(Shown::DmNotSent {
                user: x,
                random_id,
                text,
                why,
            }),
            DmEvent::Reported { user: x, id } => Some(Shown::DmReported { user: x, id }),
            DmEvent::Error(e) => Some(Shown::Error(e)),
        }
    }

    /// Club messages from others after the last one read.
    pub fn unread(&self) -> usize {
        let me = self.my_xuid();
        self.club
            .as_ref()
            .map_or(0, |c| c.messages.iter().filter(|m| m.id > c.read_max && sender(m).id != me).count())
    }

    /// Applies one report of the session; `cmds` gets what it asks for next (the friends after a sign-in, a new club's history).
    pub fn apply(&mut self, ev: ChatEvent, cmds: &mut Vec<Cmd>) -> Option<Shown> {
        match ev {
            ChatEvent::Status(s) => {
                if let Status::Online { .. } = s {
                    cmds.push(Cmd::RefreshFriends);
                    if let Some(c) = &self.club {
                        let after = if c.loaded { c.messages.last().map(|m| m.id).unwrap_or(0) } else { 0 };
                        cmds.push(Cmd::LoadClub { club: c.id, after });
                    }
                }
                self.status = s;
                None
            }
            ChatEvent::Friends(l) => {
                self.friends_list(l, cmds);
                None
            }
            ChatEvent::Presence { user: x, presence } => {
                for f in self.friends.iter_mut().filter(|f| user(f).id == x) {
                    f.presence = presence.clone();
                }
                self.sort_friends();
                None
            }
            ChatEvent::ClubPage {
                club,
                messages,
                read_max_id,
                fresh,
            } => {
                if let Some(c) = self.club.as_mut().filter(|c| c.id == club) {
                    if fresh {
                        c.messages = messages;
                    } else {
                        let last = c.messages.last().map(|m| m.id).unwrap_or(0);
                        c.messages.extend(messages.into_iter().filter(|m| m.id > last));
                    }
                    c.loaded = true;
                    c.read_max = c.read_max.max(read_max_id);
                }
                None
            }
            ChatEvent::ClubMessage(m) => {
                let mine = sender(&m).id == self.my_xuid();
                let club = m.club_id;
                let c = self.club.as_mut().filter(|c| c.id == club)?;
                if c.messages.iter().any(|x| x.id == m.id) {
                    return None;
                }
                c.messages.push(m);
                c.messages.sort_by_key(|x| x.id);
                (!mine).then_some(Shown::ClubPost { club })
            }
            ChatEvent::SendFailed { text, why } => Some(Shown::NotSent { text, why }),
            ChatEvent::Gamerpic { user, version, png } => Some(Shown::Gamerpic { user, version, png }),
            ChatEvent::Notice(t) => Some(Shown::Notice(t)),
            ChatEvent::Error(t) => Some(Shown::Error(t)),
            ChatEvent::Dm(e) => self.apply_dm(e),
        }
    }

    fn friends_list(&mut self, l: types::friends::List, cmds: &mut Vec<Cmd>) {
        let enums::Contact::Contact(me) = l.me;
        let unwrap = |v: Vec<enums::Contact>| v.into_iter().map(|enums::Contact::Contact(c)| c).collect::<Vec<_>>();
        self.friends = unwrap(l.friends);
        self.incoming = unwrap(l.incoming);
        self.outgoing = unwrap(l.outgoing);
        match club_of(&me) {
            Some(cl) if self.club.as_ref().is_some_and(|c| c.id == cl.id) => {
                let c = self.club.as_mut().unwrap();
                c.members = cl.members;
                c.name = cl.name.clone();
            }
            Some(cl) => {
                self.club = Some(Club {
                    id: cl.id,
                    tag: cl.tag.clone(),
                    name: cl.name.clone(),
                    members: cl.members,
                    messages: vec![],
                    loaded: false,
                    read_max: 0,
                });
                cmds.push(Cmd::LoadClub { club: cl.id, after: 0 });
            }
            None => self.club = None,
        }
        self.me = Some(me);
        self.sort_friends();
        for i in 0..self.dms.len() {
            if let Some(t) = self.gamertag(self.dms[i].user) {
                self.dms[i].gamertag = t;
            }
        }
    }

    fn sort_friends(&mut self) {
        self.friends.sort_by(|a, b| {
            presence_rank(&a.presence)
                .cmp(&presence_rank(&b.presence))
                .then(user(a).gamertag.to_lowercase().cmp(&user(b).gamertag.to_lowercase()))
        });
    }
}

/// Why there is no chat session.
#[derive(Debug, Clone, PartialEq)]
pub enum Blocked {
    NoAccount,
    NoServer(String),
}

/// The running chat: its runtime, the command channel and the state.
pub struct Service {
    rt: Option<tokio::runtime::Runtime>,
    cmd: mpsc::UnboundedSender<Cmd>,
    rx: stdmpsc::Receiver<ChatEvent>,
    pub state: State,
}

impl Service {
    /// Signs in with this PC's account key on the channel's chat realm (`FH2MP_CHAT_ADDR` / `FH2MP_CHAT_KEY` for a local server).
    pub fn start(dev: bool, wake: Wake) -> Result<Service, Blocked> {
        let key = match crate::keystore::load(dev) {
            Ok(Some((k, _))) => k,
            Ok(None) => return Err(Blocked::NoAccount),
            Err(e) => return Err(Blocked::NoServer(format!("the account key on this PC cannot be read ({e})"))),
        };
        let realm = crate::realm::pick(dev).map_err(Blocked::NoServer)?;
        tracing::info!(target: "chat", realm = realm.name, addr = %realm.addr, "chat.starting");
        let mut cfg = Config::new(realm.addr.clone(), realm.key.clone());
        cfg.app_version = format!("encore-launcher {}", crate::version());
        let config = crate::paths::config_dir(dev);
        let _ = std::fs::create_dir_all(&config);
        // the DMs' device key and history key rest beside the account key (keyring, else <config>/chat/*.key)
        let dm = DmSetup::open(
            &config,
            &SecretPlace::chat(ChatSecret::Device, dev),
            &SecretPlace::chat(ChatSecret::Store, dev),
            &key,
        );
        let account = Account {
            key,
            device_id: crate::realm::device_id(&config),
        };
        let off = dm.as_ref().err().cloned();
        if let Some(e) = &off {
            tracing::warn!(target: "chat", error = %e, "chat.dm_unavailable");
        }
        let mut s = Service::with_dm(cfg, account, dm.ok(), wake);
        if let Some(e) = off {
            s.state.dm_device = DeviceState::Unavailable(format!("messages cannot be kept on this PC ({e})"));
        }
        Ok(s)
    }

    /// The session without DMs.
    pub fn with(cfg: Config, account: Account, wake: Wake) -> Service {
        Service::with_dm(cfg, account, None, wake)
    }

    /// The session with this PC's DM parts (`DmSetup::open`), when given.
    pub fn with_dm(cfg: Config, account: Account, dm: Option<DmSetup>, wake: Wake) -> Service {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("chat")
            .enable_all()
            .build()
            .expect("tokio runtime");
        let (cmd, cmds) = mpsc::unbounded_channel();
        let (tx, rx) = stdmpsc::channel();
        rt.spawn(run_with(cfg, account, dm, cmds, tx, wake));
        Service {
            rt: Some(rt),
            cmd,
            rx,
            state: State::default(),
        }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.cmd.send(c);
    }

    /// Applies what the session reported since the last call. -> what to show once.
    pub fn pump(&mut self) -> Vec<Shown> {
        let mut shown = Vec::new();
        let mut cmds = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            shown.extend(self.state.apply(ev, &mut cmds));
        }
        for c in cmds {
            self.send(c);
        }
        shown
    }

    /// Waits up to `limit` for the session's next report and applies it with whatever else came. -> what to show once.
    pub fn pump_wait(&mut self, limit: Duration) -> Vec<Shown> {
        let mut cmds = Vec::new();
        let mut shown = Vec::new();
        if let Ok(ev) = self.rx.recv_timeout(limit) {
            shown.extend(self.state.apply(ev, &mut cmds));
        }
        for c in cmds {
            self.send(c);
        }
        shown.extend(self.pump());
        shown
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // ends the session loop (the command channel closes), then the runtime
        let (tx, _) = mpsc::unbounded_channel();
        drop(std::mem::replace(&mut self.cmd, tx));
        if let Some(rt) = self.rt.take() {
            rt.shutdown_timeout(Duration::from_secs(2));
        }
    }
}

#[cfg(test)]
mod tests {
    //! The service against the Go test server's demo mode (FH2MP native/cmd/fh2mp-mt-testserver -demo): sign-in, friends and the club
    //! loaded by the state on its own, a post, a pushed post, a presence change and a refusal. Skipped without Go and without
    //! FH2MP_MT_TESTSERVER, unless ENCORE_REQUIRE_INTEROP is set.
    use super::*;
    #[cfg(feature = "interop")]
    use std::io::{BufRead, BufReader, Write};
    #[cfg(feature = "interop")]
    use std::process::{Command, Stdio};

    /// A club read reported back (an empty page carrying the read mark) clears the club's unread count at once and keeps its messages.
    #[test]
    fn a_club_read_clears_its_unread_count_at_once() {
        let post = |id: i64, from: i64| types::ClubMessage {
            id,
            club_id: 5,
            sender: enums::User::User(types::User {
                id: from,
                gamertag: "x".into(),
            }),
            text: "t".into(),
            date: 1,
        };
        let mut st = State {
            status: Status::Online {
                xuid: 1,
                gamertag: "Me".into(),
            },
            club: Some(Club {
                id: 5,
                tag: "FOX".into(),
                name: "Foxes".into(),
                members: 2,
                messages: vec![post(10, 2), post(11, 2)],
                loaded: true,
                read_max: 9,
            }),
            ..State::default()
        };
        assert_eq!(st.unread(), 2);
        let page = ChatEvent::ClubPage {
            club: 5,
            messages: vec![],
            read_max_id: 11,
            fresh: false,
        };
        assert!(st.apply(page, &mut vec![]).is_none());
        assert_eq!((st.unread(), st.club.as_ref().unwrap().messages.len()), (0, 2));
    }

    /// The test server binary, built once per test run (two tests share it).
    #[cfg(feature = "interop")]
    fn server() -> Option<std::path::PathBuf> {
        static BUILT: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        BUILT
            .get_or_init(|| {
                if let Ok(p) = std::env::var("FH2MP_MT_TESTSERVER") {
                    return Some(p.into());
                }
                let src = std::env::var_os("FH2MP_SRC")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../FH2MP"));
                let out = std::env::temp_dir().join(format!("encore-mt-demo-{}{}", std::process::id(), std::env::consts::EXE_SUFFIX));
                let ok = Command::new("go")
                    .args(["build", "-o"])
                    .arg(&out)
                    .arg("./cmd/fh2mp-mt-testserver")
                    .current_dir(src.join("native"))
                    .status()
                    .ok()?
                    .success();
                ok.then_some(out)
            })
            .clone()
    }

    #[cfg(feature = "interop")]
    fn until(s: &mut Service, what: &str, mut f: impl FnMut(&State, &[Shown]) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < end {
            let shown = s.pump_wait(Duration::from_millis(200));
            if f(&s.state, &shown) {
                return;
            }
        }
        panic!("no {what} in 20 s: {:?}", s.state.status);
    }

    #[cfg(feature = "interop")]
    #[test]
    fn the_service_against_the_demo_server() {
        let Some(bin) = server() else {
            assert!(
                std::env::var_os("ENCORE_REQUIRE_INTEROP").is_none(),
                "no MT test server: set FH2MP_MT_TESTSERVER or FH2MP_SRC"
            );
            eprintln!("skipped: no Go toolchain and no FH2MP_MT_TESTSERVER");
            return;
        };
        let pem = std::env::temp_dir().join(format!("encore-mt-demo-{}.pem", std::process::id()));
        let mut child = Command::new(bin)
            .arg("-demo")
            .arg("-pubout")
            .arg(&pem)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let addr = lines.next().unwrap().unwrap().strip_prefix("listening ").unwrap().to_string();
        let _ = lines.next();
        let key = fh2mp_mtproto::ServerKey::from_pem(&std::fs::read_to_string(&pem).unwrap()).unwrap();
        let account = Account {
            key: ed25519_dalek::SigningKey::from_bytes(&[7; 32]),
            device_id: 9,
        };
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let w = woken.clone();
        let mut s = Service::with(
            Config::new(addr, key),
            account,
            Arc::new(move || {
                w.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }),
        );

        until(&mut s, "sign-in, friends and the club", |st, _| {
            matches!(st.status, Status::Online { .. }) && st.friends.len() == 3 && st.club.as_ref().is_some_and(|c| c.loaded && c.messages.len() == 3)
        });
        assert!(woken.load(std::sync::atomic::Ordering::Relaxed) > 0);
        // the dash's screens see it as the community's lists (mtbridge.rs): three friends, the club's conversation first with its posts
        let shown = crate::mtbridge::overlay(&crate::community::Snapshot::default(), &s.state);
        assert_eq!(shown.friends.len(), 3);
        assert_eq!(shown.chats.first().map(|c| c.id.as_str()), Some(crate::mtbridge::CLUB_CHAT));
        assert_eq!(crate::mtbridge::club_messages(&s.state).map(|m| m.len()), Some(3));
        let ranks: Vec<u8> = s.state.friends.iter().map(|f| presence_rank(&f.presence)).collect();
        assert!(ranks.windows(2).all(|w| w[0] <= w[1]), "friends sorted by presence: {ranks:?}");
        let club = s.state.club.as_ref().unwrap().id;
        s.send(Cmd::SendClub {
            club,
            random_id: random_id(),
            text: "hello from encore".into(),
        });
        until(&mut s, "own post", |st, shown| {
            st.club.as_ref().is_some_and(|c| c.messages.iter().any(|m| m.text == "hello from encore")) && !shown.contains(&Shown::ClubPost { club })
        });
        writeln!(stdin, "say Pixelwolf21378 ready when you are").unwrap();
        until(&mut s, "pushed post", |_, shown| shown.contains(&Shown::ClubPost { club }));
        writeln!(stdin, "presence DebugFox roadtrip").unwrap();
        until(&mut s, "presence change", |st, _| {
            st.friends
                .iter()
                .any(|f| matches!(&f.presence, enums::Presence::Playing(p) if p.lobby_kind == "roadtrip"))
        });
        assert_eq!(presence_rank(&s.state.friends[0].presence), 0, "the player on a Road Trip comes first");
        s.send(Cmd::AddFriend("nobody".into()));
        until(&mut s, "add refusal", |_, shown| {
            shown.iter().any(|x| matches!(x, Shown::Error(e) if e.contains("No player")))
        });
        drop(s);
        child.kill().ok();
        child.wait().ok();
        std::fs::remove_file(&pem).ok();
    }

    /// One demo server for a test, its stdout read on a thread of its own (so a command's answer never blocks it) and its log in a file.
    #[cfg(feature = "interop")]
    struct Demo {
        child: std::process::Child,
        stdin: std::process::ChildStdin,
        lines: stdmpsc::Receiver<String>,
        addr: String,
        key: fh2mp_mtproto::ServerKey,
        pem: std::path::PathBuf,
        log: std::path::PathBuf,
    }

    #[cfg(feature = "interop")]
    impl Demo {
        fn start(bin: &std::path::Path, name: &str) -> Demo {
            let base = std::env::temp_dir().join(format!("encore-mt-{name}-{}", std::process::id()));
            let (pem, log) = (base.with_extension("pem"), base.with_extension("log"));
            let mut child = Command::new(bin)
                .arg("-demo")
                .arg("-pubout")
                .arg(&pem)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(std::fs::File::create(&log).unwrap())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take().unwrap();
            let out = child.stdout.take().unwrap();
            let (tx, lines) = stdmpsc::channel();
            std::thread::spawn(move || {
                for l in BufReader::new(out).lines() {
                    let Ok(l) = l else { break };
                    if tx.send(l).is_err() {
                        break;
                    }
                }
            });
            let first = lines.recv_timeout(Duration::from_secs(20)).expect("the demo server starts");
            let addr = first.strip_prefix("listening ").expect("listening <addr>").to_string();
            let _ = lines.recv_timeout(Duration::from_secs(20));
            let key = fh2mp_mtproto::ServerKey::from_pem(&std::fs::read_to_string(&pem).unwrap()).unwrap();
            Demo {
                child,
                stdin,
                lines,
                addr,
                key,
                pem,
                log,
            }
        }

        /// A stdin command. -> its answer line.
        fn cmd(&mut self, line: &str) -> String {
            writeln!(self.stdin, "{line}").unwrap();
            self.lines.recv_timeout(Duration::from_secs(20)).expect("the demo answers")
        }

        /// A session with DMs on this server, its DM parts in `home` with file-only keys (no keyring entry, no player folder).
        fn dm_service(&self, home: &std::path::Path, seed: u8, device_id: i64) -> Service {
            let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]);
            let chat = home.join("chat");
            let setup = DmSetup::open(
                home,
                &SecretPlace::file_only(chat.join("device.key")),
                &SecretPlace::file_only(chat.join("store.key")),
                &key,
            )
            .unwrap();
            Service::with_dm(
                Config::new(self.addr.clone(), self.key.clone()),
                Account { key, device_id },
                Some(setup),
                Arc::new(|| {}),
            )
        }
    }

    #[cfg(feature = "interop")]
    impl Drop for Demo {
        fn drop(&mut self) {
            self.child.kill().ok();
            self.child.wait().ok();
            std::fs::remove_file(&self.pem).ok();
        }
    }

    #[cfg(feature = "interop")]
    const FOX: i64 = 0x9000000000d03;

    #[cfg(feature = "interop")]
    fn texts(st: &State, user: i64) -> Vec<(bool, String, MsgState)> {
        st.dm(user)
            .map(|d| d.messages.iter().map(|m| (m.outgoing, m.text.clone(), m.state)).collect())
            .unwrap_or_default()
    }

    #[cfg(feature = "interop")]
    fn has(st: &State, user: i64, outgoing: bool, text: &str) -> bool {
        texts(st, user).iter().any(|(o, t, _)| *o == outgoing && t == text)
    }

    /// Signed in with the friends listed and the chat device answered for; false when this test server has no end-to-end DMs.
    #[cfg(feature = "interop")]
    fn signed_in_with_dms(s: &mut Service) -> bool {
        until(s, "sign-in with a chat device", |st, _| {
            matches!(st.status, Status::Online { .. }) && st.friends.len() == 3 && st.dm_device != DeviceState::Unknown
        });
        s.state.dm_device == DeviceState::Registered
    }

    /// End-to-end DMs against the demo's DebugFox (FH2MP native/cmd/fh2mp-mt-testserver peer.go: a friend with a chat device that
    /// accepts every secret chat, answers each sealed text with "echo: <text>" and starts a chat itself on `dm DebugFox <text>`): a chat
    /// DebugFox starts is accepted by this PC and its text arrives; the answer's echo comes back on it; a report of the echo passes the
    /// server's franking check; a second account requests a chat itself and gets its echo; the texts are sealed on disk; after a restart the
    /// conversation, its chat and numbers are still there. Skipped without the test server, or with one that has no DMs (FH2MP before the
    /// P3 server half), unless ENCORE_REQUIRE_INTEROP is set.
    #[cfg(feature = "interop")]
    #[test]
    fn dms_against_the_demo_peer() {
        let require = std::env::var_os("ENCORE_REQUIRE_INTEROP").is_some();
        let Some(bin) = server() else {
            assert!(!require, "no MT test server: set FH2MP_MT_TESTSERVER or FH2MP_SRC");
            eprintln!("skipped: no Go toolchain and no FH2MP_MT_TESTSERVER");
            return;
        };
        let mut demo = Demo::start(&bin, "dm");
        let homes = std::env::temp_dir().join(format!("encore-dm-interop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&homes);
        let (home1, home2) = (homes.join("one"), homes.join("two"));
        let mut s = demo.dm_service(&home1, 8, 0x5151);
        if !signed_in_with_dms(&mut s) {
            assert!(
                !require,
                "the test server has no end-to-end DMs: {:?} (log {})",
                s.state.dm_device,
                demo.log.display()
            );
            eprintln!("skipped: this test server has no end-to-end DMs ({:?})", s.state.dm_device);
            return;
        }
        assert!(s.state.friends.iter().any(|f| user(f).id == FOX), "DebugFox is a friend");

        // DebugFox starts a chat: this PC accepts it by itself and its text arrives
        let said = demo.cmd("dm DebugFox are you there?");
        let mut posted = false;
        until(&mut s, "DebugFox's chat and text", |st, shown| {
            posted |= shown.contains(&Shown::DmPost { user: FOX });
            posted
                && st
                    .dm(FOX)
                    .and_then(|d| d.last.as_ref())
                    .is_some_and(|m| !m.outgoing && m.text == "are you there?")
        });
        assert_eq!(s.state.dm(FOX).map(|d| d.link.clone()), Some(DmLink::Ready), "{said}");
        assert_eq!(s.state.dm(FOX).map(|d| d.gamertag.as_str()), Some("DebugFox"));
        s.send(Cmd::OpenDm(FOX));
        until(&mut s, "the conversation", |st, _| {
            st.dm(FOX).is_some_and(|d| d.loaded) && has(st, FOX, false, "are you there?")
        });

        // an answer on the chat DebugFox started: sealed out, its echo sealed back
        let rid = random_id();
        s.send(Cmd::SendDm {
            user: FOX,
            random_id: rid,
            text: "hello from encore".into(),
        });
        until(&mut s, "the echo", |st, _| {
            has(st, FOX, false, "echo: hello from encore")
                && texts(st, FOX)
                    .iter()
                    .any(|(o, t, state)| *o && t == "hello from encore" && *state != MsgState::Sending)
        });
        let mine = s.state.dm(FOX).unwrap().messages.iter().find(|m| m.outgoing).unwrap().clone();
        assert_eq!((mine.random_id, mine.state == MsgState::Failed), (rid, false));
        let echo = s
            .state
            .dm(FOX)
            .unwrap()
            .messages
            .iter()
            .find(|m| m.text == "echo: hello from encore")
            .unwrap()
            .id;
        s.send(Cmd::ReadDm { user: FOX, max_id: echo });
        until(&mut s, "read", |st, _| st.dm(FOX).is_some_and(|d| d.unread == 0));
        // the echo reported: the server checks the franking key against DebugFox's commitment
        s.send(Cmd::ReportDm {
            user: FOX,
            id: echo,
            reason: "interop test".into(),
        });
        until(&mut s, "the report taken", |_, shown| {
            shown.contains(&Shown::DmReported { user: FOX, id: echo })
        });

        // a second account asks DebugFox for a chat itself (this side the admin) and gets its echo
        let mut s2 = demo.dm_service(&home2, 9, 0x5252);
        assert!(signed_in_with_dms(&mut s2));
        s2.send(Cmd::OpenDm(FOX));
        until(&mut s2, "a chat DebugFox accepted", |st, _| {
            st.dm(FOX).is_some_and(|d| d.link == DmLink::Ready)
        });
        s2.send(Cmd::SendDm {
            user: FOX,
            random_id: random_id(),
            text: "second account here".into(),
        });
        until(&mut s2, "the second echo", |st, _| has(st, FOX, false, "echo: second account here"));
        drop(s2);

        // on disk the texts are sealed; with the store key they open again, in order
        drop(s);
        let chat = home1.join("chat");
        for e in std::fs::read_dir(&chat).unwrap() {
            let p = e.unwrap().path();
            let raw = std::fs::read(&p).unwrap();
            for plain in [&b"are you there?"[..], b"hello from encore", b"echo: "] {
                assert!(
                    !raw.windows(plain.len()).any(|w| w == plain),
                    "{} holds {:?} readable",
                    p.display(),
                    String::from_utf8_lossy(plain)
                );
            }
        }
        let (key, _) = SecretPlace::file_only(chat.join("store.key")).load().unwrap().unwrap();
        let owner: String = ed25519_dalek::SigningKey::from_bytes(&[8; 32])
            .verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let store = crate::dmstore::Store::open(&chat.join("history.db"), &key, &owner).unwrap();
        let rows: Vec<String> = store.history(FOX, 10).unwrap().into_iter().map(|r| r.text).collect();
        assert_eq!(rows, vec!["are you there?", "hello from encore", "echo: hello from encore"]);
        assert!(store.pts().is_some(), "the update sequence is kept with the history");
        drop(store);

        // after a restart: the same device, the chat and its numbers, the history
        let mut s = demo.dm_service(&home1, 8, 0x5151);
        assert!(signed_in_with_dms(&mut s));
        s.send(Cmd::OpenDm(FOX));
        until(&mut s, "the kept conversation", |st, _| {
            st.dm(FOX).is_some_and(|d| d.loaded && d.messages.len() == 3 && d.link == DmLink::Ready)
        });
        s.send(Cmd::SendDm {
            user: FOX,
            random_id: random_id(),
            text: "after a restart".into(),
        });
        until(&mut s, "the echo after a restart", |st, _| has(st, FOX, false, "echo: after a restart"));
        let said = demo.cmd("dm DebugFox still here");
        until(&mut s, "DebugFox again on the same chat", |st, _| has(st, FOX, false, "still here"));
        assert_eq!(s.state.dms.iter().filter(|d| d.user == FOX).count(), 1, "{said}");
        drop(s);
        std::fs::remove_dir_all(&homes).ok();
    }
}

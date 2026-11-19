//! The chat service: the account's chat session (MTProto on the service's own schema, `fh2mp-mtproto`) on a tokio runtime of its own, and
//! the chat as the screens show it (`State`: friends with presence, requests, the club and its messages). No drawing here: the window sends
//! `Cmd`s, calls `Service::pump` when woken and draws `Service::state`; what the window shows once (toasts, pictures) comes back from
//! `pump` as `Shown`. Carried from FH2MP's chat core (client/crates/fh2mp-chat net.rs and the state half of app.rs).

use std::sync::Arc;
use std::sync::mpsc as stdmpsc;
use std::time::Duration;

use fh2mp_mtproto::tl::{enums, functions, types};
use fh2mp_mtproto::{Account, Client, Config, Error, Event, start};
use tokio::sync::mpsc;
use tokio::time::timeout;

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
}

#[derive(Clone)]
struct Out {
    tx: stdmpsc::Sender<ChatEvent>,
    wake: Wake,
}

impl Out {
    fn send(&self, u: ChatEvent) {
        let _ = self.tx.send(u);
        (self.wake)();
    }
}

/// Runs the session until the command channel ends. After a sign-out or a refusal it waits for `Cmd::Reconnect` (never by itself:
/// another PC may hold the session now).
pub async fn run(cfg: Config, account: Account, mut cmds: mpsc::UnboundedReceiver<Cmd>, tx: stdmpsc::Sender<ChatEvent>, wake: Wake) {
    let out = Out { tx, wake };
    loop {
        out.send(ChatEvent::Status(Status::Connecting));
        let (client, mut ev) = start(cfg.clone(), account.clone(), None);
        let ended = loop {
            tokio::select! {
                e = ev.recv() => match e {
                    Some(Event::Connected { user, .. }) => {
                        tracing::info!(target: "chat", xuid = %format!("{:#x}", user.id), "chat.signed_in");
                        out.send(ChatEvent::Status(Status::Online { xuid: user.id, gamertag: user.gamertag }))
                    }
                    Some(Event::Update(u)) => update(&client, &out, u),
                    Some(Event::Applied { .. }) => {}
                    Some(Event::Resync { .. }) => spawn_cmd(&client, &out, Cmd::RefreshFriends),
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
        // end-to-end direct messages (board item "MTProto chat P3"): not handled yet
        enums::Update::Encryption(_) | enums::Update::NewEncryptedMessage(_) | enums::Update::ChatDevice(_) => {}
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
        other => return format!("the chat server said {other}"),
    }
    .into()
}

async fn run_cmd(client: &Client, out: &Out, c: Cmd) -> Result<(), String> {
    match c {
        Cmd::RefreshFriends => {
            let enums::friends::List::List(l) = call(client, &functions::friends::Get {}).await?;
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
        }
        Cmd::Gamerpic(user) => {
            let enums::users::Gamerpic::Gamerpic(g) = call(client, &functions::users::GetGamerpic { user_id: user }).await?;
            out.send(ChatEvent::Gamerpic {
                user,
                version: g.version,
                png: g.png,
            });
        }
        Cmd::Reconnect => {}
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
        let account = Account {
            key,
            device_id: crate::realm::device_id(&{
                let c = crate::paths::config_dir(dev);
                let _ = std::fs::create_dir_all(&c);
                c
            }),
        };
        Ok(Service::with(cfg, account, wake))
    }

    pub fn with(cfg: Config, account: Account, wake: Wake) -> Service {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("chat")
            .enable_all()
            .build()
            .expect("tokio runtime");
        let (cmd, cmds) = mpsc::unbounded_channel();
        let (tx, rx) = stdmpsc::channel();
        rt.spawn(run(cfg, account, cmds, tx, wake));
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
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    fn server() -> Option<std::path::PathBuf> {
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
    }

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
}

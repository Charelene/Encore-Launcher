//! The chat link (board item "MTProto chat P6", chat link v2, encore_core::link_wire): Encore's loopback server for the in-game Guide's
//! Messages pages, so that end-to-end DMs reach the game while their keys stay in Encore. It listens on 127.0.0.1 (a port the OS picks)
//! with a fresh 32-byte secret for the life of the dash; FH2's Play writes both into the game's `fh2mp-chat.txt`
//! (encore_fh2::shim::write_chat_link).
//!
//! One Guide at a time: HELLO first and within 5 s, with the secret (compared in constant time), version 2 and the session's account (0, or
//! the account Encore is signed in as); anything else is refused (BYE 4). A new Guide replaces the old one (BYE 2 to the old). A welcomed
//! Guide gets WELCOME, the conversation list (CHATS) at once and on every change, its open conversation's messages (MESSAGES, the newest
//! that fit one frame) at once and on every change, the end of each post (SENT) and a NOTICE for what arrives.
//!
//! The community thread (socialnet.rs) is the source: the link hands it what the Guide asked (`GuideCmd`), routed there the dash's way, and
//! it feeds the link what changed (`Feed`); the link keeps what it last sent, so only changes go out. Nothing in the game ever holds a chat
//! key, and the logs carry chat ids, sizes and frame types, never text.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use encore_core::chat::{self, MsgState};
use encore_core::community::{Chat, Message};
use encore_core::link_wire::{self as wire, Discovery, Framed, Msg};
use encore_core::mtbridge;

/// HELLO comes within this long of the connection, or the connection closes (BYE 3).
pub const HELLO_WITHIN: Duration = Duration::from_secs(5);
/// A Guide that takes longer than this to take a frame is dropped.
const WRITE_WAIT: Duration = Duration::from_secs(5);

/// What the Guide asked, for the community thread.
#[derive(Clone, Debug, PartialEq)]
pub enum GuideCmd {
    /// A Guide was welcomed (a new one replaces the old: nothing of it is open).
    Hello,
    /// The Guide is gone.
    Gone,
    /// Its open conversation (a friend's xuid in decimal, or "club").
    Open(String),
    /// Its open conversation closed.
    Close,
    /// A post; `Feed::Sent` answers it by `request`.
    Send { request: u32, chat: String, text: String },
    /// Read up to `max_id`.
    Read { chat: String, max_id: i64 },
}

/// What the community thread tells the link.
#[derive(Clone, Debug, PartialEq)]
pub enum Feed {
    /// The account Encore is signed in as (0 unknown), whether DMs are end to end now, and the conversation list as the dash's Messages page
    /// has it.
    State { xuid: u64, e2e: bool, chats: Vec<wire::Chat> },
    /// A conversation's messages, oldest first: they go out while it is the Guide's open one.
    Messages(String, Vec<wire::Message>),
    /// The end of the Guide's post `request`: Ok, or the server's or the session's words.
    Sent(u32, Result<(), String>),
    /// Something arrived (`wire::NOTICE_*`): the conversation, the sender's gamertag, the text.
    Notice { kind: u8, chat: String, title: String, text: String },
}

/// The community thread's end of the link.
#[derive(Clone)]
pub struct Feeder(Sender<Input>);

impl Feeder {
    pub fn send(&self, f: Feed) {
        let _ = self.0.send(Input::Feed(f));
    }
}

/// The running link: where it listens and with which secret. Dropped, it says BYE 2 to the Guide and stops.
pub struct Link {
    addr: Discovery,
    tx: Sender<Input>,
    stop: Arc<AtomicBool>,
}

impl Link {
    /// The port and secret, for the game's discovery file.
    pub fn discovery(&self) -> Discovery {
        self.addr
    }

    pub fn feeder(&self) -> Feeder {
        Feeder(self.tx.clone())
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Input::Stop);
        // wakes the accept, which then sees the stop
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.addr.port)), Duration::from_millis(500));
    }
}

/// What the link's own thread takes, in order.
enum Input {
    /// A connection said HELLO; `stream` is where to write to it.
    Hello {
        conn: u64,
        hello: Hello,
        stream: TcpStream,
    },
    Frame(u64, Msg),
    /// A connection ended: by a protocol error (true), or closed.
    Ended(u64, bool),
    Feed(Feed),
    Stop,
}

struct Hello {
    version: u16,
    secret: [u8; 32],
    pid: u32,
    xuid: u64,
}

/// Starts listening; `on_guide` gets what the Guide asks, on the link's thread.
pub fn start(on_guide: impl Fn(GuideCmd) + Send + 'static) -> io::Result<Link> {
    start_with(on_guide, HELLO_WITHIN)
}

fn start_with(on_guide: impl Fn(GuideCmd) + Send + 'static, hello_within: Duration) -> io::Result<Link> {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
    let port = listener.local_addr()?.port();
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| io::Error::other(e.to_string()))?;
    let (tx, rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let server = Server {
        secret,
        on_guide: Box::new(on_guide),
        xuid: 0,
        e2e: false,
        chats: vec![],
        guide: None,
    };
    std::thread::Builder::new().name("chatlink".into()).spawn(move || server.run(rx))?;
    let (atx, astop) = (tx.clone(), stop.clone());
    std::thread::Builder::new()
        .name("chatlink-accept".into())
        .spawn(move || accept(listener, atx, astop, hello_within))?;
    tracing::info!(target: "chatlink", port, "chatlink.listening");
    Ok(Link {
        addr: Discovery { port, secret },
        tx,
        stop,
    })
}

fn accept(listener: TcpListener, tx: Sender<Input>, stop: Arc<AtomicBool>, hello_within: Duration) {
    let mut conn = 0u64;
    for s in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match s {
            Ok(s) => {
                conn += 1;
                let tx = tx.clone();
                let id = conn;
                if let Err(e) = std::thread::Builder::new()
                    .name("chatlink-guide".into())
                    .spawn(move || read_conn(id, s, tx, hello_within))
                {
                    tracing::warn!(target: "chatlink", error = %e, "chatlink.no_thread");
                }
            }
            Err(e) => {
                tracing::warn!(target: "chatlink", error = %e, "chatlink.accept_failed");
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

/// Reads more of the connection into `buf`. -> false at its end.
fn read_more(s: &mut TcpStream, buf: &mut Vec<u8>) -> io::Result<bool> {
    let mut chunk = [0u8; 16384];
    let n = s.read(&mut chunk)?;
    buf.extend_from_slice(&chunk[..n]);
    Ok(n > 0)
}

fn write_frame(s: &mut TcpStream, m: &Msg) -> io::Result<usize> {
    let bytes = m.encode().ok_or_else(|| io::Error::other("does not encode"))?;
    s.write_all(&bytes)?;
    Ok(bytes.len())
}

/// One connection's reader: its HELLO (within `hello_within`), then its frames, to the link's thread. Before HELLO the connection is this
/// thread's alone, so it says BYE 3 itself; after it, only the link's thread writes.
fn read_conn(id: u64, mut s: TcpStream, tx: Sender<Input>, hello_within: Duration) {
    let _ = s.set_nodelay(true);
    let deadline = Instant::now() + hello_within;
    let mut buf = Vec::new();
    let first = loop {
        match wire::frame(&buf) {
            Framed::Msg(m, n) => {
                buf.drain(..n);
                break Some(m);
            }
            Framed::Bad => break None,
            Framed::Partial => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break None;
        }
        let _ = s.set_read_timeout(Some(left));
        match read_more(&mut s, &mut buf) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {}
            Err(_) => return,
        }
    };
    let Some(Msg::Hello { version, secret, pid, xuid }) = first else {
        tracing::info!(target: "chatlink", conn = id, "chatlink.no_hello");
        let _ = s.set_write_timeout(Some(WRITE_WAIT));
        let _ = write_frame(&mut s, &Msg::Bye { reason: wire::BYE_PROTOCOL });
        let _ = s.shutdown(Shutdown::Both);
        return;
    };
    let _ = s.set_read_timeout(None);
    let Ok(w) = s.try_clone() else { return };
    let hello = Hello { version, secret, pid, xuid };
    if tx.send(Input::Hello { conn: id, hello, stream: w }).is_err() {
        return;
    }
    loop {
        loop {
            match wire::frame(&buf) {
                Framed::Msg(m, n) => {
                    buf.drain(..n);
                    if tx.send(Input::Frame(id, m)).is_err() {
                        return;
                    }
                }
                Framed::Bad => {
                    let _ = tx.send(Input::Ended(id, true));
                    return;
                }
                Framed::Partial => break,
            }
        }
        if !matches!(read_more(&mut s, &mut buf), Ok(true)) {
            let _ = tx.send(Input::Ended(id, false));
            return;
        }
    }
}

/// The Guide that is welcomed now, and what it was last sent.
struct Guide {
    conn: u64,
    stream: TcpStream,
    /// The account its HELLO named (0 unknown).
    xuid: u64,
    open: Option<String>,
    chats_sent: Vec<u8>,
    messages_sent: Vec<u8>,
}

/// The link's thread: the welcomed Guide and the community's last word.
struct Server {
    secret: [u8; 32],
    on_guide: Box<dyn Fn(GuideCmd) + Send>,
    xuid: u64,
    e2e: bool,
    chats: Vec<wire::Chat>,
    guide: Option<Guide>,
}

impl Server {
    fn run(mut self, rx: Receiver<Input>) {
        while let Ok(i) = rx.recv() {
            match i {
                Input::Stop => {
                    self.drop_guide(Some(wire::BYE_ENCORE_CLOSING), "encore_closing");
                    return;
                }
                Input::Hello { conn, hello, stream } => self.hello(conn, hello, stream),
                Input::Frame(conn, m) if self.is(conn) => self.frame(m),
                Input::Ended(conn, protocol) if self.is(conn) => {
                    if protocol {
                        self.drop_guide(Some(wire::BYE_PROTOCOL), "protocol_error");
                    } else {
                        self.drop_guide(None, "closed");
                    }
                }
                // a connection refused or replaced
                Input::Frame(..) | Input::Ended(..) => {}
                Input::Feed(f) => self.feed(f),
            }
        }
    }

    fn is(&self, conn: u64) -> bool {
        self.guide.as_ref().is_some_and(|g| g.conn == conn)
    }

    fn hello(&mut self, conn: u64, h: Hello, mut stream: TcpStream) {
        let refused = if !wire::same_secret(&h.secret, &self.secret) {
            Some("secret")
        } else if h.version != wire::VERSION {
            Some("version")
        } else if h.xuid != 0 && h.xuid != self.xuid {
            Some("account")
        } else {
            None
        };
        let _ = stream.set_write_timeout(Some(WRITE_WAIT));
        if let Some(why) = refused {
            tracing::info!(target: "chatlink", conn, why, version = h.version, "chatlink.refused");
            let _ = write_frame(&mut stream, &Msg::Bye { reason: wire::BYE_REFUSED });
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        self.drop_guide(Some(wire::BYE_ENCORE_CLOSING), "replaced");
        tracing::info!(target: "chatlink", conn, pid = h.pid, "chatlink.welcomed");
        self.guide = Some(Guide {
            conn,
            stream,
            xuid: h.xuid,
            open: None,
            chats_sent: vec![],
            messages_sent: vec![],
        });
        (self.on_guide)(GuideCmd::Hello);
        let welcome = Msg::Welcome {
            version: wire::VERSION,
            flags: if self.e2e { wire::WELCOME_E2E } else { 0 },
            xuid: self.xuid,
        };
        if self.write(&welcome) {
            self.chats_out();
        }
    }

    /// A frame of the welcomed Guide.
    fn frame(&mut self, m: Msg) {
        let Some(g) = self.guide.as_mut() else { return };
        let conn = g.conn;
        match m {
            Msg::Open { chat } => {
                tracing::info!(target: "chatlink", conn, chat = %chat, "chatlink.open");
                g.open = Some(chat.clone());
                g.messages_sent.clear();
                (self.on_guide)(GuideCmd::Open(chat));
            }
            Msg::Close => {
                tracing::info!(target: "chatlink", conn, "chatlink.close");
                g.open = None;
                g.messages_sent.clear();
                (self.on_guide)(GuideCmd::Close);
            }
            Msg::Send { request, chat, text } => {
                tracing::info!(target: "chatlink", conn, request, chat = %chat, size = text.len(), "chatlink.send");
                (self.on_guide)(GuideCmd::Send { request, chat, text });
            }
            Msg::Read { chat, max_id } => {
                tracing::debug!(target: "chatlink", conn, chat = %chat, max_id, "chatlink.read");
                (self.on_guide)(GuideCmd::Read { chat, max_id });
            }
            Msg::Bye { reason } => {
                tracing::info!(target: "chatlink", conn, reason, "chatlink.bye");
                self.drop_guide(None, "bye");
            }
            Msg::Unknown { kind } => tracing::debug!(target: "chatlink", conn, kind, "chatlink.skipped"),
            // Encore's own frames, or HELLO again: not the Guide's to send
            other => tracing::info!(target: "chatlink", conn, frame = other.name(), "chatlink.unexpected"),
        }
    }

    fn feed(&mut self, f: Feed) {
        match f {
            Feed::State { xuid, e2e, chats } => {
                self.e2e = e2e;
                self.chats = chats;
                if xuid != self.xuid {
                    tracing::info!(target: "chatlink", known = xuid != 0, "chatlink.account");
                    self.xuid = xuid;
                    // Encore signed in as another account than the game's session
                    if self.guide.as_ref().is_some_and(|g| g.xuid != 0 && xuid != 0 && g.xuid != xuid) {
                        self.drop_guide(Some(wire::BYE_REFUSED), "account_changed");
                    }
                }
                self.chats_out();
            }
            Feed::Messages(chat, msgs) => {
                let Some(g) = self.guide.as_ref().filter(|g| g.open.as_deref() == Some(chat.as_str())) else {
                    return;
                };
                let m = wire::messages_fitting(&chat, &msgs);
                let Some(bytes) = m.encode() else { return };
                if bytes == g.messages_sent {
                    return;
                }
                if let Msg::Messages { messages, .. } = &m {
                    tracing::debug!(target: "chatlink", chat = %chat, count = messages.len(), of = msgs.len(), size = bytes.len(), "chatlink.messages");
                }
                if self.write_bytes("messages", &bytes)
                    && let Some(g) = self.guide.as_mut()
                {
                    g.messages_sent = bytes;
                }
            }
            Feed::Sent(request, r) => {
                let (ok, why) = match r {
                    Ok(()) => (true, String::new()),
                    Err(why) => (false, why),
                };
                self.write(&Msg::Sent { request, ok, why });
            }
            Feed::Notice { kind, chat, title, text } => {
                self.write(&Msg::Notice { kind, chat, title, text });
            }
        }
    }

    /// CHATS when the list differs from what the Guide was last sent.
    fn chats_out(&mut self) {
        let Some(g) = &self.guide else { return };
        let m = wire::chats_fitting(&self.chats);
        let Some(bytes) = m.encode() else { return };
        if bytes == g.chats_sent {
            return;
        }
        if self.write_bytes("chats", &bytes)
            && let Some(g) = self.guide.as_mut()
        {
            g.chats_sent = bytes;
        }
    }

    /// Sends `m` to the welcomed Guide, if any. -> whether it went.
    fn write(&mut self, m: &Msg) -> bool {
        match m.encode() {
            Some(bytes) => self.write_bytes(m.name(), &bytes),
            None => {
                tracing::warn!(target: "chatlink", frame = m.name(), "chatlink.not_encoded");
                false
            }
        }
    }

    /// A Guide that cannot take a frame is dropped.
    fn write_bytes(&mut self, name: &str, bytes: &[u8]) -> bool {
        let Some(g) = self.guide.as_mut() else { return false };
        match g.stream.write_all(bytes) {
            Ok(()) => {
                tracing::debug!(target: "chatlink", conn = g.conn, frame = name, size = bytes.len(), "chatlink.sent");
                true
            }
            Err(e) => {
                tracing::info!(target: "chatlink", conn = g.conn, frame = name, error = %e, "chatlink.write_failed");
                self.drop_guide(None, "write_failed");
                false
            }
        }
    }

    /// The welcomed Guide goes (with a BYE when one is due), and the community hears so.
    fn drop_guide(&mut self, bye: Option<u8>, why: &str) {
        let Some(mut g) = self.guide.take() else { return };
        if let Some(reason) = bye {
            let _ = write_frame(&mut g.stream, &Msg::Bye { reason });
        }
        let _ = g.stream.shutdown(Shutdown::Both);
        tracing::info!(target: "chatlink", conn = g.conn, why, "chatlink.guide_gone");
        (self.on_guide)(GuideCmd::Gone);
    }
}

/// A conversation of the dash's Messages page as CHATS has it; `e2e`: it runs end to end now.
pub fn chat_entry(c: &Chat, e2e: bool) -> wire::Chat {
    let mut flags = 0;
    if e2e {
        flags |= wire::CHAT_E2E;
    }
    if c.is_club() {
        flags |= wire::CHAT_CLUB;
    }
    wire::Chat {
        id: c.id.clone(),
        title: c.title.clone(),
        last: c.last.clone(),
        unread: c.unread.clamp(0, i64::from(i32::MAX)) as i32,
        last_incoming: c.last_incoming,
        flags,
    }
}

fn entry(m: &Message, state: u8) -> wire::Message {
    wire::Message {
        id: m.id,
        sender: m.sender,
        gamertag: m.gamertag.clone(),
        body: m.body.clone(),
        created: m.created as i64,
        state,
    }
}

/// The community's messages of a conversation (REST) as MESSAGES has them: this player's (`me`) sent; of the others', the newest `unread`
/// unread and the rest seen (the community counts a conversation's unread, not each message's).
pub fn rest_messages(msgs: &[Message], me: u64, unread: i64) -> Vec<wire::Message> {
    let mut left = unread.max(0);
    let mut out: Vec<wire::Message> = msgs
        .iter()
        .rev()
        .map(|m| {
            let state = if m.sender == me {
                wire::STATE_SENT
            } else if left > 0 {
                left -= 1;
                wire::STATE_UNREAD
            } else {
                wire::STATE_SEEN
            };
            entry(m, state)
        })
        .collect();
    out.reverse();
    out
}

/// The session's club messages once loaded: this player's sent, the others' seen up to the club's read mark and unread after it.
pub fn club_messages(st: &chat::State) -> Option<Vec<wire::Message>> {
    let read_max = st.club.as_ref()?.read_max;
    let me = st.my_xuid() as u64;
    let msgs = mtbridge::club_messages(st)?;
    Some(
        msgs.iter()
            .map(|m| {
                let state = if m.sender == me {
                    wire::STATE_SENT
                } else if m.id <= read_max {
                    wire::STATE_SEEN
                } else {
                    wire::STATE_UNREAD
                };
                entry(m, state)
            })
            .collect(),
    )
}

/// A message's state as MESSAGES has it.
pub fn state_of(s: MsgState) -> u8 {
    match s {
        MsgState::Unread => wire::STATE_UNREAD,
        MsgState::Seen => wire::STATE_SEEN,
        MsgState::Sending => wire::STATE_SENDING,
        MsgState::Sent => wire::STATE_SENT,
        MsgState::Read => wire::STATE_READ,
        MsgState::Failed => wire::STATE_FAILED,
    }
}

/// A DM conversation's messages with their states, once it was opened (`chat::Cmd::OpenDm`).
pub fn dm_messages(st: &chat::State, user: i64) -> Option<Vec<wire::Message>> {
    let d = st.dm(user)?;
    let msgs = mtbridge::dm_messages(st, user)?;
    Some(msgs.iter().zip(&d.messages).map(|(m, dm)| entry(m, state_of(dm.state))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: u64 = 0x0009_0000_0000_0d01;
    const DM: &str = "2533274790399235";

    /// The Guide's side of the link, as the contract lays it out.
    struct TestGuide {
        s: TcpStream,
        buf: Vec<u8>,
    }

    impl TestGuide {
        fn connect(link: &Link) -> TestGuide {
            let s = TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, link.discovery().port))).expect("connects");
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            TestGuide { s, buf: vec![] }
        }

        fn hello(link: &Link, xuid: u64) -> TestGuide {
            let mut g = TestGuide::connect(link);
            g.send(&Msg::Hello {
                version: wire::VERSION,
                secret: link.discovery().secret,
                pid: 4242,
                xuid,
            });
            g
        }

        fn send(&mut self, m: &Msg) {
            self.s.write_all(&m.encode().unwrap()).unwrap();
        }

        /// The next frame; None when Encore closed the link.
        fn next(&mut self) -> Option<Msg> {
            loop {
                match wire::frame(&self.buf) {
                    Framed::Msg(m, n) => {
                        self.buf.drain(..n);
                        return Some(m);
                    }
                    Framed::Bad => panic!("Encore sent a bad frame"),
                    Framed::Partial => {}
                }
                match read_more(&mut self.s, &mut self.buf) {
                    Ok(true) => {}
                    Ok(false) => return None,
                    Err(e) if e.kind() == io::ErrorKind::ConnectionReset || e.kind() == io::ErrorKind::ConnectionAborted => return None,
                    Err(e) => panic!("no frame from Encore: {e}"),
                }
            }
        }

        /// The raw size of the next frame, and the frame.
        fn next_sized(&mut self) -> (usize, Msg) {
            let before = self.buf.len();
            while self.buf.len() < 4 || self.buf.len() < 4 + u32::from_le_bytes(self.buf[..4].try_into().unwrap()) as usize {
                assert!(read_more(&mut self.s, &mut self.buf).unwrap(), "closed after {before} bytes");
            }
            let n = 4 + u32::from_le_bytes(self.buf[..4].try_into().unwrap()) as usize;
            (n, self.next().unwrap())
        }
    }

    /// The link over a fake community: what the Guide asks comes out of the receiver, the test feeds the rest.
    fn link() -> (Link, Receiver<GuideCmd>) {
        let (tx, rx) = channel();
        let link = start_with(
            move |g| {
                let _ = tx.send(g);
            },
            Duration::from_millis(400),
        )
        .expect("listens");
        (link, rx)
    }

    fn asked(rx: &Receiver<GuideCmd>) -> GuideCmd {
        rx.recv_timeout(Duration::from_secs(10)).expect("the Guide's command")
    }

    fn chat(id: &str, title: &str, last: &str, unread: i32, flags: u8) -> wire::Chat {
        wire::Chat {
            id: id.into(),
            title: title.into(),
            last: last.into(),
            unread,
            last_incoming: 9,
            flags,
        }
    }

    fn msg(id: i64, body: &str, state: u8) -> wire::Message {
        wire::Message {
            id,
            sender: ME,
            gamertag: "You".into(),
            body: body.into(),
            created: 1_763_520_000 + id,
            state,
        }
    }

    fn signed_in(chats: Vec<wire::Chat>) -> Feed {
        Feed::State { xuid: ME, e2e: true, chats }
    }

    /// A Guide welcomed with the account and the flag, the list at once and again only when it changes; its open conversation's messages
    /// at once and on change, never another's; a post's end both ways; read marks and posts handed to the community; a notice.
    #[test]
    fn a_guide_gets_its_conversations_and_posts_through_the_link() {
        let (link, rx) = link();
        let feed = link.feeder();
        let list = vec![
            chat("club", "[FHT] FH2MP Testers", "ok", 3, wire::CHAT_CLUB),
            chat(DM, "DebugFox", "echo: hi", 1, wire::CHAT_E2E),
        ];
        feed.send(signed_in(list.clone()));
        let mut g = TestGuide::hello(&link, ME);
        assert_eq!(
            g.next(),
            Some(Msg::Welcome {
                version: 2,
                flags: wire::WELCOME_E2E,
                xuid: ME
            })
        );
        assert_eq!(g.next(), Some(Msg::Chats(list.clone())));
        assert_eq!(asked(&rx), GuideCmd::Hello);

        // the same list again is not sent; a changed one is
        feed.send(signed_in(list.clone()));
        let mut changed = list.clone();
        changed[1].last = "new".into();
        changed[1].unread = 2;
        feed.send(signed_in(changed.clone()));
        assert_eq!(g.next(), Some(Msg::Chats(changed)));

        g.send(&Msg::Open { chat: DM.into() });
        assert_eq!(asked(&rx), GuideCmd::Open(DM.into()));
        feed.send(Feed::Messages("club".into(), vec![msg(1, "not this one", 3)]));
        let first = vec![msg(8, "hi", wire::STATE_SENDING)];
        feed.send(Feed::Messages(DM.into(), first.clone()));
        assert_eq!(
            g.next(),
            Some(Msg::Messages {
                chat: DM.into(),
                messages: first.clone()
            })
        );
        feed.send(Feed::Messages(DM.into(), first.clone()));
        let then = vec![msg(8, "hi", wire::STATE_SENT)];
        feed.send(Feed::Messages(DM.into(), then.clone()));
        assert_eq!(
            g.next(),
            Some(Msg::Messages {
                chat: DM.into(),
                messages: then
            })
        );

        g.send(&Msg::Send {
            request: 7,
            chat: DM.into(),
            text: "ready? \u{1F3C1}".into(),
        });
        assert_eq!(
            asked(&rx),
            GuideCmd::Send {
                request: 7,
                chat: DM.into(),
                text: "ready? \u{1F3C1}".into()
            }
        );
        feed.send(Feed::Sent(7, Ok(())));
        assert_eq!(
            g.next(),
            Some(Msg::Sent {
                request: 7,
                ok: true,
                why: String::new()
            })
        );
        g.send(&Msg::Send {
            request: 8,
            chat: "club".into(),
            text: "x".into(),
        });
        assert!(matches!(asked(&rx), GuideCmd::Send { request: 8, .. }));
        feed.send(Feed::Sent(8, Err("Not friends.".into())));
        assert_eq!(
            g.next(),
            Some(Msg::Sent {
                request: 8,
                ok: false,
                why: "Not friends.".into()
            })
        );

        g.send(&Msg::Read { chat: DM.into(), max_id: 9 });
        assert_eq!(asked(&rx), GuideCmd::Read { chat: DM.into(), max_id: 9 });
        // an unknown frame is skipped by its length
        g.s.write_all(&[4, 0, 0, 0, 0x77, 0, 1, 2]).unwrap();
        let notice = Feed::Notice {
            kind: wire::NOTICE_DM,
            chat: DM.into(),
            title: "DebugFox".into(),
            text: "echo: hi".into(),
        };
        feed.send(notice);
        assert_eq!(
            g.next(),
            Some(Msg::Notice {
                kind: wire::NOTICE_DM,
                chat: DM.into(),
                title: "DebugFox".into(),
                text: "echo: hi".into()
            })
        );

        // closed: its messages no longer go; opened again: at once, even unchanged
        g.send(&Msg::Close);
        assert_eq!(asked(&rx), GuideCmd::Close);
        feed.send(Feed::Messages(DM.into(), first.clone()));
        g.send(&Msg::Open { chat: DM.into() });
        assert_eq!(asked(&rx), GuideCmd::Open(DM.into()));
        feed.send(Feed::Messages(DM.into(), first.clone()));
        assert_eq!(
            g.next(),
            Some(Msg::Messages {
                chat: DM.into(),
                messages: first
            })
        );

        // the game closes
        g.send(&Msg::Bye {
            reason: wire::BYE_GAME_CLOSING,
        });
        assert_eq!(asked(&rx), GuideCmd::Gone);
        assert_eq!(g.next(), None);
        drop(link);
    }

    /// HELLO with the wrong secret, another version or another account is refused (BYE 4); one with no account (0) is welcomed; anything
    /// but HELLO first, or nothing in time, is a protocol error (BYE 3). The community hears of none but the welcomed one.
    #[test]
    fn hello_is_checked() {
        let (link, rx) = link();
        link.feeder().send(signed_in(vec![]));
        let d = link.discovery();
        let mut wrong = d.secret;
        wrong[31] ^= 1;
        let refusals = [
            (wrong, wire::VERSION, ME),
            (d.secret, 1, ME),
            (d.secret, 3, ME),
            (d.secret, wire::VERSION, ME + 2),
        ];
        for (secret, version, xuid) in refusals {
            let mut g = TestGuide::connect(&link);
            g.send(&Msg::Hello {
                version,
                secret,
                pid: 1,
                xuid,
            });
            assert_eq!(
                g.next(),
                Some(Msg::Bye { reason: wire::BYE_REFUSED }),
                "version {version}, xuid {xuid:#x}"
            );
            assert_eq!(g.next(), None);
        }
        let mut g = TestGuide::connect(&link);
        g.send(&Msg::Open { chat: "club".into() });
        assert_eq!(g.next(), Some(Msg::Bye { reason: wire::BYE_PROTOCOL }), "OPEN before HELLO");
        assert_eq!(g.next(), None);
        let mut g = TestGuide::connect(&link);
        let t = Instant::now();
        assert_eq!(g.next(), Some(Msg::Bye { reason: wire::BYE_PROTOCOL }), "no HELLO in time");
        assert_eq!(g.next(), None);
        assert!(t.elapsed() >= Duration::from_millis(350), "{:?}", t.elapsed());
        assert!(rx.try_recv().is_err(), "nothing reached the community");

        let mut g = TestGuide::hello(&link, 0);
        assert!(matches!(g.next(), Some(Msg::Welcome { xuid: ME, .. })));
        assert_eq!(asked(&rx), GuideCmd::Hello);
        // a frame longer than 65536: BYE 3 and the link closes
        g.s.write_all(&[2, 0, 1, 0, 10, 0]).unwrap();
        assert_eq!(g.next(), Some(Msg::Chats(vec![])));
        assert_eq!(g.next(), Some(Msg::Bye { reason: wire::BYE_PROTOCOL }));
        assert_eq!(g.next(), None);
        assert_eq!(asked(&rx), GuideCmd::Gone);
        assert_eq!(HELLO_WITHIN, Duration::from_secs(5), "the contract's 5 s");
    }

    /// Before the community has said who is signed in, a Guide naming an account is refused (the Guide tries again in 10 s); once Encore
    /// is signed in as another account than the game's session, the welcomed Guide is refused.
    #[test]
    fn the_account_must_be_encores() {
        let (link, rx) = link();
        let mut g = TestGuide::hello(&link, ME);
        assert_eq!(g.next(), Some(Msg::Bye { reason: wire::BYE_REFUSED }));
        link.feeder().send(signed_in(vec![]));
        let mut g = TestGuide::hello(&link, ME);
        assert!(matches!(g.next(), Some(Msg::Welcome { .. })));
        assert_eq!(asked(&rx), GuideCmd::Hello);
        assert_eq!(g.next(), Some(Msg::Chats(vec![])));
        link.feeder().send(Feed::State {
            xuid: ME + 2,
            e2e: false,
            chats: vec![],
        });
        assert_eq!(g.next(), Some(Msg::Bye { reason: wire::BYE_REFUSED }));
        assert_eq!(asked(&rx), GuideCmd::Gone);
    }

    /// A conversation too long for one frame goes as its newest messages that fit 65536 bytes, oldest first.
    #[test]
    fn a_long_conversation_keeps_its_newest_messages() {
        let (link, rx) = link();
        link.feeder().send(signed_in(vec![]));
        let mut g = TestGuide::hello(&link, ME);
        g.next();
        g.next();
        assert_eq!(asked(&rx), GuideCmd::Hello);
        g.send(&Msg::Open { chat: "club".into() });
        assert_eq!(asked(&rx), GuideCmd::Open("club".into()));
        let long: Vec<wire::Message> = (1..=300).map(|i| msg(i, &"z".repeat(900), wire::STATE_SEEN)).collect();
        link.feeder().send(Feed::Messages("club".into(), long));
        let (size, m) = g.next_sized();
        assert!(size <= wire::MAX_FRAME + 4, "{size} bytes");
        assert!(size > wire::MAX_FRAME + 4 - 1000, "as many as fit: {size} bytes");
        let Msg::Messages { chat, messages } = m else { panic!("messages") };
        assert_eq!(chat, "club");
        assert_eq!(messages.last().map(|m| m.id), Some(300));
        assert!(messages.len() < 300 && messages.windows(2).all(|w| w[0].id < w[1].id));
    }

    /// A second Guide that says HELLO replaces the first (BYE 2 to it); what follows goes to the second only; Encore closing says BYE 2.
    #[test]
    fn a_second_guide_replaces_the_first() {
        let (link, rx) = link();
        link.feeder().send(signed_in(vec![chat("club", "[FHT] Testers", "", 0, wire::CHAT_CLUB)]));
        let mut a = TestGuide::hello(&link, ME);
        assert!(matches!(a.next(), Some(Msg::Welcome { .. })));
        assert!(matches!(a.next(), Some(Msg::Chats(_))));
        assert_eq!(asked(&rx), GuideCmd::Hello);
        a.send(&Msg::Open { chat: "club".into() });
        assert_eq!(asked(&rx), GuideCmd::Open("club".into()));
        let mut b = TestGuide::hello(&link, ME);
        assert!(matches!(b.next(), Some(Msg::Welcome { .. })));
        assert!(matches!(b.next(), Some(Msg::Chats(c)) if c.len() == 1), "the list at once");
        assert_eq!(
            a.next(),
            Some(Msg::Bye {
                reason: wire::BYE_ENCORE_CLOSING
            })
        );
        assert_eq!(a.next(), None);
        assert_eq!(asked(&rx), GuideCmd::Gone);
        assert_eq!(asked(&rx), GuideCmd::Hello);
        // the first Guide's open conversation is not the second's
        link.feeder().send(Feed::Messages("club".into(), vec![msg(1, "a", 3)]));
        link.feeder().send(Feed::Sent(1, Ok(())));
        assert!(matches!(b.next(), Some(Msg::Sent { request: 1, ok: true, .. })));
        drop(link);
        assert_eq!(
            b.next(),
            Some(Msg::Bye {
                reason: wire::BYE_ENCORE_CLOSING
            })
        );
        assert_eq!(b.next(), None);
    }

    fn rest(id: i64, sender: u64) -> Message {
        Message {
            id,
            sender,
            gamertag: if sender == ME { "Me".into() } else { "Pixelwolf".into() },
            body: format!("m{id}"),
            created: 1_700_000_000.0 + id as f64,
        }
    }

    /// The community counts a conversation's unread: its newest that many from others are unread, the earlier ones seen, this player's
    /// sent; the club and a DM conversation are flagged.
    #[test]
    fn the_communitys_conversations_in_the_links_shapes() {
        let msgs = [rest(1, 2), rest(2, ME), rest(3, 2), rest(4, 2)];
        let w = rest_messages(&msgs, ME, 2);
        assert_eq!(
            w.iter().map(|m| (m.id, m.state)).collect::<Vec<_>>(),
            vec![
                (1, wire::STATE_SEEN),
                (2, wire::STATE_SENT),
                (3, wire::STATE_UNREAD),
                (4, wire::STATE_UNREAD)
            ]
        );
        assert_eq!(
            (w[0].gamertag.as_str(), w[0].body.as_str(), w[0].created),
            ("Pixelwolf", "m1", 1_700_000_001)
        );
        let club = Chat {
            id: "club".into(),
            title: "[FOX] Foxes".into(),
            unread: 1 << 40,
            ..Chat::default()
        };
        assert_eq!(chat_entry(&club, false).flags, wire::CHAT_CLUB);
        assert_eq!(chat_entry(&club, false).unread, i32::MAX);
        let dm = Chat {
            id: DM.into(),
            ..Chat::default()
        };
        assert_eq!(chat_entry(&dm, true).flags, wire::CHAT_E2E);
        assert_eq!(chat_entry(&dm, false).flags, 0);
    }
}

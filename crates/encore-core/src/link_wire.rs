//! Chat link v2 between the in-game Guide (`guide/`, in the game) and Encore (the launcher's chatlink.rs), board item "MTProto chat P6":
//! loopback TCP frames that carry the Guide's conversations, end-to-end DMs included, whose keys stay in Encore. Laid out in
//! `testdata/chat_link.txt` (FH2MP's `shim/tests/vectors/chat_link.txt`); the C side is `guide/include/chat_link_wire.h`; both are tested
//! against those vectors. v2 replaces v1 (the shim's link, never used by a shipped component) entirely.
//!
//! Every frame: u32 length of what follows (2 + payload, at most [`MAX_FRAME`]), u16 type, payload; all integers little-endian. A `str` is a
//! u16 byte length and that many UTF-8 bytes, at most [`MAX_STR`] (the sender cuts longer text at a UTF-8 boundary). Unknown types are
//! skipped by their length; a length over [`MAX_FRAME`] or a payload that does not decode exactly closes the link (BYE 3).

/// The protocol version both sides speak.
pub const VERSION: u16 = 2;
/// Largest type + payload of one frame.
pub const MAX_FRAME: usize = 65536;
/// Largest string, in bytes.
pub const MAX_STR: usize = 8192;

/// BYE reasons.
pub const BYE_GAME_CLOSING: u8 = 1;
pub const BYE_ENCORE_CLOSING: u8 = 2;
pub const BYE_PROTOCOL: u8 = 3;
/// The secret, the version or the account was not Encore's.
pub const BYE_REFUSED: u8 = 4;

/// WELCOME flags: DMs are end to end now.
pub const WELCOME_E2E: u8 = 1;

/// CHATS flags of a conversation.
pub const CHAT_E2E: u8 = 1;
pub const CHAT_CLUB: u8 = 2;

/// A message's state in MESSAGES.
pub const STATE_UNREAD: u8 = 0;
pub const STATE_SEEN: u8 = 1;
pub const STATE_SENDING: u8 = 2;
pub const STATE_SENT: u8 = 3;
pub const STATE_READ: u8 = 4;
pub const STATE_FAILED: u8 = 5;

/// NOTICE kinds.
pub const NOTICE_DM: u8 = 1;
pub const NOTICE_CLUB: u8 = 2;
pub const NOTICE_NEW_PC: u8 = 3;

/// One conversation of CHATS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chat {
    /// A friend's xuid in decimal, or "club".
    pub id: String,
    pub title: String,
    /// The last message's text.
    pub last: String,
    pub unread: i32,
    /// The id of the newest message someone else sent, 0 when nobody did.
    pub last_incoming: i64,
    /// [`CHAT_E2E`], [`CHAT_CLUB`].
    pub flags: u8,
}

/// One message of MESSAGES.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub id: i64,
    pub sender: u64,
    pub gamertag: String,
    pub body: String,
    /// Seconds since 1970.
    pub created: i64,
    /// `STATE_*`.
    pub state: u8,
}

/// One frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    /// Guide -> Encore, first and within 5 s: `xuid` is the session's (0 unknown).
    Hello { version: u16, secret: [u8; 32], pid: u32, xuid: u64 },
    /// Encore -> Guide: [`WELCOME_E2E`]; the account Encore is signed in as (0 unknown).
    Welcome { version: u16, flags: u8, xuid: u64 },
    /// Either way: `BYE_*`.
    Bye { reason: u8 },
    /// Guide -> Encore: the conversation open in the Guide.
    Open { chat: String },
    /// Guide -> Encore: the open conversation closed.
    Close,
    /// Guide -> Encore: a post (1-2000 characters); SENT answers it by `request`.
    Send { request: u32, chat: String, text: String },
    /// Guide -> Encore: read up to `max_id` (the newest message seen).
    Read { chat: String, max_id: i64 },
    /// Encore -> Guide: the conversation list.
    Chats(Vec<Chat>),
    /// Encore -> Guide: the open conversation's messages, oldest first.
    Messages { chat: String, messages: Vec<Message> },
    /// Encore -> Guide: a post's end; `why` is empty when it went.
    Sent { request: u32, ok: bool, why: String },
    /// Encore -> Guide: `NOTICE_*`, the conversation, the sender's gamertag and the text.
    Notice { kind: u8, chat: String, title: String, text: String },
    /// A type this build does not know (skipped by its length).
    Unknown { kind: u16 },
}

/// What [`frame`] found at the start of a buffer.
#[derive(Debug, PartialEq, Eq)]
pub enum Framed {
    /// A whole frame: the message and how many bytes it took.
    Msg(Msg, usize),
    /// More bytes are needed.
    Partial,
    /// An impossible length or a malformed known message: the link must close (BYE 3).
    Bad,
}

/// `s` cut to at most `max` bytes at a UTF-8 boundary.
pub fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut i = max;
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

/// The bytes a `str` takes on the wire (cut to [`MAX_STR`]).
fn str_size(s: &str) -> usize {
    2 + cut(s, MAX_STR).len()
}

impl Chat {
    fn size(&self) -> usize {
        str_size(&self.id) + str_size(&self.title) + str_size(&self.last) + 4 + 8 + 1
    }

    fn put(&self, w: &mut Vec<u8>) {
        put_str(w, &self.id);
        put_str(w, &self.title);
        put_str(w, &self.last);
        w.extend_from_slice(&self.unread.to_le_bytes());
        w.extend_from_slice(&self.last_incoming.to_le_bytes());
        w.push(self.flags);
    }
}

impl Message {
    fn size(&self) -> usize {
        8 + 8 + str_size(&self.gamertag) + str_size(&self.body) + 8 + 1
    }

    fn put(&self, w: &mut Vec<u8>) {
        w.extend_from_slice(&self.id.to_le_bytes());
        w.extend_from_slice(&self.sender.to_le_bytes());
        put_str(w, &self.gamertag);
        put_str(w, &self.body);
        w.extend_from_slice(&self.created.to_le_bytes());
        w.push(self.state);
    }
}

fn put_str(w: &mut Vec<u8>, s: &str) {
    let s = cut(s, MAX_STR);
    w.extend_from_slice(&(s.len() as u16).to_le_bytes());
    w.extend_from_slice(s.as_bytes());
}

/// The most payload one frame carries (its length counts the type's 2 bytes too).
const MAX_PAYLOAD: usize = MAX_FRAME - 2;

impl Msg {
    pub fn kind(&self) -> u16 {
        match self {
            Msg::Hello { .. } => 1,
            Msg::Welcome { .. } => 2,
            Msg::Bye { .. } => 9,
            Msg::Open { .. } => 10,
            Msg::Close => 11,
            Msg::Send { .. } => 12,
            Msg::Read { .. } => 13,
            Msg::Chats(_) => 20,
            Msg::Messages { .. } => 21,
            Msg::Sent { .. } => 22,
            Msg::Notice { .. } => 23,
            Msg::Unknown { kind } => *kind,
        }
    }

    /// The frame's name, for the logs.
    pub fn name(&self) -> &'static str {
        match self {
            Msg::Hello { .. } => "hello",
            Msg::Welcome { .. } => "welcome",
            Msg::Bye { .. } => "bye",
            Msg::Open { .. } => "open",
            Msg::Close => "close",
            Msg::Send { .. } => "send",
            Msg::Read { .. } => "read",
            Msg::Chats(_) => "chats",
            Msg::Messages { .. } => "messages",
            Msg::Sent { .. } => "sent",
            Msg::Notice { .. } => "notice",
            Msg::Unknown { .. } => "unknown",
        }
    }

    /// The whole frame, every string cut to [`MAX_STR`] at a UTF-8 boundary; None for an Unknown message, more than 65535 entries or a
    /// frame over [`MAX_FRAME`] ([`chats_fitting`] and [`messages_fitting`] make lists that fit).
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut p = Vec::new();
        match self {
            Msg::Hello { version, secret, pid, xuid } => {
                p.extend_from_slice(&version.to_le_bytes());
                p.extend_from_slice(secret);
                p.extend_from_slice(&pid.to_le_bytes());
                p.extend_from_slice(&xuid.to_le_bytes());
            }
            Msg::Welcome { version, flags, xuid } => {
                p.extend_from_slice(&version.to_le_bytes());
                p.push(*flags);
                p.extend_from_slice(&xuid.to_le_bytes());
            }
            Msg::Bye { reason } => p.push(*reason),
            Msg::Open { chat } => put_str(&mut p, chat),
            Msg::Close => {}
            Msg::Send { request, chat, text } => {
                p.extend_from_slice(&request.to_le_bytes());
                put_str(&mut p, chat);
                put_str(&mut p, text);
            }
            Msg::Read { chat, max_id } => {
                put_str(&mut p, chat);
                p.extend_from_slice(&max_id.to_le_bytes());
            }
            Msg::Chats(chats) => {
                p.extend_from_slice(&u16::try_from(chats.len()).ok()?.to_le_bytes());
                for c in chats {
                    c.put(&mut p);
                }
            }
            Msg::Messages { chat, messages } => {
                put_str(&mut p, chat);
                p.extend_from_slice(&u16::try_from(messages.len()).ok()?.to_le_bytes());
                for m in messages {
                    m.put(&mut p);
                }
            }
            Msg::Sent { request, ok, why } => {
                p.extend_from_slice(&request.to_le_bytes());
                p.push(*ok as u8);
                put_str(&mut p, why);
            }
            Msg::Notice { kind, chat, title, text } => {
                p.push(*kind);
                put_str(&mut p, chat);
                put_str(&mut p, title);
                put_str(&mut p, text);
            }
            Msg::Unknown { .. } => return None,
        }
        if p.len() > MAX_PAYLOAD {
            return None;
        }
        let mut out = Vec::with_capacity(p.len() + 6);
        out.extend_from_slice(&((p.len() + 2) as u32).to_le_bytes());
        out.extend_from_slice(&self.kind().to_le_bytes());
        out.extend_from_slice(&p);
        Some(out)
    }
}

/// CHATS with the first of `chats` that fit one frame (the list's order is the screens': what does not fit is its end).
pub fn chats_fitting(chats: &[Chat]) -> Msg {
    let mut room = MAX_PAYLOAD - 2;
    let n = chats
        .iter()
        .take(u16::MAX as usize)
        .take_while(|c| {
            let s = c.size();
            let fits = s <= room;
            room = room.saturating_sub(s);
            fits
        })
        .count();
    Msg::Chats(chats[..n].to_vec())
}

/// MESSAGES of `chat` with the newest of `messages` (oldest first) that fit one frame, still oldest first.
pub fn messages_fitting(chat: &str, messages: &[Message]) -> Msg {
    let mut room = MAX_PAYLOAD - str_size(chat) - 2;
    let n = messages
        .iter()
        .rev()
        .take(u16::MAX as usize)
        .take_while(|m| {
            let s = m.size();
            let fits = s <= room;
            room = room.saturating_sub(s);
            fits
        })
        .count();
    Msg::Messages {
        chat: cut(chat, MAX_STR).to_string(),
        messages: messages[messages.len() - n..].to_vec(),
    }
}

/// Reads a payload field by field; `done` says whether it was all of it.
struct Reader<'a> {
    p: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let b = self.p.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(b)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    /// A `str`: at most [`MAX_STR`] bytes of UTF-8.
    fn str(&mut self) -> Option<String> {
        let n = self.u16()? as usize;
        if n > MAX_STR {
            return None;
        }
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }

    fn done(&self) -> Option<()> {
        (self.at == self.p.len()).then_some(())
    }
}

fn decode(kind: u16, p: &[u8]) -> Option<Msg> {
    let mut r = Reader { p, at: 0 };
    let m = match kind {
        1 => Msg::Hello {
            version: r.u16()?,
            secret: r.take(32)?.try_into().ok()?,
            pid: r.u32()?,
            xuid: r.u64()?,
        },
        2 => Msg::Welcome {
            version: r.u16()?,
            flags: r.u8()?,
            xuid: r.u64()?,
        },
        9 => Msg::Bye { reason: r.u8()? },
        10 => Msg::Open { chat: r.str()? },
        11 => Msg::Close,
        12 => Msg::Send {
            request: r.u32()?,
            chat: r.str()?,
            text: r.str()?,
        },
        13 => Msg::Read {
            chat: r.str()?,
            max_id: r.i64()?,
        },
        20 => {
            let n = r.u16()?;
            let mut chats = Vec::with_capacity(n.min(1024) as usize);
            for _ in 0..n {
                chats.push(Chat {
                    id: r.str()?,
                    title: r.str()?,
                    last: r.str()?,
                    unread: r.i32()?,
                    last_incoming: r.i64()?,
                    flags: r.u8()?,
                });
            }
            Msg::Chats(chats)
        }
        21 => {
            let chat = r.str()?;
            let n = r.u16()?;
            let mut messages = Vec::with_capacity(n.min(1024) as usize);
            for _ in 0..n {
                messages.push(Message {
                    id: r.i64()?,
                    sender: r.u64()?,
                    gamertag: r.str()?,
                    body: r.str()?,
                    created: r.i64()?,
                    state: r.u8()?,
                });
            }
            Msg::Messages { chat, messages }
        }
        22 => Msg::Sent {
            request: r.u32()?,
            ok: r.u8()? != 0,
            why: r.str()?,
        },
        23 => Msg::Notice {
            kind: r.u8()?,
            chat: r.str()?,
            title: r.str()?,
            text: r.str()?,
        },
        k => return Some(Msg::Unknown { kind: k }),
    };
    r.done()?;
    Some(m)
}

/// The first frame in `buf`.
pub fn frame(buf: &[u8]) -> Framed {
    if buf.len() < 4 {
        return Framed::Partial;
    }
    let n = u32::from_le_bytes(buf[..4].try_into().expect("4 bytes")) as usize;
    if !(2..=MAX_FRAME).contains(&n) {
        return Framed::Bad;
    }
    if buf.len() < 4 + n {
        return Framed::Partial;
    }
    match decode(u16::from_le_bytes([buf[4], buf[5]]), &buf[6..4 + n]) {
        Some(m) => Framed::Msg(m, 4 + n),
        None => Framed::Bad,
    }
}

/// Two secrets compared in constant time.
pub fn same_secret(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Where the Guide finds Encore's link: `<game>/data/bin/fh2mp-chat.txt`, written at Play beside the session file and gone with it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Discovery {
    pub port: u16,
    pub secret: [u8; 32],
}

impl std::fmt::Debug for Discovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Discovery {{ port: {}, secret: .. }}", self.port)
    }
}

impl Discovery {
    /// The file's text: `port=<decimal>` and `secret=<64 lowercase hex>`, each line ending in `\n`.
    pub fn text(&self) -> String {
        let hex: String = self.secret.iter().map(|b| format!("{b:02x}")).collect();
        format!("port={}\nsecret={hex}\n", self.port)
    }

    /// The file read back; None unless it has both lines as [`Discovery::text`] writes them.
    pub fn parse(text: &str) -> Option<Discovery> {
        let (mut port, mut secret) = (None, None);
        for line in text.split_terminator('\n') {
            match line.split_once('=')? {
                ("port", p) if p.bytes().all(|c| c.is_ascii_digit()) => port = p.parse().ok().filter(|&p: &u16| p != 0),
                ("secret", s) if s.len() == 64 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) => {
                    let mut b = [0u8; 32];
                    for (i, x) in b.iter_mut().enumerate() {
                        *x = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
                    }
                    secret = Some(b);
                }
                _ => return None,
            }
        }
        Some(Discovery {
            port: port?,
            secret: secret?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contract's vectors (FH2MP P6, chat link v2), the body `testdata/chat_link.txt` takes in v2: each value below encodes to exactly
    /// its line and decodes back, with or without that file.
    const CONTRACT: &str = "\
hello 3000000001000200000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f92100000010d000000000900
welcome 0d0000000200020001010d000000000900
bye 03000000090003
open 080000000a000400636c7562
close 020000000b00
send 250000000c00070000001000323533333237343739303339393233350b0072656164793f20f09f8f81
read 100000000d000400636c75622a00000000000000
chats 7d000000140002000400636c756213005b4648545d204648324d5020546573746572731c006f6b2c206d6565742061742074686520666573746976616c206875620300000029000000000000000210003235333332373437393033393932333508004465627567466f7808006563686f3a20686901000000090000000000000001
messages 65000000150010003235333332373437393033393932333502000800000000000000010d0000000009000300596f7502006869002e1d6900000000030900000000000000030d00000000090008004465627567466f7808006563686f3a206869032e1d690000000000
sent 15000000160007000000000c004e6f7420667269656e64732e
notice 2900000017000110003235333332373437393033393932333508004465627567466f7808006563686f3a206869
";

    fn lines(text: &str) -> Vec<(String, Vec<u8>)> {
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let (name, hex) = l.split_once(' ').unwrap();
                let bytes = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect();
                (name.to_string(), bytes)
            })
            .collect()
    }

    const ME: u64 = 0x0009_0000_0000_0d01;
    const FOX: u64 = 0x0009_0000_0000_0d03;
    const DM: &str = "2533274790399235";

    fn expected(name: &str) -> Msg {
        let mut secret = [0u8; 32];
        for (i, b) in secret.iter_mut().enumerate() {
            *b = i as u8;
        }
        match name {
            "hello" => Msg::Hello {
                version: 2,
                secret,
                pid: 4242,
                xuid: ME,
            },
            "welcome" => Msg::Welcome {
                version: 2,
                flags: WELCOME_E2E,
                xuid: ME,
            },
            "bye" => Msg::Bye { reason: BYE_PROTOCOL },
            "open" => Msg::Open { chat: "club".into() },
            "close" => Msg::Close,
            "send" => Msg::Send {
                request: 7,
                chat: DM.into(),
                text: "ready? \u{1F3C1}".into(),
            },
            "read" => Msg::Read {
                chat: "club".into(),
                max_id: 42,
            },
            "chats" => Msg::Chats(vec![
                Chat {
                    id: "club".into(),
                    title: "[FHT] FH2MP Testers".into(),
                    last: "ok, meet at the festival hub".into(),
                    unread: 3,
                    last_incoming: 41,
                    flags: CHAT_CLUB,
                },
                Chat {
                    id: DM.into(),
                    title: "DebugFox".into(),
                    last: "echo: hi".into(),
                    unread: 1,
                    last_incoming: 9,
                    flags: CHAT_E2E,
                },
            ]),
            "messages" => Msg::Messages {
                chat: DM.into(),
                messages: vec![
                    Message {
                        id: 8,
                        sender: ME,
                        gamertag: "You".into(),
                        body: "hi".into(),
                        created: 1_763_520_000,
                        state: STATE_SENT,
                    },
                    Message {
                        id: 9,
                        sender: FOX,
                        gamertag: "DebugFox".into(),
                        body: "echo: hi".into(),
                        created: 1_763_520_003,
                        state: STATE_UNREAD,
                    },
                ],
            },
            "sent" => Msg::Sent {
                request: 7,
                ok: false,
                why: "Not friends.".into(),
            },
            "notice" => Msg::Notice {
                kind: NOTICE_DM,
                chat: DM.into(),
                title: "DebugFox".into(),
                text: "echo: hi".into(),
            },
            other => panic!("no expected value for vector {other}"),
        }
    }

    fn check(v: Vec<(String, Vec<u8>)>) {
        assert_eq!(v.len(), 11);
        for (name, bytes) in v {
            let want = expected(&name);
            assert_eq!(want.encode().as_deref(), Some(&bytes[..]), "{name} encodes differently");
            assert_eq!(frame(&bytes), Framed::Msg(want, bytes.len()), "{name} decodes differently");
        }
    }

    #[test]
    fn matches_the_contract_vectors() {
        assert_eq!(DM, FOX.to_string(), "a DM's id is the friend's xuid in decimal");
        check(lines(CONTRACT));
    }

    /// The shared vectors file, once FH2MP's v2 copy is in `testdata/`: the same lines as the contract's. Until then (it still holds v1)
    /// this says so and passes, except where the interop lane asks for the shared files (ENCORE_REQUIRE_INTEROP).
    #[test]
    fn matches_the_shared_vectors_file() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/chat_link.txt");
        let text = std::fs::read_to_string(path).expect("chat_link.txt");
        let v = lines(&text);
        let v2 = v.iter().any(|(n, b)| n == "hello" && b.len() >= 8 && b[6..8] == VERSION.to_le_bytes());
        if !v2 {
            assert!(
                std::env::var_os("ENCORE_REQUIRE_INTEROP").is_none(),
                "testdata/chat_link.txt still holds chat link v1: copy FH2MP's v2 vectors and raise proto/FH2MP_COMMIT"
            );
            eprintln!("testdata/chat_link.txt still holds chat link v1: checked against the contract's vectors only");
            return;
        }
        assert_eq!(v, lines(CONTRACT), "the shared vectors differ from the contract's");
        check(v);
    }

    #[test]
    fn framing() {
        let c = Msg::Close.encode().unwrap();
        let o = Msg::Open { chat: "club".into() }.encode().unwrap();
        let both = [c.clone(), o.clone()].concat();
        assert_eq!(frame(&both[..3]), Framed::Partial);
        assert_eq!(frame(&both[..c.len() - 1]), Framed::Partial);
        assert_eq!(frame(&both), Framed::Msg(Msg::Close, c.len()));
        assert_eq!(frame(&both[c.len()..both.len() - 1]), Framed::Partial);
        assert_eq!(frame(&both[c.len()..]), Framed::Msg(Msg::Open { chat: "club".into() }, o.len()));
        assert_eq!(frame(&[1, 0, 0, 0, 0, 0]), Framed::Bad, "length 1");
        assert_eq!(frame(&[1, 0, 1, 0, 0, 0]), Framed::Bad, "length 65537");
        assert_eq!(
            frame(&[0, 0, 1, 0]),
            Framed::Partial,
            "length 65536 is allowed: the frame is not all here yet"
        );
        assert_eq!(frame(&[2, 0, 0, 0, 77]), Framed::Partial);
        assert_eq!(
            frame(&[4, 0, 0, 0, 77, 0, 9, 9]),
            Framed::Msg(Msg::Unknown { kind: 77 }, 8),
            "skipped by its length"
        );
        // known types decode exactly: a byte too many, a byte too few, a string past its frame, a string over the cap, bad UTF-8
        assert_eq!(frame(&[4, 0, 0, 0, 9, 0, 1, 2]), Framed::Bad, "a BYE of 2 bytes");
        assert_eq!(frame(&[2, 0, 0, 0, 9, 0]), Framed::Bad, "a BYE of none");
        assert_eq!(frame(&[3, 0, 0, 0, 11, 0, 0]), Framed::Bad, "a CLOSE with a payload");
        assert_eq!(frame(&[5, 0, 0, 0, 10, 0, 9, 0, b'c']), Framed::Bad, "a string longer than its frame");
        assert_eq!(frame(&[6, 0, 0, 0, 10, 0, 2, 0, 0xc3, 0x28]), Framed::Bad, "not UTF-8");
        let mut long = vec![0u8; 4];
        long.extend_from_slice(&10u16.to_le_bytes());
        long.extend_from_slice(&((MAX_STR + 1) as u16).to_le_bytes());
        long.extend(std::iter::repeat_n(b'a', MAX_STR + 1));
        let n = (long.len() - 4) as u32;
        long[..4].copy_from_slice(&n.to_le_bytes());
        assert_eq!(frame(&long), Framed::Bad, "a string over 8192 bytes");
        assert_eq!(Msg::Unknown { kind: 77 }.encode(), None);
    }

    /// A text over 8192 bytes goes cut at a UTF-8 boundary: 8190 ASCII bytes and a flag of 4 bytes leave 8190, not half a flag.
    #[test]
    fn strings_are_cut_at_a_character() {
        let text = format!("{}\u{1F3C1}tail", "a".repeat(MAX_STR - 2));
        let f = Msg::Notice {
            kind: NOTICE_CLUB,
            chat: "club".into(),
            title: "Pixelwolf".into(),
            text,
        }
        .encode()
        .unwrap();
        let Framed::Msg(Msg::Notice { text, .. }, _) = frame(&f) else {
            panic!("a notice")
        };
        assert_eq!(text, "a".repeat(MAX_STR - 2));
        assert_eq!(cut("ab\u{e9}", 3), "ab");
        assert_eq!(cut("ab\u{e9}", 4), "ab\u{e9}");
    }

    /// A long conversation keeps its newest messages that fit one frame (65536), oldest first; a long list keeps its first conversations.
    #[test]
    fn lists_fit_one_frame() {
        let msgs: Vec<Message> = (1..=200)
            .map(|i| Message {
                id: i,
                sender: FOX,
                gamertag: "DebugFox".into(),
                body: "x".repeat(1000),
                created: 1_763_520_000 + i,
                state: STATE_SEEN,
            })
            .collect();
        let m = messages_fitting(DM, &msgs);
        let f = m.encode().expect("fits");
        assert!(f.len() <= MAX_FRAME + 4);
        let Msg::Messages { messages, .. } = &m else { panic!() };
        assert!(messages.len() > 50 && messages.len() < 200, "{}", messages.len());
        assert_eq!(messages.last().unwrap().id, 200, "the newest is in");
        assert!(messages.windows(2).all(|w| w[0].id + 1 == w[1].id), "the newest, oldest first");
        let one_more = Msg::Messages {
            chat: DM.into(),
            messages: msgs[200 - messages.len() - 1..].to_vec(),
        };
        assert_eq!(one_more.encode(), None, "one more would not fit");
        assert_eq!(frame(&f), Framed::Msg(m.clone(), f.len()));
        let chats: Vec<Chat> = (0..100)
            .map(|i| Chat {
                id: i.to_string(),
                last: "y".repeat(1000),
                ..Chat::default()
            })
            .collect();
        let Msg::Chats(kept) = chats_fitting(&chats) else { panic!() };
        assert!(kept.len() > 50 && kept.len() < 100);
        assert_eq!(kept[0].id, "0", "the list's start");
        assert!(Msg::Chats(kept).encode().is_some());
        assert_eq!(Msg::Chats(chats).encode(), None);
    }

    #[test]
    fn the_discovery_file() {
        let mut secret = [0u8; 32];
        secret[0] = 0xab;
        secret[31] = 0x01;
        let d = Discovery { port: 50123, secret };
        let t = d.text();
        assert_eq!(t, format!("port=50123\nsecret=ab{}01\n", "0".repeat(60)));
        assert_eq!(Discovery::parse(&t), Some(d));
        assert_eq!(Discovery::parse("port=1\n"), None);
        assert_eq!(Discovery::parse(&t.to_uppercase()), None);
        assert!(!format!("{d:?}").contains("ab0"), "the secret stays out of the logs");
        assert!(same_secret(&secret, &secret));
        assert!(!same_secret(&secret, &[0u8; 32]));
    }
}

//! Discord Rich Presence: the card under the player's name in Discord, set through the Discord client's local RPC socket (IPC). Written
//! from Discord's own documentation of that protocol (discord.com/developers/docs/topics/rpc and the discord-rpc reference client's
//! wire format): each frame is a little-endian u32 opcode, a little-endian u32 length and that many bytes of JSON. The client says
//! HANDSHAKE `{v: 1, client_id}`, Discord answers with a READY dispatch, then each `SET_ACTIVITY {pid, activity}` gets its own answer
//! (`activity: null` takes the card down). Discord listens on `\\.\pipe\discord-ipc-N` on Windows and on a `discord-ipc-N` socket in the
//! runtime or temp folder elsewhere, N = 0..9 for the clients running at once (FH2MP issue 539).

use std::io::{self, Read, Write};

use serde_json::{Value, json};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

/// The longest frame read: Discord's answers are a few hundred bytes.
const MAX_FRAME: usize = 64 * 1024;

/// The Discord application "Encore" (Discord Developer Portal): the name above the card, and the art assets the card's pictures name.
/// An application id is public. Empty: no Rich Presence in this build.
pub const CLIENT_ID: &str = "1573534986932322344";

/// One frame on the wire.
pub fn encode(op: u32, body: &Value) -> Vec<u8> {
    let json = body.to_string();
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}

/// The next frame: (opcode, its JSON).
pub fn read_frame(r: &mut impl Read) -> io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let op = u32::from_le_bytes(head[..4].try_into().unwrap());
    let len = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("a {len}-byte frame")));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    let v = serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok((op, v))
}

/// What Discord said to a SET_ACTIVITY.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Set,
    /// Discord refused this card (its `ERROR` dispatch: code and message); the link itself is fine.
    Refused(i64, String),
}

/// A link to the Discord client, after its handshake.
pub struct Client<S> {
    s: S,
    nonce: u64,
}

impl<S: Read + Write> Client<S> {
    /// HANDSHAKE, then Discord's READY.
    pub fn handshake(mut s: S, client_id: &str) -> io::Result<Client<S>> {
        s.write_all(&encode(OP_HANDSHAKE, &json!({"v": 1, "client_id": client_id})))?;
        s.flush()?;
        let mut c = Client { s, nonce: 0 };
        let v = c.answer()?;
        if v["evt"] == "READY" {
            Ok(c)
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Discord answered the handshake with {v}"),
            ))
        }
    }

    /// The card to show for process `pid` (Discord ties it to that process and takes it down when it ends), or None to take it down.
    pub fn set_activity(&mut self, pid: u32, activity: Option<&Value>) -> io::Result<Answer> {
        self.nonce += 1;
        let body = json!({"cmd": "SET_ACTIVITY", "args": {"pid": pid, "activity": activity}, "nonce": self.nonce.to_string()});
        self.s.write_all(&encode(OP_FRAME, &body))?;
        self.s.flush()?;
        let v = self.answer()?;
        Ok(if v["evt"] == "ERROR" {
            Answer::Refused(
                v["data"]["code"].as_i64().unwrap_or(0),
                v["data"]["message"].as_str().unwrap_or("").to_string(),
            )
        } else {
            Answer::Set
        })
    }

    /// The next dispatch, answering pings on the way; CLOSE is an error (Discord closes on a bad client id, and when it quits).
    fn answer(&mut self) -> io::Result<Value> {
        loop {
            let (op, v) = read_frame(&mut self.s)?;
            match op {
                OP_FRAME => return Ok(v),
                OP_PING => {
                    self.s.write_all(&encode(OP_PONG, &v))?;
                    self.s.flush()?;
                }
                OP_CLOSE => {
                    let why = v["message"].as_str().unwrap_or("closed").to_string();
                    return Err(io::Error::new(io::ErrorKind::ConnectionAborted, why));
                }
                _ => {}
            }
        }
    }
}

/// A link to Discord on whatever carries it here.
pub trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// The Discord clients' sockets, in the order Discord numbers them.
pub fn endpoints() -> Vec<std::path::PathBuf> {
    #[cfg(windows)]
    {
        (0..10).map(|n| std::path::PathBuf::from(format!(r"\\.\pipe\discord-ipc-{n}"))).collect()
    }
    #[cfg(unix)]
    {
        let mut dirs: Vec<std::path::PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
            .iter()
            .filter_map(|k| std::env::var_os(k).filter(|v| !v.is_empty()))
            .map(Into::into)
            .collect();
        dirs.push("/tmp".into());
        dirs.dedup();
        // Discord itself, then its Flatpak and Snap packages, which keep the socket in a folder of their own
        let subs = ["", "app/com.discordapp.Discord", "snap.discord"];
        let mut out = vec![];
        for n in 0..10 {
            for d in &dirs {
                for s in subs {
                    out.push(d.join(s).join(format!("discord-ipc-{n}")));
                }
            }
        }
        out
    }
}

fn open(path: &std::path::Path) -> io::Result<Box<dyn Stream>> {
    #[cfg(windows)]
    {
        Ok(Box::new(std::fs::OpenOptions::new().read(true).write(true).open(path)?))
    }
    #[cfg(unix)]
    {
        let s = std::os::unix::net::UnixStream::connect(path)?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
        Ok(Box::new(s))
    }
}

/// The first running Discord client that takes the handshake. NotFound when none is running.
pub fn connect(client_id: &str) -> io::Result<Client<Box<dyn Stream>>> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "Discord is not running");
    for p in endpoints() {
        match open(&p) {
            Ok(s) => match Client::handshake(s, client_id) {
                Ok(c) => return Ok(c),
                Err(e) => last = e,
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Discord in memory: what it will say, and what it was told.
    struct Fake {
        says: Cursor<Vec<u8>>,
        told: Vec<u8>,
    }

    impl Fake {
        fn new(frames: &[(u32, Value)]) -> Fake {
            Fake {
                says: Cursor::new(frames.iter().flat_map(|(op, v)| encode(*op, v)).collect()),
                told: vec![],
            }
        }

        fn told(&self) -> Vec<(u32, Value)> {
            let mut r = Cursor::new(self.told.clone());
            std::iter::from_fn(|| read_frame(&mut r).ok()).collect()
        }
    }

    impl Read for Fake {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.says.read(b)
        }
    }

    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.told.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn ready() -> (u32, Value) {
        (OP_FRAME, json!({"cmd": "DISPATCH", "evt": "READY", "data": {"v": 1}}))
    }

    #[test]
    fn a_frame_is_opcode_length_and_json() {
        assert_eq!(
            encode(OP_HANDSHAKE, &json!({"v": 1})),
            b"\x00\x00\x00\x00\x07\x00\x00\x00{\"v\":1}".to_vec()
        );
        let (op, v) = read_frame(&mut Cursor::new(encode(OP_PONG, &json!({"a": [1, 2]})))).unwrap();
        assert_eq!((op, v), (OP_PONG, json!({"a": [1, 2]})));
    }

    #[test]
    fn a_huge_frame_is_refused() {
        let mut b = OP_FRAME.to_le_bytes().to_vec();
        b.extend_from_slice(&(10_000_000u32).to_le_bytes());
        assert_eq!(read_frame(&mut Cursor::new(b)).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn handshake_then_a_card_then_none() {
        let set = (OP_FRAME, json!({"cmd": "SET_ACTIVITY", "evt": null, "data": {}}));
        let fake = Fake::new(&[ready(), set.clone(), (OP_PING, json!({"p": 1})), set]);
        let mut c = Client::handshake(fake, "123").unwrap();
        let card = json!({"details": "In Launcher"});
        assert_eq!(c.set_activity(42, Some(&card)).unwrap(), Answer::Set);
        assert_eq!(c.set_activity(42, None).unwrap(), Answer::Set);
        let told = c.s.told();
        assert_eq!(told[0], (OP_HANDSHAKE, json!({"v": 1, "client_id": "123"})));
        assert_eq!(told[1].0, OP_FRAME);
        assert_eq!(told[1].1["cmd"], "SET_ACTIVITY");
        assert_eq!(told[1].1["args"], json!({"pid": 42, "activity": card}));
        assert_eq!(told[2].1["args"], json!({"pid": 42, "activity": null}));
        assert_ne!(told[1].1["nonce"], told[2].1["nonce"]);
        // the ping before the second answer got its pong, with the ping's own data
        assert_eq!(told[3], (OP_PONG, json!({"p": 1})));
    }

    #[test]
    fn a_refused_card_and_a_closed_link() {
        let err = (
            OP_FRAME,
            json!({"cmd": "SET_ACTIVITY", "evt": "ERROR", "data": {"code": 4000, "message": "bad state"}}),
        );
        let mut c = Client::handshake(Fake::new(&[ready(), err]), "1").unwrap();
        assert_eq!(c.set_activity(1, Some(&json!({}))).unwrap(), Answer::Refused(4000, "bad state".into()));
        let closed = Fake::new(&[(OP_CLOSE, json!({"code": 4000, "message": "Invalid Client ID"}))]);
        let e = Client::handshake(closed, "nope").err().unwrap();
        assert_eq!(e.kind(), io::ErrorKind::ConnectionAborted);
        assert_eq!(e.to_string(), "Invalid Client ID");
    }
}

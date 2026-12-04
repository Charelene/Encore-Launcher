//! The end-to-end DMs' local history, on this PC only (board item "MTProto chat P3"): SQLite (rusqlite with its bundled SQLite) at
//! `<config>/chat/history.db`. Every message's text and franking key, every secret chat's keys and counters, the messages kept to answer
//! a Resend and the friends' pinned device keys are sealed with XChaCha20-Poly1305 (RustCrypto's chacha20poly1305) under the 32-byte store
//! key (keystore `ChatSecret::Store`), each bound to its row by the associated data, so a sealed value moved to another row does not open.
//! What stays readable on disk: with whom, when, which way and in what state a message is, and the gamertags.
//!
//! Rows belong to an owner (the account's public key, hex), so a second account on the PC sees only its own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rusqlite::{Connection, OptionalExtension, params};
use zeroize::Zeroizing;

/// A sealed value, opened (wiped when dropped).
pub type Sealed = Zeroizing<Vec<u8>>;

/// How many sent messages a chat keeps to answer a Resend (contract 2.5).
pub const KEPT: i64 = 100;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (owner TEXT NOT NULL, k TEXT NOT NULL, v INTEGER NOT NULL, PRIMARY KEY (owner, k));
CREATE TABLE IF NOT EXISTS ident (owner TEXT NOT NULL PRIMARY KEY, me INTEGER NOT NULL, realm TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pins (owner TEXT NOT NULL, user_id INTEGER NOT NULL, sealed BLOB NOT NULL, PRIMARY KEY (owner, user_id));
CREATE TABLE IF NOT EXISTS chats (owner TEXT NOT NULL, chat_id INTEGER NOT NULL, peer INTEGER NOT NULL, sealed BLOB NOT NULL,
    PRIMARY KEY (owner, chat_id));
CREATE TABLE IF NOT EXISTS kept (owner TEXT NOT NULL, chat_id INTEGER NOT NULL, out_seq INTEGER NOT NULL, sealed BLOB NOT NULL,
    PRIMARY KEY (owner, chat_id, out_seq));
CREATE TABLE IF NOT EXISTS peers (owner TEXT NOT NULL, user_id INTEGER NOT NULL, gamertag TEXT NOT NULL, PRIMARY KEY (owner, user_id));
CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY AUTOINCREMENT, owner TEXT NOT NULL, peer INTEGER NOT NULL,
    chat_id INTEGER NOT NULL, random_id INTEGER NOT NULL, outgoing INTEGER NOT NULL, date INTEGER NOT NULL, state INTEGER NOT NULL,
    sealed BLOB NOT NULL);
CREATE INDEX IF NOT EXISTS messages_peer ON messages (owner, peer, id);
CREATE INDEX IF NOT EXISTS messages_random ON messages (owner, peer, random_id);
CREATE TABLE IF NOT EXISTS aliases (owner TEXT NOT NULL, peer INTEGER NOT NULL, random_id INTEGER NOT NULL, row INTEGER NOT NULL,
    PRIMARY KEY (owner, peer, random_id));
";

/// Where a message stands: outgoing ones go Sending -> Sent -> Read (or Failed), incoming ones are Unread until the player reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsgState {
    Sending,
    Sent,
    Read,
    Failed,
    Unread,
    Seen,
}

impl MsgState {
    fn code(self) -> i64 {
        match self {
            MsgState::Sending => 0,
            MsgState::Sent => 1,
            MsgState::Read => 2,
            MsgState::Failed => 3,
            MsgState::Unread => 10,
            MsgState::Seen => 11,
        }
    }

    fn from_code(c: i64) -> MsgState {
        match c {
            0 => MsgState::Sending,
            1 => MsgState::Sent,
            2 => MsgState::Read,
            3 => MsgState::Failed,
            10 => MsgState::Unread,
            _ => MsgState::Seen,
        }
    }
}

/// One message as kept on this PC.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// This PC's id: increasing in the order messages were kept.
    pub id: i64,
    pub peer: i64,
    /// The secret chat it went over (0 while an outgoing one waits for a chat).
    pub chat_id: i32,
    pub random_id: i64,
    pub outgoing: bool,
    /// Seconds since 1970: the server's date once it relayed the message, before that this PC's.
    pub date: i32,
    pub state: MsgState,
    pub text: String,
    /// An incoming message's franking key (for a report); empty for outgoing ones.
    pub franking_key: Vec<u8>,
}

/// A conversation in the list: the peer, its newest message and how many from the peer are unread.
#[derive(Clone, Debug, PartialEq)]
pub struct Conversation {
    pub peer: i64,
    pub last: Row,
    pub unread: i64,
}

fn e(e: rusqlite::Error) -> String {
    format!("history.db: {e}")
}

pub struct Store {
    db: Mutex<Connection>,
    cipher: XChaCha20Poly1305,
    owner: String,
}

impl Store {
    /// Opens (or makes) the history file; on Unix it is made private (0600) before SQLite writes to it.
    pub fn open(path: &Path, key: &[u8; 32], owner: &str) -> Result<Store, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(path);
        }
        Store::with(Connection::open(path).map_err(e)?, key, owner)
    }

    /// A store in memory (tests).
    pub fn in_memory(key: &[u8; 32], owner: &str) -> Result<Store, String> {
        Store::with(Connection::open_in_memory().map_err(e)?, key, owner)
    }

    fn with(db: Connection, key: &[u8; 32], owner: &str) -> Result<Store, String> {
        // deleted rows (old keys, discarded chats) are overwritten in the file, not left in free pages
        db.execute_batch("PRAGMA secure_delete = ON;").map_err(e)?;
        db.execute_batch(SCHEMA).map_err(e)?;
        let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| "store key is not 32 bytes".to_string())?;
        Ok(Store {
            db: Mutex::new(db),
            cipher,
            owner: owner.to_string(),
        })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The peers with outgoing messages not relayed yet.
    pub fn sending_peers(&self) -> Result<Vec<i64>, String> {
        let db = self.db();
        let mut st = db
            .prepare("SELECT DISTINCT peer FROM messages WHERE owner = ?1 AND outgoing = 1 AND state = 0")
            .map_err(e)?;
        st.query_map(params![self.owner], |r| r.get(0))
            .map_err(e)?
            .collect::<Result<_, _>>()
            .map_err(e)
    }

    fn aad(&self, table: &str, key: &[i64]) -> Vec<u8> {
        let mut a = format!("encore-dm-v1\0{table}\0{}\0", self.owner).into_bytes();
        for k in key {
            a.extend_from_slice(&k.to_le_bytes());
        }
        a
    }

    /// nonce(24) || ciphertext || tag(16).
    fn seal(&self, aad: &[u8], plain: &[u8]) -> Vec<u8> {
        let mut n = [0u8; 24];
        getrandom::fill(&mut n).expect("the system's random source");
        let nonce = XNonce::from(n);
        let ct = self
            .cipher
            .encrypt(&nonce, Payload { msg: plain, aad })
            .expect("XChaCha20-Poly1305 seals any length");
        let mut out = n.to_vec();
        out.extend_from_slice(&ct);
        out
    }

    fn unseal(&self, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
        if sealed.len() < 24 + 16 {
            return Err("a sealed row is too short".into());
        }
        let nonce = XNonce::from(<[u8; 24]>::try_from(&sealed[..24]).unwrap());
        self.cipher
            .decrypt(&nonce, Payload { msg: &sealed[24..], aad })
            .map(Zeroizing::new)
            .map_err(|_| "a sealed row does not open (another store key, or moved)".to_string())
    }

    /// Runs `f` as one transaction (a savepoint, so it nests): everything it wrote stays, or nothing.
    ///
    /// The lock on the connection is not held across `f` (its writes take it each), so this holds while one task owns the store, as
    /// chat.rs's dm_task owns the Manager that owns it: a second user of the store during `f` would write inside this savepoint. The
    /// one name nests: RELEASE and ROLLBACK TO take the newest savepoint of that name (SQLite's savepoint stack).
    pub fn atomically<T>(&self, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.db().execute_batch("SAVEPOINT dm").map_err(e)?;
        match f() {
            Ok(v) => {
                self.db().execute_batch("RELEASE dm").map_err(e)?;
                Ok(v)
            }
            Err(err) => {
                let _ = self.db().execute_batch("ROLLBACK TO dm; RELEASE dm");
                Err(err)
            }
        }
    }

    // --- meta ---

    /// Who the account is on which server (its xuid and the realm), as the last sign-in said: the updates a session catches up on come
    /// before it says so again.
    pub fn identity(&self) -> Option<(i64, String)> {
        self.db()
            .query_row("SELECT me, realm FROM ident WHERE owner = ?1", params![self.owner], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_identity(&self, me: i64, realm: &str) -> Result<(), String> {
        self.db()
            .execute(
                "INSERT INTO ident (owner, me, realm) VALUES (?1, ?2, ?3) ON CONFLICT (owner) DO UPDATE SET me = excluded.me, realm = excluded.realm",
                params![self.owner, me, realm],
            )
            .map_err(e)?;
        Ok(())
    }

    /// The account's update sequence the history is current to.
    pub fn pts(&self) -> Option<i32> {
        self.db()
            .query_row("SELECT v FROM meta WHERE owner = ?1 AND k = 'pts'", params![self.owner], |r| {
                r.get::<_, i64>(0)
            })
            .optional()
            .ok()
            .flatten()
            .map(|v| v as i32)
    }

    pub fn set_pts(&self, pts: i32) -> Result<(), String> {
        self.db()
            .execute(
                "INSERT INTO meta (owner, k, v) VALUES (?1, 'pts', ?2) ON CONFLICT (owner, k) DO UPDATE SET v = excluded.v",
                params![self.owner, pts as i64],
            )
            .map_err(e)?;
        Ok(())
    }

    // --- sealed blobs: pins, chats, kept messages ---

    pub fn put_pin(&self, user: i64, blob: &[u8]) -> Result<(), String> {
        let sealed = self.seal(&self.aad("pins", &[user]), blob);
        self.db()
            .execute(
                "INSERT INTO pins (owner, user_id, sealed) VALUES (?1, ?2, ?3) ON CONFLICT (owner, user_id) DO UPDATE SET sealed = excluded.sealed",
                params![self.owner, user, sealed],
            )
            .map_err(e)?;
        Ok(())
    }

    pub fn pins(&self) -> Result<Vec<(i64, Sealed)>, String> {
        let db = self.db();
        let mut st = db.prepare("SELECT user_id, sealed FROM pins WHERE owner = ?1").map_err(e)?;
        let rows = st
            .query_map(params![self.owner], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))
            .map_err(e)?;
        let mut out = Vec::new();
        for r in rows {
            let (user, sealed) = r.map_err(e)?;
            out.push((user, self.unseal(&self.aad("pins", &[user]), &sealed)?));
        }
        Ok(out)
    }

    pub fn put_chat(&self, chat_id: i32, peer: i64, blob: &[u8]) -> Result<(), String> {
        let sealed = self.seal(&self.aad("chats", &[chat_id as i64, peer]), blob);
        self.db()
            .execute(
                "INSERT INTO chats (owner, chat_id, peer, sealed) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (owner, chat_id) DO UPDATE SET peer = excluded.peer, sealed = excluded.sealed",
                params![self.owner, chat_id, peer, sealed],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Every secret chat: (chat_id, peer, its state).
    pub fn chats(&self) -> Result<Vec<(i32, i64, Sealed)>, String> {
        let db = self.db();
        let mut st = db.prepare("SELECT chat_id, peer, sealed FROM chats WHERE owner = ?1").map_err(e)?;
        let rows = st
            .query_map(params![self.owner], |r| {
                Ok((r.get::<_, i32>(0)?, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?))
            })
            .map_err(e)?;
        let mut out = Vec::new();
        for r in rows {
            let (chat, peer, sealed) = r.map_err(e)?;
            out.push((chat, peer, self.unseal(&self.aad("chats", &[chat as i64, peer]), &sealed)?));
        }
        Ok(out)
    }

    /// A chat goes, with the messages it kept for Resend.
    pub fn delete_chat(&self, chat_id: i32) -> Result<(), String> {
        self.db()
            .execute("DELETE FROM chats WHERE owner = ?1 AND chat_id = ?2", params![self.owner, chat_id])
            .map_err(e)?;
        self.db()
            .execute("DELETE FROM kept WHERE owner = ?1 AND chat_id = ?2", params![self.owner, chat_id])
            .map_err(e)?;
        Ok(())
    }

    /// A sent message kept to answer a Resend; only the newest `KEPT` of a chat stay.
    pub fn put_kept(&self, chat_id: i32, out_seq: i32, blob: &[u8]) -> Result<(), String> {
        let sealed = self.seal(&self.aad("kept", &[chat_id as i64, out_seq as i64]), blob);
        self.db()
            .execute(
                "INSERT INTO kept (owner, chat_id, out_seq, sealed) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (owner, chat_id, out_seq) DO UPDATE SET sealed = excluded.sealed",
                params![self.owner, chat_id, out_seq, sealed],
            )
            .map_err(e)?;
        self.db()
            .execute(
                "DELETE FROM kept WHERE owner = ?1 AND chat_id = ?2 AND out_seq NOT IN
                 (SELECT out_seq FROM kept WHERE owner = ?1 AND chat_id = ?2 ORDER BY out_seq DESC LIMIT ?3)",
                params![self.owner, chat_id, KEPT],
            )
            .map_err(e)?;
        Ok(())
    }

    /// The kept messages with out_seq_no in start..=end, in order.
    pub fn kept(&self, chat_id: i32, start: i32, end: i32) -> Result<Vec<(i32, Sealed)>, String> {
        let db = self.db();
        let mut st = db
            .prepare("SELECT out_seq, sealed FROM kept WHERE owner = ?1 AND chat_id = ?2 AND out_seq BETWEEN ?3 AND ?4 ORDER BY out_seq")
            .map_err(e)?;
        let rows = st
            .query_map(params![self.owner, chat_id, start, end], |r| {
                Ok((r.get::<_, i32>(0)?, r.get::<_, Vec<u8>>(1)?))
            })
            .map_err(e)?;
        let mut out = Vec::new();
        for r in rows {
            let (seq, sealed) = r.map_err(e)?;
            out.push((seq, self.unseal(&self.aad("kept", &[chat_id as i64, seq as i64]), &sealed)?));
        }
        Ok(out)
    }

    // --- gamertags ---

    pub fn set_gamertag(&self, user: i64, tag: &str) -> Result<(), String> {
        self.db()
            .execute(
                "INSERT INTO peers (owner, user_id, gamertag) VALUES (?1, ?2, ?3)
                 ON CONFLICT (owner, user_id) DO UPDATE SET gamertag = excluded.gamertag",
                params![self.owner, user, tag],
            )
            .map_err(e)?;
        Ok(())
    }

    pub fn gamertags(&self) -> Result<HashMap<i64, String>, String> {
        let db = self.db();
        let mut st = db.prepare("SELECT user_id, gamertag FROM peers WHERE owner = ?1").map_err(e)?;
        let rows = st
            .query_map(params![self.owner], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    // --- messages ---

    fn body(&self, id: i64, text: &str, franking_key: &[u8]) -> Vec<u8> {
        let plain = Zeroizing::new(serde_json::json!({"t": text, "k": B64.encode(franking_key)}).to_string());
        self.seal(&self.aad("messages", &[id]), plain.as_bytes())
    }

    /// Keeps a message. -> its id on this PC.
    #[allow(clippy::too_many_arguments)]
    pub fn add_message(
        &self,
        peer: i64,
        chat_id: i32,
        random_id: i64,
        outgoing: bool,
        date: i32,
        state: MsgState,
        text: &str,
        franking_key: &[u8],
    ) -> Result<i64, String> {
        self.atomically(|| {
            self.db()
                .execute(
                    "INSERT INTO messages (owner, peer, chat_id, random_id, outgoing, date, state, sealed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, x'')",
                    params![self.owner, peer, chat_id, random_id, outgoing, date, state.code()],
                )
                .map_err(e)?;
            let id = self.db().last_insert_rowid();
            self.db()
                .execute(
                    "UPDATE messages SET sealed = ?1 WHERE id = ?2",
                    params![self.body(id, text, franking_key), id],
                )
                .map_err(e)?;
            Ok(id)
        })
    }

    fn row(&self, r: &rusqlite::Row<'_>) -> rusqlite::Result<(Row, Vec<u8>)> {
        Ok((
            Row {
                id: r.get(0)?,
                peer: r.get(1)?,
                chat_id: r.get(2)?,
                random_id: r.get(3)?,
                outgoing: r.get(4)?,
                date: r.get(5)?,
                state: MsgState::from_code(r.get(6)?),
                text: String::new(),
                franking_key: Vec::new(),
            },
            r.get(7)?,
        ))
    }

    fn open_row(&self, (mut row, sealed): (Row, Vec<u8>)) -> Result<Row, String> {
        let plain = self.unseal(&self.aad("messages", &[row.id]), &sealed)?;
        let v: serde_json::Value = serde_json::from_slice(&plain).map_err(|_| "a sealed message is not JSON".to_string())?;
        row.text = v["t"].as_str().unwrap_or_default().to_string();
        row.franking_key = B64.decode(v["k"].as_str().unwrap_or_default()).unwrap_or_default();
        Ok(row)
    }

    fn query(&self, sql_where: &str, args: impl rusqlite::Params) -> Result<Vec<Row>, String> {
        let sql = format!("SELECT id, peer, chat_id, random_id, outgoing, date, state, sealed FROM messages WHERE {sql_where}");
        let db = self.db();
        let mut st = db.prepare(&sql).map_err(e)?;
        let rows = st.query_map(args, |r| self.row(r)).map_err(e)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(self.open_row(r.map_err(e)?)?);
        }
        Ok(out)
    }

    pub fn message(&self, id: i64) -> Result<Option<Row>, String> {
        Ok(self.query("owner = ?1 AND id = ?2", params![self.owner, id])?.pop())
    }

    /// The newest `limit` messages with `peer`, oldest first.
    pub fn history(&self, peer: i64, limit: i64) -> Result<Vec<Row>, String> {
        let mut v = self.query("owner = ?1 AND peer = ?2 ORDER BY id DESC LIMIT ?3", params![self.owner, peer, limit])?;
        v.reverse();
        Ok(v)
    }

    /// Outgoing messages to `peer` that were not relayed yet, oldest first.
    pub fn sending(&self, peer: i64) -> Result<Vec<Row>, String> {
        self.query(
            "owner = ?1 AND peer = ?2 AND outgoing = 1 AND state = 0 ORDER BY id",
            params![self.owner, peer],
        )
    }

    /// Every conversation, the most recent first.
    pub fn conversations(&self) -> Result<Vec<Conversation>, String> {
        let heads = {
            let db = self.db();
            let mut st = db
                .prepare(
                    "SELECT peer, MAX(id), SUM(CASE WHEN state = 10 THEN 1 ELSE 0 END) FROM messages WHERE owner = ?1 GROUP BY peer ORDER BY MAX(id) DESC",
                )
                .map_err(e)?;
            st.query_map(params![self.owner], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?
        };
        let mut out = Vec::new();
        for (peer, last, unread) in heads {
            if let Some(last) = self.message(last)? {
                out.push(Conversation { peer, last, unread });
            }
        }
        Ok(out)
    }

    pub fn set_state(&self, id: i64, state: MsgState) -> Result<(), String> {
        self.db()
            .execute(
                "UPDATE messages SET state = ?1 WHERE owner = ?2 AND id = ?3",
                params![state.code(), self.owner, id],
            )
            .map_err(e)?;
        Ok(())
    }

    /// An outgoing message the server relayed: its chat and the server's date (its random_id stays the first one it went out under).
    pub fn set_sent(&self, id: i64, chat_id: i32, date: i32) -> Result<(), String> {
        self.db()
            .execute(
                "UPDATE messages SET chat_id = ?1, date = ?2, state = CASE WHEN state = 2 THEN 2 ELSE 1 END WHERE owner = ?3 AND id = ?4",
                params![chat_id, date, self.owner, id],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Another random_id an outgoing message went out under (a Resend answer has a fresh one), so a read receipt naming it lands.
    pub fn add_alias(&self, id: i64, peer: i64, random_id: i64) -> Result<(), String> {
        self.db()
            .execute(
                "INSERT OR REPLACE INTO aliases (owner, peer, random_id, row) VALUES (?1, ?2, ?3, ?4)",
                params![self.owner, peer, random_id, id],
            )
            .map_err(e)?;
        Ok(())
    }

    /// An outgoing message sealed on a chat, before the server relayed it.
    pub fn set_chat(&self, id: i64, chat_id: i32, random_id: i64) -> Result<(), String> {
        self.db()
            .execute(
                "UPDATE messages SET chat_id = ?1, random_id = ?2 WHERE owner = ?3 AND id = ?4",
                params![chat_id, random_id, self.owner, id],
            )
            .map_err(e)?;
        Ok(())
    }

    /// The incoming messages from `peer` up to `max_id` that were unread, now read. -> those.
    pub fn mark_seen(&self, peer: i64, max_id: i64) -> Result<Vec<Row>, String> {
        let rows = self.query(
            "owner = ?1 AND peer = ?2 AND outgoing = 0 AND state = 10 AND id <= ?3 ORDER BY id",
            params![self.owner, peer, max_id],
        )?;
        for r in &rows {
            self.set_state(r.id, MsgState::Seen)?;
        }
        Ok(rows)
    }

    /// The peer read our messages with these random_ids. -> the ids that changed.
    pub fn mark_read_out(&self, peer: i64, random_ids: &[i64]) -> Result<Vec<i64>, String> {
        let mut changed = Vec::new();
        for rid in random_ids {
            let ids: Vec<i64> = self
                .db()
                .prepare(
                    "SELECT id FROM messages WHERE owner = ?1 AND peer = ?2 AND outgoing = 1 AND state IN (0, 1) AND (random_id = ?3 OR id IN
                     (SELECT row FROM aliases WHERE owner = ?1 AND peer = ?2 AND random_id = ?3))",
                )
                .map_err(e)?
                .query_map(params![self.owner, peer, rid], |r| r.get(0))
                .map_err(e)?
                .collect::<Result<_, _>>()
                .map_err(e)?;
            for id in ids {
                self.set_state(id, MsgState::Read)?;
                changed.push(id);
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("encore-dmstore-{name}-{}", std::process::id()))
    }

    #[test]
    fn texts_and_blobs_are_sealed_on_disk_and_open_again() {
        let dir = tmp("seal");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("chat").join("history.db");
        let key = [9u8; 32];
        {
            let s = Store::open(&path, &key, "aa").unwrap();
            let id = s
                .add_message(5, 7, 11, false, 1000, MsgState::Unread, "meet at the festival hub", &[3; 32])
                .unwrap();
            s.put_chat(7, 5, b"chat key material 0123456789").unwrap();
            s.put_pin(5, b"pinned device key").unwrap();
            s.put_kept(7, 0, b"kept for resend").unwrap();
            s.set_pts(42).unwrap();
            assert_eq!(s.message(id).unwrap().unwrap().text, "meet at the festival hub");
        }
        let raw = std::fs::read(&path).unwrap();
        for plain in [
            &b"meet at the festival hub"[..],
            b"chat key material",
            b"pinned device key",
            b"kept for resend",
        ] {
            assert!(
                !raw.windows(plain.len()).any(|w| w == plain),
                "{:?} is readable on disk",
                String::from_utf8_lossy(plain)
            );
        }
        let s = Store::open(&path, &key, "aa").unwrap();
        assert_eq!(s.pts(), Some(42));
        let h = s.history(5, 10).unwrap();
        assert_eq!(
            (h.len(), h[0].text.as_str(), h[0].franking_key.as_slice()),
            (1, "meet at the festival hub", &[3u8; 32][..])
        );
        assert_eq!(&**s.chats().unwrap()[0].2, b"chat key material 0123456789");
        assert_eq!(&*s.pins().unwrap()[0].1, b"pinned device key");
        assert_eq!(&*s.kept(7, 0, 10).unwrap()[0].1, b"kept for resend");
        // another owner sees nothing; another key opens nothing
        let other = Store::open(&path, &key, "bb").unwrap();
        assert!(other.history(5, 10).unwrap().is_empty() && other.pts().is_none());
        let wrong = Store::open(&path, &[8u8; 32], "aa").unwrap();
        assert!(wrong.history(5, 10).is_err());
        drop((s, other, wrong));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_sealed_value_moved_to_another_row_does_not_open() {
        let s = Store::in_memory(&[1; 32], "aa").unwrap();
        let a = s.add_message(5, 1, 1, true, 1, MsgState::Sent, "first", &[]).unwrap();
        let b = s.add_message(5, 1, 2, true, 2, MsgState::Sent, "second", &[]).unwrap();
        s.db()
            .execute(
                "UPDATE messages SET sealed = (SELECT sealed FROM messages WHERE id = ?1) WHERE id = ?2",
                params![a, b],
            )
            .unwrap();
        assert!(s.message(b).is_err());
        assert_eq!(s.message(a).unwrap().unwrap().text, "first");
    }

    #[test]
    fn conversations_states_and_the_kept_window() {
        let s = Store::in_memory(&[2; 32], "aa").unwrap();
        let o = s.add_message(5, 0, 100, true, 10, MsgState::Sending, "hi", &[]).unwrap();
        let i1 = s.add_message(5, 1, 200, false, 11, MsgState::Unread, "yo", &[1; 32]).unwrap();
        let i2 = s.add_message(5, 1, 201, false, 12, MsgState::Unread, "there?", &[2; 32]).unwrap();
        s.add_message(6, 2, 300, false, 13, MsgState::Unread, "other friend", &[3; 32]).unwrap();
        assert_eq!(s.sending(5).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), vec![o]);
        let convs = s.conversations().unwrap();
        assert_eq!(convs.iter().map(|c| (c.peer, c.unread)).collect::<Vec<_>>(), vec![(6, 1), (5, 2)]);
        assert_eq!(convs[1].last.id, i2);
        assert_eq!(s.mark_seen(5, i1).unwrap().len(), 1);
        assert_eq!(s.conversations().unwrap()[1].unread, 1);
        s.set_chat(o, 1, 101).unwrap();
        s.set_sent(o, 1, 20).unwrap();
        assert_eq!(s.message(o).unwrap().unwrap().state, MsgState::Sent);
        assert_eq!(
            s.mark_read_out(5, &[100]).unwrap(),
            Vec::<i64>::new(),
            "the random_id before it was sealed no longer names it"
        );
        // a resent copy under a fresh random_id: a receipt naming either lands
        s.add_alias(o, 5, 102).unwrap();
        assert_eq!(s.mark_read_out(5, &[102]).unwrap(), vec![o]);
        assert_eq!(s.message(o).unwrap().unwrap().state, MsgState::Read);
        assert_eq!(s.mark_read_out(5, &[101]).unwrap(), Vec::<i64>::new(), "read once");
        for seq in 0..150 {
            s.put_kept(1, seq * 2, &[seq as u8]).unwrap();
        }
        let kept = s.kept(1, 0, 1000).unwrap();
        assert_eq!(kept.len(), KEPT as usize);
        assert_eq!(kept[0].0, 100, "the oldest 50 went");
        s.delete_chat(1).unwrap();
        assert!(s.kept(1, 0, 1000).unwrap().is_empty());
        // a failed transaction leaves nothing
        let r: Result<(), String> = s.atomically(|| {
            s.set_pts(9)?;
            Err("no".into())
        });
        assert!(r.is_err() && s.pts().is_none());
    }
}

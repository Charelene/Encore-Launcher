//! The end-to-end DMs' secret chat manager (board item "MTProto chat P3"): this install's chat device (registered after every sign-in),
//! the friends' device keys pinned on first use, secret chats requested and accepted (signed DH on the pinned group, contract 2.2-2.3),
//! messages sealed and opened in sequence order with Resend, re-keying, discards, franking commitments and reports, and the history kept on
//! this PC only, sealed (`dmstore.rs`). The scheme is Telegram's end-to-end encryption on our own schema; the crypto is
//! `fh2mp_mtproto::secret`. It runs on the chat service's runtime (`chat.rs`), one input at a time, so a chat's state never races.
//!
//! The server never gets a key, a secret or a text: only sealed bytes, public DH values with their device signatures, and commitments.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::SigningKey;
use fh2mp_mtproto::secret::{self, Exchange, KeyStep, Keys, Order, Parties, Role, Secret, Seq};
use fh2mp_mtproto::tl::{Deserializable, RemoteCall, Serializable, enums, functions, types};
use fh2mp_mtproto::{Client, Error};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use zeroize::Zeroizing;

use crate::dmstore::{MsgState, Row, Store};

/// A DM's text: 1 to 2000 characters, as the club's.
pub const MAX_CHARS: usize = 2000;
/// How many of a conversation's newest messages a load shows.
pub const HISTORY_PAGE: i64 = 200;
/// Held messages after a gap before the chat is given up (contract 2.5).
const HELD_MAX: usize = 100;

// --- what the screens get ---

/// Whether this PC can send and receive DMs.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum DeviceState {
    #[default]
    Unknown,
    /// This install's chat device is the account's current one.
    Registered,
    /// Why not (the server refused the device, the keyring or the history cannot be used, another PC took over).
    Unavailable(String),
}

/// The secret chat under a conversation.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum DmLink {
    /// None yet (one is requested with the first message, or when the conversation opens).
    #[default]
    None,
    /// Requested, waiting for the friend's PC to accept.
    Securing,
    Ready,
    /// Why there can be none now (the friend has no chat device yet, is not a friend, ...).
    Unavailable(String),
}

/// One message of a conversation, as the screens show it.
#[derive(Clone, Debug, PartialEq)]
pub struct DmMessage {
    /// This PC's id: increasing in the order the messages came.
    pub id: i64,
    pub random_id: i64,
    pub outgoing: bool,
    pub text: String,
    /// Seconds since 1970.
    pub date: i32,
    pub state: MsgState,
}

impl From<&Row> for DmMessage {
    fn from(r: &Row) -> Self {
        DmMessage {
            id: r.id,
            random_id: r.random_id,
            outgoing: r.outgoing,
            text: r.text.clone(),
            date: r.date,
            state: r.state,
        }
    }
}

/// A conversation in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct DmSummary {
    pub user: i64,
    /// As last known on this PC (empty when never known).
    pub gamertag: String,
    pub last: DmMessage,
    pub unread: i64,
}

/// What the screens ask of the DMs.
#[derive(Clone, Debug, PartialEq)]
pub enum DmCmd {
    /// The conversation with a friend: its history from this PC, and a secret chat requested when there is none.
    Open(i64),
    /// A new message; `random_id` names it in the events that follow.
    Send { user: i64, random_id: i64, text: String },
    /// The player read the conversation up to `max_id` (this PC's id); the friend's PC is told which.
    Read { user: i64, max_id: i64 },
    /// Reports a received message (its text and franking key go to the server, which checks them against the commitment it kept).
    Report { user: i64, id: i64, reason: String },
    /// The conversation list again.
    List,
}

/// What the DMs report.
#[derive(Clone, Debug, PartialEq)]
pub enum DmEvent {
    Device(DeviceState),
    /// Every conversation, the most recent first.
    List(Vec<DmSummary>),
    /// A conversation's newest messages (oldest first), on `DmCmd::Open`.
    History {
        user: i64,
        messages: Vec<DmMessage>,
    },
    /// A message is new or changed state (sent, read, failed); `fresh` = it just came from the friend.
    Message {
        user: i64,
        message: DmMessage,
        fresh: bool,
    },
    Link {
        user: i64,
        link: DmLink,
    },
    /// The friend's device key changed: the old secret chat was dropped ("<gamertag> is on a new PC").
    NewPc {
        user: i64,
    },
    /// A message could not go (it stays in the history as Failed).
    NotSent {
        user: i64,
        random_id: i64,
        text: String,
        why: String,
    },
    Reported {
        user: i64,
        id: i64,
    },
    Error(String),
}

// --- the server ---

/// Why a call failed: the server's error name, or no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum CallError {
    Server(String),
    Failed(String),
}

impl CallError {
    pub fn code(&self) -> &str {
        match self {
            CallError::Server(c) => c,
            CallError::Failed(_) => "",
        }
    }
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::Server(c) => f.write_str(&crate::chat::friendly(c)),
            CallError::Failed(w) => f.write_str(w),
        }
    }
}

/// The server as the manager calls it: the chat client, or a test's fake.
pub trait Rpc: Sync {
    fn call<R>(&self, req: &R) -> impl Future<Output = Result<R::Return, CallError>> + Send
    where
        R: RemoteCall + Sync,
        R::Return: Send;
}

/// The signed-in chat client, each call with a deadline.
pub struct ClientRpc(pub Client);

const CALL_WAIT: Duration = Duration::from_secs(20);

impl Rpc for ClientRpc {
    async fn call<R>(&self, req: &R) -> Result<R::Return, CallError>
    where
        R: RemoteCall + Sync,
        R::Return: Send,
    {
        match tokio::time::timeout(CALL_WAIT, self.0.invoke(req)).await {
            Ok(Ok(r)) => Ok(r),
            Ok(Err(Error::Rpc { message, .. })) => Err(CallError::Server(message)),
            Ok(Err(e)) => Err(CallError::Failed(e.to_string())),
            Err(_) => Err(CallError::Failed(format!("no answer in {} s", CALL_WAIT.as_secs()))),
        }
    }
}

// --- what is kept (sealed) ---

fn b64(b: &[u8]) -> String {
    B64.encode(b)
}

fn unb64<const N: usize>(s: &str) -> Option<Zeroizing<[u8; N]>> {
    let v = Zeroizing::new(B64.decode(s).ok()?);
    Some(Zeroizing::new(v.as_slice().try_into().ok()?))
}

#[derive(Serialize, Deserialize)]
struct ChatBlob {
    peer: i64,
    admin: bool,
    parties: [i64; 4],
    created: i64,
    sent: i32,
    received: i32,
    asked: i32,
    #[serde(default)]
    a: Option<String>,
    #[serde(default)]
    keys: Option<KeysBlob>,
}

#[derive(Serialize, Deserialize)]
struct KeysBlob {
    current: String,
    made: i64,
    used: u32,
    previous: Option<String>,
    previous_left: u32,
    /// 0 none, 1 requested (secret), 2 accepted (key)
    exchange: u8,
    exchange_id: i64,
    exchange_value: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct PinBlob {
    device_id: i64,
    pubkey: String,
    account_key: String,
}

/// A sent message kept to answer a Resend: its numbers, date and content (a text with its history row, or a service action as TL).
#[derive(Serialize, Deserialize)]
struct KeptBlob {
    in_seq: i32,
    out_seq: i32,
    date: i32,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    row: Option<i64>,
}

// a handful per account: the keys stay inline rather than boxed
#[allow(clippy::large_enum_variant)]
enum Link {
    /// The admin's secret, until the participant accepts.
    Waiting(Secret),
    Ready(Keys),
}

struct Held {
    layer: types::DecryptedMessageLayer,
    date: i32,
}

struct Chat {
    id: i32,
    peer: i64,
    role: Role,
    parties: Parties,
    created: i64,
    seq: Seq,
    link: Link,
    /// Messages after a gap, by out_seq_no (this run only: the update sequence is not saved past them, so they come again).
    held: BTreeMap<i32, Held>,
    /// The highest out_seq_no a Resend asked for (-1: none).
    asked: i32,
}

impl Chat {
    fn blob(&self) -> Zeroizing<Vec<u8>> {
        let p = self.parties;
        let mut b = ChatBlob {
            peer: self.peer,
            admin: self.role == Role::Admin,
            parties: [p.admin_id, p.admin_device, p.participant_id, p.participant_device],
            created: self.created,
            sent: self.seq.sent,
            received: self.seq.received,
            asked: self.asked,
            a: None,
            keys: None,
        };
        match &self.link {
            Link::Waiting(a) => b.a = Some(b64(a.to_bytes().as_ref())),
            Link::Ready(k) => {
                let (exchange, exchange_id, exchange_value) = match &k.exchange {
                    Exchange::None => (0, 0, None),
                    Exchange::Requested { id, secret } => (1, *id, Some(b64(secret.to_bytes().as_ref()))),
                    Exchange::Accepted { id, key } => (2, *id, Some(b64(key.to_bytes().as_ref()))),
                };
                b.keys = Some(KeysBlob {
                    current: b64(k.current.to_bytes().as_ref()),
                    made: k.made,
                    used: k.used,
                    previous: k.previous.as_ref().map(|p| b64(p.to_bytes().as_ref())),
                    previous_left: k.previous_left,
                    exchange,
                    exchange_id,
                    exchange_value,
                });
            }
        }
        Zeroizing::new(serde_json::to_vec(&b).expect("a chat serializes"))
    }

    fn from_blob(id: i32, raw: &[u8]) -> Option<Chat> {
        let b: ChatBlob = serde_json::from_slice(raw).ok()?;
        let link = match (&b.a, &b.keys) {
            (_, Some(k)) => {
                let exchange = match (k.exchange, &k.exchange_value) {
                    (1, Some(v)) => Exchange::Requested {
                        id: k.exchange_id,
                        secret: Secret::from_bytes(&*unb64::<256>(v)?),
                    },
                    (2, Some(v)) => Exchange::Accepted {
                        id: k.exchange_id,
                        key: secret::ChatKey::from_bytes(&*unb64::<256>(v)?),
                    },
                    _ => Exchange::None,
                };
                let previous = match &k.previous {
                    Some(p) => Some(secret::ChatKey::from_bytes(&*unb64::<256>(p)?)),
                    None => None,
                };
                Link::Ready(Keys {
                    current: secret::ChatKey::from_bytes(&*unb64::<256>(&k.current)?),
                    made: k.made,
                    used: k.used,
                    previous,
                    previous_left: k.previous_left,
                    exchange,
                })
            }
            (Some(a), None) => Link::Waiting(Secret::from_bytes(&*unb64::<256>(a)?)),
            (None, None) => return None,
        };
        Some(Chat {
            id,
            peer: b.peer,
            role: if b.admin { Role::Admin } else { Role::Participant },
            parties: Parties {
                admin_id: b.parties[0],
                admin_device: b.parties[1],
                participant_id: b.parties[2],
                participant_device: b.parties[3],
            },
            created: b.created,
            seq: Seq {
                sent: b.sent,
                received: b.received,
            },
            link,
            held: BTreeMap::new(),
            asked: b.asked,
        })
    }

    fn keys(&mut self) -> Option<&mut Keys> {
        match &mut self.link {
            Link::Ready(k) => Some(k),
            Link::Waiting(_) => None,
        }
    }
}

#[derive(Clone)]
struct Pin {
    device_id: i64,
    pubkey: [u8; 32],
}

fn refused(chat: i32, reason: &str) {
    warn!(target: "chat", chat, reason, "chat.e2e_refused");
}

fn random_i64() -> i64 {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).expect("the system's random source");
    i64::from_le_bytes(b)
}

fn random_i32() -> i32 {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).expect("the system's random source");
    i32::from_le_bytes(b)
}

/// A clock in seconds since 1970 (tests move it).
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    })
}

/// This install's DM parts: the sealed history and the chat device key.
pub struct DmSetup {
    pub store: Store,
    pub device: SigningKey,
}

impl DmSetup {
    /// `<config>/chat/history.db` under the store key, and the device key, each from its place (made the first time). The history's
    /// owner is the account's public key.
    pub fn open(
        config: &std::path::Path,
        device: &crate::keystore::SecretPlace,
        store_key: &crate::keystore::SecretPlace,
        account: &SigningKey,
    ) -> Result<DmSetup, String> {
        let (seed, _) = device.get_or_make()?;
        let (key, _) = store_key.get_or_make()?;
        let owner: String = account.verifying_key().to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let store = Store::open(&config.join("chat").join("history.db"), &key, &owner)?;
        Ok(DmSetup {
            store,
            device: SigningKey::from_bytes(&seed),
        })
    }
}

/// The secret chats of this account on this PC.
pub struct Manager {
    store: Store,
    account: SigningKey,
    device: SigningKey,
    device_id: i64,
    me: i64,
    realm: String,
    device_state: DeviceState,
    chats: HashMap<i32, Chat>,
    pins: HashMap<i64, Pin>,
    tags: HashMap<i64, String>,
    /// Sealed messages came since the last messages.ackEncrypted.
    unacked: bool,
    events: Vec<DmEvent>,
    clock: Clock,
}

impl Manager {
    /// Loads the chats, pins and gamertags kept on this PC. A chat that does not open is dropped (logged).
    pub fn new(setup: DmSetup, account: SigningKey, device_id: i64, clock: Clock) -> Result<Manager, String> {
        let store = setup.store;
        let mut chats = HashMap::new();
        for (id, _, raw) in store.chats()? {
            match Chat::from_blob(id, &raw) {
                Some(c) => {
                    chats.insert(id, c);
                }
                None => warn!(target: "chat", chat = id, "chat.e2e_state_unreadable"),
            }
        }
        let mut pins = HashMap::new();
        for (user, raw) in store.pins()? {
            if let Ok(p) = serde_json::from_slice::<PinBlob>(&raw)
                && let Some(pk) = unb64::<32>(&p.pubkey)
            {
                pins.insert(
                    user,
                    Pin {
                        device_id: p.device_id,
                        pubkey: *pk,
                    },
                );
            }
        }
        let tags = store.gamertags()?;
        // known before the session signs in again: the updates it catches up on come first
        let (me, realm) = store.identity().unwrap_or_default();
        Ok(Manager {
            store,
            account,
            device: setup.device,
            device_id,
            me,
            realm,
            device_state: DeviceState::Unknown,
            chats,
            pins,
            tags,
            unacked: false,
            events: Vec::new(),
            clock,
        })
    }

    /// The update sequence the history is current to (the session starts from it, so sealed messages that came meanwhile arrive).
    pub fn pts(&self) -> Option<i32> {
        self.store.pts()
    }

    /// What happened since the last call.
    pub fn take(&mut self) -> Vec<DmEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, e: DmEvent) {
        self.events.push(e);
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn persist(&self, chat: &Chat) {
        if let Err(e) = self.store.put_chat(chat.id, chat.peer, &chat.blob()) {
            warn!(target: "chat", chat = chat.id, error = %e, "chat.e2e_state_not_saved");
        }
    }

    fn ready_with(&self, peer: i64) -> Option<i32> {
        self.chats
            .values()
            .filter(|c| c.peer == peer && matches!(c.link, Link::Ready(_)))
            .max_by_key(|c| (c.created, c.id))
            .map(|c| c.id)
    }

    fn waiting_with(&self, peer: i64) -> Option<i32> {
        self.chats
            .values()
            .find(|c| c.peer == peer && matches!(c.link, Link::Waiting(_)))
            .map(|c| c.id)
    }

    fn row_event(&mut self, row: &Row, fresh: bool) {
        self.emit(DmEvent::Message {
            user: row.peer,
            message: DmMessage::from(row),
            fresh,
        });
    }

    fn list(&mut self) {
        match self.store.conversations() {
            Ok(v) => {
                let l = v
                    .iter()
                    .map(|c| DmSummary {
                        user: c.peer,
                        gamertag: self.tags.get(&c.peer).cloned().unwrap_or_default(),
                        last: DmMessage::from(&c.last),
                        unread: c.unread,
                    })
                    .collect();
                self.emit(DmEvent::List(l));
            }
            Err(e) => self.emit(DmEvent::Error(e)),
        }
    }

    /// The friends' gamertags, from the friend list.
    pub fn friends(&mut self, list: &[(i64, String)]) {
        for (id, tag) in list {
            if self.tags.get(id) != Some(tag) {
                let _ = self.store.set_gamertag(*id, tag);
                self.tags.insert(*id, tag.clone());
            }
        }
    }

    // --- the session ---

    /// Signed in: this install's chat device is registered (signed by the account key, contract 2.1), the update sequence is saved, and
    /// what waited for the session goes out.
    pub async fn signed_in(&mut self, rpc: &impl Rpc, me: i64, realm: &str, pts: i32) {
        self.me = me;
        self.realm = realm.to_string();
        if let Err(e) = self.store.set_identity(me, realm) {
            warn!(target: "chat", error = %e, "chat.identity_not_saved");
        }
        let pubkey = self.device.verifying_key().to_bytes();
        let signature = secret::sign_device(&self.account, realm, self.device_id, &self.device);
        let state = match rpc
            .call(&functions::account::RegisterDevice {
                pubkey: pubkey.to_vec(),
                signature: signature.to_vec(),
            })
            .await
        {
            Ok(enums::ChatDevice::Device(d)) if d.pubkey == pubkey && d.device_id == self.device_id && d.user_id == me => {
                info!(target: "chat", device = format_args!("{:016x}", self.device_id as u64), "chat.device_registered");
                DeviceState::Registered
            }
            Ok(_) => DeviceState::Unavailable("the chat server registered another device".into()),
            Err(e) => {
                warn!(target: "chat", error = %e, "chat.device_not_registered");
                DeviceState::Unavailable(e.to_string())
            }
        };
        self.device_state = state.clone();
        self.emit(DmEvent::Device(state));
        if !self.chats.values().any(|c| !c.held.is_empty()) {
            let _ = self.store.set_pts(pts);
        }
        self.list();
        if self.device_state == DeviceState::Registered {
            self.retry(rpc).await;
        }
    }

    /// Sealed messages the server never confirmed go again (same numbers, fresh random_id: a repeat is dropped by its numbers), and
    /// messages waiting for a chat get one.
    async fn retry(&mut self, rpc: &impl Rpc) {
        let ids: Vec<i32> = self.chats.keys().copied().collect();
        for id in ids {
            let Some(mut chat) = self.chats.remove(&id) else { continue };
            if matches!(chat.link, Link::Ready(_)) {
                let unconfirmed: Vec<i64> = self
                    .store
                    .sending(chat.peer)
                    .unwrap_or_default()
                    .iter()
                    .filter(|r| r.chat_id == chat.id)
                    .map(|r| r.id)
                    .collect();
                if !unconfirmed.is_empty() {
                    for (_, raw) in self.store.kept(chat.id, 0, i32::MAX).unwrap_or_default() {
                        if let Ok(k) = serde_json::from_slice::<KeptBlob>(&raw)
                            && k.row.is_some_and(|r| unconfirmed.contains(&r))
                        {
                            self.resend_kept(rpc, &mut chat, k).await;
                        }
                    }
                }
            }
            self.chats.insert(id, chat);
        }
        for peer in self.store.sending_peers().unwrap_or_default() {
            self.flush(rpc, peer).await;
        }
    }

    /// One of the end-to-end updates (updateEncryption, updateNewEncryptedMessage, updateChatDevice).
    pub async fn update(&mut self, rpc: &impl Rpc, u: enums::Update) {
        match u {
            enums::Update::Encryption(e) => match e.chat {
                enums::EncryptedChat::Requested(r) => self.on_requested(rpc, r).await,
                enums::EncryptedChat::Chat(c) => self.on_accepted(rpc, c).await,
                enums::EncryptedChat::Discarded(d) => self.on_discarded(rpc, d.id).await,
                enums::EncryptedChat::Waiting(_) => {}
            },
            enums::Update::NewEncryptedMessage(m) => {
                let enums::EncryptedMessage::Message(m) = m.message;
                self.on_message(rpc, m).await;
            }
            enums::Update::ChatDevice(d) => self.on_chat_device(rpc, d.user_id, d.device_id).await,
            _ => {}
        }
    }

    /// The stored updates up to `pts` were handled: the history is current to it, and the server may drop the sealed messages' bytes.
    /// Not while messages are held after a gap: a restart would not get them again.
    pub async fn applied(&mut self, rpc: &impl Rpc, pts: i32) {
        if self.chats.values().any(|c| !c.held.is_empty()) {
            return;
        }
        if let Err(e) = self.store.set_pts(pts) {
            warn!(target: "chat", error = %e, "chat.pts_not_saved");
        }
        if self.unacked {
            match rpc.call(&functions::messages::AckEncrypted { max_pts: pts }).await {
                Ok(_) => self.unacked = false,
                Err(e) => warn!(target: "chat", error = %e, "chat.e2e_ack_failed"),
            }
        }
    }

    /// Stored updates were lost (differenceTooLong): chats still waiting for an accept may never get it, so they go (a new one is
    /// requested with the next message); gaps in the others show up by their numbers.
    pub fn resync(&mut self, pts: i32) {
        let waiting: Vec<i32> = self.chats.values().filter(|c| matches!(c.link, Link::Waiting(_))).map(|c| c.id).collect();
        for id in waiting {
            if let Some(c) = self.chats.remove(&id) {
                let _ = self.store.delete_chat(id);
                self.emit(DmEvent::Link {
                    user: c.peer,
                    link: DmLink::None,
                });
            }
        }
        if !self.chats.values().any(|c| !c.held.is_empty()) {
            let _ = self.store.set_pts(pts);
        }
    }

    pub async fn command(&mut self, rpc: &impl Rpc, c: DmCmd) {
        match c {
            DmCmd::List => self.list(),
            DmCmd::Open(user) => {
                match self.store.history(user, HISTORY_PAGE) {
                    Ok(rows) => self.emit(DmEvent::History {
                        user,
                        messages: rows.iter().map(DmMessage::from).collect(),
                    }),
                    Err(e) => self.emit(DmEvent::Error(e)),
                }
                let link = self.ensure_chat(rpc, user).await;
                self.emit(DmEvent::Link { user, link });
            }
            DmCmd::Send { user, random_id, text } => self.send(rpc, user, random_id, text).await,
            DmCmd::Read { user, max_id } => self.read(rpc, user, max_id).await,
            DmCmd::Report { user, id, reason } => self.report(rpc, user, id, reason).await,
        }
    }

    // --- chats ---

    /// A ready chat with `peer`, or one requested.
    async fn ensure_chat(&mut self, rpc: &impl Rpc, peer: i64) -> DmLink {
        if self.ready_with(peer).is_some() {
            return DmLink::Ready;
        }
        if self.waiting_with(peer).is_some() {
            return DmLink::Securing;
        }
        if let DeviceState::Unavailable(why) = &self.device_state {
            return DmLink::Unavailable(why.clone());
        }
        if self.device_state != DeviceState::Registered {
            return DmLink::None;
        }
        match self.request(rpc, peer).await {
            Ok(()) => DmLink::Securing,
            Err(why) => DmLink::Unavailable(why),
        }
    }

    /// The friend's current chat device, its certificate checked (contract 2.1), pinned on first use; a different one than pinned is a
    /// new PC: the old chats with that friend go.
    async fn peer_device(&mut self, rpc: &impl Rpc, peer: i64) -> Result<(i64, [u8; 32]), String> {
        let enums::users::Devices::Devices(d) = rpc
            .call(&functions::users::GetDevices { user_id: peer })
            .await
            .map_err(|e| e.to_string())?;
        let dev = d
            .devices
            .into_iter()
            .map(|enums::ChatDevice::Device(x)| x)
            .filter(|x| x.user_id == peer && secret::verify_device(x, &self.realm).is_ok())
            .max_by_key(|x| x.date)
            .ok_or_else(|| "not set up for messages on their PC yet".to_string())?;
        let pubkey: [u8; 32] = dev
            .pubkey
            .as_slice()
            .try_into()
            .map_err(|_| "a device key of the wrong size".to_string())?;
        match self.pins.get(&peer) {
            Some(p) if p.device_id == dev.device_id && p.pubkey == pubkey => return Ok((dev.device_id, pubkey)),
            Some(_) => {
                info!(target: "chat", user = format_args!("{peer:#x}"), "chat.e2e_new_device");
                self.drop_chats_with(rpc, peer, true).await;
                self.emit(DmEvent::NewPc { user: peer });
            }
            None => {}
        }
        self.pin(peer, dev.device_id, pubkey, &dev.account_key);
        Ok((dev.device_id, pubkey))
    }

    fn pin(&mut self, peer: i64, device_id: i64, pubkey: [u8; 32], account_key: &[u8]) {
        let blob = serde_json::to_vec(&PinBlob {
            device_id,
            pubkey: b64(&pubkey),
            account_key: b64(account_key),
        })
        .expect("a pin serializes");
        let _ = self.store.put_pin(peer, &blob);
        self.pins.insert(peer, Pin { device_id, pubkey });
    }

    /// The server's random for a new DH secret, the group checked against the pinned one.
    async fn dh_random(&self, rpc: &impl Rpc) -> Result<Vec<u8>, String> {
        match rpc
            .call(&functions::messages::GetDhConfig {
                version: secret::DH_VERSION,
                random_length: 256,
            })
            .await
            .map_err(|e| e.to_string())?
        {
            enums::messages::DhConfig::NotModified(n) => Ok(n.random),
            enums::messages::DhConfig::Config(c) => {
                secret::check_dh_config(c.g, &c.p).map_err(|e| e.to_string())?;
                Ok(c.random)
            }
        }
    }

    /// messages.requestEncryption to the friend's current device, g_a signed with this device's key.
    async fn request(&mut self, rpc: &impl Rpc, peer: i64) -> Result<(), String> {
        for attempt in 0..2 {
            let (device_id, _) = self.peer_device(rpc, peer).await?;
            let random = self.dh_random(rpc).await?;
            let a = Secret::generate(&random);
            let g_a = a.public();
            secret::check_g(&g_a).map_err(|e| e.to_string())?;
            let parties = Parties {
                admin_id: self.me,
                admin_device: self.device_id,
                participant_id: peer,
                participant_device: device_id,
            };
            let g_a_sig = secret::sign(&self.device, &secret::request_message(&parties, &g_a));
            match rpc
                .call(&functions::messages::RequestEncryption {
                    user_id: peer,
                    device_id,
                    random_id: random_i32(),
                    g_a: g_a.to_vec(),
                    g_a_sig: g_a_sig.to_vec(),
                })
                .await
            {
                Ok(enums::EncryptedChat::Waiting(w)) => {
                    info!(target: "chat", chat = w.id, user = format_args!("{peer:#x}"), "chat.e2e_requested");
                    let chat = Chat {
                        id: w.id,
                        peer,
                        role: Role::Admin,
                        parties,
                        created: self.now(),
                        seq: Seq::default(),
                        link: Link::Waiting(a),
                        held: BTreeMap::new(),
                        asked: -1,
                    };
                    self.persist(&chat);
                    self.chats.insert(w.id, chat);
                    return Ok(());
                }
                Ok(_) => return Err("the chat server answered the request oddly".into()),
                Err(e) if e.code() == "DEVICE_CHANGED" && attempt == 0 => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("the friend's device keeps changing".into())
    }

    /// A friend asks for a secret chat: accepted when the request is signed by their pinned device and names this device. When both
    /// asked at once, the request of the larger user id stays and the other is discarded on both sides.
    async fn on_requested(&mut self, rpc: &impl Rpc, r: types::EncryptedChatRequested) {
        if self.chats.contains_key(&r.id) {
            return;
        }
        if r.participant_id != self.me || r.participant_device != self.device_id {
            refused(r.id, "not_this_device");
            return;
        }
        let pubkey = match self.pins.get(&r.admin_id) {
            Some(p) if p.device_id == r.admin_device => p.pubkey,
            _ => match self.peer_device(rpc, r.admin_id).await {
                Ok((dev, pk)) if dev == r.admin_device => pk,
                _ => {
                    refused(r.id, "admin_device");
                    self.discard_on_server(rpc, r.id).await;
                    return;
                }
            },
        };
        let parties = Parties {
            admin_id: r.admin_id,
            admin_device: r.admin_device,
            participant_id: self.me,
            participant_device: self.device_id,
        };
        if let Err(e) = secret::verify(&pubkey, &secret::request_message(&parties, &r.g_a), &r.g_a_sig).and_then(|_| secret::check_g(&r.g_a)) {
            refused(r.id, e.reason());
            self.discard_on_server(rpc, r.id).await;
            return;
        }
        if let Some(ours) = self.waiting_with(r.admin_id) {
            if self.me > r.admin_id {
                info!(target: "chat", chat = r.id, kept = ours, "chat.e2e_both_requested");
                self.discard_on_server(rpc, r.id).await;
                return;
            }
            if let Some(c) = self.chats.remove(&ours) {
                self.drop_chat(rpc, c, true).await;
            }
        }
        let random = match self.dh_random(rpc).await {
            Ok(r) => r,
            Err(e) => {
                warn!(target: "chat", chat = r.id, error = %e, "chat.e2e_accept_failed");
                return;
            }
        };
        let b = Secret::generate(&random);
        let Ok(key) = b.shared(&r.g_a) else {
            refused(r.id, "dh_range");
            return;
        };
        let g_b = b.public();
        let fp = key.fingerprint();
        let g_b_sig = secret::sign(&self.device, &secret::accept_message(r.id, &parties, &r.g_a, &g_b, fp));
        match rpc
            .call(&functions::messages::AcceptEncryption {
                chat_id: r.id,
                g_b: g_b.to_vec(),
                key_fingerprint: fp,
                g_b_sig: g_b_sig.to_vec(),
            })
            .await
        {
            Ok(enums::EncryptedChat::Chat(c)) if c.key_fingerprint == fp => {}
            Ok(_) => {
                refused(r.id, "accept_answer");
                return;
            }
            Err(e) => {
                warn!(target: "chat", chat = r.id, error = %e, "chat.e2e_accept_failed");
                return;
            }
        }
        info!(target: "chat", chat = r.id, user = format_args!("{:#x}", r.admin_id), "chat.e2e_accepted");
        // an older chat with the same friend: their PC lost it, this one replaces it
        let older: Vec<i32> = self.chats.values().filter(|c| c.peer == r.admin_id).map(|c| c.id).collect();
        for id in older {
            if let Some(c) = self.chats.remove(&id) {
                self.drop_chat(rpc, c, true).await;
            }
        }
        let chat = Chat {
            id: r.id,
            peer: r.admin_id,
            role: Role::Participant,
            parties,
            created: self.now(),
            seq: Seq::default(),
            link: Link::Ready(Keys::new(key, self.now())),
            held: BTreeMap::new(),
            asked: -1,
        };
        self.persist(&chat);
        self.chats.insert(r.id, chat);
        self.emit(DmEvent::Link {
            user: r.admin_id,
            link: DmLink::Ready,
        });
        self.flush(rpc, r.admin_id).await;
    }

    /// Our request was accepted: the participant's signature checked against its pinned device, the key made and its fingerprint compared.
    async fn on_accepted(&mut self, rpc: &impl Rpc, c: types::EncryptedChat) {
        let Some(mut chat) = self.chats.remove(&c.id) else { return };
        let Link::Waiting(a) = &chat.link else {
            self.chats.insert(c.id, chat);
            return;
        };
        let p = chat.parties;
        let same = c.admin_id == p.admin_id
            && c.admin_device == p.admin_device
            && c.participant_id == p.participant_id
            && c.participant_device == p.participant_device;
        let pk = self
            .pins
            .get(&chat.peer)
            .filter(|pin| pin.device_id == p.participant_device)
            .map(|pin| pin.pubkey);
        let signed = same
            && pk.is_some_and(|pk| {
                secret::verify(
                    &pk,
                    &secret::accept_message(c.id, &p, &a.public(), &c.g_a_or_b, c.key_fingerprint),
                    &c.sig,
                )
                .is_ok()
            });
        if !signed {
            refused(c.id, "signature");
            self.drop_chat(rpc, chat, true).await;
            return;
        }
        let key = match a.shared(&c.g_a_or_b) {
            Ok(k) if k.fingerprint() == c.key_fingerprint => k,
            Ok(_) => {
                refused(c.id, "key_fingerprint");
                self.drop_chat(rpc, chat, true).await;
                return;
            }
            Err(e) => {
                refused(c.id, e.reason());
                self.drop_chat(rpc, chat, true).await;
                return;
            }
        };
        info!(target: "chat", chat = c.id, "chat.e2e_ready");
        chat.link = Link::Ready(Keys::new(key, self.now()));
        let peer = chat.peer;
        self.persist(&chat);
        self.chats.insert(c.id, chat);
        self.emit(DmEvent::Link {
            user: peer,
            link: DmLink::Ready,
        });
        self.flush(rpc, peer).await;
    }

    async fn on_discarded(&mut self, rpc: &impl Rpc, id: i32) {
        let Some(chat) = self.chats.remove(&id) else { return };
        info!(target: "chat", chat = id, "chat.e2e_discarded");
        let peer = chat.peer;
        self.drop_chat(rpc, chat, false).await;
        // messages waiting for this chat get another one
        if !self.store.sending(peer).unwrap_or_default().is_empty() && !self.chats.values().any(|c| c.peer == peer) {
            let link = self.ensure_chat(rpc, peer).await;
            self.emit(DmEvent::Link { user: peer, link });
        }
    }

    /// A friend's chat device changed (or this account's, from another PC).
    async fn on_chat_device(&mut self, rpc: &impl Rpc, user: i64, device: i64) {
        if user == self.me {
            if device != self.device_id {
                warn!(target: "chat", "chat.device_taken_over");
                let s = DeviceState::Unavailable("Messages moved to another PC.".into());
                self.device_state = s.clone();
                self.emit(DmEvent::Device(s));
            }
            return;
        }
        if !self.pins.contains_key(&user) {
            return;
        }
        // the push names the device id only, and a new key may come under the same id: the device list says which key it is now
        // (peer_device drops the old chats and says "new PC" when it differs from the pin)
        let pin = self.pins.get(&user).map(|p| (p.device_id, p.pubkey));
        let now = self.peer_device(rpc, user).await.ok();
        if now.is_none() && pin.is_some_and(|(d, _)| d != device) {
            // the new device is not listed (yet): the old chats are gone all the same
            self.drop_chats_with(rpc, user, false).await;
            self.pins.remove(&user);
            self.emit(DmEvent::NewPc { user });
        }
        if now.is_some() && now == pin {
            return;
        }
        if !self.store.history(user, 1).unwrap_or_default().is_empty() {
            let link = self.ensure_chat(rpc, user).await;
            self.emit(DmEvent::Link { user, link });
        }
    }

    async fn drop_chats_with(&mut self, rpc: &impl Rpc, peer: i64, tell_server: bool) {
        let ids: Vec<i32> = self.chats.values().filter(|c| c.peer == peer).map(|c| c.id).collect();
        for id in ids {
            if let Some(c) = self.chats.remove(&id) {
                self.drop_chat(rpc, c, tell_server).await;
            }
        }
    }

    async fn discard_on_server(&self, rpc: &impl Rpc, id: i32) {
        if let Err(e) = rpc.call(&functions::messages::DiscardEncryption { chat_id: id }).await {
            info!(target: "chat", chat = id, error = %e, "chat.e2e_discard_failed");
        }
    }

    /// A chat goes (its keys wiped from the history); the server is told unless it told us.
    async fn drop_chat(&mut self, rpc: &impl Rpc, chat: Chat, tell_server: bool) {
        let _ = self.store.delete_chat(chat.id);
        if tell_server {
            self.discard_on_server(rpc, chat.id).await;
        }
        let peer = chat.peer;
        drop(chat);
        if !self.chats.values().any(|c| c.peer == peer) {
            self.emit(DmEvent::Link {
                user: peer,
                link: DmLink::None,
            });
        }
    }

    /// The chat with `peer` is ready: what waited for it goes out, oldest first.
    async fn flush(&mut self, rpc: &impl Rpc, peer: i64) {
        let rows: Vec<Row> = self
            .store
            .sending(peer)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.chat_id == 0 || !self.chats.contains_key(&r.chat_id))
            .collect();
        if rows.is_empty() {
            return;
        }
        let Some(id) = self.ready_with(peer) else {
            let link = self.ensure_chat(rpc, peer).await;
            self.emit(DmEvent::Link { user: peer, link });
            return;
        };
        let Some(mut chat) = self.chats.remove(&id) else { return };
        for row in rows {
            self.send_text(rpc, &mut chat, row).await;
        }
        self.chats.insert(id, chat);
    }

    // --- sending ---

    async fn send(&mut self, rpc: &impl Rpc, user: i64, random_id: i64, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() || text.chars().count() > MAX_CHARS {
            self.emit(DmEvent::NotSent {
                user,
                random_id,
                text,
                why: crate::chat::friendly("BAD_MESSAGE"),
            });
            return;
        }
        let now = self.now() as i32;
        let id = match self.store.add_message(user, 0, random_id, true, now, MsgState::Sending, &text, &[]) {
            Ok(id) => id,
            Err(e) => {
                self.emit(DmEvent::NotSent {
                    user,
                    random_id,
                    text,
                    why: e,
                });
                return;
            }
        };
        let Ok(Some(row)) = self.store.message(id) else { return };
        self.row_event(&row, false);
        if let Some(cid) = self.ready_with(user) {
            let Some(mut chat) = self.chats.remove(&cid) else { return };
            self.send_text(rpc, &mut chat, row).await;
            self.chats.insert(cid, chat);
            return;
        }
        let link = self.ensure_chat(rpc, user).await;
        if let DmLink::Unavailable(why) = &link {
            let _ = self.store.set_state(id, MsgState::Failed);
            if let Ok(Some(r)) = self.store.message(id) {
                self.row_event(&r, false);
            }
            self.emit(DmEvent::NotSent {
                user,
                random_id,
                text,
                why: why.clone(),
            });
        }
        self.emit(DmEvent::Link { user, link });
    }

    /// Seals one message with the current key. -> the sealed data, or None when it does not fit an envelope.
    fn seal(&self, chat: &mut Chat, in_seq: i32, out_seq: i32, message: enums::DecryptedMessage) -> Option<Vec<u8>> {
        let role = chat.role;
        let keys = chat.keys()?;
        let layer = secret::layer_bytes(in_seq, out_seq, message);
        let data = secret::seal(&keys.current, role, &layer);
        let fp = keys.current.fingerprint();
        keys.used_once(fp);
        (data.len() <= secret::MAX_DATA).then_some(data)
    }

    /// A text's first send on a ready chat (a re-key first when the key is due, as the Go reference does).
    async fn send_text(&mut self, rpc: &impl Rpc, chat: &mut Chat, row: Row) {
        let now = self.now();
        if let Some(keys) = chat.keys()
            && keys.due(now)
        {
            let action = keys.request(random_i64(), Secret::generate(&[]));
            info!(target: "chat", chat = chat.id, "chat.e2e_rekey_started");
            self.send_service(rpc, chat, action).await;
        }
        let (in_seq, out_seq) = chat.seq.next_out(chat.role);
        let fk = secret::random32();
        let message = enums::DecryptedMessage::Message(types::DecryptedMessage {
            random_id: row.random_id,
            date: row.date,
            text: row.text.clone(),
            franking_key: fk.to_vec(),
        });
        let Some(data) = self.seal(chat, in_seq, out_seq, message) else {
            let _ = self.store.set_state(row.id, MsgState::Failed);
            self.emit(DmEvent::NotSent {
                user: chat.peer,
                random_id: row.random_id,
                text: row.text.clone(),
                why: crate::chat::friendly("MESSAGE_TOO_LONG"),
            });
            return;
        };
        let commitment = secret::commitment(&fk[..], self.me, chat.peer, row.random_id, &row.text);
        let kept = serde_json::to_vec(&KeptBlob {
            in_seq,
            out_seq,
            date: row.date,
            text: Some(row.text.clone()),
            action: None,
            row: Some(row.id),
        })
        .expect("a kept message serializes");
        let saved = self.store.atomically(|| {
            self.store.put_chat(chat.id, chat.peer, &chat.blob())?;
            self.store.put_kept(chat.id, out_seq, &kept)?;
            self.store.set_chat(row.id, chat.id, row.random_id)
        });
        if let Err(e) = saved {
            warn!(target: "chat", chat = chat.id, error = %e, "chat.e2e_state_not_saved");
        }
        self.relay(rpc, chat, Some(row.id), row.random_id, data, commitment.to_vec()).await;
    }

    /// A service message (read receipts, Resend, the re-key steps), numbered and kept like a text.
    async fn send_service(&mut self, rpc: &impl Rpc, chat: &mut Chat, action: enums::DecryptedMessageAction) {
        let (in_seq, out_seq) = chat.seq.next_out(chat.role);
        let random_id = random_i64();
        let kept = serde_json::to_vec(&KeptBlob {
            in_seq,
            out_seq,
            date: self.now() as i32,
            text: None,
            action: Some(b64(&action.to_bytes())),
            row: None,
        })
        .expect("a kept message serializes");
        let message = enums::DecryptedMessage::Service(types::DecryptedMessageService { random_id, action });
        let Some(data) = self.seal(chat, in_seq, out_seq, message) else { return };
        // a service message carries a commitment over an empty text under a key of its own (a report of it simply fails)
        let commitment = secret::commitment(&*secret::random32(), self.me, chat.peer, random_id, "");
        let _ = self.store.atomically(|| {
            self.store.put_chat(chat.id, chat.peer, &chat.blob())?;
            self.store.put_kept(chat.id, out_seq, &kept)
        });
        self.relay(rpc, chat, None, random_id, data, commitment.to_vec()).await;
    }

    /// A kept message again, for a Resend or after a send whose answer was lost: its original numbers, a fresh random_id, franking key
    /// and commitment (the server does not relay a repeated random_id; the receiver drops a repeat by its numbers, contract 2.5).
    async fn resend_kept(&mut self, rpc: &impl Rpc, chat: &mut Chat, k: KeptBlob) {
        let random_id = random_i64();
        let fk = secret::random32();
        let (message, text) = match (&k.text, &k.action) {
            (Some(t), _) => (
                enums::DecryptedMessage::Message(types::DecryptedMessage {
                    random_id,
                    date: k.date,
                    text: t.clone(),
                    franking_key: fk.to_vec(),
                }),
                t.as_str(),
            ),
            (None, Some(a)) => {
                let Some(action) = B64.decode(a).ok().and_then(|b| enums::DecryptedMessageAction::from_bytes(&b).ok()) else {
                    return;
                };
                (enums::DecryptedMessage::Service(types::DecryptedMessageService { random_id, action }), "")
            }
            (None, None) => return,
        };
        let commitment = secret::commitment(&fk[..], self.me, chat.peer, random_id, text);
        let Some(data) = self.seal(chat, k.in_seq, k.out_seq, message) else {
            return;
        };
        if let Some(row) = k.row {
            // the friend's read receipts may name either random_id
            let _ = self.store.add_alias(row, chat.peer, random_id);
        }
        self.persist(chat);
        self.relay(rpc, chat, k.row, random_id, data, commitment.to_vec()).await;
    }

    /// messages.sendEncrypted. A text's row becomes Sent with the server's date; refused, it is Failed; without an answer it stays
    /// Sending and goes again from what was kept after the next sign-in.
    async fn relay(&mut self, rpc: &impl Rpc, chat: &Chat, row: Option<i64>, random_id: i64, data: Vec<u8>, commitment: Vec<u8>) {
        let r = rpc
            .call(&functions::messages::SendEncrypted {
                chat_id: chat.id,
                random_id,
                data,
                commitment,
            })
            .await;
        let Some(row) = row else {
            if let Err(e) = r {
                info!(target: "chat", chat = chat.id, error = %e, "chat.e2e_service_not_sent");
            }
            return;
        };
        match r {
            Ok(enums::messages::SentEncryptedMessage::Message(s)) => {
                let _ = self.store.set_sent(row, chat.id, s.date);
            }
            Err(CallError::Server(code)) => {
                warn!(target: "chat", chat = chat.id, error = %code, "chat.e2e_send_refused");
                let _ = self.store.set_state(row, MsgState::Failed);
                if let Ok(Some(r)) = self.store.message(row) {
                    self.emit(DmEvent::NotSent {
                        user: chat.peer,
                        random_id: r.random_id,
                        text: r.text.clone(),
                        why: crate::chat::friendly(&code),
                    });
                }
            }
            Err(CallError::Failed(why)) => info!(target: "chat", chat = chat.id, why = %why, "chat.e2e_send_unanswered"),
        }
        if let Ok(Some(r)) = self.store.message(row) {
            self.row_event(&r, false);
        }
    }

    async fn read(&mut self, rpc: &impl Rpc, user: i64, max_id: i64) {
        let rows = match self.store.mark_seen(user, max_id) {
            Ok(r) => r,
            Err(e) => return self.emit(DmEvent::Error(e)),
        };
        for r in &rows {
            if let Ok(Some(now)) = self.store.message(r.id) {
                self.row_event(&now, false);
            }
        }
        let Some(cid) = self.ready_with(user) else { return };
        let Some(mut chat) = self.chats.remove(&cid) else { return };
        for part in rows.chunks(100) {
            let random_ids = part.iter().map(|r| r.random_id).collect();
            let action = enums::DecryptedMessageAction::ReadMessages(types::DecryptedMessageActionReadMessages { random_ids });
            self.send_service(rpc, &mut chat, action).await;
        }
        self.chats.insert(cid, chat);
    }

    async fn report(&mut self, rpc: &impl Rpc, user: i64, id: i64, reason: String) {
        let row = match self.store.message(id) {
            Ok(Some(r)) if !r.outgoing && r.peer == user => r,
            _ => return self.emit(DmEvent::Error("That message cannot be reported.".into())),
        };
        let r = rpc
            .call(&functions::messages::ReportEncrypted {
                chat_id: row.chat_id,
                random_id: row.random_id,
                text: row.text.clone(),
                franking_key: row.franking_key.clone(),
                reason,
            })
            .await;
        match r {
            Ok(true) => {
                info!(target: "chat", chat = row.chat_id, "chat.e2e_reported");
                self.emit(DmEvent::Reported { user, id });
            }
            Ok(false) => self.emit(DmEvent::Error("The report was not taken.".into())),
            Err(e) => self.emit(DmEvent::Error(e.to_string())),
        }
    }

    // --- receiving ---

    async fn on_message(&mut self, rpc: &impl Rpc, m: types::EncryptedMessage) {
        self.unacked = true;
        let Some(mut chat) = self.chats.remove(&m.chat_id) else {
            refused(m.chat_id, "unknown_chat");
            return;
        };
        match self.receive(rpc, &mut chat, m).await {
            Ok(()) => {
                self.chats.insert(chat.id, chat);
            }
            Err(why) => {
                warn!(target: "chat", chat = chat.id, why, "chat.e2e_broken");
                self.drop_chat(rpc, chat, true).await;
            }
        }
    }

    /// Opens one sealed message and takes it in order (holding it after a gap and asking a Resend). Err = the chat is broken.
    async fn receive(&mut self, rpc: &impl Rpc, chat: &mut Chat, m: types::EncryptedMessage) -> Result<(), &'static str> {
        let from = chat.role.other();
        let layer = {
            let Some(keys) = chat.keys() else {
                refused(chat.id, "not_accepted");
                return Ok(());
            };
            let fp = secret::data_fingerprint(&m.bytes).unwrap_or(0);
            let Some(key) = keys.find(fp) else {
                refused(chat.id, secret::Refused::Fingerprint.reason());
                return Ok(());
            };
            let layer = match secret::open(key, from, &m.bytes).and_then(|inner| secret::parse_layer(&inner)) {
                Ok(l) => l,
                Err(r) => {
                    refused(chat.id, r.reason());
                    return Ok(());
                }
            };
            keys.used_once(fp);
            layer
        };
        let random_id = match &layer.message {
            enums::DecryptedMessage::Message(x) => x.random_id,
            enums::DecryptedMessage::Service(s) => s.random_id,
        };
        if random_id != m.random_id {
            refused(chat.id, "random_id");
            return Ok(());
        }
        if let enums::DecryptedMessage::Message(x) = &layer.message
            && !secret::check_commitment(&m.commitment, &x.franking_key, chat.peer, self.me, x.random_id, &x.text)
        {
            refused(chat.id, "commitment");
            return Ok(());
        }
        match chat.seq.check(chat.role, layer.in_seq_no, layer.out_seq_no) {
            Order::Repeat => {
                self.persist(chat);
                Ok(())
            }
            Order::Broken(why) => Err(why),
            Order::Gap { start, end } => {
                info!(target: "chat", chat = chat.id, start, end, "chat.e2e_gap");
                // only what is really missing: messages already held below this one are not asked again
                let mut end = end;
                while end >= start && chat.held.contains_key(&end) {
                    end -= 2;
                }
                chat.held.insert(layer.out_seq_no, Held { layer, date: m.date });
                if chat.held.len() > HELD_MAX {
                    return Err("more than 100 messages held after a gap");
                }
                if end > chat.asked {
                    let start = if start <= chat.asked { chat.asked + 2 } else { start };
                    chat.asked = end;
                    let action = enums::DecryptedMessageAction::Resend(types::DecryptedMessageActionResend {
                        start_seq_no: start,
                        end_seq_no: end,
                    });
                    self.send_service(rpc, chat, action).await;
                }
                self.persist(chat);
                Ok(())
            }
            Order::Next => {
                let mut next = Some(Held { layer, date: m.date });
                while let Some(h) = next.take() {
                    chat.seq.take();
                    self.take_one(rpc, chat, h).await;
                    let expected = chat.seq.expected(chat.role);
                    if let Some(h2) = chat.held.remove(&expected) {
                        match chat.seq.check(chat.role, h2.layer.in_seq_no, h2.layer.out_seq_no) {
                            Order::Next => next = Some(h2),
                            Order::Broken(why) => return Err(why),
                            _ => {}
                        }
                    }
                }
                self.persist(chat);
                Ok(())
            }
        }
    }

    /// One message taken in order: a text goes into the history together with the chat's numbers; a service action runs.
    async fn take_one(&mut self, rpc: &impl Rpc, chat: &mut Chat, h: Held) {
        match h.layer.message {
            enums::DecryptedMessage::Message(x) => {
                let saved = self.store.atomically(|| {
                    let id = self
                        .store
                        .add_message(chat.peer, chat.id, x.random_id, false, h.date, MsgState::Unread, &x.text, &x.franking_key)?;
                    self.store.put_chat(chat.id, chat.peer, &chat.blob())?;
                    Ok(id)
                });
                match saved.and_then(|id| self.store.message(id)) {
                    Ok(Some(row)) => self.row_event(&row, true),
                    Ok(None) => {}
                    Err(e) => warn!(target: "chat", chat = chat.id, error = %e, "chat.e2e_not_kept"),
                }
            }
            enums::DecryptedMessage::Service(s) => self.service(rpc, chat, s.action).await,
        }
    }

    async fn service(&mut self, rpc: &impl Rpc, chat: &mut Chat, action: enums::DecryptedMessageAction) {
        let now = self.now();
        match action {
            enums::DecryptedMessageAction::ReadMessages(r) => {
                for id in self.store.mark_read_out(chat.peer, &r.random_ids).unwrap_or_default() {
                    if let Ok(Some(row)) = self.store.message(id) {
                        self.row_event(&row, false);
                    }
                }
            }
            enums::DecryptedMessageAction::Typing | enums::DecryptedMessageAction::Noop => {}
            enums::DecryptedMessageAction::Resend(r) => {
                info!(target: "chat", chat = chat.id, start = r.start_seq_no, end = r.end_seq_no, "chat.e2e_resend_asked");
                for (_, raw) in self.store.kept(chat.id, r.start_seq_no, r.end_seq_no).unwrap_or_default() {
                    if let Ok(k) = serde_json::from_slice::<KeptBlob>(&raw) {
                        self.resend_kept(rpc, chat, k).await;
                    }
                }
            }
            enums::DecryptedMessageAction::RequestKey(r) => {
                let Some(keys) = chat.keys() else { return };
                let step = keys.on_request(r.exchange_id, &r.g_a, || Secret::generate(&[]));
                self.step(rpc, chat, step).await;
            }
            enums::DecryptedMessageAction::AcceptKey(a) => {
                let Some(keys) = chat.keys() else { return };
                let (step, key) = keys.on_accept(a.exchange_id, &a.g_b, a.key_fingerprint);
                match (step, key) {
                    (KeyStep::Commit(commit), Some(key)) => {
                        // CommitKey goes sealed with the old key; everything after it with the new one
                        self.send_service(rpc, chat, commit).await;
                        if let Some(keys) = chat.keys() {
                            keys.commit_switch(key, now);
                        }
                        info!(target: "chat", chat = chat.id, "chat.e2e_rekeyed");
                    }
                    (step, _) => self.step(rpc, chat, step).await,
                }
            }
            enums::DecryptedMessageAction::CommitKey(c) => {
                let Some(keys) = chat.keys() else { return };
                let before = keys.current.fingerprint();
                let step = keys.on_commit(c.exchange_id, c.key_fingerprint, now);
                if chat.keys().is_some_and(|k| k.current.fingerprint() != before) {
                    info!(target: "chat", chat = chat.id, "chat.e2e_rekeyed");
                }
                self.step(rpc, chat, step).await;
            }
            enums::DecryptedMessageAction::AbortKey(a) => {
                if let Some(keys) = chat.keys() {
                    keys.on_abort(a.exchange_id);
                }
            }
        }
    }

    async fn step(&mut self, rpc: &impl Rpc, chat: &mut Chat, step: KeyStep) {
        match step {
            KeyStep::Nothing => {}
            KeyStep::Send(a) | KeyStep::Commit(a) => self.send_service(rpc, chat, a).await,
        }
    }

    #[cfg(test)]
    fn chat_with(&self, peer: i64) -> Option<&Chat> {
        self.ready_with(peer).and_then(|id| self.chats.get(&id))
    }
}

#[cfg(test)]
mod tests {
    //! Two managers against an in-memory server that follows the contract's relay rules (2.3, 2.8): stored updates with pts, a repeated
    //! random_id answered without relaying, acks, the device replacement's discards and pushes, the franking check of a report.
    use super::*;
    use fh2mp_mtproto::tl::Identifiable;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicI64, Ordering};

    #[derive(Default)]
    struct FakeChat {
        admin: i64,
        admin_device: i64,
        participant: i64,
        participant_device: i64,
        g_a: Vec<u8>,
        g_a_sig: Vec<u8>,
        accepted: bool,
        discarded: bool,
    }

    /// (chat, sender, random_id) -> (recipient, commitment, first date)
    type Relayed = HashMap<(i32, i64, i64), (i64, Vec<u8>, i32)>;

    #[derive(Default)]
    struct World {
        devices: HashMap<i64, types::ChatDevice>,
        account_keys: HashMap<i64, Vec<u8>>,
        chats: HashMap<i32, FakeChat>,
        next_chat: i32,
        inbox: HashMap<i64, Vec<(i32, enums::Update)>>,
        pts: HashMap<i64, i32>,
        relayed: Relayed,
        acked: HashMap<i64, i32>,
        reports: usize,
        /// test hooks: drop the next envelope to this user; deliver every envelope twice; flip a byte of the next envelope
        drop_next_to: Option<i64>,
        duplicate: bool,
        tamper_next: bool,
        date: i32,
    }

    #[derive(Clone)]
    struct Fake(Arc<Mutex<World>>);

    struct Session {
        world: Fake,
        me: i64,
    }

    fn ser<T: Serializable>(t: T) -> Vec<u8> {
        t.to_bytes()
    }

    impl World {
        fn store(&mut self, to: i64, u: enums::Update) {
            let pts = self.pts.entry(to).or_insert(0);
            *pts += 1;
            let p = *pts;
            self.inbox.entry(to).or_default().push((p, u));
        }

        fn friends(&self, a: i64, b: i64) -> bool {
            a != b && self.account_keys.contains_key(&a) && self.account_keys.contains_key(&b)
        }

        fn handle(&mut self, me: i64, b: &[u8]) -> Result<Vec<u8>, CallError> {
            let err = |c: &str| Err(CallError::Server(c.into()));
            let id = u32::from_le_bytes(b[..4].try_into().unwrap());
            let body = &b[4..];
            self.date += 1;
            let date = self.date;
            match id {
                functions::account::RegisterDevice::CONSTRUCTOR_ID => {
                    let r = functions::account::RegisterDevice::from_bytes(body).unwrap();
                    let account_key = self.account_keys[&me].clone();
                    let d = types::ChatDevice {
                        user_id: me,
                        device_id: device_of(me),
                        pubkey: r.pubkey.clone(),
                        account_key,
                        signature: r.signature,
                        date,
                    };
                    if secret::verify_device(&d, "test").is_err() {
                        return err("DEVICE_SIGNATURE_INVALID");
                    }
                    let replaced = self.devices.get(&me).is_some_and(|o| o.pubkey != d.pubkey || o.device_id != d.device_id);
                    if replaced {
                        let gone: Vec<i32> = self
                            .chats
                            .iter()
                            .filter(|(_, c)| !c.discarded && (c.admin == me || c.participant == me))
                            .map(|(id, _)| *id)
                            .collect();
                        for id in gone {
                            let c = self.chats.get_mut(&id).unwrap();
                            c.discarded = true;
                            let (a, p) = (c.admin, c.participant);
                            for to in [a, p] {
                                self.store(to, discarded(id, date));
                            }
                        }
                    }
                    self.devices.insert(me, d.clone());
                    if replaced {
                        let others: Vec<i64> = self.account_keys.keys().copied().filter(|x| *x != me).collect();
                        for o in others {
                            // pushed without pts: here it rides the same queue
                            self.inbox.entry(o).or_default().push((
                                -1,
                                enums::Update::ChatDevice(types::UpdateChatDevice {
                                    user_id: me,
                                    device_id: d.device_id,
                                }),
                            ));
                        }
                    }
                    Ok(ser(enums::ChatDevice::Device(d)))
                }
                functions::users::GetDevices::CONSTRUCTOR_ID => {
                    let r = functions::users::GetDevices::from_bytes(body).unwrap();
                    let devices = self.devices.get(&r.user_id).cloned().map(enums::ChatDevice::Device).into_iter().collect();
                    Ok(ser(enums::users::Devices::Devices(types::users::Devices { devices })))
                }
                functions::messages::GetDhConfig::CONSTRUCTOR_ID => {
                    let r = functions::messages::GetDhConfig::from_bytes(body).unwrap();
                    let random = vec![0x5a; r.random_length as usize];
                    if r.version == secret::DH_VERSION {
                        Ok(ser(enums::messages::DhConfig::NotModified(types::messages::DhConfigNotModified {
                            random,
                        })))
                    } else {
                        Ok(ser(enums::messages::DhConfig::Config(types::messages::DhConfig {
                            g: 2,
                            p: secret::dh_prime().to_vec(),
                            version: 1,
                            random,
                        })))
                    }
                }
                functions::messages::RequestEncryption::CONSTRUCTOR_ID => {
                    let r = functions::messages::RequestEncryption::from_bytes(body).unwrap();
                    if !self.devices.contains_key(&me) {
                        return err("DEVICE_NOT_REGISTERED");
                    }
                    if !self.friends(me, r.user_id) {
                        return err("USER_NOT_FRIEND");
                    }
                    if self.devices.get(&r.user_id).map(|d| d.device_id) != Some(r.device_id) {
                        return err("DEVICE_CHANGED");
                    }
                    self.next_chat += 1;
                    let id = self.next_chat;
                    let admin_device = self.devices[&me].device_id;
                    self.chats.insert(
                        id,
                        FakeChat {
                            admin: me,
                            admin_device,
                            participant: r.user_id,
                            participant_device: r.device_id,
                            g_a: r.g_a.clone(),
                            g_a_sig: r.g_a_sig.clone(),
                            ..FakeChat::default()
                        },
                    );
                    self.store(
                        r.user_id,
                        enums::Update::Encryption(types::UpdateEncryption {
                            chat: enums::EncryptedChat::Requested(types::EncryptedChatRequested {
                                id,
                                date,
                                admin_id: me,
                                admin_device,
                                participant_id: r.user_id,
                                participant_device: r.device_id,
                                g_a: r.g_a,
                                g_a_sig: r.g_a_sig,
                            }),
                            date,
                        }),
                    );
                    Ok(ser(enums::EncryptedChat::Waiting(types::EncryptedChatWaiting {
                        id,
                        date,
                        admin_id: me,
                        admin_device,
                        participant_id: r.user_id,
                        participant_device: r.device_id,
                    })))
                }
                functions::messages::AcceptEncryption::CONSTRUCTOR_ID => {
                    let r = functions::messages::AcceptEncryption::from_bytes(body).unwrap();
                    let Some(c) = self.chats.get_mut(&r.chat_id) else {
                        return err("ENCRYPTION_ID_INVALID");
                    };
                    if c.participant != me {
                        return err("ENCRYPTION_ID_INVALID");
                    }
                    if c.discarded {
                        return err("ENCRYPTION_DECLINED");
                    }
                    if c.accepted {
                        return err("ENCRYPTION_ALREADY_ACCEPTED");
                    }
                    c.accepted = true;
                    let mk = |g: Vec<u8>, sig: Vec<u8>, c: &FakeChat| types::EncryptedChat {
                        id: r.chat_id,
                        date,
                        admin_id: c.admin,
                        admin_device: c.admin_device,
                        participant_id: c.participant,
                        participant_device: c.participant_device,
                        g_a_or_b: g,
                        sig,
                        key_fingerprint: r.key_fingerprint,
                    };
                    let to_admin = mk(r.g_b.clone(), r.g_b_sig.clone(), c);
                    let to_me = mk(c.g_a.clone(), c.g_a_sig.clone(), c);
                    let admin = c.admin;
                    self.store(
                        admin,
                        enums::Update::Encryption(types::UpdateEncryption {
                            chat: enums::EncryptedChat::Chat(to_admin),
                            date,
                        }),
                    );
                    Ok(ser(enums::EncryptedChat::Chat(to_me)))
                }
                functions::messages::DiscardEncryption::CONSTRUCTOR_ID => {
                    let r = functions::messages::DiscardEncryption::from_bytes(body).unwrap();
                    let Some(c) = self.chats.get_mut(&r.chat_id) else {
                        return err("ENCRYPTION_ID_INVALID");
                    };
                    if c.discarded {
                        return Ok(ser(true));
                    }
                    c.discarded = true;
                    let (a, p) = (c.admin, c.participant);
                    for to in [a, p] {
                        self.store(to, discarded(r.chat_id, date));
                    }
                    Ok(ser(true))
                }
                functions::messages::SendEncrypted::CONSTRUCTOR_ID => {
                    let r = functions::messages::SendEncrypted::from_bytes(body).unwrap();
                    let Some(c) = self.chats.get(&r.chat_id) else {
                        return err("ENCRYPTION_ID_INVALID");
                    };
                    if !c.accepted || c.discarded || (c.admin != me && c.participant != me) {
                        return err("ENCRYPTION_ID_INVALID");
                    }
                    if r.data.len() > 16384 {
                        return err("MESSAGE_TOO_LONG");
                    }
                    if r.commitment.len() != 32 {
                        return err("COMMITMENT_INVALID");
                    }
                    let to = if c.admin == me { c.participant } else { c.admin };
                    if let Some((_, _, first)) = self.relayed.get(&(r.chat_id, me, r.random_id)) {
                        return Ok(ser(enums::messages::SentEncryptedMessage::Message(
                            types::messages::SentEncryptedMessage { date: *first },
                        )));
                    }
                    self.relayed.insert((r.chat_id, me, r.random_id), (to, r.commitment.clone(), date));
                    let mut bytes = r.data;
                    if self.tamper_next {
                        self.tamper_next = false;
                        let n = bytes.len();
                        bytes[n - 1] ^= 1;
                    }
                    let u = enums::Update::NewEncryptedMessage(types::UpdateNewEncryptedMessage {
                        message: enums::EncryptedMessage::Message(types::EncryptedMessage {
                            random_id: r.random_id,
                            chat_id: r.chat_id,
                            date,
                            bytes,
                            commitment: r.commitment,
                        }),
                    });
                    if self.drop_next_to == Some(to) {
                        self.drop_next_to = None;
                    } else {
                        if self.duplicate {
                            self.store(to, u.clone());
                        }
                        self.store(to, u);
                    }
                    Ok(ser(enums::messages::SentEncryptedMessage::Message(
                        types::messages::SentEncryptedMessage { date },
                    )))
                }
                functions::messages::AckEncrypted::CONSTRUCTOR_ID => {
                    let r = functions::messages::AckEncrypted::from_bytes(body).unwrap();
                    self.acked.insert(me, r.max_pts);
                    Ok(ser(true))
                }
                functions::messages::ReportEncrypted::CONSTRUCTOR_ID => {
                    let r = functions::messages::ReportEncrypted::from_bytes(body).unwrap();
                    let found = self
                        .relayed
                        .iter()
                        .find(|((chat, _, rid), (to, _, _))| *chat == r.chat_id && *rid == r.random_id && *to == me);
                    let Some(((_, sender, rid), (to, commitment, _))) = found else {
                        return err("ENCRYPTION_ID_INVALID");
                    };
                    if !secret::check_commitment(commitment, &r.franking_key, *sender, *to, *rid, &r.text) {
                        return err("FRANKING_MISMATCH");
                    }
                    self.reports += 1;
                    Ok(ser(true))
                }
                other => panic!("the fake has no {other:08x}"),
            }
        }
    }

    fn discarded(id: i32, date: i32) -> enums::Update {
        enums::Update::Encryption(types::UpdateEncryption {
            chat: enums::EncryptedChat::Discarded(types::EncryptedChatDiscarded { id }),
            date,
        })
    }

    fn device_of(user: i64) -> i64 {
        user * 1000 + 7
    }

    impl Rpc for Session {
        fn call<R>(&self, req: &R) -> impl Future<Output = Result<R::Return, CallError>> + Send
        where
            R: RemoteCall + Sync,
            R::Return: Send,
        {
            let ans = self.world.0.lock().unwrap().handle(self.me, &req.to_bytes());
            async move { ans.map(|b| R::Return::from_bytes(&b).expect("the fake's answer decodes")) }
        }
    }

    struct Peer {
        m: Manager,
        rpc: Session,
        id: i64,
        delivered: usize,
        _dir: std::path::PathBuf,
    }

    const A: i64 = 0x9000000000a01;
    const B: i64 = 0x9000000000b02;

    fn clock() -> (Clock, Arc<AtomicI64>) {
        let t = Arc::new(AtomicI64::new(1_800_000_000));
        let c = t.clone();
        (Arc::new(move || c.load(Ordering::SeqCst)), t)
    }

    fn peer(world: &Fake, id: i64, seed: u8, device_seed: u8, clock: Clock) -> Peer {
        peer_on(world, id, seed, device_seed, clock, false)
    }

    /// `file`: the history in a file (the restart test), else in memory (fast).
    fn peer_on(world: &Fake, id: i64, seed: u8, device_seed: u8, clock: Clock, file: bool) -> Peer {
        let account = SigningKey::from_bytes(&[seed; 32]);
        world
            .0
            .lock()
            .unwrap()
            .account_keys
            .insert(id, account.verifying_key().to_bytes().to_vec());
        let dir = std::env::temp_dir().join(format!("encore-dm-{}-{id:x}-{device_seed}-{}", std::process::id(), random_i32() as u32));
        let store = if file {
            Store::open(&dir.join("chat").join("history.db"), &[seed; 32], "owner").unwrap()
        } else {
            Store::in_memory(&[seed; 32], "owner").unwrap()
        };
        let setup = DmSetup {
            store,
            device: SigningKey::from_bytes(&[device_seed; 32]),
        };
        let m = Manager::new(setup, account, device_of(id), clock).unwrap();
        Peer {
            m,
            rpc: Session {
                world: world.clone(),
                me: id,
            },
            id,
            delivered: 0,
            _dir: dir,
        }
    }

    impl Peer {
        async fn sign_in(&mut self) {
            let pts = self.rpc.world.0.lock().unwrap().pts.get(&self.id).copied().unwrap_or(0);
            self.m.signed_in(&self.rpc, self.id, "test", pts).await;
        }

        /// Hands this side its stored updates in order, each followed by its Applied mark. -> how many.
        async fn pump(&mut self) -> usize {
            let mut n = 0;
            loop {
                let next = {
                    let w = self.rpc.world.0.lock().unwrap();
                    w.inbox.get(&self.id).and_then(|v| v.get(self.delivered).cloned())
                };
                let Some((pts, u)) = next else { return n };
                self.delivered += 1;
                n += 1;
                self.m.update(&self.rpc, u).await;
                if pts > 0 {
                    self.m.applied(&self.rpc, pts).await;
                }
            }
        }

        async fn cmd(&mut self, c: DmCmd) {
            self.m.command(&self.rpc, c).await;
        }

        fn texts(&self, with: i64) -> Vec<String> {
            self.m.store.history(with, 1000).unwrap().into_iter().map(|r| r.text).collect()
        }
    }

    async fn settle(a: &mut Peer, b: &mut Peer) {
        for _ in 0..50 {
            if a.pump().await + b.pump().await == 0 {
                return;
            }
        }
        panic!("the two sides never settled");
    }

    async fn pair() -> (Fake, Peer, Peer, Arc<AtomicI64>) {
        pair_on(false).await
    }

    async fn pair_on(file: bool) -> (Fake, Peer, Peer, Arc<AtomicI64>) {
        let world = Fake(Arc::new(Mutex::new(World::default())));
        let (c, t) = clock();
        let mut a = peer_on(&world, A, 1, 11, c.clone(), file);
        let mut b = peer_on(&world, B, 2, 12, c, file);
        a.sign_in().await;
        b.sign_in().await;
        (world, a, b, t)
    }

    fn send(text: &str) -> (i64, String) {
        (random_i64(), text.to_string())
    }

    #[tokio::test]
    async fn a_dm_is_requested_accepted_and_carries_texts_both_ways() {
        let (world, mut a, mut b, _) = pair().await;
        assert!(a.m.take().contains(&DmEvent::Device(DeviceState::Registered)));
        // the first message waits for the chat, which the friend's PC accepts by itself
        let (rid, text) = send("hello over the secret chat");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: rid,
            text,
        })
        .await;
        let ev = a.m.take();
        assert!(
            ev.contains(&DmEvent::Link {
                user: B,
                link: DmLink::Securing
            }),
            "{ev:?}"
        );
        assert_eq!(a.m.store.history(B, 10).unwrap()[0].state, MsgState::Sending);
        settle(&mut a, &mut b).await;
        assert_eq!(b.texts(A), vec!["hello over the secret chat"]);
        let row = &a.m.store.history(B, 10).unwrap()[0];
        assert_eq!((row.state, row.random_id), (MsgState::Sent, rid));
        let ev = b.m.take();
        assert!(
            ev.iter()
                .any(|e| matches!(e, DmEvent::Message { user: A, fresh: true, message } if message.text == "hello over the secret chat"))
        );
        // the answer comes back, and both ends were acknowledged and saved their place
        let (rid2, t2) = send("echo: hello over the secret chat");
        b.cmd(DmCmd::Send {
            user: A,
            random_id: rid2,
            text: t2,
        })
        .await;
        settle(&mut a, &mut b).await;
        assert_eq!(a.texts(B), vec!["hello over the secret chat", "echo: hello over the secret chat"]);
        let (acked, pts) = {
            let w = world.0.lock().unwrap();
            (w.acked.get(&B).copied(), w.pts.get(&B).copied())
        };
        assert_eq!(acked, pts, "B acknowledged every sealed message");
        assert_eq!(b.m.pts(), pts);
        // read receipts
        let mine = b.m.store.history(A, 10).unwrap();
        b.cmd(DmCmd::Read { user: A, max_id: mine[0].id }).await;
        settle(&mut a, &mut b).await;
        assert_eq!(a.m.store.history(B, 10).unwrap()[0].state, MsgState::Read);
        assert_eq!(b.m.store.conversations().unwrap()[0].unread, 0);
        // both sides have the same chat and numbers that agree
        let (ca, cb) = (a.m.chat_with(B).unwrap(), b.m.chat_with(A).unwrap());
        assert_eq!(ca.id, cb.id);
        assert_eq!((ca.role, cb.role), (Role::Admin, Role::Participant));
        assert_eq!((ca.seq.sent, ca.seq.received), (cb.seq.received, cb.seq.sent));
    }

    #[tokio::test]
    async fn a_restart_keeps_the_chat_its_numbers_and_the_history() {
        let (world, mut a, mut b, t) = pair_on(true).await;
        let (r1, t1) = send("before the restart");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r1,
            text: t1,
        })
        .await;
        settle(&mut a, &mut b).await;
        // B's PC starts again from what it kept
        let dir = b._dir.clone();
        let store = Store::open(&dir.join("chat").join("history.db"), &[2; 32], "owner").unwrap();
        let setup = DmSetup {
            store,
            device: SigningKey::from_bytes(&[12; 32]),
        };
        let clock: Clock = Arc::new(move || t.load(Ordering::SeqCst));
        let mut b2 = Peer {
            m: Manager::new(setup, SigningKey::from_bytes(&[2; 32]), device_of(B), clock).unwrap(),
            rpc: Session { world: world.clone(), me: B },
            id: B,
            delivered: b.delivered,
            _dir: dir,
        };
        // a message that came while B's PC was off arrives with the catch-up, before the session says it is signed in
        let (r0, t0) = send("while the PC was off");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r0,
            text: t0,
        })
        .await;
        b2.pump().await;
        assert_eq!(b2.texts(A), vec!["before the restart", "while the PC was off"]);
        b2.sign_in().await;
        let (r2, t2) = send("after the restart");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r2,
            text: t2,
        })
        .await;
        settle(&mut a, &mut b2).await;
        assert_eq!(b2.texts(A), vec!["before the restart", "while the PC was off", "after the restart"]);
        let (r3, t3) = send("and back");
        b2.cmd(DmCmd::Send {
            user: A,
            random_id: r3,
            text: t3,
        })
        .await;
        settle(&mut a, &mut b2).await;
        assert_eq!(a.texts(B).last().map(String::as_str), Some("and back"));
    }

    #[tokio::test]
    async fn after_100_messages_the_key_changes_on_both_sides() {
        let (_w, mut a, mut b, _) = pair().await;
        let (r, t) = send("0");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        settle(&mut a, &mut b).await;
        let first = a.m.chat_with(B).unwrap().keys_fp();
        for i in 1..130 {
            let (r, t) = send(&i.to_string());
            if i % 2 == 0 {
                a.cmd(DmCmd::Send {
                    user: B,
                    random_id: r,
                    text: t,
                })
                .await;
            } else {
                b.cmd(DmCmd::Send {
                    user: A,
                    random_id: r,
                    text: t,
                })
                .await;
            }
            settle(&mut a, &mut b).await;
        }
        let (fa, fb) = (a.m.chat_with(B).unwrap().keys_fp(), b.m.chat_with(A).unwrap().keys_fp());
        assert_eq!(fa, fb, "both sides switched to the same key");
        assert_ne!(fa, first, "the key changed");
        let mut all = a.texts(B);
        all.sort_by_key(|s| s.parse::<i32>().unwrap());
        assert_eq!(all.len(), 130, "every message arrived across the switch");
        // seven days later the next message starts a re-key too
        let before = fa;
        let (r, t) = send("a week later");
        let t0 = (a.m.clock)();
        let clock_now = a.m.clock.clone();
        let _ = clock_now;
        a.m.clock = Arc::new(move || t0 + secret::REKEY_AFTER_SECS + 1);
        b.m.clock = a.m.clock.clone();
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        settle(&mut a, &mut b).await;
        assert_ne!(a.m.chat_with(B).unwrap().keys_fp(), before);
        assert_eq!(a.m.chat_with(B).unwrap().keys_fp(), b.m.chat_with(A).unwrap().keys_fp());
        assert_eq!(b.texts(A).last().map(String::as_str), Some("a week later"));
    }

    impl Chat {
        fn keys_fp(&self) -> i64 {
            match &self.link {
                Link::Ready(k) => k.current.fingerprint(),
                Link::Waiting(_) => 0,
            }
        }
    }

    #[tokio::test]
    async fn when_both_sides_start_a_rekey_at_once_they_end_on_one_key() {
        let (_w, mut a, mut b, _) = pair().await;
        let (r, t) = send("hi");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        settle(&mut a, &mut b).await;
        let old = a.m.chat_with(B).unwrap().keys_fp();
        for (p, other) in [(&mut a, B), (&mut b, A)] {
            let id = p.m.ready_with(other).unwrap();
            if let Some(Link::Ready(k)) = p.m.chats.get_mut(&id).map(|c| &mut c.link) {
                k.used = secret::REKEY_AFTER_MESSAGES;
            }
        }
        // both send before either hears from the other: two RequestKeys cross
        let (r1, t1) = send("from a");
        let (r2, t2) = send("from b");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r1,
            text: t1,
        })
        .await;
        b.cmd(DmCmd::Send {
            user: A,
            random_id: r2,
            text: t2,
        })
        .await;
        settle(&mut a, &mut b).await;
        let (fa, fb) = (a.m.chat_with(B).unwrap().keys_fp(), b.m.chat_with(A).unwrap().keys_fp());
        assert_eq!(fa, fb);
        assert_ne!(fa, old);
        assert!(a.texts(B).contains(&"from b".to_string()) && b.texts(A).contains(&"from a".to_string()));
        let (r3, t3) = send("after");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r3,
            text: t3,
        })
        .await;
        settle(&mut a, &mut b).await;
        assert_eq!(b.texts(A).last().map(String::as_str), Some("after"));
    }

    #[tokio::test]
    async fn a_lost_message_is_asked_again_and_the_order_kept() {
        let (world, mut a, mut b, _) = pair().await;
        let (r, t) = send("one");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        settle(&mut a, &mut b).await;
        world.0.lock().unwrap().drop_next_to = Some(B);
        for text in ["two", "three", "four"] {
            let (r, t) = send(text);
            a.cmd(DmCmd::Send {
                user: B,
                random_id: r,
                text: t,
            })
            .await;
        }
        let pts_before = b.m.pts();
        b.pump().await;
        assert_eq!(b.texts(A), vec!["one"], "three and four wait for two");
        assert_eq!(b.m.pts(), pts_before, "the place is not saved past held messages");
        settle(&mut a, &mut b).await;
        assert_eq!(b.texts(A), vec!["one", "two", "three", "four"]);
        assert!(b.m.chat_with(A).unwrap().held.is_empty());
        assert_eq!(b.m.pts(), world.0.lock().unwrap().pts.get(&B).copied());
        // the resent copy went under a fresh random_id; A's row follows it, so B's receipt still lands
        let rows = b.m.store.history(A, 10).unwrap();
        b.cmd(DmCmd::Read {
            user: A,
            max_id: rows.last().unwrap().id,
        })
        .await;
        settle(&mut a, &mut b).await;
        let states: Vec<(String, MsgState, i64)> =
            a.m.store
                .history(B, 10)
                .unwrap()
                .into_iter()
                .map(|r| (r.text, r.state, r.random_id))
                .collect();
        let theirs: Vec<(String, i64)> = rows.into_iter().map(|r| (r.text, r.random_id)).collect();
        assert!(states.iter().all(|s| s.1 == MsgState::Read), "{states:?} / {theirs:?}");
    }

    #[tokio::test]
    async fn repeats_and_tampered_envelopes_are_dropped() {
        let (world, mut a, mut b, _) = pair().await;
        let (r, t) = send("first");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        settle(&mut a, &mut b).await;
        world.0.lock().unwrap().duplicate = true;
        let (r, t) = send("twice on the wire");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        settle(&mut a, &mut b).await;
        world.0.lock().unwrap().duplicate = false;
        assert_eq!(b.texts(A), vec!["first", "twice on the wire"], "the repeat is dropped by its numbers");
        world.0.lock().unwrap().tamper_next = true;
        let (r, t) = send("tampered");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        b.pump().await;
        assert_eq!(b.texts(A).len(), 2, "a tampered envelope is never shown");
        // the next one is a gap after the dropped one: B asks again and gets the real text
        let (r, t) = send("next");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        settle(&mut a, &mut b).await;
        assert_eq!(b.texts(A), vec!["first", "twice on the wire", "tampered", "next"]);
    }

    #[tokio::test]
    async fn a_new_pc_drops_the_old_chat_and_a_new_one_starts() {
        let (world, mut a, mut b, t) = pair().await;
        let (r, tx) = send("on the old PC");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: tx,
        })
        .await;
        settle(&mut a, &mut b).await;
        let old = a.m.chat_with(B).unwrap().id;
        a.m.take();
        // B moves to a new PC: a new device key, nothing kept
        let clock: Clock = Arc::new(move || t.load(Ordering::SeqCst));
        let mut b2 = peer(&world, B, 2, 99, clock);
        b2.delivered = b.delivered;
        b2.sign_in().await;
        settle(&mut a, &mut b2).await;
        let ev = a.m.take();
        assert!(ev.contains(&DmEvent::NewPc { user: B }), "{ev:?}");
        let new = a.m.chat_with(B).expect("a new chat started").id;
        assert_ne!(new, old);
        let (r, tx) = send("on the new PC");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: tx,
        })
        .await;
        settle(&mut a, &mut b2).await;
        assert_eq!(b2.texts(A), vec!["on the new PC"]);
    }

    #[tokio::test]
    async fn a_report_proves_the_text_and_a_changed_text_does_not() {
        let (world, mut a, mut b, _) = pair().await;
        let (r, t) = send("report me");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r,
            text: t,
        })
        .await;
        settle(&mut a, &mut b).await;
        let row = b.m.store.history(A, 1).unwrap().remove(0);
        b.cmd(DmCmd::Report {
            user: A,
            id: row.id,
            reason: "spam".into(),
        })
        .await;
        assert!(b.m.take().contains(&DmEvent::Reported { user: A, id: row.id }));
        assert_eq!(world.0.lock().unwrap().reports, 1);
        // a forged text fails the server's check
        let r = b
            .rpc
            .call(&functions::messages::ReportEncrypted {
                chat_id: row.chat_id,
                random_id: row.random_id,
                text: "something else".into(),
                franking_key: row.franking_key.clone(),
                reason: "spam".into(),
            })
            .await;
        assert_eq!(r, Err(CallError::Server("FRANKING_MISMATCH".into())));
        // one's own message cannot be reported
        let mine = a.m.store.history(B, 1).unwrap().remove(0);
        a.cmd(DmCmd::Report {
            user: B,
            id: mine.id,
            reason: "x".into(),
        })
        .await;
        assert!(a.m.take().iter().any(|e| matches!(e, DmEvent::Error(_))));
    }

    #[tokio::test]
    async fn when_both_open_at_once_one_chat_stays() {
        let (_w, mut a, mut b, _) = pair().await;
        a.cmd(DmCmd::Open(B)).await;
        b.cmd(DmCmd::Open(A)).await;
        let (r1, t1) = send("crossed a");
        let (r2, t2) = send("crossed b");
        a.cmd(DmCmd::Send {
            user: B,
            random_id: r1,
            text: t1,
        })
        .await;
        b.cmd(DmCmd::Send {
            user: A,
            random_id: r2,
            text: t2,
        })
        .await;
        settle(&mut a, &mut b).await;
        let (ca, cb) = (a.m.chat_with(B).unwrap().id, b.m.chat_with(A).unwrap().id);
        assert_eq!(ca, cb, "the same chat on both sides");
        assert_eq!(a.m.chats.len(), 1);
        assert_eq!(b.m.chats.len(), 1);
        // B's id is the larger: B's request is the one that stayed
        assert_eq!(b.m.chat_with(A).unwrap().role, Role::Admin);
        assert_eq!(a.texts(B).iter().filter(|t| t.starts_with("crossed")).count(), 2);
        assert_eq!(b.texts(A).iter().filter(|t| t.starts_with("crossed")).count(), 2);
    }

    #[tokio::test]
    async fn a_request_whose_signature_does_not_verify_is_refused() {
        let (world, mut a, mut b, _) = pair().await;
        a.cmd(DmCmd::Open(B)).await;
        // the server swaps in another g_a with the old signature
        {
            let mut w = world.0.lock().unwrap();
            let inbox = w.inbox.get_mut(&B).unwrap();
            let Some((_, enums::Update::Encryption(e))) = inbox.last_mut() else {
                panic!()
            };
            let enums::EncryptedChat::Requested(r) = &mut e.chat else { panic!() };
            r.g_a = Secret::from_randoms(&[3; 256], &[]).public().to_vec();
        }
        b.pump().await;
        assert!(b.m.chats.is_empty(), "no chat on a forged g_a");
        settle(&mut a, &mut b).await;
        assert!(a.m.chats.is_empty(), "the request was discarded on both sides");
    }

    #[tokio::test]
    async fn texts_out_of_bounds_and_strangers_are_refused() {
        let (world, mut a, _b, _) = pair().await;
        a.cmd(DmCmd::Send {
            user: B,
            random_id: 1,
            text: "   ".into(),
        })
        .await;
        assert!(a.m.take().iter().any(|e| matches!(e, DmEvent::NotSent { .. })));
        a.cmd(DmCmd::Send {
            user: B,
            random_id: 2,
            text: "x".repeat(MAX_CHARS + 1),
        })
        .await;
        assert!(a.m.take().iter().any(|e| matches!(e, DmEvent::NotSent { .. })));
        // a player without a chat device
        world.0.lock().unwrap().account_keys.insert(0x77, vec![0; 32]);
        a.cmd(DmCmd::Open(0x77)).await;
        let ev = a.m.take();
        assert!(
            ev.iter().any(|e| matches!(
                e,
                DmEvent::Link {
                    user: 0x77,
                    link: DmLink::Unavailable(_)
                }
            )),
            "{ev:?}"
        );
    }
}

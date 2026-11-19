//! End-to-end direct messages (board item "MTProto chat P3"): the crypto of the chat's secret chats, without any I/O. The byte formats are
//! FH2MP's P3 contract (sections 2.1 to 2.7); the scheme is Telegram's end-to-end encryption (core.telegram.org/api/end-to-end, its
//! sequence numbers /api/end-to-end/seq_no and re-keying /api/end-to-end/pfs) on our own schema, with device certificates, signed DH
//! values and franking added.
//!
//! - Device certificate: the account key signs this install's chat device key (`device_message`).
//! - DH: RFC 3526 group 14 (2048-bit MODP, g = 2), pinned; the client's secret mixes in the server's random; every received g_a / g_b is
//!   range-checked; the exponentiation is crypto-bigint's constant-time Montgomery ladder (RustCrypto, Apache-2.0 OR MIT): it has no
//!   branch or memory access that depends on the exponent, unlike num-bigint's `modpow`.
//! - Sealing: MTProto 2.0's msg_key and AES key derivation with x = 0 for the chat's admin and 8 for its participant, AES-256-IGE from
//!   grammers-crypto (the grammers project, MIT OR Apache-2.0), 12 to 1024 bytes of random padding.
//! - Sequence numbers, re-keying and franking commitments as the contract defines them.
//!
//! Secrets (a, b, the chat keys) live in `Zeroizing` buffers and are never formatted by `Debug`.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use fh2mp_tl::{Deserializable, Serializable, enums, types};
use hmac::{KeyInit, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{NonZero, Odd, U2048};

/// The version messages.getDhConfig names for the pinned group.
pub const DH_VERSION: i32 = 1;
/// The pinned group's generator.
pub const DH_G: i32 = 2;
/// The inner layer this client writes (decryptedMessageLayer.layer).
pub const LAYER: i32 = 1;
/// Re-key after this many messages on one key (sent and received together) ...
pub const REKEY_AFTER_MESSAGES: u32 = 100;
/// ... or this long after the key was made, seconds.
pub const REKEY_AFTER_SECS: i64 = 7 * 24 * 3600;
/// The previous key is kept until this many messages went on the new one.
pub const KEEP_PREVIOUS_MESSAGES: u32 = 100;
/// sendEncrypted.data is at most this long (contract 2.8).
pub const MAX_DATA: usize = 16384;

/// RFC 3526 section 3, the 2048-bit MODP group (id 14): p = 2^2048 - 2^1984 - 1 + 2^64 * ( [2^1918 pi] + 124476 ), as the RFC prints it.
const P_HEX: &str = concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A08798E3404DD",
    "EF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F",
    "83655D23DCA3AD961C62F356208552BB9ED529077096966D670C354E4ABC9804F1746C08CA18217C32905E462E36CE3B",
    "E39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF6955817183995497CEA956AE515D2261898FA0510",
    "15728E5A8AACAA68FFFFFFFFFFFFFFFF",
);

const P: Odd<U2048> = Odd::<U2048>::from_be_hex(P_HEX);

/// The pinned prime, 256 bytes big-endian.
pub fn dh_prime() -> [u8; 256] {
    be(&P.get())
}

fn be(n: &U2048) -> [u8; 256] {
    let mut out = [0u8; 256];
    out.copy_from_slice(n.to_be_bytes().as_ref());
    out
}

/// Why a value or a message was refused; `reason()` is the word in the `chat.e2e_refused` log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The sealed data is too short or not whole AES blocks.
    Size,
    /// The data names another key.
    Fingerprint,
    /// msg_key does not match the decrypted plaintext (tampered, or another key or side).
    MsgKey,
    /// The length prefix or the padding is out of bounds.
    Padding,
    /// The inner TL does not decode, or names no layer.
    Layer,
    /// Fewer than 15 random bytes in the inner layer.
    RandomBytes,
    /// An Ed25519 signature or public key does not verify.
    Signature,
    /// messages.dhConfig names another group than the pinned one.
    DhConfig,
    /// A g_a / g_b outside 2^1984 .. p - 2^1984, or not 256 bytes.
    DhRange,
    /// The key fingerprint does not match the key both sides should have.
    KeyFingerprint,
    /// The envelope and the inner message disagree (random_id), or the franking commitment does not match.
    Envelope,
    /// The re-key exchange went wrong (unknown exchange, fingerprint mismatch).
    Rekey,
}

impl Refused {
    pub fn reason(self) -> &'static str {
        match self {
            Refused::Size => "size",
            Refused::Fingerprint => "fingerprint",
            Refused::MsgKey => "msg_key",
            Refused::Padding => "padding",
            Refused::Layer => "layer",
            Refused::RandomBytes => "random_bytes",
            Refused::Signature => "signature",
            Refused::DhConfig => "dh_config",
            Refused::DhRange => "dh_range",
            Refused::KeyFingerprint => "key_fingerprint",
            Refused::Envelope => "envelope",
            Refused::Rekey => "rekey",
        }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::DhConfig => f.write_str("DH config is not the pinned group"),
            other => write!(f, "refused: {}", other.reason()),
        }
    }
}

impl std::error::Error for Refused {}

// --- 2.1 device certificate ---

/// `"FH2MP-CHAT-DEVICE-v1\0" || realm || "\0" || u64LE(device_id) || device_pub(32)`.
pub fn device_message(realm: &str, device_id: i64, device_pub: &[u8; 32]) -> Vec<u8> {
    let mut m = b"FH2MP-CHAT-DEVICE-v1\0".to_vec();
    m.extend_from_slice(realm.as_bytes());
    m.push(0);
    m.extend_from_slice(&device_id.to_le_bytes());
    m.extend_from_slice(device_pub);
    m
}

/// The account key's signature over this install's device key (account.registerDevice).
pub fn sign_device(account: &SigningKey, realm: &str, device_id: i64, device: &SigningKey) -> [u8; 64] {
    account
        .sign(&device_message(realm, device_id, &device.verifying_key().to_bytes()))
        .to_bytes()
}

/// A chat device as the server lists it: its signature by its account key over its own fields.
pub fn verify_device(d: &types::ChatDevice, realm: &str) -> Result<(), Refused> {
    let pubkey: [u8; 32] = d.pubkey.as_slice().try_into().map_err(|_| Refused::Signature)?;
    verify(&d.account_key, &device_message(realm, d.device_id, &pubkey), &d.signature)
}

/// Ed25519 (RFC 8032) verification, strict: non-canonical and small-order keys are refused.
pub fn verify(public: &[u8], msg: &[u8], sig: &[u8]) -> Result<(), Refused> {
    let public: [u8; 32] = public.try_into().map_err(|_| Refused::Signature)?;
    let key = VerifyingKey::from_bytes(&public).map_err(|_| Refused::Signature)?;
    let sig = Signature::from_slice(sig).map_err(|_| Refused::Signature)?;
    key.verify_strict(msg, &sig).map_err(|_| Refused::Signature)
}

// --- 2.2 DH group and keys ---

/// A dhConfig the server sent must be the pinned group.
pub fn check_dh_config(g: i32, p: &[u8]) -> Result<(), Refused> {
    if g == DH_G && p == dh_prime().as_slice() {
        Ok(())
    } else {
        Err(Refused::DhConfig)
    }
}

/// The range check of every received g_a / g_b: 256 bytes, `1 < v < p-1` and `2^(2048-64) <= v <= p - 2^(2048-64)`.
pub fn check_g(v: &[u8]) -> Result<(), Refused> {
    if v.len() != 256 {
        return Err(Refused::DhRange);
    }
    // public values: variable-time comparisons are fine here
    let n = U2048::from_be_slice(v);
    let p = P.get();
    let low = U2048::ONE.shl_vartime(2048 - 64);
    let high = p.wrapping_sub(&low);
    let p1 = p.wrapping_sub(&U2048::ONE);
    let ok = n.cmp_vartime(&U2048::ONE).is_gt() && n.cmp_vartime(&p1).is_lt() && n.cmp_vartime(&low).is_ge() && n.cmp_vartime(&high).is_le();
    if ok { Ok(()) } else { Err(Refused::DhRange) }
}

fn params() -> FixedMontyParams<{ U2048::LIMBS }> {
    // the modulus is public, so its Montgomery parameters may be computed in variable time
    FixedMontyParams::new_vartime(P)
}

/// base^exp mod p, constant-time in `exp` (crypto-bigint's fixed-window Montgomery exponentiation over every exponent bit).
fn modexp(base: &U2048, exp: &U2048) -> Zeroizing<[u8; 256]> {
    let r = FixedMontyForm::new(base, &params()).pow(exp).retrieve();
    Zeroizing::new(be(&r))
}

/// One side's DH secret (a or b), reduced mod p.
pub struct Secret {
    a: Zeroizing<[u8; 256]>,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl Secret {
    /// 256 fresh random bytes XOR the server's random (dhConfig.random).
    pub fn generate(server_random: &[u8]) -> Secret {
        let mut own = Zeroizing::new([0u8; 256]);
        getrandom::fill(own.as_mut()).expect("the system's random source");
        Secret::from_randoms(&own, server_random)
    }

    /// `own XOR server_random` (right-aligned when shorter than 256 bytes; only its last 256 bytes when longer), read big-endian, mod p.
    pub fn from_randoms(own: &[u8; 256], server_random: &[u8]) -> Secret {
        let mut a = Zeroizing::new(*own);
        let r = &server_random[server_random.len().saturating_sub(256)..];
        let off = 256 - r.len();
        for (i, b) in r.iter().enumerate() {
            a[off + i] ^= b;
        }
        let n = U2048::from_be_slice(a.as_ref());
        let reduced = n.rem(&NonZero::new(P.get()).expect("p is not zero"));
        Secret {
            a: Zeroizing::new(be(&reduced)),
        }
    }

    /// The stored form (already reduced).
    pub fn from_bytes(a: &[u8; 256]) -> Secret {
        Secret { a: Zeroizing::new(*a) }
    }

    pub fn to_bytes(&self) -> Zeroizing<[u8; 256]> {
        self.a.clone()
    }

    /// g^a mod p.
    pub fn public(&self) -> [u8; 256] {
        *modexp(&U2048::from_u64(DH_G as u64), &U2048::from_be_slice(self.a.as_ref()))
    }

    /// The shared key with the peer's public value, after its range check.
    pub fn shared(&self, peer: &[u8]) -> Result<ChatKey, Refused> {
        check_g(peer)?;
        let key = modexp(&U2048::from_be_slice(peer), &U2048::from_be_slice(self.a.as_ref()));
        Ok(ChatKey::from_bytes(&key))
    }
}

/// `i64` from the last 8 bytes of SHA1(key), little-endian.
pub fn fingerprint(key: &[u8; 256]) -> i64 {
    let h = Sha1::digest(key);
    i64::from_le_bytes(h[12..20].try_into().unwrap())
}

/// A secret chat's 256-byte key and its fingerprint.
#[derive(Clone)]
pub struct ChatKey {
    key: Zeroizing<[u8; 256]>,
    fingerprint: i64,
}

impl std::fmt::Debug for ChatKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ChatKey({:016x})", self.fingerprint as u64)
    }
}

impl ChatKey {
    pub fn from_bytes(key: &[u8; 256]) -> ChatKey {
        ChatKey {
            key: Zeroizing::new(*key),
            fingerprint: fingerprint(key),
        }
    }

    pub fn to_bytes(&self) -> Zeroizing<[u8; 256]> {
        self.key.clone()
    }

    pub fn fingerprint(&self) -> i64 {
        self.fingerprint
    }
}

// --- 2.3 request and accept signatures ---

/// Who is in a secret chat: the requester (admin) and the other side (participant), each with its chat device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parties {
    pub admin_id: i64,
    pub admin_device: i64,
    pub participant_id: i64,
    pub participant_device: i64,
}

impl Parties {
    fn put(&self, m: &mut Vec<u8>) {
        for v in [self.admin_id, self.admin_device, self.participant_id, self.participant_device] {
            m.extend_from_slice(&v.to_le_bytes());
        }
    }
}

/// `"FH2MP-CHAT-DH-v1\0request\0" || ids || g_a(256)`, signed by the admin's device key. requestEncryption's random_id is not in it: the
/// participant only gets encryptedChatRequested, which does not carry it.
pub fn request_message(p: &Parties, g_a: &[u8]) -> Vec<u8> {
    let mut m = b"FH2MP-CHAT-DH-v1\0request\0".to_vec();
    p.put(&mut m);
    m.extend_from_slice(g_a);
    m
}

/// `"FH2MP-CHAT-DH-v1\0accept\0" || i32LE(chat_id) || ids || g_a(256) || g_b(256) || u64LE(key_fingerprint)`, signed by the
/// participant's device key.
pub fn accept_message(chat_id: i32, p: &Parties, g_a: &[u8], g_b: &[u8], key_fingerprint: i64) -> Vec<u8> {
    let mut m = b"FH2MP-CHAT-DH-v1\0accept\0".to_vec();
    m.extend_from_slice(&chat_id.to_le_bytes());
    p.put(&mut m);
    m.extend_from_slice(g_a);
    m.extend_from_slice(g_b);
    m.extend_from_slice(&key_fingerprint.to_le_bytes());
    m
}

pub fn sign(device: &SigningKey, msg: &[u8]) -> [u8; 64] {
    device.sign(msg).to_bytes()
}

// --- 2.4 sealing ---

/// A side of a secret chat: the admin seals with x = 0 and has the sequence bit 0, the participant x = 8 and bit 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Admin,
    Participant,
}

impl Role {
    pub fn x(self) -> usize {
        match self {
            Role::Admin => 0,
            Role::Participant => 8,
        }
    }

    pub fn bit(self) -> i32 {
        match self {
            Role::Admin => 0,
            Role::Participant => 1,
        }
    }

    pub fn other(self) -> Role {
        match self {
            Role::Admin => Role::Participant,
            Role::Participant => Role::Admin,
        }
    }
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

/// MTProto 2.0's aes_key and aes_iv from the key and msg_key (core.telegram.org/mtproto/description; as grammers-crypto's `calc_key`).
fn kdf(key: &[u8; 256], msg_key: &[u8], x: usize) -> (Zeroizing<[u8; 32]>, Zeroizing<[u8; 32]>) {
    let a = Zeroizing::new(sha256(&[msg_key, &key[x..x + 36]]));
    let b = Zeroizing::new(sha256(&[&key[40 + x..40 + x + 36], msg_key]));
    let mut aes_key = Zeroizing::new([0u8; 32]);
    aes_key[0..8].copy_from_slice(&a[0..8]);
    aes_key[8..24].copy_from_slice(&b[8..24]);
    aes_key[24..32].copy_from_slice(&a[24..32]);
    let mut aes_iv = Zeroizing::new([0u8; 32]);
    aes_iv[0..8].copy_from_slice(&b[0..8]);
    aes_iv[8..24].copy_from_slice(&a[8..24]);
    aes_iv[24..32].copy_from_slice(&b[24..32]);
    (aes_key, aes_iv)
}

/// The msg_key, aes_key and aes_iv a whole plaintext (length, inner, padding) is sealed with by `from`, for the cross-language vectors.
pub fn derive(key: &ChatKey, from: Role, plaintext: &[u8]) -> ([u8; 16], Zeroizing<[u8; 32]>, Zeroizing<[u8; 32]>) {
    let mk = msg_key(&key.key, plaintext, from.x());
    let (k, iv) = kdf(&key.key, &mk, from.x());
    (mk, k, iv)
}

fn msg_key(key: &[u8; 256], plaintext: &[u8], x: usize) -> [u8; 16] {
    let large = sha256(&[&key[88 + x..88 + x + 32], plaintext]);
    large[8..24].try_into().unwrap()
}

/// How much padding a sealed inner of `len` bytes gets: 12 to 27 bytes to fill the last block, plus 0 to 3 random blocks.
fn padding_len(len: usize) -> usize {
    let base = 12 + (16 - (4 + len + 12) % 16) % 16;
    let mut r = [0u8; 1];
    getrandom::fill(&mut r).expect("the system's random source");
    base + 16 * (r[0] as usize % 4)
}

/// Seals an inner layer (`decryptedMessageLayer`, boxed TL) with fresh random padding.
pub fn seal(key: &ChatKey, from: Role, inner: &[u8]) -> Vec<u8> {
    let mut pad = vec![0u8; padding_len(inner.len())];
    getrandom::fill(&mut pad).expect("the system's random source");
    seal_padded(key, from, inner, &pad).expect("the padding fits by construction")
}

/// Seals with the given padding (12 to 1024 bytes making the plaintext whole blocks): `u64LE(fingerprint) || msg_key ||
/// AES-256-IGE(u32LE(len) || inner || padding)`.
pub fn seal_padded(key: &ChatKey, from: Role, inner: &[u8], padding: &[u8]) -> Result<Vec<u8>, Refused> {
    if !(12..=1024).contains(&padding.len()) || !(4 + inner.len() + padding.len()).is_multiple_of(16) {
        return Err(Refused::Padding);
    }
    let x = from.x();
    let mut pt = Zeroizing::new(Vec::with_capacity(4 + inner.len() + padding.len()));
    pt.extend_from_slice(&(inner.len() as u32).to_le_bytes());
    pt.extend_from_slice(inner);
    pt.extend_from_slice(padding);
    let mk = msg_key(&key.key, &pt, x);
    let (aes_key, aes_iv) = kdf(&key.key, &mk, x);
    grammers_crypto::aes::ige_encrypt(&mut pt, &aes_key, &aes_iv);
    let mut out = Vec::with_capacity(24 + pt.len());
    out.extend_from_slice(&key.fingerprint.to_le_bytes());
    out.extend_from_slice(&mk);
    out.extend_from_slice(&pt);
    Ok(out)
}

/// The key fingerprint a sealed message names.
pub fn data_fingerprint(data: &[u8]) -> Option<i64> {
    Some(i64::from_le_bytes(data.get(..8)?.try_into().ok()?))
}

/// Opens data sealed by `from` under `key`: the fingerprint, msg_key (compared in constant time), the length and the padding are checked.
/// -> the inner layer's bytes.
pub fn open(key: &ChatKey, from: Role, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, Refused> {
    if data.len() < 24 + 16 || !(data.len() - 24).is_multiple_of(16) {
        return Err(Refused::Size);
    }
    if data_fingerprint(data) != Some(key.fingerprint) {
        return Err(Refused::Fingerprint);
    }
    let x = from.x();
    let mk = &data[8..24];
    let (aes_key, aes_iv) = kdf(&key.key, mk, x);
    let mut pt = Zeroizing::new(data[24..].to_vec());
    grammers_crypto::aes::ige_decrypt(&mut pt, &aes_key, &aes_iv);
    let ours = msg_key(&key.key, &pt, x);
    if !bool::from(ours.ct_eq(mk)) {
        return Err(Refused::MsgKey);
    }
    let len = u32::from_le_bytes(pt[..4].try_into().unwrap()) as usize;
    let padding = pt.len().checked_sub(4).and_then(|n| n.checked_sub(len)).ok_or(Refused::Padding)?;
    if !(12..=1024).contains(&padding) {
        return Err(Refused::Padding);
    }
    Ok(Zeroizing::new(pt[4..4 + len].to_vec()))
}

/// The inner layer around a message, with 16 fresh random bytes.
pub fn layer_bytes(in_seq_no: i32, out_seq_no: i32, message: enums::DecryptedMessage) -> Vec<u8> {
    let mut random_bytes = vec![0u8; 16];
    getrandom::fill(&mut random_bytes).expect("the system's random source");
    enums::DecryptedMessageLayer::Layer(types::DecryptedMessageLayer {
        random_bytes,
        layer: LAYER,
        in_seq_no,
        out_seq_no,
        message,
    })
    .to_bytes()
}

/// Decodes an opened inner layer: it must be layer 1 with nothing after it, and carry at least 15 random bytes.
pub fn parse_layer(inner: &[u8]) -> Result<types::DecryptedMessageLayer, Refused> {
    let whole = enums::DecryptedMessageLayer::from_bytes(inner).map_err(|_| Refused::Layer)?;
    if whole.to_bytes().len() != inner.len() {
        return Err(Refused::Layer);
    }
    let enums::DecryptedMessageLayer::Layer(l) = whole;
    if l.layer != LAYER {
        return Err(Refused::Layer);
    }
    if l.random_bytes.len() < 15 {
        return Err(Refused::RandomBytes);
    }
    Ok(l)
}

// --- 2.5 sequence numbers ---

/// One side's message counts on a chat (Telegram's seq_no rule).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seq {
    /// Messages this side sent on the chat.
    pub sent: i32,
    /// Messages this side took from the peer, in order.
    pub received: i32,
}

/// Where a received message stands in the peer's numbering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// The one expected next.
    Next,
    /// Already taken: dropped.
    Repeat,
    /// Messages are missing before it: `start..=end` in the sender's numbering (decryptedMessageActionResend).
    Gap { start: i32, end: i32 },
    /// The numbering cannot be right (wrong parity, or the peer claims to have read more than this side sent): the chat is broken.
    Broken(&'static str),
}

impl Seq {
    /// The numbers of the next message this side (`me`) sends: (in_seq_no, out_seq_no); counts it as sent.
    pub fn next_out(&mut self, me: Role) -> (i32, i32) {
        let out = 2 * self.sent + me.bit();
        let inn = 2 * self.received + (1 - me.bit());
        self.sent += 1;
        (inn, out)
    }

    /// The peer's out_seq_no this side expects next.
    pub fn expected(&self, me: Role) -> i32 {
        2 * self.received + me.other().bit()
    }

    /// Checks a message from the peer; `take` counts it once it is in order and handled.
    pub fn check(&self, me: Role, in_seq_no: i32, out_seq_no: i32) -> Order {
        let peer = me.other();
        if out_seq_no < 0 || out_seq_no & 1 != peer.bit() {
            return Order::Broken("out_seq_no parity");
        }
        if in_seq_no < 0 || in_seq_no & 1 != me.bit() {
            return Order::Broken("in_seq_no parity");
        }
        if (in_seq_no - me.bit()) / 2 > self.sent {
            return Order::Broken("in_seq_no ahead of what was sent");
        }
        let expected = self.expected(me);
        match out_seq_no.cmp(&expected) {
            std::cmp::Ordering::Less => Order::Repeat,
            std::cmp::Ordering::Equal => Order::Next,
            std::cmp::Ordering::Greater => Order::Gap {
                start: expected,
                end: out_seq_no - 2,
            },
        }
    }

    pub fn take(&mut self) {
        self.received += 1;
    }
}

// --- 2.6 re-key ---

/// A re-key exchange in flight on one side.
#[derive(Debug)]
pub enum Exchange {
    None,
    /// This side sent RequestKey and waits for AcceptKey.
    Requested {
        id: i64,
        secret: Secret,
    },
    /// This side sent AcceptKey and waits for CommitKey; the next key is known.
    Accepted {
        id: i64,
        key: ChatKey,
    },
}

/// A chat's keys: the current one, the previous one (kept to open late messages), and the re-key exchanges in flight.
#[derive(Debug)]
pub struct Keys {
    pub current: ChatKey,
    /// When the current key was made, seconds since 1970.
    pub made: i64,
    /// Messages sealed or opened with the current key.
    pub used: u32,
    pub previous: Option<ChatKey>,
    /// How many more messages the previous key may open before it is forgotten.
    pub previous_left: u32,
    pub exchange: Exchange,
}

/// What an exchange step asks this side to send (sealed with the current key, before any switch).
#[derive(Debug, PartialEq)]
pub enum KeyStep {
    Nothing,
    Send(enums::DecryptedMessageAction),
    /// Send this CommitKey, then call `Keys::commit_switch` with the key: everything after it is sealed with the new key.
    Commit(enums::DecryptedMessageAction),
}

impl Keys {
    pub fn new(key: ChatKey, now: i64) -> Keys {
        Keys {
            current: key,
            made: now,
            used: 0,
            previous: None,
            previous_left: 0,
            exchange: Exchange::None,
        }
    }

    /// The current key has done its share and no exchange is in flight.
    pub fn due(&self, now: i64) -> bool {
        matches!(self.exchange, Exchange::None) && (self.used >= REKEY_AFTER_MESSAGES || now - self.made >= REKEY_AFTER_SECS)
    }

    /// Starts an exchange: RequestKey{exchange_id, g_a'}.
    pub fn request(&mut self, id: i64, secret: Secret) -> enums::DecryptedMessageAction {
        let g_a = secret.public().to_vec();
        self.exchange = Exchange::Requested { id, secret };
        enums::DecryptedMessageAction::RequestKey(types::DecryptedMessageActionRequestKey { exchange_id: id, g_a })
    }

    /// The peer's RequestKey: AcceptKey with this side's g_b'. When both sides started at once, the exchange with the larger exchange_id
    /// (as u64) wins and the other is answered with AbortKey; a second request while one accepted waits for its CommitKey is aborted too.
    pub fn on_request(&mut self, id: i64, g_a: &[u8], secret: impl FnOnce() -> Secret) -> KeyStep {
        match &self.exchange {
            Exchange::Requested { id: ours, .. } if (id as u64) <= (*ours as u64) => return abort(id),
            Exchange::Accepted { .. } => return abort(id),
            _ => {}
        }
        let b = secret();
        let Ok(key) = b.shared(g_a) else {
            // a value out of range: this exchange ends, ours (if any) was the smaller one and is dropped as well
            self.exchange = Exchange::None;
            return abort(id);
        };
        let fp = key.fingerprint();
        let g_b = b.public().to_vec();
        self.exchange = Exchange::Accepted { id, key };
        KeyStep::Send(enums::DecryptedMessageAction::AcceptKey(types::DecryptedMessageActionAcceptKey {
            exchange_id: id,
            g_b,
            key_fingerprint: fp,
        }))
    }

    /// The peer's AcceptKey to our RequestKey: CommitKey, and the new key to switch to once it is sent. An AcceptKey for no exchange of ours
    /// is ignored; a bad g_b' or a fingerprint that does not match ends the exchange with AbortKey.
    pub fn on_accept(&mut self, id: i64, g_b: &[u8], key_fingerprint: i64) -> (KeyStep, Option<ChatKey>) {
        let Exchange::Requested { id: ours, secret } = &self.exchange else {
            return (KeyStep::Nothing, None);
        };
        if *ours != id {
            return (KeyStep::Nothing, None);
        }
        let key = match secret.shared(g_b) {
            Ok(k) if k.fingerprint() == key_fingerprint => k,
            _ => {
                self.exchange = Exchange::None;
                return (abort(id), None);
            }
        };
        let step = KeyStep::Commit(enums::DecryptedMessageAction::CommitKey(types::DecryptedMessageActionCommitKey {
            exchange_id: id,
            key_fingerprint,
        }));
        (step, Some(key))
    }

    /// After CommitKey went out sealed with the old key.
    pub fn commit_switch(&mut self, key: ChatKey, now: i64) {
        self.switch(key, now);
    }

    /// The peer's CommitKey to our AcceptKey: switch. A CommitKey for no exchange of ours is ignored; one naming another fingerprint ends
    /// the exchange with AbortKey.
    pub fn on_commit(&mut self, id: i64, key_fingerprint: i64, now: i64) -> KeyStep {
        if !matches!(&self.exchange, Exchange::Accepted { id: ours, .. } if *ours == id) {
            return KeyStep::Nothing;
        }
        let Exchange::Accepted { key, .. } = std::mem::replace(&mut self.exchange, Exchange::None) else {
            unreachable!("checked above")
        };
        if key.fingerprint() != key_fingerprint {
            return abort(id);
        }
        self.switch(key, now);
        KeyStep::Nothing
    }

    /// The peer's AbortKey: the exchange of that id ends.
    pub fn on_abort(&mut self, id: i64) {
        let ours = match &self.exchange {
            Exchange::Requested { id, .. } | Exchange::Accepted { id, .. } => Some(*id),
            Exchange::None => None,
        };
        if ours == Some(id) {
            self.exchange = Exchange::None;
        }
    }

    fn switch(&mut self, key: ChatKey, now: i64) {
        self.previous = Some(std::mem::replace(&mut self.current, key));
        self.previous_left = KEEP_PREVIOUS_MESSAGES;
        self.made = now;
        self.used = 0;
        self.exchange = Exchange::None;
    }

    /// The key a sealed message names: the current one, the previous one, or the one an accepted exchange is about to switch to.
    pub fn find(&self, fp: i64) -> Option<&ChatKey> {
        if self.current.fingerprint() == fp {
            return Some(&self.current);
        }
        if let Some(p) = self.previous.as_ref().filter(|p| p.fingerprint() == fp) {
            return Some(p);
        }
        match &self.exchange {
            Exchange::Accepted { key, .. } if key.fingerprint() == fp => Some(key),
            _ => None,
        }
    }

    /// A message was sealed or opened under `fp`: those on the current key count towards the next re-key; the previous key opens 100
    /// more and is then forgotten.
    pub fn used_once(&mut self, fp: i64) {
        if fp == self.current.fingerprint() {
            self.used = self.used.saturating_add(1);
        } else if self.previous.as_ref().is_some_and(|p| p.fingerprint() == fp) {
            self.previous_left = self.previous_left.saturating_sub(1);
            if self.previous_left == 0 {
                self.previous = None;
            }
        }
    }
}

fn abort(id: i64) -> KeyStep {
    KeyStep::Send(enums::DecryptedMessageAction::AbortKey(types::DecryptedMessageActionAbortKey {
        exchange_id: id,
    }))
}

// --- 2.7 franking ---

type HmacSha256 = hmac::Hmac<Sha256>;

fn frank_mac(franking_key: &[u8], sender_id: i64, recipient_id: i64, random_id: i64, text: &str) -> HmacSha256 {
    let mut m = <HmacSha256 as KeyInit>::new_from_slice(franking_key).expect("HMAC takes any key length");
    m.update(b"FH2MP-CHAT-FRANK-v1\0");
    m.update(&sender_id.to_le_bytes());
    m.update(&recipient_id.to_le_bytes());
    m.update(&random_id.to_le_bytes());
    m.update(text.as_bytes());
    m
}

/// `HMAC-SHA256(franking_key, "FH2MP-CHAT-FRANK-v1\0" || u64LE(sender_id) || u64LE(recipient_id) || u64LE(random_id) || text)`.
pub fn commitment(franking_key: &[u8], sender_id: i64, recipient_id: i64, random_id: i64, text: &str) -> [u8; 32] {
    frank_mac(franking_key, sender_id, recipient_id, random_id, text)
        .finalize()
        .into_bytes()
        .into()
}

/// The commitment a received message came with matches its text and franking key (constant time).
pub fn check_commitment(commitment: &[u8], franking_key: &[u8], sender_id: i64, recipient_id: i64, random_id: i64, text: &str) -> bool {
    frank_mac(franking_key, sender_id, recipient_id, random_id, text)
        .verify_slice(commitment)
        .is_ok()
}

/// 32 fresh random bytes (franking keys).
pub fn random32() -> Zeroizing<[u8; 32]> {
    let mut k = Zeroizing::new([0u8; 32]);
    getrandom::fill(k.as_mut()).expect("the system's random source");
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seed: u8) -> ChatKey {
        let mut k = [0u8; 256];
        for (i, b) in k.iter_mut().enumerate() {
            *b = seed.wrapping_mul(31).wrapping_add(i as u8);
        }
        ChatKey::from_bytes(&k)
    }

    fn secret(seed: u8) -> Secret {
        Secret::from_randoms(&[seed; 256], &[0x5a; 32])
    }

    fn text_layer(in_seq: i32, out_seq: i32, text: &str) -> Vec<u8> {
        layer_bytes(
            in_seq,
            out_seq,
            enums::DecryptedMessage::Message(types::DecryptedMessage {
                random_id: 77,
                date: 1_700_000_000,
                text: text.into(),
                franking_key: vec![1; 32],
            }),
        )
    }

    #[test]
    fn the_pinned_prime_is_rfc_3526_group_14() {
        let p = dh_prime();
        assert_eq!(p.len() * 8, 2048);
        assert_eq!(P.get().bit_width_vartime(), 2048, "the top bit is set");
        assert!(p[..8].iter().all(|&b| b == 0xff), "top 64 bits all ones");
        assert!(p[248..].iter().all(|&b| b == 0xff), "bottom 64 bits all ones");
        assert_eq!(&p[8..12], &[0xc9, 0x0f, 0xda, 0xa2], "then pi's bits, as the RFC prints them");
        // a slip in the 512 hex digits would break these: p is prime (Fermat, base 3) and, being 7 mod 8 with q = (p-1)/2 prime, has 2 in
        // its order-q subgroup (2^q = 1)
        let one = {
            let mut o = [0u8; 256];
            o[255] = 1;
            o
        };
        let pm1 = P.get().wrapping_sub(&U2048::ONE);
        assert_eq!(*modexp(&U2048::from_u64(3), &pm1), one);
        assert_eq!(*modexp(&U2048::from_u64(2), &pm1.shr_vartime(1)), one);
        assert_eq!(p[255] & 7, 7);
        assert!(check_dh_config(2, &p).is_ok());
        assert_eq!(check_dh_config(3, &p), Err(Refused::DhConfig));
        let mut q = p;
        q[100] ^= 1;
        assert_eq!(check_dh_config(2, &q), Err(Refused::DhConfig));
    }

    #[test]
    fn both_sides_reach_the_same_key_and_the_range_is_checked() {
        let (a, b) = (secret(1), secret(2));
        let (ga, gb) = (a.public(), b.public());
        assert!(check_g(&ga).is_ok() && check_g(&gb).is_ok());
        let (ka, kb) = (a.shared(&gb).unwrap(), b.shared(&ga).unwrap());
        assert_eq!(*ka.to_bytes(), *kb.to_bytes());
        assert_eq!(ka.fingerprint(), kb.fingerprint());
        assert_eq!(ka.fingerprint(), fingerprint(&ka.to_bytes()));
        // the bounds: 2^1984 (byte 7 = 1) and p - 2^1984 (p's byte 7 is 0xff) are in; one below and one above are out
        let p = dh_prime();
        let mut low = [0u8; 256];
        low[7] = 1;
        assert!(check_g(&low).is_ok());
        let mut below = [0u8; 256];
        below[8..].fill(0xff);
        assert_eq!(check_g(&below), Err(Refused::DhRange));
        let mut high = p;
        high[7] = 0xfe;
        assert!(check_g(&high).is_ok());
        // p - 2^1984 + 1: p ends in 64 one bits, so the carry runs into byte 247
        let mut above = high;
        above[248..].fill(0);
        above[247] += 1;
        assert_eq!(check_g(&above), Err(Refused::DhRange));
        // and the plain ones: 2, p - 1, p, a short value
        let mut two = [0u8; 256];
        two[255] = 2;
        let mut p1 = p;
        p1[255] -= 1;
        assert_eq!(check_g(&two), Err(Refused::DhRange));
        assert_eq!(check_g(&p1), Err(Refused::DhRange));
        assert_eq!(check_g(&p), Err(Refused::DhRange));
        assert_eq!(check_g(&ga[1..]), Err(Refused::DhRange));
        assert_eq!(a.shared(&two).unwrap_err(), Refused::DhRange);
    }

    #[test]
    fn the_secret_mixes_the_servers_random_right_aligned_and_is_reduced() {
        let own = [0u8; 256];
        let s = Secret::from_randoms(&own, &[0xff; 3]);
        let b = s.to_bytes();
        assert!(b[..253].iter().all(|&x| x == 0) && b[253..] == [0xff; 3]);
        // all ones is above p: reduced
        let s = Secret::from_randoms(&[0xff; 256], &[]);
        let b = s.to_bytes();
        assert!(U2048::from_be_slice(b.as_ref()).cmp_vartime(&P.get()).is_lt());
        // 2^0: g^1 = 2
        let mut one = [0u8; 256];
        one[255] = 1;
        let mut two = [0u8; 256];
        two[255] = 2;
        assert_eq!(Secret::from_bytes(&one).public(), two);
    }

    #[test]
    fn device_certificates_and_dh_signatures_verify_and_refuse_tampering() {
        let account = SigningKey::from_bytes(&[3; 32]);
        let device = SigningKey::from_bytes(&[4; 32]);
        let sig = sign_device(&account, "test", 0x77, &device);
        let mut d = types::ChatDevice {
            user_id: 1,
            device_id: 0x77,
            pubkey: device.verifying_key().to_bytes().to_vec(),
            account_key: account.verifying_key().to_bytes().to_vec(),
            signature: sig.to_vec(),
            date: 0,
        };
        assert!(verify_device(&d, "test").is_ok());
        assert_eq!(verify_device(&d, "prod"), Err(Refused::Signature), "the realm is signed");
        d.device_id = 0x78;
        assert_eq!(verify_device(&d, "test"), Err(Refused::Signature));
        d.device_id = 0x77;
        d.pubkey[0] ^= 1;
        assert_eq!(verify_device(&d, "test"), Err(Refused::Signature));
        let m = device_message("test", 1, &[9; 32]);
        assert_eq!(&m[..21], b"FH2MP-CHAT-DEVICE-v1\0");
        assert_eq!(m.len(), 21 + 4 + 1 + 8 + 32);

        let parties = Parties {
            admin_id: 1,
            admin_device: 2,
            participant_id: 3,
            participant_device: 4,
        };
        let ga = secret(5).public();
        let gb = secret(6).public();
        let req = request_message(&parties, &ga);
        assert_eq!(req.len(), 25 + 32 + 256);
        let rs = sign(&device, &req);
        assert!(verify(&device.verifying_key().to_bytes(), &req, &rs).is_ok());
        let mut bad = req.clone();
        bad[30] ^= 1;
        assert_eq!(verify(&device.verifying_key().to_bytes(), &bad, &rs), Err(Refused::Signature));
        let acc = accept_message(9, &parties, &ga, &gb, -1);
        assert_eq!(acc.len(), 24 + 4 + 32 + 512 + 8);
        let asig = sign(&device, &acc);
        assert!(verify(&device.verifying_key().to_bytes(), &acc, &asig).is_ok());
        assert_eq!(verify(&account.verifying_key().to_bytes(), &acc, &asig), Err(Refused::Signature));
    }

    #[test]
    fn sealed_messages_open_on_the_other_side_only() {
        let k = key(1);
        let inner = text_layer(1, 0, "hello there");
        let data = seal(&k, Role::Admin, &inner);
        assert_eq!(data_fingerprint(&data), Some(k.fingerprint()));
        assert!((data.len() - 24).is_multiple_of(16));
        assert_eq!(*open(&k, Role::Admin, &data).unwrap(), inner);
        // the participant's direction derives other AES keys
        assert_eq!(open(&k, Role::Participant, &data), Err(Refused::MsgKey));
        // another key
        assert_eq!(open(&key(2), Role::Admin, &data), Err(Refused::Fingerprint));
        let l = parse_layer(&open(&k, Role::Admin, &data).unwrap()).unwrap();
        assert_eq!((l.in_seq_no, l.out_seq_no, l.layer), (1, 0, 1));
        assert!(matches!(l.message, enums::DecryptedMessage::Message(m) if m.text == "hello there"));
    }

    #[test]
    fn tampering_and_bad_padding_are_refused() {
        let k = key(3);
        let inner = text_layer(1, 0, "x");
        let data = seal(&k, Role::Participant, &inner);
        for i in [8, 20, 24, 40, data.len() - 1] {
            let mut t = data.clone();
            t[i] ^= 0x80;
            assert_eq!(open(&k, Role::Participant, &t), Err(Refused::MsgKey), "byte {i}");
        }
        assert_eq!(open(&k, Role::Participant, &data[..data.len() - 16]), Err(Refused::MsgKey));
        assert_eq!(open(&k, Role::Participant, &data[..data.len() - 1]), Err(Refused::Size));
        assert_eq!(open(&k, Role::Participant, &data[..32]), Err(Refused::Size));
        // padding the seal side refuses
        assert_eq!(seal_padded(&k, Role::Admin, &inner, &[0; 4]), Err(Refused::Padding));
        assert_eq!(seal_padded(&k, Role::Admin, &[0; 12], &[0; 1028]), Err(Refused::Padding));
        assert_eq!(seal_padded(&k, Role::Admin, &[0; 12], &[0; 13]), Err(Refused::Padding));
        // a plaintext whose length prefix leaves less than 12 bytes of padding, sealed correctly otherwise
        let mut pt = 20u32.to_le_bytes().to_vec(); // claims 20 of 28 bytes: 4 bytes of padding
        pt.extend_from_slice(&[7; 28]);
        let raw = raw_seal(&k, Role::Admin, &pt);
        assert_eq!(open(&k, Role::Admin, &raw), Err(Refused::Padding));
        // a length beyond the plaintext
        let mut pt = 1000u32.to_le_bytes().to_vec();
        pt.extend_from_slice(&[7; 28]);
        assert_eq!(open(&k, Role::Admin, &raw_seal(&k, Role::Admin, &pt)), Err(Refused::Padding));
        // padding of more than 1024 bytes
        let mut pt = 0u32.to_le_bytes().to_vec();
        pt.extend_from_slice(&vec![7; 1036]);
        assert_eq!(open(&k, Role::Admin, &raw_seal(&k, Role::Admin, &pt)), Err(Refused::Padding));
        // too few random bytes in the layer
        let short = enums::DecryptedMessageLayer::Layer(types::DecryptedMessageLayer {
            random_bytes: vec![0; 14],
            layer: 1,
            in_seq_no: 0,
            out_seq_no: 0,
            message: enums::DecryptedMessage::Service(types::DecryptedMessageService {
                random_id: 1,
                action: enums::DecryptedMessageAction::Noop,
            }),
        })
        .to_bytes();
        assert_eq!(parse_layer(&short).unwrap_err(), Refused::RandomBytes);
        // bytes after the layer, or another layer number
        let mut trailing = text_layer(1, 0, "x");
        trailing.extend_from_slice(&[0; 4]);
        assert_eq!(parse_layer(&trailing).unwrap_err(), Refused::Layer);
        let mut l2 = parse_layer(&text_layer(1, 0, "x")).unwrap();
        l2.layer = 2;
        assert_eq!(
            parse_layer(&enums::DecryptedMessageLayer::Layer(l2).to_bytes()).unwrap_err(),
            Refused::Layer
        );
        assert_eq!(parse_layer(&[1, 2, 3, 4]).unwrap_err(), Refused::Layer);
    }

    /// Seals a whole plaintext as given (length prefix and padding included), to test what `open` refuses.
    fn raw_seal(k: &ChatKey, from: Role, pt: &[u8]) -> Vec<u8> {
        let x = from.x();
        let mut pt = pt.to_vec();
        let mk = msg_key(&k.key, &pt, x);
        let (ak, iv) = kdf(&k.key, &mk, x);
        grammers_crypto::aes::ige_encrypt(&mut pt, &ak, &iv);
        let mut out = k.fingerprint().to_le_bytes().to_vec();
        out.extend_from_slice(&mk);
        out.extend_from_slice(&pt);
        out
    }

    #[test]
    fn sequence_numbers_follow_telegrams_rule() {
        let (mut admin, mut part) = (Seq::default(), Seq::default());
        // admin sends two, participant takes them
        let m1 = admin.next_out(Role::Admin);
        let m2 = admin.next_out(Role::Admin);
        assert_eq!((m1, m2), ((1, 0), (1, 2)));
        assert_eq!(part.check(Role::Participant, m1.0, m1.1), Order::Next);
        part.take();
        assert_eq!(part.check(Role::Participant, m1.0, m1.1), Order::Repeat);
        assert_eq!(part.check(Role::Participant, m2.0, m2.1), Order::Next);
        part.take();
        // the participant answers: its in_seq_no says it took two
        let r1 = part.next_out(Role::Participant);
        assert_eq!(r1, (4, 1));
        assert_eq!(admin.check(Role::Admin, r1.0, r1.1), Order::Next);
        admin.take();
        // a gap: the admin's 3rd message is lost, the 4th arrives
        let _lost = admin.next_out(Role::Admin);
        let m4 = admin.next_out(Role::Admin);
        assert_eq!(part.check(Role::Participant, m4.0, m4.1), Order::Gap { start: 4, end: 4 });
        let m5 = admin.next_out(Role::Admin);
        assert_eq!(part.check(Role::Participant, m5.0, m5.1), Order::Gap { start: 4, end: 6 });
        // broken: wrong parity, or a claim to have taken messages never sent
        assert_eq!(part.check(Role::Participant, m4.0, 5), Order::Broken("out_seq_no parity"));
        assert_eq!(part.check(Role::Participant, 2, 6), Order::Broken("in_seq_no parity"));
        assert_eq!(part.check(Role::Participant, 5, 6), Order::Broken("in_seq_no ahead of what was sent"));
    }

    #[test]
    fn a_rekey_switches_both_sides() {
        let k = key(9);
        let (mut a, mut b) = (Keys::new(k.clone(), 0), Keys::new(k, 0));
        assert!(!a.due(10));
        a.used = 100;
        assert!(a.due(10));
        let req = a.request(11, secret(1));
        assert!(!a.due(10), "an exchange is in flight");
        let enums::DecryptedMessageAction::RequestKey(r) = req else { panic!() };
        let KeyStep::Send(enums::DecryptedMessageAction::AcceptKey(acc)) = b.on_request(r.exchange_id, &r.g_a, || secret(2)) else {
            panic!()
        };
        // b can open messages under the coming key already
        assert!(b.find(acc.key_fingerprint).is_some());
        let (step, new) = a.on_accept(acc.exchange_id, &acc.g_b, acc.key_fingerprint);
        let KeyStep::Commit(enums::DecryptedMessageAction::CommitKey(c)) = step else {
            panic!()
        };
        let old = a.current.fingerprint();
        a.commit_switch(new.unwrap(), 50);
        assert_eq!(a.current.fingerprint(), acc.key_fingerprint);
        assert_eq!(a.previous.as_ref().unwrap().fingerprint(), old);
        assert_eq!((a.used, a.made), (0, 50));
        assert_eq!(b.on_commit(c.exchange_id, c.key_fingerprint, 51), KeyStep::Nothing);
        assert_eq!(*a.current.to_bytes(), *b.current.to_bytes());
        // the old key opens 100 late messages, then it is forgotten; messages on the new key count towards the next re-key
        assert!(b.find(old).is_some());
        for _ in 0..100 {
            assert!(b.find(old).is_some());
            b.used_once(old);
        }
        b.used_once(b.current.fingerprint());
        assert_eq!(b.used, 1);
        assert!(b.find(old).is_none());
        // seven days
        assert!(b.due(51 + REKEY_AFTER_SECS));
    }

    #[test]
    fn a_wrong_fingerprint_or_commit_is_refused() {
        let k = key(10);
        let (mut a, mut b) = (Keys::new(k.clone(), 0), Keys::new(k, 0));
        let enums::DecryptedMessageAction::RequestKey(r) = a.request(1, secret(3)) else {
            panic!()
        };
        let KeyStep::Send(enums::DecryptedMessageAction::AcceptKey(acc)) = b.on_request(1, &r.g_a, || secret(4)) else {
            panic!()
        };
        let (step, new) = a.on_accept(1, &acc.g_b, acc.key_fingerprint ^ 1);
        assert!(new.is_none());
        assert_eq!(step, abort(1));
        assert!(matches!(a.exchange, Exchange::None));
        // a CommitKey for another exchange is ignored; one with another fingerprint is aborted and b keeps its key
        let before = b.current.fingerprint();
        assert_eq!(b.on_commit(2, acc.key_fingerprint, 5), KeyStep::Nothing);
        assert!(matches!(b.exchange, Exchange::Accepted { id: 1, .. }));
        assert_eq!(b.on_commit(1, acc.key_fingerprint ^ 1, 5), abort(1));
        assert!(matches!(b.exchange, Exchange::None));
        assert_eq!(b.current.fingerprint(), before);
        // an out-of-range g_a is aborted
        assert_eq!(b.on_request(3, &[0u8; 256], || secret(5)), abort(3));
        // a second request while one accepted waits for its CommitKey is aborted
        let KeyStep::Send(_) = b.on_request(4, &r.g_a, || secret(6)) else {
            panic!()
        };
        assert_eq!(b.on_request(5, &r.g_a, || secret(7)), abort(5));
        b.on_abort(4);
        assert!(matches!(b.exchange, Exchange::None));
        // an AcceptKey nobody asked for is ignored
        assert!(matches!(a.on_accept(7, &acc.g_b, acc.key_fingerprint), (KeyStep::Nothing, None)));
    }

    #[test]
    fn when_both_start_the_larger_exchange_id_wins() {
        let k = key(11);
        let (mut a, mut b) = (Keys::new(k.clone(), 0), Keys::new(k, 0));
        // as u64, -1 (0xffff...) is larger than 5
        let enums::DecryptedMessageAction::RequestKey(ra) = a.request(5, secret(6)) else {
            panic!()
        };
        let enums::DecryptedMessageAction::RequestKey(rb) = b.request(-1, secret(7)) else {
            panic!()
        };
        // a gets b's larger one: drops its own and accepts
        let KeyStep::Send(enums::DecryptedMessageAction::AcceptKey(acc)) = a.on_request(rb.exchange_id, &rb.g_a, || secret(8)) else {
            panic!()
        };
        // b gets a's smaller one: aborts it and keeps its own
        assert_eq!(b.on_request(ra.exchange_id, &ra.g_a, || secret(9)), abort(5));
        assert!(matches!(b.exchange, Exchange::Requested { id: -1, .. }));
        // a gets the abort of its own (already dropped): nothing changes
        a.on_abort(5);
        assert!(matches!(a.exchange, Exchange::Accepted { id: -1, .. }));
        let (KeyStep::Commit(enums::DecryptedMessageAction::CommitKey(c)), Some(new)) = b.on_accept(acc.exchange_id, &acc.g_b, acc.key_fingerprint)
        else {
            panic!()
        };
        b.commit_switch(new, 1);
        assert_eq!(a.on_commit(c.exchange_id, c.key_fingerprint, 1), KeyStep::Nothing);
        assert_eq!(a.current.fingerprint(), b.current.fingerprint());
        assert_ne!(a.current.fingerprint(), key(11).fingerprint());
    }

    #[test]
    fn franking_commitments_bind_sender_recipient_id_and_text() {
        let fk = [5u8; 32];
        let c = commitment(&fk, 1, 2, 3, "hi");
        assert!(check_commitment(&c, &fk, 1, 2, 3, "hi"));
        assert!(!check_commitment(&c, &fk, 2, 1, 3, "hi"));
        assert!(!check_commitment(&c, &fk, 1, 2, 4, "hi"));
        assert!(!check_commitment(&c, &fk, 1, 2, 3, "hj"));
        assert!(!check_commitment(&c, &[6; 32], 1, 2, 3, "hi"));
        assert!(!check_commitment(&c[..31], &fk, 1, 2, 3, "hi"));
    }
}

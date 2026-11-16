//! The player's identity: an Ed25519 key pair made on this PC. There is no password and no e-mail; the key is the account
//! (launcher/fh2mp_launcher/identity.py). The server only ever sees the public key. The private key (a 32-byte seed) rests in keystore.rs
//! and can be written down as a recovery code (`FH2R1-XXXXX-...`) to move the account to another PC; whoever has the code has the account,
//! so it is shown once and never sent anywhere.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub use fh2mp_mtproto::sign_message;

pub const RECOVERY_PREFIX: &str = "FH2R1";

/// Why a recovery code was not taken.
#[derive(Clone, Debug, PartialEq)]
pub enum RecoveryError {
    NotACode,
    BadCharacters,
    Incomplete,
}

impl std::fmt::Display for RecoveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RecoveryError::NotACode => "that is not an FH2MP recovery code",
            RecoveryError::BadCharacters => "the code contains characters that cannot be part of it",
            RecoveryError::Incomplete => "the code is incomplete or has a typo",
        })
    }
}

impl std::error::Error for RecoveryError {}

pub fn b64u(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}

pub fn unb64u(s: &str) -> Result<Vec<u8>, base64::DecodeError> {
    URL_SAFE_NO_PAD.decode(s.trim_end_matches('='))
}

/// Hashcash: SHA-256(challenge || pubkey || counter as big-endian u64) starts with `bits` zero bits.
pub fn pow_ok(challenge: &[u8], pubkey: &[u8], counter: u64, bits: u32) -> bool {
    let h = Sha256::new()
        .chain_update(challenge)
        .chain_update(pubkey)
        .chain_update(counter.to_be_bytes())
        .finalize();
    leading_zero_bits(&h) >= bits
}

fn leading_zero_bits(h: &[u8]) -> u32 {
    let mut n = 0;
    for b in h {
        if *b == 0 {
            n += 8;
        } else {
            return n + b.leading_zeros();
        }
    }
    n
}

/// Finds a counter for `pow_ok` (a second or two at the usual difficulty). Checks `cancelled` and reports progress every 2^15 tries.
/// -> None when cancelled.
pub fn solve_pow(challenge: &[u8], pubkey: &[u8], bits: u32, progress: &mut dyn FnMut(u64), cancelled: &dyn Fn() -> bool) -> Option<u64> {
    let base = Sha256::new().chain_update(challenge).chain_update(pubkey);
    let mut n: u64 = 0;
    loop {
        for _ in 0..(1u64 << 15) {
            if leading_zero_bits(&base.clone().chain_update(n.to_be_bytes()).finalize()) >= bits {
                return Some(n);
            }
            n += 1;
        }
        if cancelled() {
            return None;
        }
        progress(n);
    }
}

fn check(seed: &[u8]) -> [u8; 4] {
    let h = Sha256::new().chain_update(b"FH2MP-recovery-v1").chain_update(seed).finalize();
    [h[0], h[1], h[2], h[3]]
}

/// The account key.
#[derive(Clone)]
pub struct Identity {
    key: SigningKey,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Identity({})", self.pubkey_b64())
    }
}

impl Identity {
    pub fn from_seed(seed: &[u8; 32]) -> Identity {
        Identity {
            key: SigningKey::from_bytes(seed),
        }
    }

    pub fn from_key(key: SigningKey) -> Identity {
        Identity { key }
    }

    /// A new key from the system's random source.
    pub fn generate() -> Identity {
        let mut seed = Zeroizing::new([0u8; 32]);
        getrandom::fill(seed.as_mut()).expect("the system's random source");
        Identity::from_seed(&seed)
    }

    pub fn seed(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.key.to_bytes())
    }

    pub fn key(&self) -> &SigningKey {
        &self.key
    }

    pub fn pubkey(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    pub fn pubkey_b64(&self) -> String {
        b64u(&self.pubkey())
    }

    /// The signature the server checks for `purpose` (register, login) under `realm` (the server's env).
    pub fn sign(&self, realm: &str, purpose: &str, challenge: &[u8], fields: &[&[u8]]) -> [u8; 64] {
        self.key.sign(&sign_message(realm, purpose, challenge, fields)).to_bytes()
    }

    /// `FH2R1-XXXXX-XXXXX-...`: Base32 of the seed and 4 check bytes, so a typo is noticed.
    pub fn recovery_code(&self) -> Zeroizing<String> {
        let seed = self.seed();
        let mut raw = Zeroizing::new(seed.to_vec());
        raw.extend_from_slice(&check(seed.as_ref()));
        let body = Zeroizing::new(base32_encode(&raw));
        let groups: Vec<&str> = body.as_bytes().chunks(5).map(|c| std::str::from_utf8(c).expect("ascii")).collect();
        Zeroizing::new(format!("{RECOVERY_PREFIX}-{}", groups.join("-")))
    }

    /// A code as the player typed it: case, dashes and spaces do not matter.
    pub fn from_recovery_code(code: &str) -> Result<Identity, RecoveryError> {
        let s: Zeroizing<String> = Zeroizing::new(code.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect());
        let body = s.strip_prefix(RECOVERY_PREFIX).ok_or(RecoveryError::NotACode)?;
        let raw = Zeroizing::new(base32_decode(body).ok_or(RecoveryError::BadCharacters)?);
        if raw.len() != 36 || raw[32..] != check(&raw[..32]) {
            return Err(RecoveryError::Incomplete);
        }
        let seed: [u8; 32] = raw[..32].try_into().expect("32 bytes");
        Ok(Identity::from_seed(&seed))
    }
}

const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// RFC 4648 Base32 without padding (Python's b32encode with the `=` stripped).
fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(5) {
        let mut buf = [0u8; 5];
        buf[..chunk.len()].copy_from_slice(chunk);
        let v = u64::from_be_bytes([0, 0, 0, buf[0], buf[1], buf[2], buf[3], buf[4]]);
        let chars = (chunk.len() * 8).div_ceil(5);
        for i in 0..chars {
            out.push(B32[((v >> (35 - i * 5)) & 31) as usize] as char);
        }
    }
    out
}

fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u64, 0u32);
    for c in s.bytes() {
        let v = B32.iter().position(|&b| b == c)? as u64;
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    // a valid encoding leaves fewer than 5 zero bits
    (bits < 5 && acc == 0).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};

    fn vectors() -> serde_json::Value {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/auth.json");
        serde_json::from_slice(&std::fs::read(p).expect("testdata/auth.json")).unwrap()
    }

    #[test]
    fn sign_message_and_pow_match_the_server() {
        let v = vectors();
        let raw: Vec<u8> = (0..41).collect();
        let pk: Vec<u8> = (0..32).collect();
        let got: String = sign_message("dev", "login", &raw, &[&pk, b"tag"])
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(got, v["sign"].as_str().unwrap());
        for (c, want) in v["pow"].as_array().unwrap().iter().enumerate() {
            assert_eq!(pow_ok(&raw, &pk, c as u64, 4), want[0].as_bool().unwrap(), "counter {c}");
        }
    }

    #[test]
    fn a_registration_the_server_accepted_verifies_here() {
        let r = &vectors()["interop"]["register"];
        let challenge = unb64u(r["challenge"].as_str().unwrap()).unwrap();
        let pubkey = unb64u(r["pubkey"].as_str().unwrap()).unwrap();
        assert!(pow_ok(
            &challenge,
            &pubkey,
            r["pow"].as_u64().unwrap(),
            r["bits"].as_u64().unwrap() as u32
        ));
        let vk = VerifyingKey::from_bytes(&pubkey.clone().try_into().unwrap()).unwrap();
        let sig = Signature::from_slice(&unb64u(r["sig"].as_str().unwrap()).unwrap()).unwrap();
        let msg = sign_message("dev", "register", &challenge, &[&pubkey, r["tag"].as_str().unwrap().as_bytes()]);
        vk.verify(&msg, &sig).expect("the server's realm 'dev' signature");
        let mut never = |_| {};
        let n = solve_pow(&challenge, &pubkey, 6, &mut never, &|| false).unwrap();
        assert!(n <= 144 && pow_ok(&challenge, &pubkey, n, 6));
    }

    #[test]
    fn recovery_codes_round_trip_and_catch_typos() {
        // RFC 8032 test 1 seed
        let seed: [u8; 32] = unb64u("nWGxne_9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A").unwrap().try_into().unwrap();
        let id = Identity::from_seed(&seed);
        let code = id.recovery_code();
        assert!(code.starts_with("FH2R1-") && code.split('-').skip(1).all(|g| g.len() <= 5));
        assert_eq!(code.len(), 6 + 58 + 11); // 36 bytes = 58 Base32 characters in groups of five
        let back = Identity::from_recovery_code(&code.to_lowercase().replace('-', " ")).unwrap();
        assert_eq!(back.pubkey(), id.pubkey());
        let mut typo = code.to_string();
        let last = typo.pop().unwrap();
        typo.push(if last == 'A' { 'B' } else { 'A' });
        assert_eq!(Identity::from_recovery_code(&typo).unwrap_err(), RecoveryError::Incomplete);
        assert_eq!(Identity::from_recovery_code("hello").unwrap_err(), RecoveryError::NotACode);
        assert_eq!(Identity::from_recovery_code("FH2R1-1111").unwrap_err(), RecoveryError::BadCharacters);
    }

    #[test]
    fn base32_matches_rfc4648() {
        for (raw, enc) in [
            (&b""[..], ""),
            (b"f", "MY"),
            (b"fo", "MZXQ"),
            (b"foo", "MZXW6"),
            (b"foob", "MZXW6YQ"),
            (b"fooba", "MZXW6YTB"),
            (b"foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(base32_encode(raw), enc);
            assert_eq!(base32_decode(enc).unwrap(), raw);
        }
    }
}

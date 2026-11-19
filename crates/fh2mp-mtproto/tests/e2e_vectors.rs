//! The end-to-end DM vectors (FH2MP native/testdata/e2e_vectors.json, written by the Go reference of the P3 contract's client crypto, copied
//! to testdata/ with proto/FH2MP_COMMIT): from fixed seeds and randoms, every signed message and its signature, a, g_a, b, g_b, the key and
//! its fingerprint, a sealed message with fixed padding and a franking commitment must come out byte-identical here.
//!
//! Without the file the test says so and passes, unless ENCORE_REQUIRE_INTEROP is set (release/ci.sh interop).
//!
//! The shape read (each section an object or a list of them; hex for bytes; integers as JSON numbers or as decimal / 0x-hex strings):
//! - `p`: the group's prime
//! - `device`: account_seed, device_seed, realm, device_id, device_pub, message, signature
//! - `dh`: server_random, a_random, a, g_a, b_random, b, g_b, key, fingerprint
//! - `request`: device_seed, admin_id, admin_device, participant_id, participant_device, random_id, g_a, message, signature
//! - `accept`: device_seed, chat_id, admin_id, admin_device, participant_id, participant_device, g_a, g_b, key_fingerprint, message, signature
//! - `seal`: key, sender ("admin" or "participant"), inner, padding, data
//! - `frank`: franking_key, sender_id, recipient_id, random_id, text, commitment

use ed25519_dalek::SigningKey;
use fh2mp_mtproto::secret::{self, ChatKey, Parties, Role, Secret};
use serde_json::Value;

fn vectors() -> Option<Value> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/e2e_vectors.json");
    match std::fs::read_to_string(&p) {
        Ok(t) => Some(serde_json::from_str(&t).expect("e2e_vectors.json is not JSON")),
        Err(_) => {
            assert!(
                std::env::var_os("ENCORE_REQUIRE_INTEROP").is_none(),
                "{} is missing: copy FH2MP's native/testdata/e2e_vectors.json",
                p.display()
            );
            eprintln!("skipped: no vectors yet ({})", p.display());
            None
        }
    }
}

fn items<'a>(v: &'a Value, section: &str) -> Vec<&'a Value> {
    match v.get(section) {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(o @ Value::Object(_)) => vec![o],
        _ => panic!("e2e_vectors.json has no section {section:?}"),
    }
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or_else(|| panic!("a vector has no {k:?}: {v}"))
}

fn hex(v: &Value, k: &str) -> Vec<u8> {
    let s = field(v, k).as_str().unwrap_or_else(|| panic!("{k} is not a hex string"));
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(s.len().is_multiple_of(2), "{k}: odd hex length");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn arr<const N: usize>(v: &Value, k: &str) -> [u8; N] {
    hex(v, k)
        .try_into()
        .unwrap_or_else(|b: Vec<u8>| panic!("{k}: {} bytes, {N} expected", b.len()))
}

fn int(v: &Value, k: &str) -> i64 {
    match field(v, k) {
        Value::Number(n) => n.as_i64().or_else(|| n.as_u64().map(|u| u as i64)).expect("an integer"),
        Value::String(s) => match s.strip_prefix("0x") {
            Some(h) => u64::from_str_radix(h, 16).expect("hex integer") as i64,
            None => s.parse::<i64>().or_else(|_| s.parse::<u64>().map(|u| u as i64)).expect("decimal integer"),
        },
        other => panic!("{k} is not an integer: {other}"),
    }
}

fn parties(v: &Value) -> Parties {
    Parties {
        admin_id: int(v, "admin_id"),
        admin_device: int(v, "admin_device"),
        participant_id: int(v, "participant_id"),
        participant_device: int(v, "participant_device"),
    }
}

#[test]
fn e2e_crypto_matches_the_go_reference() {
    let Some(v) = vectors() else { return };
    let mut checked = 0;

    assert_eq!(hex(&v, "p"), secret::dh_prime(), "the pinned prime");

    for d in items(&v, "device") {
        let account = SigningKey::from_bytes(&arr(d, "account_seed"));
        let device = SigningKey::from_bytes(&arr(d, "device_seed"));
        assert_eq!(device.verifying_key().to_bytes(), arr::<32>(d, "device_pub"), "device_pub");
        let realm = field(d, "realm").as_str().unwrap();
        let id = int(d, "device_id");
        assert_eq!(
            secret::device_message(realm, id, &arr(d, "device_pub")),
            hex(d, "message"),
            "device message"
        );
        assert_eq!(
            secret::sign_device(&account, realm, id, &device).to_vec(),
            hex(d, "signature"),
            "device signature"
        );
        checked += 1;
    }

    for d in items(&v, "dh") {
        let random = hex(d, "server_random");
        let a = Secret::from_randoms(&arr(d, "a_random"), &random);
        let b = Secret::from_randoms(&arr(d, "b_random"), &random);
        assert_eq!(*a.to_bytes(), arr::<256>(d, "a"), "a");
        assert_eq!(*b.to_bytes(), arr::<256>(d, "b"), "b");
        assert_eq!(a.public(), arr::<256>(d, "g_a"), "g_a");
        assert_eq!(b.public(), arr::<256>(d, "g_b"), "g_b");
        let ka = a.shared(&b.public()).unwrap();
        let kb = b.shared(&a.public()).unwrap();
        assert_eq!(*ka.to_bytes(), arr::<256>(d, "key"), "key");
        assert_eq!(*kb.to_bytes(), arr::<256>(d, "key"), "key from b's side");
        assert_eq!(ka.fingerprint(), int(d, "fingerprint"), "fingerprint");
        checked += 1;
    }

    for d in items(&v, "request") {
        let device = SigningKey::from_bytes(&arr(d, "device_seed"));
        let m = secret::request_message(&parties(d), int(d, "random_id") as i32, &hex(d, "g_a"));
        assert_eq!(m, hex(d, "message"), "request message");
        assert_eq!(secret::sign(&device, &m).to_vec(), hex(d, "signature"), "g_a_sig");
        assert!(secret::verify(&device.verifying_key().to_bytes(), &m, &hex(d, "signature")).is_ok());
        checked += 1;
    }

    for d in items(&v, "accept") {
        let device = SigningKey::from_bytes(&arr(d, "device_seed"));
        let m = secret::accept_message(
            int(d, "chat_id") as i32,
            &parties(d),
            &hex(d, "g_a"),
            &hex(d, "g_b"),
            int(d, "key_fingerprint"),
        );
        assert_eq!(m, hex(d, "message"), "accept message");
        assert_eq!(secret::sign(&device, &m).to_vec(), hex(d, "signature"), "g_b_sig");
        checked += 1;
    }

    for d in items(&v, "seal") {
        let key = ChatKey::from_bytes(&arr(d, "key"));
        let from = match field(d, "sender").as_str().unwrap() {
            "admin" => Role::Admin,
            "participant" => Role::Participant,
            other => panic!("sender {other:?}"),
        };
        let inner = hex(d, "inner");
        let data = secret::seal_padded(&key, from, &inner, &hex(d, "padding")).unwrap();
        assert_eq!(data, hex(d, "data"), "sealed data");
        assert_eq!(*secret::open(&key, from, &hex(d, "data")).unwrap(), inner, "opened");
        assert!(secret::parse_layer(&inner).is_ok(), "the inner layer decodes");
        checked += 1;
    }

    for d in items(&v, "frank") {
        let text = field(d, "text").as_str().unwrap();
        let c = secret::commitment(
            &hex(d, "franking_key"),
            int(d, "sender_id"),
            int(d, "recipient_id"),
            int(d, "random_id"),
            text,
        );
        assert_eq!(c.to_vec(), hex(d, "commitment"), "commitment");
        checked += 1;
    }
    assert!(checked >= 6, "only {checked} vectors");
}

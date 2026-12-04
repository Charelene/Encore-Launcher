//! The end-to-end DM vectors (FH2MP native/testdata/e2e_vectors.json, written by the Go reference of the P3 contract's client crypto,
//! internal/mt/e2e; copied to testdata/ with proto/FH2MP_COMMIT): from fixed seeds and randoms, both devices' certificates, a, g_a, b, g_b,
//! the key and its fingerprint, the request and accept messages and signatures, two sealed messages with fixed padding (one each way) and
//! their franking commitments, the range check's edges and the TL encodings of the end-to-end part of the schema must come out
//! byte-identical here.
//!
//! Without the file the test says so and passes, unless ENCORE_REQUIRE_INTEROP is set (release/ci.sh sets it).

use ed25519_dalek::SigningKey;
use fh2mp_mtproto::secret::{self, ChatKey, Parties, Role, Secret};
use fh2mp_mtproto::tl::{Deserializable, Identifiable, Serializable, enums, functions, types};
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

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or_else(|| panic!("a vector has no {k:?}"))
}

fn hex(v: &Value, k: &str) -> Vec<u8> {
    let s = field(v, k).as_str().unwrap_or_else(|| panic!("{k} is not a hex string"));
    assert!(s.len().is_multiple_of(2), "{k}: odd hex length");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn arr<const N: usize>(v: &Value, k: &str) -> [u8; N] {
    hex(v, k)
        .try_into()
        .unwrap_or_else(|b: Vec<u8>| panic!("{k}: {} bytes, {N} expected", b.len()))
}

fn int(v: &Value, k: &str) -> i64 {
    let n = field(v, k);
    n.as_i64()
        .or_else(|| n.as_u64().map(|u| u as i64))
        .unwrap_or_else(|| panic!("{k} is not an integer"))
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    field(v, k).as_str().unwrap_or_else(|| panic!("{k} is not a string"))
}

/// One side: its account and device keys, the device certificate, its DH secret and public value.
struct Side {
    id: i64,
    device_id: i64,
    device: SigningKey,
    secret: Secret,
}

fn side(v: &Value, realm: &str, name: &str) -> Side {
    let s = field(v, name);
    let account = SigningKey::from_bytes(&arr(s, "account_seed"));
    let device = SigningKey::from_bytes(&arr(s, "device_seed"));
    assert_eq!(account.verifying_key().to_bytes(), arr::<32>(s, "account_pub"), "{name} account_pub");
    assert_eq!(device.verifying_key().to_bytes(), arr::<32>(s, "device_pub"), "{name} device_pub");
    let device_id = int(s, "device_id");
    let msg = secret::device_message(realm, device_id, &device.verifying_key().to_bytes());
    assert_eq!(msg, hex(s, "device_msg"), "{name} device_msg");
    let sig = secret::sign_device(&account, realm, device_id, &device);
    assert_eq!(sig.to_vec(), hex(s, "device_sig"), "{name} device_sig");
    let cert = types::ChatDevice {
        user_id: int(s, "user_id"),
        device_id,
        pubkey: device.verifying_key().to_bytes().to_vec(),
        account_key: account.verifying_key().to_bytes().to_vec(),
        signature: sig.to_vec(),
        date: 0,
    };
    assert!(secret::verify_device(&cert, realm).is_ok(), "{name} certificate verifies");
    let secret = Secret::from_randoms(&arr(s, "fresh"), &hex(s, "server_random"));
    assert_eq!(*secret.to_bytes(), arr::<256>(s, "secret"), "{name} secret");
    assert_eq!(secret.public(), arr::<256>(s, "public"), "{name} public");
    Side {
        id: int(s, "user_id"),
        device_id,
        device,
        secret,
    }
}

/// Decodes the Go bytes as the named type and encodes them again (a request bare after its constructor id, as tests/vectors.rs does).
fn request<R: Identifiable + Deserializable + Serializable>(b: &[u8]) -> Vec<u8> {
    assert_eq!(u32::from_le_bytes(b[..4].try_into().unwrap()), R::CONSTRUCTOR_ID);
    R::from_bytes(&b[4..]).unwrap().to_bytes()
}

fn roundtrip(name: &str, b: &[u8]) -> Vec<u8> {
    match name {
        "chatDevice" => enums::ChatDevice::from_bytes(b).unwrap().to_bytes(),
        "users.devices" => enums::users::Devices::from_bytes(b).unwrap().to_bytes(),
        "messages.dhConfig" | "messages.dhConfigNotModified" => enums::messages::DhConfig::from_bytes(b).unwrap().to_bytes(),
        "encryptedChatWaiting" | "encryptedChatRequested" | "encryptedChat" | "encryptedChatDiscarded" => {
            enums::EncryptedChat::from_bytes(b).unwrap().to_bytes()
        }
        "encryptedMessage" => enums::EncryptedMessage::from_bytes(b).unwrap().to_bytes(),
        "messages.sentEncryptedMessage" => enums::messages::SentEncryptedMessage::from_bytes(b).unwrap().to_bytes(),
        "updateEncryption" | "updateNewEncryptedMessage" | "updateChatDevice" => enums::Update::from_bytes(b).unwrap().to_bytes(),
        "account.registerDevice" => request::<functions::account::RegisterDevice>(b),
        "users.getDevices" => request::<functions::users::GetDevices>(b),
        "messages.getDhConfig" => request::<functions::messages::GetDhConfig>(b),
        "messages.requestEncryption" => request::<functions::messages::RequestEncryption>(b),
        "messages.acceptEncryption" => request::<functions::messages::AcceptEncryption>(b),
        "messages.discardEncryption" => request::<functions::messages::DiscardEncryption>(b),
        "messages.sendEncrypted" => request::<functions::messages::SendEncrypted>(b),
        "messages.ackEncrypted" => request::<functions::messages::AckEncrypted>(b),
        "messages.reportEncrypted" => request::<functions::messages::ReportEncrypted>(b),
        n if n.starts_with("decryptedMessageLayer") => {
            let out = enums::DecryptedMessageLayer::from_bytes(b).unwrap().to_bytes();
            assert!(secret::parse_layer(b).is_ok(), "{n} passes the layer checks");
            out
        }
        other => panic!("no Rust type mapped for vector {other}"),
    }
}

#[test]
fn e2e_crypto_matches_the_go_reference() {
    let Some(v) = vectors() else { return };
    let realm = text(&v, "realm");

    // 2.2: the pinned group and the edges of the range check
    assert_eq!(hex(&v, "p"), secret::dh_prime(), "p");
    assert!(secret::check_dh_config(int(&v, "g") as i32, &hex(&v, "p")).is_ok());
    let ranges = field(&v, "range").as_array().unwrap();
    for r in ranges {
        let ok = field(r, "ok").as_bool().unwrap();
        assert_eq!(secret::check_g(&hex(r, "value")).is_ok(), ok, "range {}", text(r, "value"));
    }

    // 2.1 and 2.2: both sides' certificates, secrets and public values, and the key they share
    let admin = side(&v, realm, "admin");
    let part = side(&v, realm, "participant");
    let (g_a, g_b) = (admin.secret.public(), part.secret.public());
    let key = admin.secret.shared(&g_b).unwrap();
    assert_eq!(*key.to_bytes(), arr::<256>(&v, "key"), "key");
    assert_eq!(*part.secret.shared(&g_a).unwrap().to_bytes(), *key.to_bytes(), "the participant's key");
    assert_eq!(key.fingerprint(), int(&v, "key_fingerprint"), "key_fingerprint");
    assert_eq!(key.fingerprint().to_le_bytes().to_vec(), hex(&v, "key_fingerprint_le"));

    // 2.3: the request and accept messages and their device signatures
    let parties = Parties {
        admin_id: admin.id,
        admin_device: admin.device_id,
        participant_id: part.id,
        participant_device: part.device_id,
    };
    let rq = field(&v, "request");
    let req = secret::request_message(&parties, &g_a);
    assert_eq!(req, hex(rq, "req_msg"), "req_msg");
    assert_eq!(secret::sign(&admin.device, &req).to_vec(), hex(rq, "g_a_sig"), "g_a_sig");
    assert!(secret::verify(&admin.device.verifying_key().to_bytes(), &req, &hex(rq, "g_a_sig")).is_ok());
    let ac = field(&v, "accept");
    let acc = secret::accept_message(int(ac, "chat_id") as i32, &parties, &g_a, &g_b, key.fingerprint());
    assert_eq!(acc, hex(ac, "acc_msg"), "acc_msg");
    assert_eq!(secret::sign(&part.device, &acc).to_vec(), hex(ac, "g_b_sig"), "g_b_sig");

    // 2.4 and 2.7: one message each way, sealed with fixed random bytes and padding, and its commitment
    let messages = field(&v, "messages").as_array().unwrap();
    for m in messages {
        let (from, sender, recipient) = match text(m, "sender") {
            "admin" => (Role::Admin, admin.id, part.id),
            "participant" => (Role::Participant, part.id, admin.id),
            other => panic!("sender {other:?}"),
        };
        assert_eq!(from.x() as i64, int(m, "x"));
        let inner = enums::DecryptedMessageLayer::Layer(types::DecryptedMessageLayer {
            random_bytes: hex(m, "random_bytes"),
            layer: secret::LAYER,
            in_seq_no: int(m, "in_seq_no") as i32,
            out_seq_no: int(m, "out_seq_no") as i32,
            message: enums::DecryptedMessage::Message(types::DecryptedMessage {
                random_id: int(m, "random_id"),
                date: int(m, "date") as i32,
                text: text(m, "text").into(),
                franking_key: hex(m, "franking_key"),
            }),
        })
        .to_bytes();
        assert_eq!(inner, hex(m, "inner"), "inner");
        let mut plaintext = (inner.len() as u32).to_le_bytes().to_vec();
        plaintext.extend_from_slice(&inner);
        plaintext.extend_from_slice(&hex(m, "padding"));
        assert_eq!(plaintext, hex(m, "plaintext"), "plaintext");
        let ck = ChatKey::from_bytes(&key.to_bytes());
        let (mk, aes_key, aes_iv) = secret::derive(&ck, from, &plaintext);
        assert_eq!(mk.to_vec(), hex(m, "msg_key"), "msg_key");
        assert_eq!(aes_key.to_vec(), hex(m, "aes_key"), "aes_key");
        assert_eq!(aes_iv.to_vec(), hex(m, "aes_iv"), "aes_iv");
        let data = secret::seal_padded(&ck, from, &inner, &hex(m, "padding")).unwrap();
        assert_eq!(data, hex(m, "data"), "data");
        assert_eq!(*secret::open(&ck, from, &hex(m, "data")).unwrap(), inner, "opened");
        assert!(secret::open(&ck, from.other(), &data).is_err(), "the other direction does not open it");
        let c = secret::commitment(&hex(m, "franking_key"), sender, recipient, int(m, "random_id"), text(m, "text"));
        assert_eq!(c.to_vec(), hex(m, "commitment"), "commitment");
    }

    // the schema's end-to-end part encodes as Go's does
    let tl = field(&v, "tl").as_array().unwrap();
    for t in tl {
        let name = text(t, "name");
        let b = hex(t, "hex");
        assert_eq!(roundtrip(name, &b), b, "{name}");
    }
    assert!(
        !ranges.is_empty() && messages.len() >= 2 && tl.len() >= 20,
        "fewer vectors than the Go side writes"
    );
}

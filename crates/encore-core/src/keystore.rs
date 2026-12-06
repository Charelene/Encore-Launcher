//! Where the account key rests, exactly where the FH2MP launcher keeps it (launcher/fh2mp_launcher/keystore.py), so every launcher of the
//! account (and a rolled-back FH2MP launcher) finds the same key: the system keyring as python-keyring writes it, service `fh2mp-launcher`,
//! account `identity-v1` (dev launcher: `identity-v1-dev`), else the private file `<FH2MP config dir>/identity.key`
//! (`{"v": 1, "seed": "<b64url>"}`). The seed never leaves this process and is never logged.
//!
//! The chat's own secrets of this install (its device key and the key of the local DM history, `ChatSecret`) rest the same way under the
//! service `fh2mp-chat` (never `fh2mp-launcher`, whose entries stay untouched), with their private files in Encore's chat folder
//! (`SecretPlace`).

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::SigningKey;
use zeroize::Zeroizing;

pub const SERVICE: &str = "fh2mp-launcher";
/// The chat's own secrets rest under a service of their own: python-keyring re-files an entry already under a service's plain target as
/// "account@service" when another account of that service is saved, so keeping them apart leaves the account key's entries as they are.
pub const CHAT_SERVICE: &str = "fh2mp-chat";

pub fn account(dev: bool) -> &'static str {
    if dev { "identity-v1-dev" } else { "identity-v1" }
}

/// The launcher's config folder (launcher/fh2mp_launcher/paths.py config_dir), FH2MP_LAUNCHER_HOME first; with only ENCORE_HOME set (a
/// test home), that folder, so a test's key never lands beside the player's.
pub fn config_dir(dev: bool) -> PathBuf {
    if let Some(h) = std::env::var_os("FH2MP_LAUNCHER_HOME").or_else(|| std::env::var_os("ENCORE_HOME")) {
        return PathBuf::from(h);
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home);
        base.join(if dev { "FH2MP-Dev" } else { "FH2MP" })
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Application Support").join(if dev { "FH2MP-Dev" } else { "FH2MP" })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"));
        base.join(if dev { "fh2mp-dev" } else { "fh2mp" })
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Where the key came from, for the status line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Keyring,
    File,
}

/// Loads the account key: the keyring first (as the launcher does), then the private file. Ok(None) = no account on this PC yet.
pub fn load(dev: bool) -> Result<Option<(SigningKey, Source)>, String> {
    if std::env::var_os("FH2MP_NO_KEYRING").is_none() {
        match read_seed(SERVICE, account(dev)) {
            Ok(Some(seed)) => return Ok(Some((SigningKey::from_bytes(&seed), Source::Keyring))),
            Ok(None) => {}
            Err(e) => tracing::warn!(error = %e, "keyring entry unreadable; trying the private file"),
        }
    }
    match read_file(&config_dir(dev))? {
        Some(seed) => Ok(Some((SigningKey::from_bytes(&seed), Source::File))),
        None => Ok(None),
    }
}

fn decode_seed(text: &str) -> Result<Zeroizing<[u8; 32]>, String> {
    let raw = Zeroizing::new(URL_SAFE_NO_PAD.decode(text.trim()).map_err(|e| format!("not base64url: {e}"))?);
    let seed: [u8; 32] = raw
        .as_slice()
        .try_into()
        .map_err(|_| format!("seed is {} bytes, expected 32", raw.len()))?;
    Ok(Zeroizing::new(seed))
}

/// The private-file fallback: `<config dir>/identity.key` = {"v": 1, "seed": "<b64url>"}.
pub fn read_file(dir: &Path) -> Result<Option<Zeroizing<[u8; 32]>>, String> {
    read_seed_file(&dir.join("identity.key"))
}

/// `{"v": 1, "seed": "<b64url>"}` at `path`; Ok(None) when there is no file.
fn read_seed_file(path: &Path) -> Result<Option<Zeroizing<[u8; 32]>>, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let raw = match std::fs::read(path) {
        Ok(r) => Zeroizing::new(r),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{name}: {e}")),
    };
    let v: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| format!("{name} is not JSON"))?;
    let seed = v.get("seed").and_then(|s| s.as_str()).ok_or(format!("{name} has no seed"))?;
    decode_seed(seed).map(Some)
}

/// The chat's own secrets on this install (board item "MTProto chat P3"), kept like the account key beside it: the keyring entry under the
/// service `fh2mp-chat`, else a private file in Encore's chat folder in the same JSON shape (`{"v": 1, "seed": "<b64url>"}`, 32 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatSecret {
    /// The chat device's Ed25519 seed (`chat-device-v1`, `<config>/chat/device.key`); only its public half is ever sent.
    Device,
    /// The XChaCha20-Poly1305 key the local DM history is sealed with (`chat-store-v1`, `<config>/chat/store.key`).
    Store,
}

impl ChatSecret {
    pub fn entry(self, dev: bool) -> &'static str {
        match (self, dev) {
            (ChatSecret::Device, false) => "chat-device-v1",
            (ChatSecret::Device, true) => "chat-device-v1-dev",
            (ChatSecret::Store, false) => "chat-store-v1",
            (ChatSecret::Store, true) => "chat-store-v1-dev",
        }
    }

    pub fn file(self) -> &'static str {
        match self {
            ChatSecret::Device => "device.key",
            ChatSecret::Store => "store.key",
        }
    }
}

/// A secret and where it came from.
pub type Loaded = (Zeroizing<[u8; 32]>, Source);

/// Where one secret rests: a keyring entry of service `fh2mp-chat` (None: no keyring) and the private file fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretPlace {
    pub entry: Option<&'static str>,
    pub file: PathBuf,
}

impl SecretPlace {
    /// The channel's place for `which`: the keyring unless FH2MP_NO_KEYRING is set, and `<Encore config>/chat/<file>` (ENCORE_HOME first).
    pub fn chat(which: ChatSecret, dev: bool) -> SecretPlace {
        SecretPlace {
            entry: std::env::var_os("FH2MP_NO_KEYRING").is_none().then(|| which.entry(dev)),
            file: crate::paths::config_dir(dev).join("chat").join(which.file()),
        }
    }

    /// Only the private file (tests, rigs).
    pub fn file_only(file: PathBuf) -> SecretPlace {
        SecretPlace { entry: None, file }
    }

    /// The keyring first, then the private file. Ok(None) = not made yet.
    pub fn load(&self) -> Result<Option<Loaded>, String> {
        if let Some(entry) = self.entry {
            match read_seed(CHAT_SERVICE, entry) {
                Ok(Some(s)) => return Ok(Some((s, Source::Keyring))),
                Ok(None) => {}
                Err(e) => tracing::warn!(target: "keys", entry, error = %e, "keys.chat_keyring_unreadable"),
            }
        }
        Ok(read_seed_file(&self.file)?.map(|s| (s, Source::File)))
    }

    /// Into the keyring (read back), else the private file; a secret that went into the keyring takes the file's place.
    pub fn save(&self, secret: &[u8; 32]) -> Result<Source, String> {
        let text = Zeroizing::new(URL_SAFE_NO_PAD.encode(secret));
        if let Some(entry) = self.entry {
            match write_seed(CHAT_SERVICE, entry, &text) {
                Ok(()) => match read_seed(CHAT_SERVICE, entry) {
                    Ok(Some(back)) if *back == *secret => {
                        let _ = std::fs::remove_file(&self.file);
                        return Ok(Source::Keyring);
                    }
                    _ => tracing::warn!(target: "keys", entry, then = "private file", "keys.keyring_write_lost"),
                },
                Err(kind) => tracing::warn!(target: "keys", entry, error = %kind, then = "private file", "keys.keyring_write_failed"),
            }
        }
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let body = Zeroizing::new(format!(r#"{{"v": 1, "seed": "{}"}}"#, *text));
        crate::paths::atomic_write(&self.file, body.as_bytes(), 0o600, false).map_err(|e| format!("{}: {e}", self.file.display()))?;
        Ok(Source::File)
    }

    /// The secret, made from the system's random source and kept the first time.
    pub fn get_or_make(&self) -> Result<Loaded, String> {
        if let Some(s) = self.load()? {
            return Ok(s);
        }
        let mut fresh = Zeroizing::new([0u8; 32]);
        getrandom::fill(fresh.as_mut()).map_err(|e| format!("random source: {e}"))?;
        self.save(&fresh)?;
        // what is kept is what is used: read it back
        self.load()?.ok_or_else(|| "the new chat secret did not stay".to_string())
    }

    /// Removes it from the keyring and the private file.
    pub fn delete(&self) {
        if let Some(entry) = self.entry
            && let Err(kind) = delete_seed(CHAT_SERVICE, entry)
        {
            tracing::warn!(target: "keys", entry, error = %kind, "keys.keyring_delete_failed");
        }
        let _ = std::fs::remove_file(&self.file);
    }
}

/// Windows: python-keyring's WinVaultKeyring writes a generic credential with TargetName = service and UserName = account; when a second
/// account is saved under the same service the older one moves to the target "account@service". The blob is the password in UTF-16-LE.
#[cfg(windows)]
fn read_credential(target: &str) -> Option<(String, Zeroizing<Vec<u8>>)> {
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: wide is NUL-terminated; on success CredReadW hands back a buffer that is read here and then freed with CredFree.
    unsafe {
        if CredReadW(wide.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) == 0 || cred.is_null() {
            return None;
        }
        let c = &*cred;
        let mut user = String::new();
        if !c.UserName.is_null() {
            let mut n = 0;
            while *c.UserName.add(n) != 0 {
                n += 1;
            }
            user = String::from_utf16_lossy(std::slice::from_raw_parts(c.UserName, n));
        }
        // a credential with an empty blob can have CredentialBlob null, which from_raw_parts never takes (even for 0 bytes)
        let blob = Zeroizing::new(if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
        });
        CredFree(cred as *const _);
        Some((user, blob))
    }
}

#[cfg(windows)]
fn read_seed(service: &str, user: &str) -> Result<Option<Zeroizing<[u8; 32]>>, String> {
    let blob = match read_credential(service) {
        Some((u, b)) if u == user => b,
        _ => match read_credential(&format!("{user}@{service}")) {
            Some((u, b)) if u == user => b,
            Some((u, _)) => return Err(format!("compound entry {user}@{service} carries user {u:?}")),
            None => return Ok(None),
        },
    };
    if blob.len() % 2 != 0 {
        return Err(format!("blob of {} bytes is not UTF-16", blob.len()));
    }
    let units: Vec<u16> = blob.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
    let text = Zeroizing::new(String::from_utf16(&units).map_err(|_| "blob is not valid UTF-16".to_string())?);
    decode_seed(&text).map(Some)
}

/// Linux: python-keyring's SecretService backend: default collection, attributes {service, username}, first item, password in UTF-8.
#[cfg(target_os = "linux")]
fn read_seed(service: &str, user: &str) -> Result<Option<Zeroizing<[u8; 32]>>, String> {
    use secret_service::blocking::SecretService;
    use secret_service::{EncryptionType, Error};
    use std::collections::HashMap;
    let ss = SecretService::connect(EncryptionType::Dh).map_err(|e| format!("secret service: {e}"))?;
    let coll = match ss.get_default_collection() {
        Ok(c) => c,
        Err(Error::NoResult) => return Ok(None),
        Err(e) => return Err(format!("default collection: {e}")),
    };
    coll.ensure_unlocked().map_err(|e| format!("unlock collection: {e}"))?;
    let items = coll
        .search_items(HashMap::from([("service", service), ("username", user)]))
        .map_err(|e| format!("search: {e}"))?;
    let Some(item) = items.first() else { return Ok(None) };
    item.ensure_unlocked().map_err(|e| format!("unlock item: {e}"))?;
    let secret = Zeroizing::new(item.get_secret().map_err(|e| format!("get secret: {e}"))?);
    let text = std::str::from_utf8(&secret).map_err(|_| "secret is not UTF-8".to_string())?;
    decode_seed(text).map(Some)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn read_seed(_service: &str, _user: &str) -> Result<Option<Zeroizing<[u8; 32]>>, String> {
    Ok(None)
}

/// Stores the key in the keyring, or in the private file when the keyring refuses or loses it (it is read back). A key that went into the
/// keyring takes the private file's place. -> where it went.
pub fn save(dev: bool, key: &SigningKey) -> Result<Source, String> {
    let seed = Zeroizing::new(URL_SAFE_NO_PAD.encode(key.to_bytes()));
    if std::env::var_os("FH2MP_NO_KEYRING").is_none() {
        match write_seed(SERVICE, account(dev), &seed) {
            Ok(()) => match read_seed(SERVICE, account(dev)) {
                Ok(Some(back)) if *back == key.to_bytes() => {
                    let _ = std::fs::remove_file(config_dir(dev).join("identity.key"));
                    return Ok(Source::Keyring);
                }
                _ => tracing::warn!(target: "keys", then = "private file", "keys.keyring_write_lost"),
            },
            // the kind only: a keyring error can quote what it was handling
            Err(kind) => tracing::warn!(target: "keys", error = %kind, then = "private file", "keys.keyring_write_failed"),
        }
    }
    let dir = config_dir(dev);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let body = Zeroizing::new(format!(r#"{{"v": 1, "seed": "{}"}}"#, *seed));
    crate::paths::atomic_write(&dir.join("identity.key"), body.as_bytes(), 0o600, false).map_err(|e| format!("identity.key: {e}"))?;
    Ok(Source::File)
}

/// Removes the key from the keyring and the private file (forget this account on this PC).
pub fn delete(dev: bool) {
    if std::env::var_os("FH2MP_NO_KEYRING").is_none()
        && let Err(kind) = delete_seed(SERVICE, account(dev))
    {
        tracing::warn!(target: "keys", error = %kind, "keys.keyring_delete_failed");
    }
    let _ = std::fs::remove_file(config_dir(dev).join("identity.key"));
}

/// python-keyring's WinVaultKeyring.set_password: an entry already under the plain target (another account of the same service) is first
/// saved again under "account@service", then the new one takes the plain target. Generic credential, password as UTF-16-LE, comment
/// "Stored using python-keyring", persisted for the user's logon sessions everywhere (CRED_PERSIST_ENTERPRISE).
#[cfg(windows)]
fn write_seed(service: &str, user: &str, seed: &str) -> Result<(), String> {
    // the same account's entry is replaced, not kept: a copy under "user@service" would keep the old private seed, and read_seed looks
    // at the plain target first, so nothing would read it
    if let Some((old_user, blob)) = read_credential(service)
        && old_user != user
    {
        write_credential(&format!("{old_user}@{service}"), &old_user, &blob)?;
    }
    let blob: Zeroizing<Vec<u8>> = Zeroizing::new(seed.encode_utf16().flat_map(u16::to_le_bytes).collect());
    write_credential(service, user, &blob)
}

#[cfg(windows)]
fn write_credential(target: &str, user: &str, blob: &[u8]) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{CRED_PERSIST_ENTERPRISE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (mut t, mut u, mut c) = (wide(target), wide(user), wide("Stored using python-keyring"));
    // SAFETY: every pointer refers to a buffer alive for the call; CredWriteW copies what it keeps.
    let ok = unsafe {
        let mut cred: CREDENTIALW = std::mem::zeroed();
        cred.Type = CRED_TYPE_GENERIC;
        cred.TargetName = t.as_mut_ptr();
        cred.UserName = u.as_mut_ptr();
        cred.Comment = c.as_mut_ptr();
        cred.CredentialBlobSize = blob.len() as u32;
        cred.CredentialBlob = blob.as_ptr() as *mut u8;
        cred.Persist = CRED_PERSIST_ENTERPRISE;
        CredWriteW(&cred, 0)
    };
    if ok == 0 {
        Err(format!("CredWriteW failed ({})", std::io::Error::last_os_error().kind()))
    } else {
        Ok(())
    }
}

/// python-keyring's delete_password: the plain target and "account@service", each only when it holds this account.
#[cfg(windows)]
fn delete_seed(service: &str, user: &str) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
    for target in [service.to_string(), format!("{user}@{service}")] {
        if matches!(read_credential(&target), Some((u, _)) if u == user) {
            let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: wide is NUL-terminated and alive for the call.
            if unsafe { CredDeleteW(wide.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
                return Err(format!("CredDeleteW failed ({})", std::io::Error::last_os_error().kind()));
            }
        }
    }
    Ok(())
}

/// python-keyring's SecretService backend: an item in the default collection with the attributes {application, service, username}, the
/// label "Password for '<user>' on '<service>'", replacing an item with the same attributes.
#[cfg(target_os = "linux")]
fn write_seed(service: &str, user: &str, seed: &str) -> Result<(), String> {
    use secret_service::EncryptionType;
    use secret_service::blocking::SecretService;
    use std::collections::HashMap;
    let ss = SecretService::connect(EncryptionType::Dh).map_err(|e| format!("secret service: {e}"))?;
    let coll = ss.get_default_collection().map_err(|e| format!("default collection: {e}"))?;
    coll.ensure_unlocked().map_err(|e| format!("unlock collection: {e}"))?;
    let attrs = HashMap::from([("application", "Python keyring library"), ("service", service), ("username", user)]);
    coll.create_item(
        &format!("Password for '{user}' on '{service}'"),
        attrs,
        seed.as_bytes(),
        true,
        "text/plain",
    )
    .map(|_| ())
    .map_err(|e| format!("create item: {e}"))
}

#[cfg(target_os = "linux")]
fn delete_seed(service: &str, user: &str) -> Result<(), String> {
    use secret_service::blocking::SecretService;
    use secret_service::{EncryptionType, Error};
    use std::collections::HashMap;
    let ss = SecretService::connect(EncryptionType::Dh).map_err(|e| format!("secret service: {e}"))?;
    let coll = match ss.get_default_collection() {
        Ok(c) => c,
        Err(Error::NoResult) => return Ok(()),
        Err(e) => return Err(format!("default collection: {e}")),
    };
    let items = coll
        .search_items(HashMap::from([("service", service), ("username", user)]))
        .map_err(|e| format!("search: {e}"))?;
    for item in items {
        item.delete().map_err(|e| format!("delete: {e}"))?;
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn write_seed(_service: &str, _user: &str, _seed: &str) -> Result<(), String> {
    Err("no keyring on this system".into())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn delete_seed(_service: &str, _user: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_fallback_reads_the_launchers_format() {
        let dir = std::env::temp_dir().join(format!("fh2mp-chat-id-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // RFC 8032 test 1: seed 9d61b19d..., public key d75a9801...
        let seed = [
            0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec, 0x2c, 0xc4, 0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69,
            0x19, 0x70, 0x3b, 0xac, 0x03, 0x1c, 0xae, 0x7f, 0x60,
        ];
        std::fs::write(
            dir.join("identity.key"),
            format!(r#"{{"v": 1, "seed": "{}"}}"#, URL_SAFE_NO_PAD.encode(seed)),
        )
        .unwrap();
        let got = read_file(&dir).unwrap().unwrap();
        let pk = SigningKey::from_bytes(&got).verifying_key().to_bytes();
        assert_eq!(pk[..4], [0xd7, 0x5a, 0x98, 0x01]);
        std::fs::remove_dir_all(&dir).ok();
        assert!(read_file(&dir).unwrap().is_none());
    }

    #[test]
    fn without_a_keyring_the_key_goes_to_the_private_file_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("encore-keystore-{}", std::process::id()));
        // SAFETY: the only test in this binary that sets these variables.
        unsafe {
            std::env::set_var("FH2MP_LAUNCHER_HOME", &dir);
            std::env::set_var("FH2MP_NO_KEYRING", "1");
        }
        let key = SigningKey::from_bytes(&[7u8; 32]);
        assert_eq!(save(true, &key).unwrap(), Source::File);
        let text = std::fs::read_to_string(dir.join("identity.key")).unwrap();
        assert!(text.starts_with(r#"{"v": 1, "seed": ""#), "{text}");
        let (back, src) = load(true).unwrap().unwrap();
        assert_eq!((back.to_bytes(), src), (key.to_bytes(), Source::File));
        delete(true);
        assert!(load(true).unwrap().is_none());
        unsafe {
            std::env::remove_var("FH2MP_LAUNCHER_HOME");
            std::env::remove_var("FH2MP_NO_KEYRING");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The chat's secrets without a keyring: made once into `<dir>/chat/<file>` in identity.key's shape, the same one read back after, and
    /// the entry names the dev launcher keeps apart. Explicit paths: no environment variable is read, so it never meets the player's own.
    #[test]
    fn chat_secrets_are_made_once_into_the_private_file() {
        let dir = std::env::temp_dir().join(format!("encore-chat-secrets-{}", std::process::id()));
        let place = SecretPlace::file_only(dir.join("chat").join(ChatSecret::Device.file()));
        assert!(place.load().unwrap().is_none());
        let (made, src) = place.get_or_make().unwrap();
        assert_eq!(src, Source::File);
        let text = std::fs::read_to_string(dir.join("chat/device.key")).unwrap();
        assert!(text.starts_with(r#"{"v": 1, "seed": ""#), "{text}");
        assert_eq!(*read_seed_file(&place.file).unwrap().unwrap(), *made);
        let (again, _) = place.get_or_make().unwrap();
        assert_eq!(*again, *made, "made once");
        let store = SecretPlace::file_only(dir.join("chat").join(ChatSecret::Store.file()));
        assert_ne!(*store.get_or_make().unwrap().0, *made);
        place.delete();
        assert!(place.load().unwrap().is_none());
        assert_eq!(
            [
                ChatSecret::Device.entry(false),
                ChatSecret::Device.entry(true),
                ChatSecret::Store.entry(false),
                ChatSecret::Store.entry(true)
            ],
            ["chat-device-v1", "chat-device-v1-dev", "chat-store-v1", "chat-store-v1-dev"]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Writes two accounts of a test service into the Windows Credential Manager the way python-keyring does, reads both back (the first
    /// one moved to "account@service") and deletes them. It writes only under the service `encore-launcher-test-<pid>`, never the real one,
    /// and a guard made before the first write deletes both seeds (so both credential names) when the test ends, panic or not.
    #[cfg(windows)]
    #[test]
    fn windows_credential_round_trip_as_python_keyring() {
        let service = format!("encore-launcher-test-{}", std::process::id());
        /// Leaves nothing of the test service in the credential store, whatever happened: not-found is fine.
        struct Cleanup<'a>(&'a str);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                for user in ["identity-v1", "identity-v1-dev"] {
                    let _ = delete_seed(self.0, user);
                }
            }
        }
        let _cleanup = Cleanup(&service);
        let (a, b) = (
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA",
        );
        write_seed(&service, "identity-v1", a).unwrap();
        write_seed(&service, "identity-v1-dev", b).unwrap();
        assert_eq!(*read_seed(&service, "identity-v1").unwrap().unwrap(), *decode_seed(a).unwrap());
        assert_eq!(*read_seed(&service, "identity-v1-dev").unwrap().unwrap(), *decode_seed(b).unwrap());
        assert_eq!(read_credential(&service).unwrap().0, "identity-v1-dev");
        assert_eq!(read_credential(&format!("identity-v1@{service}")).unwrap().0, "identity-v1");
        // a new key for the same account replaces the old one: no copy of the old seed is kept under "account@service"
        write_seed(&service, "identity-v1-dev", a).unwrap();
        assert_eq!(*read_seed(&service, "identity-v1-dev").unwrap().unwrap(), *decode_seed(a).unwrap());
        assert!(read_credential(&format!("identity-v1-dev@{service}")).is_none());
        delete_seed(&service, "identity-v1").unwrap();
        delete_seed(&service, "identity-v1-dev").unwrap();
        assert!(read_seed(&service, "identity-v1").unwrap().is_none());
        assert!(read_credential(&service).is_none() && read_credential(&format!("identity-v1@{service}")).is_none());
    }
}

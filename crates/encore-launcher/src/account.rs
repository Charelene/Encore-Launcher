//! The account on this PC: making one (gamertag, proof of work, registration) or bringing one back with a recovery code, on a thread,
//! as the FH2MP launcher's first run did (launcher/fh2mp_launcher/ui/wizard.py, core.sign_up). The key goes where that launcher keeps
//! it (keystore), so both launchers, and every game, use the same account.

use std::sync::mpsc::Sender;

use encore_core::api::{Api, ApiError, friendly};
use encore_core::identity::Identity;
use encore_core::session::{self, Ask};
use encore_core::settings::Settings;
use encore_core::{keystore, paths};
use serde_json::Value;

#[derive(Clone, Debug)]
pub enum Job {
    Register {
        gamertag: String,
        invite: String,
    },
    Restore {
        code: String,
    },
    /// A new gamertag for the account on this PC: a sign-in with its key, then the rename.
    Rename {
        gamertag: String,
    },
    /// One of the profile's texts (`motto`, `name`, `location`, `bio`): a sign-in, then POST /v1/community/profile.
    Profile {
        field: &'static str,
        text: String,
    },
    /// The account's gamer picture: a 256 PNG to upload (PUT /v1/me/gamerpic), or None to remove it.
    Gamerpic(Option<Vec<u8>>),
    /// The avatar the editor saved: its manifest, its colour lines and its body picture (PUT /v1/me/avatar).
    Avatar {
        manifest: Vec<u8>,
        colours: String,
        body: Vec<u8>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Done {
    /// A new account and its recovery code, shown once.
    Registered {
        gamertag: String,
        code: String,
    },
    Restored {
        gamertag: String,
    },
    Renamed {
        gamertag: String,
    },
    ProfileSet {
        field: &'static str,
        text: String,
    },
    GamerpicSet,
    AvatarSet,
    /// The server takes new accounts with an invite code only.
    NeedsInvite {
        gamertag: String,
    },
    Failed(String),
}

/// The profile's texts as the server takes them (profile_text.go profileFields): (field, row label id, longest).
pub const PROFILE_FIELDS: [(&str, &str, usize); 4] = [
    ("motto", "row-motto", 21),
    ("name", "row-real-name", 40),
    ("location", "row-location", 40),
    ("bio", "row-bio", 500),
];

/// The profile's texts as last read from or written to a server (`load_profile`), for Settings > Profile, with that server's address:
/// Live and PTR have accounts of their own, so one server's texts are never shown or sent on the other (a load still running for the
/// server switched away from lands under its own address).
static PROFILE: std::sync::Mutex<Option<(String, Value)>> = std::sync::Mutex::new(None);

/// One of the profile's texts on the launcher's server (Api::current), as last read ("" before the first read there).
pub fn cached(field: &str) -> String {
    cached_on(Api::current().base(), field)
}

fn cached_on(base: &str, field: &str) -> String {
    PROFILE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|(b, _)| b == base)
        .and_then(|(_, p)| p[field].as_str())
        .unwrap_or("")
        .to_string()
}

/// The profile read from `base`.
fn set_profile(base: &str, v: Value) {
    *PROFILE.lock().unwrap_or_else(|e| e.into_inner()) = Some((base.to_string(), v));
}

/// One text written to `base`: kept with that server's others, or alone when the cache held another server's.
fn set_cached(base: &str, field: &str, text: &str) {
    let mut p = PROFILE.lock().unwrap_or_else(|e| e.into_inner());
    if p.as_ref().is_none_or(|(b, _)| b != base) {
        *p = Some((base.to_string(), serde_json::json!({})));
    }
    if let Some((_, v)) = p.as_mut() {
        v[field] = Value::String(text.to_string());
    }
}

/// `f` with the account's session token (`api`, the token): the launcher's shared session (encore_core::session), so that nothing here
/// ends a running game's session: the kept sign-in (Play's, once Play has signed in), else a sign-in while no game runs, else the
/// `game_running` refusal. Once more with a new token when its token was refused as signed out (session::after_refusal's rule).
fn signed_in<T>(api: &mut Api, id: &Identity, f: impl Fn(&Api, &str) -> Result<T, ApiError>) -> Result<T, ApiError> {
    session::global().with_token(api, id, &client(), f)
}

/// The server the profile was last loaded from ("" before the first load, which waits for the account key: Dash::key_logic).
static LOADED_FOR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// After the settings changed: the profile loaded again when System > Server switched to the other server since the last load.
pub fn follow_server(dev: bool) {
    let base = Api::current().base().to_string();
    let last = LOADED_FOR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if !last.is_empty() && last != base {
        tracing::info!(target: "auth", from = %last, to = %base, "account.profile_reload");
        load_profile(dev);
    }
}

/// Reads the profile's texts on a thread (signed in, then GET /v1/community/profile) from the launcher's server.
pub fn load_profile(dev: bool) {
    let api = Api::current();
    *LOADED_FOR.lock().unwrap_or_else(|e| e.into_inner()) = api.base().to_string();
    std::thread::spawn(move || {
        let Ok(Some((k, _))) = keystore::load(dev) else { return };
        let mut api = api;
        let r = signed_in(&mut api, &Identity::from_key(k), |a, token| a.community(token, "/profile", "GET", None));
        match r {
            Ok(v) => set_profile(api.base(), v),
            Err(e) => tracing::warn!(target: "auth", error = %e, "account.profile_unread"),
        }
        // the picture the others see (GET /v1/gamerpic/<xuid>.png, none when the account has not set one)
        let xuid = Settings::load(&paths::config_dir(dev), None, dev).xuid;
        // not when the player switched servers meanwhile: the picture is that server's account's
        if xuid != 0 && api.base() == Api::current().base() {
            match api.gamerpic(xuid) {
                Ok(png) if png.starts_with(b"\x89PNG") => keep_own_picture(Some(&png)),
                Ok(_) => {}
                Err(e) if e.code() == "not_found" || e.status() == 404 => keep_own_picture(None),
                Err(e) => tracing::warn!(target: "auth", error = %e, "account.gamerpic_unread"),
            }
        }
    });
}

/// Keeps Encore's copy of the player's picture (`<config>/gamerpic.png`) as the server has it now: written, or removed with None.
fn keep_own_picture(png: Option<&[u8]>) {
    use std::sync::atomic::Ordering;
    let Some(path) = crate::art::OWN_PICTURE_PATH.get() else { return };
    let r = match png {
        Some(p) => paths::atomic_write(path, p, 0o644, false),
        None => std::fs::remove_file(path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
    };
    if let Err(e) = r {
        tracing::warn!(target: "auth", error = %e, "account.gamerpic_not_kept");
        return;
    }
    crate::art::OWN_PICTURE.store(png.is_some(), Ordering::Relaxed);
    crate::art::PICTURE_VERSION.fetch_add(1, Ordering::Relaxed);
}

/// A new picture straight into the games' Azimuth folders (Azimuth's data/player.png, which the game and the Guide show), as the FH2MP
/// launcher's profile dialog wrote it on Save; Play writes it again. A removed one: whatever the server shows now, else Azimuth's own back.
fn give_azimuth(api: &Api, png: Option<&[u8]>, dev: bool) {
    use crate::details::{Game, folder};
    let s = Settings::load(&paths::config_dir(dev), Some(&keystore::config_dir(dev)), dev);
    let folders = [folder(Game::Fh2, &s, dev), folder(Game::Fh3, &s, dev)];
    let shown = match png {
        Some(p) => Some(p.to_vec()),
        None => api.gamerpic(s.xuid).ok().filter(|p| p.starts_with(b"\x89PNG")),
    };
    let did = encore_core::azimuth::give_picture(&folders, shown.as_deref());
    tracing::info!(target: "auth", folders = ?did, "account.gamerpic_given_to_azimuth");
}

/// This PC has an account key (Encore's or the FH2MP launcher's: the same entry).
pub fn has_key(dev: bool) -> bool {
    matches!(keystore::load(dev), Ok(Some(_)))
}

/// The key's recovery code, when there is a key.
pub fn recovery_code(dev: bool) -> Option<String> {
    let (k, _) = keystore::load(dev).ok().flatten()?;
    Some(Identity::from_key(k).recovery_code().to_string())
}

/// Runs `job` on a thread; its result goes to `tx`.
pub fn start(job: Job, dev: bool, tx: Sender<Done>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let done = work(job, dev);
        match &done {
            Done::Failed(e) => tracing::warn!(target: "auth", error = %e, "account.failed"),
            Done::NeedsInvite { .. } => tracing::info!(target: "auth", "account.invite_required"),
            Done::Registered { gamertag, .. } => tracing::info!(target: "auth", gamertag = %gamertag, "account.registered"),
            Done::Restored { gamertag } => tracing::info!(target: "auth", gamertag = %gamertag, "account.restored"),
            Done::Renamed { gamertag } => tracing::info!(target: "auth", gamertag = %gamertag, "account.renamed"),
            Done::ProfileSet { field, .. } => tracing::info!(target: "auth", field = %field, "account.profile_set"),
            Done::GamerpicSet => tracing::info!(target: "auth", "account.gamerpic_set"),
            Done::AvatarSet => tracing::info!(target: "auth", "account.avatar_set"),
        }
        let _ = tx.send(done);
        wake();
    });
}

/// The server's answer for a gamertag as it is being typed: (the name asked about, what to say about it). None: no answer (the server
/// was not reached); the name is checked again when it is sent.
pub type NameCheck = (String, Option<Result<(), String>>);

/// Asks the launcher's server (Live or PTR) about `name` on a thread (`GET /v1/gamertags/check`: valid, available, reason).
pub fn check_name(name: String, tx: Sender<NameCheck>) {
    std::thread::spawn(move || {
        let answer = match Api::current().check_name(&name) {
            Ok(v) => Some(name_answer(&v)),
            Err(e) => {
                tracing::info!(target: "auth", error = %e, "account.name_check_unanswered");
                None
            }
        };
        let _ = tx.send((name, answer));
    });
}

/// `{valid, available, reason}` -> free, or why not as a sentence.
pub fn name_answer(v: &Value) -> Result<(), String> {
    if v["valid"] == true && v["available"] == true {
        return Ok(());
    }
    Err(capital(
        v["reason"].as_str().filter(|r| !r.is_empty()).unwrap_or("that gamertag is not available"),
    ))
}

/// The account's id as the FH2MP launcher showed it (`ID 0x...`, Python's `{xuid:#x}`).
pub fn xuid_hex(xuid: u64) -> String {
    format!("{xuid:#x}")
}

/// The recovery code into Documents\encore-recovery-code.txt, readable by this user only. -> where.
pub fn save_code(code: &str) -> Result<std::path::PathBuf, String> {
    let home = std::path::PathBuf::from(
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .ok_or("no home folder")?,
    );
    let docs = home.join("Documents");
    let path = if docs.is_dir() { docs } else { home }.join("encore-recovery-code.txt");
    let body = format!("Encore / FH2MP recovery code. Whoever has it can play as you.\n\n{code}\n");
    paths::atomic_write(&path, body.as_bytes(), 0o600, false).map_err(|e| e.to_string())?;
    tracing::info!(target: "auth", path = %path.display(), "account.code_saved");
    Ok(path)
}

pub(crate) fn client() -> String {
    format!("launcher/{} {}", encore_core::version(), std::env::consts::OS)
}

/// The account's gamertag and id into the settings, as a sign-in leaves them.
fn remember(dev: bool, account: &Value) -> String {
    let dir = paths::config_dir(dev);
    let mut s = Settings::load(&dir, Some(&keystore::config_dir(dev)), dev);
    s.gamertag = account["gamertag"].as_str().unwrap_or("").to_string();
    s.xuid = account["xuid"].as_u64().unwrap_or(0);
    if let Err(e) = s.save(&dir) {
        tracing::warn!(target: "settings", error = %e, "settings.not_saved");
    }
    s.gamertag
}

/// Whether a key made for a registration that failed is kept. A key that was here before is always kept. A new one goes only when the
/// failure proves no account was made: the server refused it outright, or, when the answer never came (or the key was already
/// registered), a sign-in with it says the key has no account. Any other doubt keeps it: it may be the only way into a new account.
pub fn keep_new_key(err: &ApiError, login_after: Option<&ApiError>) -> bool {
    if err.uncertain() || err.code() == "key_exists" {
        return login_after.is_none_or(|e| e.code() != "unknown_account");
    }
    false
}

pub fn work(job: Job, dev: bool) -> Done {
    let mut api = Api::current();
    match job {
        Job::Avatar { manifest, colours, body } => {
            let Ok(Some((k, _))) = keystore::load(dev) else {
                return Done::Failed("No account key on this PC.".into());
            };
            match signed_in(&mut api, &Identity::from_key(k), |a, token| {
                a.put_avatar(token, &manifest, &colours, &body)
            }) {
                Ok(_) => Done::AvatarSet,
                Err(e) => Done::Failed(friendly(&e)),
            }
        }
        Job::Gamerpic(png) => {
            let Ok(Some((k, _))) = keystore::load(dev) else {
                return Done::Failed("No account key on this PC.".into());
            };
            let r = signed_in(&mut api, &Identity::from_key(k), |a, token| match &png {
                Some(p) => a.upload_gamerpic(token, p).map(|_| ()),
                None => a.clear_gamerpic(token).map(|_| ()),
            });
            match r {
                Ok(()) => {
                    keep_own_picture(png.as_deref());
                    give_azimuth(&api, png.as_deref(), dev);
                    Done::GamerpicSet
                }
                Err(e) => Done::Failed(friendly(&e)),
            }
        }
        Job::Profile { field, text } => {
            let Ok(Some((k, _))) = keystore::load(dev) else {
                return Done::Failed("No account key on this PC.".into());
            };
            let body = serde_json::json!({ field: text });
            match signed_in(&mut api, &Identity::from_key(k), |a, token| {
                a.community(token, "/profile", "POST", Some(&body))
            }) {
                Ok(_) => {
                    set_cached(api.base(), field, &text);
                    Done::ProfileSet { field, text }
                }
                Err(e) => Done::Failed(friendly(&e)),
            }
        }
        Job::Rename { gamertag } => {
            let Ok(Some((k, _))) = keystore::load(dev) else {
                return Done::Failed("No account key on this PC.".into());
            };
            match signed_in(&mut api, &Identity::from_key(k), |a, token| a.rename(token, &gamertag)) {
                Ok(acct) => {
                    // the answer is the account, or the account under "account"
                    let a = if acct.get("account").is_some() { &acct["account"] } else { &acct };
                    let name = a["gamertag"].as_str().unwrap_or(&gamertag).to_string();
                    let dir = paths::config_dir(dev);
                    let mut s = Settings::load(&dir, Some(&keystore::config_dir(dev)), dev);
                    s.gamertag = name.clone();
                    if let Err(e) = s.save(&dir) {
                        tracing::warn!(target: "settings", error = %e, "settings.not_saved");
                    }
                    Done::Renamed { gamertag: name }
                }
                Err(e) => Done::Failed(friendly(&e)),
            }
        }
        Job::Restore { code } => {
            let id = match Identity::from_recovery_code(&code) {
                Ok(id) => id,
                Err(e) => return Done::Failed(capital(&e.to_string())),
            };
            // the shared session: a sign-in while no game runs (the restored account may be the one a running game holds)
            match session::global().login(&mut api, &id, &client(), Ask::Shared) {
                Ok(r) => {
                    if let Err(e) = keystore::save(dev, id.key()) {
                        return Done::Failed(format!("The key could not be kept on this PC: {e}"));
                    }
                    Done::Restored {
                        gamertag: remember(dev, &r["account"]),
                    }
                }
                Err(e) if e.code() == "unknown_account" => Done::Failed("No account for that code.".into()),
                Err(e) => Done::Failed(friendly(&e)),
            }
        }
        Job::Register { gamertag, invite } => {
            // the name first: the proof of work takes a while
            match api.check_name(&gamertag) {
                Ok(v) if v["valid"] == true && v["available"] == true => {}
                Ok(v) => {
                    let reason = v["reason"].as_str().filter(|r| !r.is_empty()).unwrap_or("that gamertag is not available");
                    return Done::Failed(capital(reason));
                }
                Err(e) => return Done::Failed(friendly(&e)),
            }
            let (id, had_key) = match keystore::load(dev) {
                Ok(Some((k, _))) => (Identity::from_key(k), true),
                _ => {
                    let id = Identity::generate();
                    if let Err(e) = keystore::save(dev, id.key()) {
                        return Done::Failed(format!("The key could not be kept on this PC: {e}"));
                    }
                    (id, false)
                }
            };
            let code = id.recovery_code().to_string();
            match api.register(&id, &gamertag, &invite, &mut |_| {}, &|| false) {
                Ok(acct) => Done::Registered {
                    gamertag: remember(dev, &acct),
                    code,
                },
                Err(e) => {
                    let after = (e.uncertain() || e.code() == "key_exists").then(|| session::global().login(&mut api, &id, &client(), Ask::Shared));
                    if let Some(Ok(r)) = &after {
                        return Done::Registered {
                            gamertag: remember(dev, &r["account"]),
                            code,
                        };
                    }
                    let login_err = after.as_ref().and_then(|r| r.as_ref().err());
                    if !had_key && !keep_new_key(&e, login_err) {
                        keystore::delete(dev);
                    }
                    if e.code() == "invite_required" {
                        return Done::NeedsInvite { gamertag };
                    }
                    Done::Failed(friendly(&e))
                }
            }
        }
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    let mut out: String = c.next().map(|f| f.to_uppercase().collect()).unwrap_or_default();
    out.push_str(c.as_str());
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(code: &str) -> ApiError {
        ApiError::Refused {
            status: 400,
            code: code.into(),
            message: String::new(),
        }
    }

    /// The FH2MP launcher's rule (core.sign_up, wizard._start_account): a new key is dropped only when the failure proves there is no
    /// account behind it.
    #[test]
    fn a_new_key_is_dropped_only_when_no_account_can_be_behind_it() {
        let lost = ApiError::Unreachable { detail: "timed out".into() };
        assert!(!keep_new_key(&refused("name_taken"), None), "a plain refusal made no account");
        assert!(
            !keep_new_key(&lost, Some(&refused("unknown_account"))),
            "the sign-in says the key has no account"
        );
        assert!(
            keep_new_key(&lost, Some(&ApiError::Unreachable { detail: "down".into() })),
            "still unknown: keep it"
        );
        assert!(keep_new_key(&lost, None), "no sign-in tried: keep it");
        assert!(
            keep_new_key(&refused("key_exists"), Some(&refused("banned"))),
            "registered before, refused now: keep it"
        );
    }

    /// Live and PTR have accounts of their own: the texts read from one are never the other's, and a text written to the other starts
    /// that server's cache afresh.
    #[test]
    fn one_servers_profile_is_never_shown_on_the_other() {
        let (live, ptr) = (encore_core::api::API_STABLE, encore_core::api::API_DEV);
        set_profile(live, serde_json::json!({"motto": "live motto", "bio": "live bio"}));
        assert_eq!(cached_on(live, "motto"), "live motto");
        assert_eq!(cached_on(ptr, "motto"), "", "PTR shows nothing of Live's profile");
        set_cached(ptr, "motto", "ptr motto");
        assert_eq!((cached_on(ptr, "motto"), cached_on(ptr, "bio")), ("ptr motto".into(), String::new()));
        assert_eq!(cached_on(live, "motto"), "", "the cache is PTR's now");
        set_cached(ptr, "bio", "ptr bio");
        assert_eq!(cached_on(ptr, "motto"), "ptr motto", "a second text keeps the first");
    }

    /// GET /v1/gamertags/check answers {valid, available, reason} (native/internal/lsp/launcher.go).
    #[test]
    fn a_name_check_answer_says_free_or_why_not() {
        assert_eq!(name_answer(&serde_json::json!({"valid": true, "available": true, "reason": ""})), Ok(()));
        assert_eq!(
            name_answer(&serde_json::json!({"valid": true, "available": false, "reason": "that gamertag is taken"})),
            Err("That gamertag is taken.".into())
        );
        assert_eq!(
            name_answer(&serde_json::json!({"valid": false, "available": false, "reason": ""})),
            Err("That gamertag is not available.".into())
        );
    }

    #[test]
    fn the_account_id_reads_as_the_old_launcher_wrote_it() {
        // Python: f"{2533274790395904:#x}"
        assert_eq!(xuid_hex(2533274790395904), "0x9000000000000");
        assert_eq!(xuid_hex(0x9000_0006_A1B2_C3D4), "0x90000006a1b2c3d4");
    }

    #[test]
    fn server_reasons_read_as_sentences() {
        assert_eq!(capital("that gamertag is taken"), "That gamertag is taken.");
        assert_eq!(capital("Done."), "Done.");
    }
}

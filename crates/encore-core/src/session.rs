//! One session per account, shared by everything this launcher does with it, as the FH2MP launcher shared its token between Play and
//! every social call under one lock (launcher/fh2mp_launcher/core.py sign_in, _sign_in, community).
//!
//! The FH2MP server keeps one session per account: a sign-in ends every token handed out before it, a running game's too (FH2MP
//! native/internal/auth/auth.go: `DELETE FROM auth_sessions WHERE xuid=?`, logged as auth.session_replaced; the old token is answered
//! 401 `invalid_token` from then on). So a sign-in from anywhere but Play would knock a running game offline. The rule:
//!
//! - Play signs in fresh (`Ask::Fresh`), before its game starts; its answer is kept for every later call.
//! - Every other call takes the kept answer (`Ask::Shared`). With none kept it signs in only while no game runs, one this launcher started
//!   or one of its Azimuth folders it did not (`set_outside_games`); while one runs it is refused (`GAME_RUNNING`, in the old launcher's
//!   words).
//! - A call refused as signed out (`after_refusal`) takes the kept answer when that is newer than the token that failed (Play signed in
//!   since). Else it signs in again only when that token expired (`token_expired`) and no game runs. Any other refusal is the answer: a
//!   revoked token may belong to another launcher using this account, and signing in here would revoke that one in turn.
//!
//! Kept per server (the Api's base address) and account key, for this process. Tokens never reach the log.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api::{Api, ApiError};
use crate::identity::Identity;

/// The code of a sign-in refused because a game runs, and what the player reads (core.py community).
pub const GAME_RUNNING: &str = "game_running";
pub const GAME_RUNNING_TEXT: &str = "The game session is unavailable. Close the game before signing in again.";

/// What a sign-in is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Play: a sign-in now, whatever is kept (Play signs in before its game starts). Its answer is kept for every later call.
    Fresh,
    /// Everything else: the kept answer, else a sign-in while no game runs.
    Shared,
}

/// The refusal of a sign-in while a game runs (core.py community's PlayBlocked). `friendly` shows its message.
pub fn refused_game_running() -> ApiError {
    ApiError::Refused {
        status: 0,
        code: GAME_RUNNING.into(),
        message: GAME_RUNNING_TEXT.into(),
    }
}

/// A refusal that means the token is no longer good (the Guide's net.cpp drops its session on a 401).
pub fn signed_out(e: &ApiError) -> bool {
    e.status() == 401 || matches!(e.code(), "token_expired" | "invalid_token" | "not_signed_in")
}

/// The session token of a sign-in's answer.
pub fn token_of(reply: &Value) -> &str {
    reply["token"].as_str().unwrap_or("")
}

/// One server's and account key's last sign-in answer ({token, account, lsp, game, idleSeconds}). Its lock is held through a sign-in, so a
/// call that comes meanwhile waits for that answer and takes it.
type Slot = Arc<Mutex<Option<Value>>>;

/// Whether a game of this PC's Azimuth folders runs that this process did not start (`set_outside_games`).
type OutsideGames = Box<dyn Fn() -> bool + Send + Sync>;

fn hold(slot: &Slot) -> MutexGuard<'_, Option<Value>> {
    slot.lock().unwrap_or_else(|e| e.into_inner())
}

/// The sessions of this process (`global`), whether a game it started runs, and how to see a game it did not start (`set_outside_games`).
pub struct Sessions {
    slots: Mutex<BTreeMap<(String, String), Slot>>,
    games: AtomicUsize,
    outside: OnceLock<OutsideGames>,
}

static GLOBAL: Sessions = Sessions::new();

/// This process's sessions: every sign-in of the launcher goes through them.
pub fn global() -> &'static Sessions {
    &GLOBAL
}

/// A game counts as running while this lives (`Sessions::game_started`).
#[must_use = "the game counts as running only until this is dropped"]
pub struct GameRun<'a> {
    sessions: &'a Sessions,
}

impl Drop for GameRun<'_> {
    fn drop(&mut self) {
        self.sessions.games.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Default for Sessions {
    fn default() -> Self {
        Sessions::new()
    }
}

impl Sessions {
    pub const fn new() -> Sessions {
        Sessions {
            slots: Mutex::new(BTreeMap::new()),
            games: AtomicUsize::new(0),
            outside: OnceLock::new(),
        }
    }

    fn slot(&self, base: &str, id: &Identity) -> Slot {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots.entry((base.to_string(), id.pubkey_b64())).or_default().clone()
    }

    fn slots_of(&self, base: &str) -> Vec<Slot> {
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots.iter().filter(|((b, _), _)| b == base).map(|(_, s)| s.clone()).collect()
    }

    /// A game this launcher started runs from now until the answer is dropped (core.py game_running): nothing but Play signs in meanwhile.
    pub fn game_started(&self) -> GameRun<'_> {
        self.games.fetch_add(1, Ordering::SeqCst);
        GameRun { sessions: self }
    }

    pub fn game_running(&self) -> bool {
        self.games.load(Ordering::SeqCst) > 0
    }

    /// How to see a game this process did not start: one Encore started before this one was (re)started, or its own after the watch
    /// gave it up. A sign-in then would end the session that game holds, so it is withheld as for a game started here. Set once, at start.
    pub fn set_outside_games(&self, f: impl Fn() -> bool + Send + Sync + 'static) {
        let _ = self.outside.set(Box::new(f));
    }

    /// A game runs whose session a sign-in would end: one this process started, or one `set_outside_games` sees.
    fn any_game_running(&self) -> bool {
        self.game_running() || self.outside.get().is_some_and(|f| f())
    }

    /// The sign-in kept for `base` (any key), as `login` answered it, without signing in: the dash's Guide takes its token from here,
    /// so it never signs in itself and follows Play's fresh sign-in.
    pub fn kept(&self, base: &str) -> Option<Value> {
        self.slots_of(base).iter().find_map(|s| hold(s).clone())
    }

    /// The sign-in for `id` on `api`'s server (`client`: `launcher/<version> <os>`, what the server compares with minLauncher). Fresh:
    /// a sign-in now. Shared: the kept answer; with none, a sign-in while no game runs, else the `GAME_RUNNING` refusal.
    /// -> {token, account, lsp, game, idleSeconds}.
    pub fn login(&self, api: &mut Api, id: &Identity, client: &str, ask: Ask) -> Result<Value, ApiError> {
        let slot = self.slot(api.base(), id);
        let mut kept = hold(&slot);
        if ask == Ask::Shared {
            if let Some(r) = kept.as_ref() {
                return Ok(r.clone());
            }
            self.may_sign_in("call without a token")?;
        }
        self.sign_in(api, id, client, &mut kept)
    }

    /// A signed-in call with token `failed` was refused as signed out (`e`, see `signed_out`). -> the sign-in to call again with: the kept
    /// one when it is not `failed` (Play signed in since); else a new one when `failed` expired, or when nothing is kept (this launcher
    /// ended the session), while no game runs. Else the refusal: `e`, or `GAME_RUNNING` with nothing kept.
    pub fn after_refusal(&self, api: &mut Api, id: &Identity, client: &str, failed: &str, e: ApiError) -> Result<Value, ApiError> {
        let slot = self.slot(api.base(), id);
        let mut kept = hold(&slot);
        match kept.as_ref() {
            Some(r) if token_of(r) != failed => return Ok(r.clone()),
            // a revoked token may be another launcher's sign-in on this account: signing in would end that one in turn
            Some(_) if e.code() != "token_expired" => return Err(e),
            Some(_) => self.may_sign_in("token_expired").map_err(|_| e)?,
            None => self.may_sign_in("call without a token")?,
        }
        self.sign_in(api, id, client, &mut kept)
    }

    /// Runs `f` with the shared sign-in's token (`login`, Shared), once more with the one `after_refusal` gives when it is refused as
    /// signed out. Any other failure is not repeated (a mutation may have been carried out).
    pub fn with_token<T>(&self, api: &mut Api, id: &Identity, client: &str, f: impl Fn(&Api, &str) -> Result<T, ApiError>) -> Result<T, ApiError> {
        let r = self.login(api, id, client, Ask::Shared)?;
        let token = token_of(&r).to_string();
        match f(api, &token) {
            Err(e) if signed_out(&e) => {
                let r = self.after_refusal(api, id, client, &token, e)?;
                f(api, token_of(&r))
            }
            r => r,
        }
    }

    /// Ends session `token` on `api`'s server (POST /v1/auth/logout; a failure is ignored) and forgets it when it is the one kept, so the
    /// next call signs in again. Under the kept answer's lock: a call meanwhile waits for the end instead of using the ended token.
    pub fn end(&self, api: &Api, token: &str) {
        for slot in self.slots_of(api.base()) {
            let mut kept = hold(&slot);
            if kept.as_ref().is_some_and(|r| token_of(r) == token) {
                api.logout(token);
                *kept = None;
                return;
            }
        }
        api.logout(token);
    }

    fn may_sign_in(&self, why: &str) -> Result<(), ApiError> {
        if self.any_game_running() {
            if let Some(rep) = crate::logs::every(Duration::from_secs(60), "auth.sign_in_withheld") {
                tracing::info!(target: "auth", why, started_here = self.game_running(), repeated = (rep > 0).then_some(rep), "auth.sign_in_withheld");
            }
            return Err(refused_game_running());
        }
        tracing::info!(target: "auth", why, "auth.sign_in_needed");
        Ok(())
    }

    /// One sign-in, kept. The server ends every session of the account before it (auth.session_replaced), so the line says whether one
    /// was kept here and whether a game runs (core.py _sign_in).
    fn sign_in(&self, api: &mut Api, id: &Identity, client: &str, kept: &mut Option<Value>) -> Result<Value, ApiError> {
        let t0 = Instant::now();
        let replacing = kept.is_some();
        let r = api.login(id, client)?;
        if token_of(&r).is_empty() {
            return Err(ApiError::BadResponse);
        }
        let xuid = r["account"]["xuid"].as_u64().unwrap_or(0);
        tracing::info!(target: "auth", xuid = %format!("{xuid:#x}"), replacing_session = replacing, game_running = self.game_running(),
            elapsed_ms = t0.elapsed().as_millis() as u64, "auth.signed_in");
        *kept = Some(r.clone());
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::friendly;
    use crate::identity::b64u;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    const CLIENT: &str = "launcher/2.0.0-debug windows";

    /// What the fake server was asked: (method, path, the session token the call carried).
    type Seen = (String, String, String);

    struct Server {
        base: String,
        seen: Arc<Mutex<Vec<Seen>>>,
    }

    impl Server {
        fn api(&self) -> Api {
            Api::new(&self.base, false).unwrap()
        }

        fn seen(&self) -> Vec<Seen> {
            self.seen.lock().unwrap().clone()
        }

        fn asked(&self, method: &str, path: &str) -> usize {
            self.seen().iter().filter(|s| s.0 == method && s.1 == path).count()
        }

        fn logins(&self) -> usize {
            self.asked("POST", "/v1/auth/login")
        }

        /// The tokens the calls on `path` carried, in order.
        fn tokens_on(&self, path: &str) -> Vec<String> {
            self.seen().into_iter().filter(|s| s.1 == path).map(|s| s.2).collect()
        }
    }

    /// A server on this PC that signs in as auth.go does: a challenge, then `fh2.session-000<n>` for its n-th sign-in (on the real server
    /// each one ends the tokens before it), and a logout. Every other route answers `answer(method, path, token)` -> (status, body).
    fn server(answer: impl Fn(&str, &str, &str) -> (u16, String) + Send + 'static) -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            let mut n = 0;
            for c in l.incoming() {
                let Ok(mut c) = c else { return };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                if r.read_line(&mut line).is_err() {
                    continue;
                }
                let (mut len, mut token) = (0usize, String::new());
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                        break;
                    }
                    let (k, v) = h.split_once(':').map_or((h.as_str(), ""), |(k, v)| (k, v.trim()));
                    match k.to_ascii_lowercase().as_str() {
                        "content-length" => len = v.parse().unwrap_or(0),
                        "authorization" => token = v.trim_start_matches("Bearer ").to_string(),
                        "x-fh2mp-token" => token = v.to_string(),
                        _ => {}
                    }
                }
                let mut body = vec![0; len];
                let _ = r.read_exact(&mut body);
                let mut p = line.split_whitespace();
                let (m, path) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string());
                log.lock().unwrap().push((m.clone(), path.clone(), token.clone()));
                let (status, a) = match (m.as_str(), path.as_str()) {
                    ("POST", "/v1/auth/challenge") => (200, json!({"challenge": b64u(&[7; 32]), "realm": "test"}).to_string()),
                    ("POST", "/v1/auth/login") => {
                        n += 1;
                        let account = json!({"xuid": 0x0009_0000_0000_0042u64, "gamertag": "Tester"});
                        (200, json!({"token": format!("fh2.session-{n:04}"), "account": account}).to_string())
                    }
                    ("POST", "/v1/auth/logout") => (200, "{}".to_string()),
                    _ => answer(&m, &path, &token),
                };
                let _ = write!(
                    c,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{a}",
                    a.len()
                );
            }
        });
        Server { base, seen }
    }

    fn ok() -> impl Fn(&str, &str, &str) -> (u16, String) + Send + 'static {
        |_, _, _| (200, "{}".to_string())
    }

    fn me() -> Identity {
        Identity::from_seed(&[1; 32])
    }

    fn refused(code: &str) -> ApiError {
        ApiError::Refused {
            status: 401,
            code: code.into(),
            message: String::new(),
        }
    }

    fn token(r: Result<Value, ApiError>) -> String {
        token_of(&r.unwrap()).to_string()
    }

    /// Play signs in every time (core.py play -> sign_in), even while something is kept, and its answer is the one every later call
    /// takes.
    #[test]
    fn play_always_signs_in_and_the_others_take_its_session() {
        let srv = server(ok());
        let s = Sessions::new();
        let mut api = srv.api();
        assert_eq!(token(s.login(&mut api, &me(), CLIENT, Ask::Fresh)), "fh2.session-0001");
        assert_eq!(token(s.login(&mut api, &me(), CLIENT, Ask::Fresh)), "fh2.session-0002");
        assert_eq!(token(s.login(&mut srv.api(), &me(), CLIENT, Ask::Shared)), "fh2.session-0002");
        assert_eq!(srv.logins(), 2, "a shared call takes Play's sign-in");
    }

    /// The dash's Guide reads the kept sign-in without signing in: nothing before the first sign-in, then Play's newest, and nothing
    /// for another server.
    #[test]
    fn the_kept_sign_in_is_read_without_signing_in() {
        let srv = server(ok());
        let s = Sessions::new();
        assert!(s.kept(srv.api().base()).is_none());
        assert_eq!(srv.logins(), 0, "reading signs nothing in");
        let mut api = srv.api();
        s.login(&mut api, &me(), CLIENT, Ask::Fresh).unwrap();
        s.login(&mut api, &me(), CLIENT, Ask::Fresh).unwrap();
        assert_eq!(token(s.kept(api.base()).ok_or(refused("none"))), "fh2.session-0002");
        assert!(s.kept("http://127.0.0.1:9").is_none());
    }

    /// With nothing kept and no game running, the first call signs in, and every later one takes that sign-in.
    #[test]
    fn a_call_with_nothing_kept_signs_in_once() {
        let srv = server(ok());
        let s = Sessions::new();
        for _ in 0..3 {
            assert_eq!(token(s.login(&mut srv.api(), &me(), CLIENT, Ask::Shared)), "fh2.session-0001");
        }
        assert_eq!(srv.logins(), 1);
    }

    /// While a game runs nothing but Play signs in: a call with nothing kept is refused in the old launcher's words without asking the
    /// server (core.py community; test_community.py test_expired_live_token_is_never_silently_replaced). The game counts until every
    /// running one has ended.
    #[test]
    fn nothing_but_play_signs_in_while_a_game_runs() {
        let srv = server(ok());
        let s = Sessions::new();
        let first = s.game_started();
        let second = s.game_started();
        let e = s.login(&mut srv.api(), &me(), CLIENT, Ask::Shared).unwrap_err();
        assert_eq!(
            (e.code(), friendly(&e).as_str()),
            (GAME_RUNNING, "The game session is unavailable. Close the game before signing in again.")
        );
        assert!(!signed_out(&e), "not a token's refusal");
        assert!(srv.seen().is_empty(), "the server was not asked");
        drop(first);
        assert!(s.game_running(), "one game still runs");
        assert_eq!(s.login(&mut srv.api(), &me(), CLIENT, Ask::Shared).unwrap_err().code(), GAME_RUNNING);
        assert_eq!(
            token(s.login(&mut srv.api(), &me(), CLIENT, Ask::Fresh)),
            "fh2.session-0001",
            "Play still signs in"
        );
        drop(second);
        assert!(!s.game_running());
        assert_eq!(token(s.login(&mut srv.api(), &me(), CLIENT, Ask::Shared)), "fh2.session-0001");
        assert_eq!(srv.logins(), 1);
    }

    /// A game this process did not start (an Encore restarted while its game ran, or a game whose end the watch called too soon) holds
    /// the account's session too: nothing but Play signs in while one runs, and once it has ended the friends sign in again. Before the fix
    /// a restarted Encore's first friends refresh signed in and the running game's Guide and invites were refused 401 from then on
    /// (prod 2026-11-22: auth.session_replaced with the old token in use 79 s before).
    #[test]
    fn nothing_but_play_signs_in_while_a_game_this_process_did_not_start_runs() {
        let srv = server(ok());
        let s = Sessions::new();
        let outside = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let seen = outside.clone();
        s.set_outside_games(move || seen.load(Ordering::SeqCst));
        assert!(!s.game_running(), "not one this process started");
        assert_eq!(s.login(&mut srv.api(), &me(), CLIENT, Ask::Shared).unwrap_err().code(), GAME_RUNNING);
        assert!(srv.seen().is_empty(), "the server was not asked");
        assert_eq!(
            token(s.login(&mut srv.api(), &me(), CLIENT, Ask::Fresh)),
            "fh2.session-0001",
            "Play still signs in"
        );
        outside.store(false, Ordering::SeqCst);
        s.end(&srv.api(), "fh2.session-0001");
        assert_eq!(
            token(s.login(&mut srv.api(), &me(), CLIENT, Ask::Shared)),
            "fh2.session-0002",
            "the game has ended"
        );
    }

    /// The bug this module fixes: a friends refresh holding the token Play has since replaced is refused (`invalid_token`, the server's
    /// answer for a replaced token) and takes Play's new one; nothing signs in, so the game keeps its session.
    #[test]
    fn a_holder_of_a_replaced_token_takes_plays_new_one() {
        let srv = server(ok());
        let s = Sessions::new();
        let mut api = srv.api();
        let social = token(s.login(&mut api, &me(), CLIENT, Ask::Shared));
        let play = token(s.login(&mut api, &me(), CLIENT, Ask::Fresh));
        let _run = s.game_started();
        for code in ["invalid_token", "token_expired"] {
            let r = s.after_refusal(&mut api, &me(), CLIENT, &social, refused(code));
            assert_eq!(token(r), play, "{code}");
        }
        assert_eq!(srv.logins(), 2, "Play's and the first call's");
    }

    /// The old launcher's rule for a call refused with the kept token (core.py community; test_community.py): an expired token signs in
    /// again only while no game runs, once; a revoked one never, however often it is tried, and stays kept.
    #[test]
    fn only_an_expired_token_signs_in_again_and_only_with_no_game_running() {
        let srv = server(ok());
        let s = Sessions::new();
        let mut api = srv.api();
        let live = token(s.login(&mut api, &me(), CLIENT, Ask::Fresh));
        for running in [true, false] {
            let run = running.then(|| s.game_started());
            for _ in 0..15 {
                let e = s.after_refusal(&mut api, &me(), CLIENT, &live, refused("invalid_token")).unwrap_err();
                assert_eq!(e.code(), "invalid_token");
            }
            drop(run);
        }
        let run = s.game_started();
        let e = s.after_refusal(&mut api, &me(), CLIENT, &live, refused("token_expired")).unwrap_err();
        assert_eq!(e.code(), "token_expired", "a live game's token is never replaced");
        assert_eq!(srv.logins(), 1);
        assert_eq!(token(s.login(&mut api, &me(), CLIENT, Ask::Shared)), live, "still kept");
        drop(run);
        let fresh = token(s.after_refusal(&mut api, &me(), CLIENT, &live, refused("token_expired")));
        assert_eq!((fresh.as_str(), srv.logins()), ("fh2.session-0002", 2));
        assert_eq!(token(s.login(&mut api, &me(), CLIENT, Ask::Shared)), fresh);
    }

    /// A session this launcher ends (Forza Horizon 2's after its game) is forgotten only when it is the one kept; with none kept, a
    /// refused call signs in again while no game runs, and is refused in the old launcher's words while one does.
    #[test]
    fn an_ended_session_is_forgotten_only_when_it_is_the_one_kept() {
        let srv = server(ok());
        let s = Sessions::new();
        let mut api = srv.api();
        let kept = token(s.login(&mut api, &me(), CLIENT, Ask::Fresh));
        s.end(&api, "fh2.session-older");
        assert_eq!(
            token(s.login(&mut api, &me(), CLIENT, Ask::Shared)),
            kept,
            "an older token's end leaves the kept one"
        );
        s.end(&api, &kept);
        assert_eq!(srv.tokens_on("/v1/auth/logout"), ["fh2.session-older", kept.as_str()]);
        let run = s.game_started();
        let e = s.after_refusal(&mut api, &me(), CLIENT, &kept, refused("invalid_token")).unwrap_err();
        assert_eq!(e.code(), GAME_RUNNING);
        drop(run);
        assert_eq!(
            token(s.after_refusal(&mut api, &me(), CLIENT, &kept, refused("invalid_token"))),
            "fh2.session-0002"
        );
        assert_eq!(srv.logins(), 2);
    }

    /// `with_token` calls again only after a refusal of the token (test_community.py: a network failure neither signs in nor repeats a
    /// mutation); an expired token with no game running: one new sign-in and one more call with it.
    #[test]
    fn only_a_refused_token_is_called_again() {
        let srv = server(|m, p, _| match (m, p) {
            ("POST", "/v1/community/chat/2") => (503, r#"{"error":"unavailable","message":"try later"}"#.into()),
            (_, _) => (200, "{}".into()),
        });
        let s = Sessions::new();
        let mut api = srv.api();
        let body = json!({"text": "hello"});
        let e = s
            .with_token(&mut api, &me(), CLIENT, |a, t| a.community(t, "/chat/2", "POST", Some(&body)))
            .unwrap_err();
        assert_eq!((e.code(), srv.asked("POST", "/v1/community/chat/2"), srv.logins()), ("unavailable", 1, 1));

        let srv = server(|_, _, t| match t {
            "fh2.session-0001" => (401, r#"{"error":"token_expired","message":"the session expired"}"#.into()),
            _ => (200, r#"{"friends":[]}"#.into()),
        });
        let mut api = srv.api();
        let v = s.with_token(&mut api, &me(), CLIENT, |a, t| a.community(t, "", "GET", None)).unwrap();
        assert_eq!(v, json!({"friends": []}));
        assert_eq!(srv.tokens_on("/v1/community"), ["fh2.session-0001", "fh2.session-0002"]);
    }

    /// Kept per server and per account key: another server's or another key's sign-in is its own.
    #[test]
    fn kept_per_server_and_key() {
        let (one, two) = (server(ok()), server(ok()));
        let s = Sessions::new();
        let other = Identity::from_seed(&[2; 32]);
        assert_eq!(token(s.login(&mut one.api(), &me(), CLIENT, Ask::Fresh)), "fh2.session-0001");
        assert_eq!(token(s.login(&mut two.api(), &me(), CLIENT, Ask::Shared)), "fh2.session-0001");
        assert_eq!(token(s.login(&mut one.api(), &other, CLIENT, Ask::Shared)), "fh2.session-0002");
        assert_eq!(token(s.login(&mut one.api(), &me(), CLIENT, Ask::Shared)), "fh2.session-0001");
        assert_eq!((one.logins(), two.logins()), (2, 1));
    }

    /// auth.signed_in says whether it ended a session kept here and whether a game runs (test_logs.py
    /// test_a_sign_in_says_whether_it_ends_a_session...), and carries no token.
    #[test]
    fn the_sign_in_line_says_what_it_replaces_and_carries_no_token() {
        let srv = server(ok());
        let s = Sessions::new();
        let mut api = srv.api();
        let first = crate::logs::lines_of(|| {
            s.login(&mut api, &me(), CLIENT, Ask::Fresh).unwrap();
        });
        let _run = s.game_started();
        let second = crate::logs::lines_of(|| {
            s.login(&mut api, &me(), CLIENT, Ask::Fresh).unwrap();
        });
        let signed_in = |lines: &[String]| lines.iter().find(|l| l.contains("auth.signed_in")).cloned().unwrap_or_default();
        assert!(
            signed_in(&first).contains("xuid=0x9000000000042 replacing_session=false game_running=false"),
            "{first:?}"
        );
        assert!(
            signed_in(&second).contains("xuid=0x9000000000042 replacing_session=true game_running=true"),
            "{second:?}"
        );
        for l in first.iter().chain(&second) {
            assert!(!l.contains("session-0") && !l.contains("redacted"), "{l}");
        }
    }
}

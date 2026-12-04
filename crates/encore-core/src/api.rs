//! The FH2MP service's HTTP API (`/v1/...`, native/internal/lsp/launcher.go), called as the Python launcher called it
//! (launcher/fh2mp_launcher/api.py): JSON in and out, the run id in `X-FH2MP-Run`, the session token as `Authorization: Bearer`, refusals as
//! `{"error": <code>, "message": <text>}`.
//!
//! Connections are IPv4 only (the server publishes no IPv6 address, and a half-working IPv6 adapter can stall a connection). A system proxy
//! (often set by a VPN client or a security suite) is tried first and the direct connection after it, so a VPN cannot break the launcher.
//! The system's certificate store is tried first; when it does not trust the server, the bundled roots are tried, and kept for every later
//! call when they worked. Every failure is logged; the last one is what the player sees.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ureq::config::IpFamily;
use ureq::tls::{RootCerts, TlsConfig};

use crate::identity::{Identity, b64u, solve_pow, unb64u};

/// The body of PUT /v1/me/avatar: the manifest and the body picture in standard base64 (padded), the editor's colour lines as they are.
pub fn avatar_request(manifest: &[u8], colours: &str, body_png: &[u8]) -> Value {
    use base64::Engine;
    let b = base64::engine::general_purpose::STANDARD;
    json!({"manifest": b.encode(manifest), "colours": colours, "body": b.encode(body_png)})
}

/// A player's avatar as GET /v1/avatar/<xuid> gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct AvatarOf {
    /// The 1000-byte manifest.
    pub manifest: Vec<u8>,
    /// The editor's colour lines (`<record> <palette>`).
    pub colours: String,
    /// Goes up with every save (the cards' avatarVersion).
    pub version: f64,
}

impl AvatarOf {
    pub fn from_json(v: &Value) -> Option<AvatarOf> {
        use base64::Engine;
        let manifest = base64::engine::general_purpose::STANDARD.decode(v["manifest"].as_str()?).ok()?;
        (manifest.len() == 1000).then(|| AvatarOf {
            manifest,
            colours: v["colours"].as_str().unwrap_or("").to_string(),
            version: v["version"].as_f64().unwrap_or(0.0),
        })
    }
}

/// The public server and the test stack (different database, different accounts).
pub const API_STABLE: &str = "https://api.forza.scuffed.af";
pub const API_DEV: &str = "https://dev-api.forza.scuffed.af";

/// The launcher is on PTR (settings `channel` "dev": the dev stack) rather than Live.
static PTR: AtomicBool = AtomicBool::new(false);

/// The launcher's server from the settings' `channel` ("dev" is PTR, anything else Live): at start and whenever System > Server changes.
pub fn set_server(channel: &str) {
    let ptr = channel == "dev";
    if PTR.swap(ptr, Ordering::Relaxed) != ptr {
        tracing::info!(target: "api", server = if ptr { "ptr" } else { "live" }, "api.server_chosen");
    }
}

/// Whether the launcher is on PTR (`set_server`).
pub fn on_ptr() -> bool {
    PTR.load(Ordering::Relaxed)
}
/// What the server's logs have always seen from the launcher.
pub const USER_AGENT: &str = "FH2MP-Launcher";
/// A call slower than this is logged.
const SLOW_CALL: Duration = Duration::from_secs(5);
const JSON_LIMIT: u64 = 4_000_000;

static USE_BUNDLED: AtomicBool = AtomicBool::new(false);

/// How long a call may take: a call to the server as a whole; a download (get_stream) per phase and per read, so a large file on a slow
/// line finishes while a stalled one still ends.
#[derive(Clone, Copy)]
enum Timeout {
    Whole(Duration),
    Idle(Duration),
}

/// The header the session token goes in, only to this server (`ours`): the server's own header when it names one (`token_header`), else
/// `Authorization: Bearer`. An absolute address (the website, a picture's host) never gets the token.
fn token_header(custom: Option<&str>, ours: bool, token: Option<&str>) -> Option<(String, String)> {
    let t = token.filter(|_| ours)?;
    Some(match custom {
        Some(h) => (h.to_string(), t.to_string()),
        None => ("Authorization".to_string(), format!("Bearer {t}")),
    })
}

/// Why a call gave no usable answer.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The server answered with an error status. `code` is its error name (`token_expired`, `banned`, `unknown_account`, ...), or
    /// `http_error` when the body named none.
    Refused { status: u16, code: String, message: String },
    /// No answer at all; `detail` says why, so a screenshot of the message is enough to tell what is wrong on that computer.
    Unreachable { detail: String },
    /// An answer that is not what the API sends.
    BadResponse,
    /// The player cancelled (the proof of work of a sign-up).
    Cancelled,
}

impl ApiError {
    /// The server's error name; `unreachable`, `bad_response` and `cancelled` for the others, as api.py named them.
    pub fn code(&self) -> &str {
        match self {
            ApiError::Refused { code, .. } => code,
            ApiError::Unreachable { .. } => "unreachable",
            ApiError::BadResponse => "bad_response",
            ApiError::Cancelled => "cancelled",
        }
    }

    pub fn status(&self) -> u16 {
        if let ApiError::Refused { status, .. } = self { *status } else { 0 }
    }

    /// The request was sent but its answer never arrived: the server may have carried it out (a registration may exist).
    pub fn uncertain(&self) -> bool {
        matches!(self, ApiError::Unreachable { .. } | ApiError::BadResponse)
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Refused { status, code, message } if message.is_empty() => write!(f, "server answered {status} ({code})"),
            ApiError::Refused { message, .. } => f.write_str(message),
            ApiError::Unreachable { detail } => write!(f, "cannot reach the server ({detail})"),
            ApiError::BadResponse => f.write_str("the server sent something unexpected"),
            ApiError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for ApiError {}

/// What the player sees for a refusal or failure (core.py FRIENDLY): plain words for the codes a player meets, else the server's message.
pub fn friendly(e: &ApiError) -> String {
    let known = match e.code() {
        "unreachable" => "Can't reach the server.",
        "banned" => "This account is banned.",
        "registration_closed" => "Registration is closed.",
        "invite_required" => "Invite code needed.",
        "gamertag_taken" => "That gamertag is taken.",
        "key_exists" => "This key already has an account.",
        "rename_cooldown" => "Names can change once a week.",
        "rate_limited" => "Too many attempts. Wait a minute.",
        "ip_changed" => "Your address changed. Restart from the launcher.",
        "token_expired" => "Session expired. Press Play.",
        "invalid_token" => "Session ended. Close other launcher windows, then restart the game from this launcher.",
        _ => "",
    };
    let mut text = if known.is_empty() { e.to_string() } else { known.to_string() };
    if let ApiError::Unreachable { detail } = e {
        // the reason, so a screenshot is enough to tell what is wrong on that computer
        let d: String = detail.chars().take(300).collect();
        text.push_str(&format!(" ({d})"));
    }
    text
}

/// What a game pack's Play calls a failed sign-in, so the dash can offer the way out (main_window.py on_play's fail): the server does not
/// know this key (`unknown_account`: pick a gamertag for it), this launcher is too old for the server (`launcher_too_old`, FH2MP
/// lsp/launcher.go requireLauncher: Update Encore), the account is banned; anything else is `sign_in`.
pub fn sign_in_code(e: &ApiError) -> &'static str {
    match e.code() {
        "unknown_account" => "unknown_account",
        "launcher_too_old" => "launcher_outdated",
        "banned" => "banned",
        "unreachable" => "unreachable",
        _ => "sign_in",
    }
}

/// One server.
#[derive(Clone, Debug)]
pub struct Api {
    base: String,
    timeout: Duration,
    run: String,
    realm: Option<String>,
    /// The header the session token travels in on this server, instead of `Authorization: Bearer` (the FH3MP server reads `X-FH2MP-Token`).
    token_header: Option<String>,
}

fn is_local(host: &str) -> bool {
    host == "localhost" || host == "::1" || host == "[::1]" || host.starts_with("127.")
}

fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?']).next().unwrap_or("");
    host.rsplit_once(':')
        .filter(|(h, p)| !h.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        .map_or(host, |(h, _)| h)
}

impl Api {
    /// `base` is the server's address (`https://...`). Plain `http` is only accepted for this computer or with `allow_insecure` (testing):
    /// the sign-in would travel in the clear.
    pub fn new(base: &str, allow_insecure: bool) -> Result<Api, String> {
        let base = base.trim_end_matches('/').to_string();
        let scheme = base
            .split_once("://")
            .map(|(s, _)| s)
            .ok_or_else(|| format!("not a server address: {base:?}"))?;
        let host = host_of(&base);
        if !matches!(scheme, "http" | "https") || host.is_empty() {
            return Err(format!("not a server address: {base:?}"));
        }
        if scheme == "http" && !(is_local(host) || allow_insecure) {
            return Err("this server address is not encrypted (https): the sign-in would travel in the clear".into());
        }
        Ok(Api {
            base,
            timeout: Duration::from_secs(15),
            run: String::new(),
            realm: None,
            token_header: None,
        })
    }

    /// The channel's own server: `dev` is the test stack.
    pub fn for_channel(dev: bool) -> Api {
        Api::new(if dev { API_DEV } else { API_STABLE }, false).expect("built-in server addresses are valid")
    }

    /// The server the launcher itself talks to (sign-in, account, community, news, the Guide): PTR's (the dev stack) or Live's, as
    /// System > Server last chose (`set_server`). The games read their server from the settings themselves (`from_settings`).
    pub fn current() -> Api {
        Api::for_channel(on_ptr())
    }

    /// The server a player's settings name: `api_base` when set, else the channel's own.
    pub fn from_settings(api_base: &str, channel: &str, allow_insecure: bool) -> Result<Api, String> {
        if api_base.is_empty() {
            Ok(Api::for_channel(channel == "dev"))
        } else {
            Api::new(api_base, allow_insecure)
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The run id that ties this game start's log lines together on both sides (logs.rs).
    pub fn with_run(mut self, run: impl Into<String>) -> Self {
        self.run = run.into();
        self
    }

    /// Sends the session token in header `name` (the raw token) rather than as `Authorization: Bearer`.
    pub fn with_token_header(mut self, name: impl Into<String>) -> Self {
        self.token_header = Some(name.into());
        self
    }

    /// The server's realm (its env) once a config or challenge answered.
    pub fn realm(&self) -> Option<&str> {
        self.realm.as_deref()
    }

    fn agent(timeout: Timeout, bundled: bool, proxy: Option<&str>) -> Result<ureq::Agent, ureq::Error> {
        let roots = if bundled { RootCerts::WebPki } else { RootCerts::PlatformVerifier };
        let proxy = match proxy {
            Some(p) => Some(ureq::Proxy::new(p)?),
            None => None,
        };
        let config = ureq::Agent::config_builder().ip_family(IpFamily::Ipv4Only).http_status_as_error(false);
        let config = match timeout {
            Timeout::Whole(t) => config.timeout_global(Some(t)),
            // a download of any length: each phase up to the answer, then each read of the body, at most `t`; never the whole
            Timeout::Idle(t) => config
                .timeout_resolve(Some(t))
                .timeout_connect(Some(t))
                .timeout_send_request(Some(t))
                .timeout_recv_response(Some(t))
                .timeout_per_read(Some(t))
                .timeout_per_write(Some(t)),
        };
        Ok(config
            .tls_config(TlsConfig::builder().root_certs(roots).build())
            .proxy(proxy)
            .build()
            .into())
    }

    /// One call. `path` is `/v1/...` on this server, or an absolute `https://` address (the website, a picture), which gets no run id.
    /// `body` is (bytes, content type). -> the body, at most `limit` bytes.
    pub fn call(&self, method: &str, path: &str, body: Option<(&[u8], &str)>, token: Option<&str>, limit: u64) -> Result<Vec<u8>, ApiError> {
        self.call_timeout(method, path, body, token, limit, self.timeout)
    }

    pub fn call_timeout(
        &self,
        method: &str,
        path: &str,
        body: Option<(&[u8], &str)>,
        token: Option<&str>,
        limit: u64,
        timeout: Duration,
    ) -> Result<Vec<u8>, ApiError> {
        let where_ = path.split('?').next().unwrap_or(path).to_string();
        let t0 = Instant::now();
        let (status, payload) = self.call_status(method, path, body, token, limit, timeout)?;
        if (200..300).contains(&status) {
            tracing::trace!(target: "api", method, path = %where_, bytes = payload.len(), elapsed_ms = t0.elapsed().as_millis() as u64, "api.ok");
            return Ok(payload);
        }
        let (code, message) = match serde_json::from_slice::<Value>(&payload) {
            Ok(v) => (
                v.get("error").and_then(|e| e.as_str()).unwrap_or("http_error").to_string(),
                v.get("message").and_then(|m| m.as_str()).unwrap_or("").to_string(),
            ),
            Err(_) => ("http_error".to_string(), format!("server answered {status}")),
        };
        if let Some(rep) = crate::logs::every(Duration::from_secs(60), &format!("{method} {where_} {status}")) {
            let rep = (rep > 0).then_some(rep);
            if status == 404 {
                tracing::info!(target: "api", method, path = %where_, status, error = %code, repeated = rep, "api.http_error");
            } else {
                tracing::warn!(target: "api", method, path = %where_, status, error = %code, repeated = rep, "api.http_error");
            }
        }
        Err(ApiError::Refused { status, code, message })
    }

    /// One call as the server answered it, whatever the status: (status, body of at most `limit` bytes). Unreachable when no answer
    /// came (the proxy, the direct route and the bundled roots tried as `call` tries them). For a caller that reads the server's refusals
    /// itself: the in-game Guide over the dash (encore-guide), whose net.cpp reads them as it does over WinHTTP in the game.
    pub fn call_status(
        &self,
        method: &str,
        path: &str,
        body: Option<(&[u8], &str)>,
        token: Option<&str>,
        limit: u64,
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), ApiError> {
        let ours = !path.starts_with("https://");
        let url = if ours { format!("{}{path}", self.base) } else { path.to_string() };
        let where_ = path.split('?').next().unwrap_or(path).to_string();
        let t0 = Instant::now();
        let proxy = system_proxy();
        let mut bundled = USE_BUNDLED.load(Ordering::Relaxed);
        let mut fell_back = false;
        let (status, payload) = 'rounds: loop {
            let mut details = Vec::new();
            let mut trust = false;
            let routes: Vec<Option<&str>> = match &proxy {
                Some(p) => vec![Some(p.as_str()), None],
                None => vec![None],
            };
            for route in routes {
                match self.once(method, &url, ours, body, token, limit, timeout, bundled, route) {
                    Ok(answer) => {
                        if !details.is_empty() {
                            tracing::info!(target: "api", method, path = %where_, how = "without the proxy", after = %details.last().unwrap(),
                                "api.recovered");
                        }
                        break 'rounds answer;
                    }
                    Err(e) => {
                        let mut d = describe(&e);
                        trust |= trust_error(&d);
                        if let Some(p) = route {
                            d.push_str(&format!(" (through the proxy {})", host_of(p)));
                        }
                        tracing::warn!(target: "api", method, path = %where_, detail = %d, bundled_roots = bundled.then_some(true),
                            proxy = proxy.as_deref().map(host_of).unwrap_or("none"), "call.failed");
                        details.push(d);
                    }
                }
            }
            if trust && !bundled {
                bundled = true; // the system store may be the problem: once more with the bundled roots
                fell_back = true;
                continue;
            }
            let mut detail = details.join("; then without the proxy: ");
            if trust {
                detail.push_str(&clock_hint(&self.base));
            }
            return Err(ApiError::Unreachable { detail });
        };
        if fell_back {
            USE_BUNDLED.store(true, Ordering::Relaxed);
            tracing::warn!(target: "api", method, path = %where_, how = "bundled root certificates",
                effect = "the system certificate store is not used from now on", "api.recovered");
        }
        let took = t0.elapsed();
        if took >= SLOW_CALL && crate::logs::every(Duration::from_secs(60), &format!("api.slow {where_}")).is_some() {
            tracing::warn!(target: "api", method, path = %where_, elapsed_ms = took.as_millis() as u64, "api.slow");
        }
        Ok((status, payload))
    }

    #[allow(clippy::too_many_arguments)]
    fn once(
        &self,
        method: &str,
        url: &str,
        ours: bool,
        body: Option<(&[u8], &str)>,
        token: Option<&str>,
        limit: u64,
        timeout: Duration,
        bundled: bool,
        proxy: Option<&str>,
    ) -> Result<(u16, Vec<u8>), ureq::Error> {
        let mut req = ureq::http::Request::builder()
            .method(method)
            .uri(url)
            .header("User-Agent", format!("{USER_AGENT}/{}", crate::version()));
        if ours && !self.run.is_empty() {
            req = req.header("X-FH2MP-Run", &self.run);
        }
        if let Some((name, value)) = token_header(self.token_header.as_deref(), ours, token) {
            req = req.header(name, value);
        }
        let agent = Self::agent(Timeout::Whole(timeout), bundled, proxy)?;
        let resp = match body {
            Some((data, ctype)) => agent.run(req.header("Content-Type", ctype).body(data.to_vec())?)?,
            None => agent.run(req.body(())?)?,
        };
        let status = resp.status().as_u16();
        let payload = resp.into_body().with_config().limit(limit).read_to_vec()?;
        Ok((status, payload))
    }

    fn json(&self, method: &str, path: &str, body: Option<&Value>, token: Option<&str>) -> Result<Value, ApiError> {
        let data = body.map(|b| serde_json::to_vec(b).expect("json"));
        let raw = self.call(method, path, data.as_deref().map(|d| (d, "application/json")), token, JSON_LIMIT)?;
        let v = serde_json::from_slice(if raw.is_empty() { b"{}" } else { &raw }).map_err(|_| {
            tracing::warn!(target: "api", method, path = %path.split('?').next().unwrap_or(path), detail = "the answer was not understood",
                "call.failed");
            ApiError::BadResponse
        })?;
        Ok(v)
    }

    /// GET of a JSON document on this server.
    pub fn get_json(&self, path: &str) -> Result<Value, ApiError> {
        self.json("GET", path, None, None)
    }

    // ---- public
    pub fn status(&self) -> Result<Value, ApiError> {
        self.get_json("/v1/status")
    }

    /// `/v1/launcher/config`: env, motd, links, minLauncher, minShim, the game server's address, maintenance.
    pub fn config(&mut self) -> Result<Value, ApiError> {
        let c = self.get_json("/v1/launcher/config")?;
        self.realm = c.get("env").and_then(Value::as_str).map(str::to_string);
        Ok(c)
    }

    /// `/v1/home`: news, release notes, Azimuth, Rivals events, records, stats.
    pub fn home(&self) -> Result<Value, ApiError> {
        self.get_json("/v1/home")
    }

    /// The signed hotfix document {"doc", "sig"}, or {} when the server has none (hotfix.rs checks it).
    pub fn hotfix(&self) -> Result<Value, ApiError> {
        self.get_json("/v1/hotfix")
    }

    /// A file the server hands the launcher (sounds, art): `/v1/launcher/assets/<name>`.
    pub fn asset(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        self.call("GET", &format!("/v1/launcher/assets/{}", quote(name)), None, None, JSON_LIMIT)
    }

    pub fn challenges(&self, top: u32) -> Result<Value, ApiError> {
        self.get_json(&format!("/v1/challenges?top={top}"))
    }

    pub fn leaderboards(&self, limit: u32) -> Result<Value, ApiError> {
        self.get_json(&format!("/v1/leaderboards?limit={limit}"))
    }

    /// JSON from another https address (the website's public stats).
    pub fn get_url_json(&self, url: &str) -> Result<Value, ApiError> {
        if !url.starts_with("https://") {
            return Err(ApiError::Refused {
                status: 0,
                code: "bad_url".into(),
                message: "only https addresses are read".into(),
            });
        }
        let raw = self.call("GET", url, None, None, 200_000)?;
        serde_json::from_slice(&raw).map_err(|_| ApiError::BadResponse)
    }

    /// A picture the server's config names (hero, news cards): https only, at most `limit` bytes.
    pub fn image(&self, url: &str, limit: u64) -> Result<Vec<u8>, ApiError> {
        if !url.starts_with("https://") {
            return Err(ApiError::Refused {
                status: 0,
                code: "bad_url".into(),
                message: "pictures are only fetched over https".into(),
            });
        }
        self.call("GET", url, None, None, limit)
    }

    pub fn check_name(&self, name: &str) -> Result<Value, ApiError> {
        self.get_json(&format!("/v1/gamertags/check?name={}", quote(name)))
    }

    pub fn gamerpic(&self, xuid: u64) -> Result<Vec<u8>, ApiError> {
        self.call("GET", &format!("/v1/gamerpic/{xuid}.png"), None, None, JSON_LIMIT)
    }

    // ---- sign up / sign in
    fn challenge(&mut self) -> Result<(Value, Vec<u8>), ApiError> {
        let ch = self.json("POST", "/v1/auth/challenge", Some(&json!({})), None)?;
        self.realm = ch.get("realm").and_then(Value::as_str).map(str::to_string);
        let raw = ch
            .get("challenge")
            .and_then(Value::as_str)
            .and_then(|c| unb64u(c).ok())
            .ok_or(ApiError::BadResponse)?;
        Ok((ch, raw))
    }

    /// Makes the account: a proof of work for the server's challenge, then the signed registration. -> the account {xuid, gamertag}.
    /// A failure with `uncertain()` may still have made the account (the request went out): ask with `login` before treating it as one.
    pub fn register(
        &mut self,
        id: &Identity,
        gamertag: &str,
        invite: &str,
        progress: &mut dyn FnMut(u64),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Value, ApiError> {
        let (ch, raw) = self.challenge()?;
        let bits = ch.get("powBits").and_then(Value::as_u64).ok_or(ApiError::BadResponse)? as u32;
        let pk = id.pubkey();
        let counter = solve_pow(&raw, &pk, bits, progress, cancelled).ok_or(ApiError::Cancelled)?;
        let realm = self.realm.clone().unwrap_or_default();
        let sig = id.sign(&realm, "register", &raw, &[&pk, gamertag.as_bytes()]);
        let mut body = json!({"challenge": ch["challenge"], "pubkey": id.pubkey_b64(), "gamertag": gamertag, "pow": counter, "sig": b64u(&sig)});
        if !invite.is_empty() {
            body["invite"] = json!(invite);
        }
        let r = self.json("POST", "/v1/auth/register", Some(&body), None)?;
        r.get("account").cloned().ok_or(ApiError::BadResponse)
    }

    /// -> {token, account, lsp, game, idleSeconds}. `Refused` with code `unknown_account` (404) when this key has no account here.
    /// `client` is what the server compares with minLauncher: `launcher/<version> <os>`.
    pub fn login(&mut self, id: &Identity, client: &str) -> Result<Value, ApiError> {
        let (ch, raw) = self.challenge()?;
        let realm = self.realm.clone().unwrap_or_default();
        let sig = id.sign(&realm, "login", &raw, &[&id.pubkey()]);
        let body = json!({"challenge": ch["challenge"], "pubkey": id.pubkey_b64(), "sig": b64u(&sig), "client": client});
        self.json("POST", "/v1/auth/login", Some(&body), None)
    }

    /// A crash report (crashreport.rs). No sign-in: the game has usually ended it. -> {"id": ...}
    pub fn crash_report(&self, payload: &Value) -> Result<Value, ApiError> {
        let data = serde_json::to_vec(payload).expect("json");
        let raw = self.call_timeout(
            "POST",
            "/v1/crash-reports",
            Some((&data, "application/json")),
            None,
            JSON_LIMIT,
            Duration::from_secs(120),
        )?;
        serde_json::from_slice(&raw).map_err(|_| ApiError::BadResponse)
    }

    // ---- signed in
    pub fn me(&self, token: &str) -> Result<Value, ApiError> {
        self.json("GET", "/v1/me", None, Some(token))
    }

    /// `/v1/community<path>`: friends, clubs, lobbies, invites, chat, profiles.
    pub fn community(&self, token: &str, path: &str, method: &str, body: Option<&Value>) -> Result<Value, ApiError> {
        self.json(method, &format!("/v1/community{path}"), body, Some(token))
    }

    /// A signed-in JSON call on any path of this server (the FH3MP server's `/fh3mp/v1/...`).
    pub fn signed(&self, token: &str, method: &str, path: &str, body: Option<&Value>) -> Result<Value, ApiError> {
        self.json(method, path, body, Some(token))
    }

    pub fn rename(&self, token: &str, gamertag: &str) -> Result<Value, ApiError> {
        self.json("PATCH", "/v1/me", Some(&json!({"gamertag": gamertag})), Some(token))
    }

    pub fn upload_gamerpic(&self, token: &str, png: &[u8]) -> Result<Vec<u8>, ApiError> {
        self.call("PUT", "/v1/me/gamerpic", Some((png, "image/png")), Some(token), JSON_LIMIT)
    }

    /// The stock cars the others see for this player's custom cars (`<custom>:<candidate>/...,...`).
    pub fn put_standins(&self, token: &str, standins: &str) -> Result<Value, ApiError> {
        self.json("PUT", "/v1/me/standins", Some(&json!({"standins": standins})), Some(token))
    }

    /// The account's avatar (FH2MP's avatar API, testdata/avatar_api.json): its 1000-byte manifest, the editor's colour lines and the body
    /// picture (PNG, 64 to 1024 pixels each way). -> the avatar's new version (the cards' avatarVersion).
    pub fn put_avatar(&self, token: &str, manifest: &[u8], colours: &str, body_png: &[u8]) -> Result<f64, ApiError> {
        let v = self.json("PUT", "/v1/me/avatar", Some(&avatar_request(manifest, colours, body_png)), Some(token))?;
        v["version"].as_f64().ok_or(ApiError::BadResponse)
    }

    pub fn clear_avatar(&self, token: &str) -> Result<Value, ApiError> {
        self.json("DELETE", "/v1/me/avatar", None, Some(token))
    }

    /// A player's avatar as the others see it; None when they have none.
    pub fn avatar(&self, xuid: u64) -> Result<Option<AvatarOf>, ApiError> {
        match self.json("GET", &format!("/v1/avatar/{xuid}"), None, None) {
            Ok(v) => AvatarOf::from_json(&v).map(Some).ok_or(ApiError::BadResponse),
            Err(ApiError::Refused { status: 404, code, .. }) if code == "no_avatar" => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// A player's body picture (`/v1/avatar/<xuid>.png`).
    pub fn avatar_png(&self, xuid: u64) -> Result<Vec<u8>, ApiError> {
        self.call("GET", &format!("/v1/avatar/{xuid}.png"), None, None, JSON_LIMIT)
    }

    /// The avatar items the account owns (rewards, granted by the server only), by id.
    pub fn avatar_items(&self, token: &str) -> Result<Vec<String>, ApiError> {
        let v = self.json("GET", "/v1/me/avatar/items", None, Some(token))?;
        let items = v["items"].as_array().ok_or(ApiError::BadResponse)?;
        Ok(items.iter().filter_map(|i| i["item"].as_str().map(str::to_string)).collect())
    }

    pub fn clear_gamerpic(&self, token: &str) -> Result<Value, ApiError> {
        self.json("DELETE", "/v1/me/gamerpic", None, Some(token))
    }

    /// -> {name, sha256, size, xzSize, path} of the car database the server plays with, or None when it sets none (`no_gamedb`, or a 404
    /// from a server before car-database sync).
    pub fn gamedb(&self, token: &str) -> Result<Option<Value>, ApiError> {
        match self.json("GET", "/v1/gamedb", None, Some(token)) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.code() == "no_gamedb" || e.status() == 404 => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// -> the same for the server's car database with an add-on's rows (`addon`: "lightbars"), or None when the server has no such copy
    /// (`no_gamedb`, or a 404 from a server before add-on copies).
    pub fn gamedb_addon(&self, token: &str, addon: &str) -> Result<Option<Value>, ApiError> {
        match self.json("GET", &format!("/v1/gamedb/{addon}"), None, Some(token)) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.code() == "no_gamedb" || e.status() == 404 => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn gamedb_download(&self, token: &str, path: &str, limit: u64) -> Result<Vec<u8>, ApiError> {
        self.call_timeout("GET", path, None, Some(token), limit, Duration::from_secs(120))
    }

    /// Ends the session; a failure is ignored (the token expires on its own).
    pub fn logout(&self, token: &str) {
        let _ = self.json("POST", "/v1/auth/logout", Some(&json!({})), Some(token));
    }
}

/// A GET whose body is read as a stream (downloads), with the same connection rules as `Api::call`: IPv4, the system proxy then direct,
/// the system's roots then the bundled ones. -> the response of a 2xx status.
pub fn get_stream(url: &str, timeout: Duration) -> Result<ureq::http::Response<ureq::Body>, String> {
    let proxy = system_proxy();
    let mut bundled = USE_BUNDLED.load(Ordering::Relaxed);
    loop {
        let mut details = Vec::new();
        let mut trust = false;
        let routes: Vec<Option<&str>> = match &proxy {
            Some(p) => vec![Some(p.as_str()), None],
            None => vec![None],
        };
        for route in routes {
            let attempt = Api::agent(Timeout::Idle(timeout), bundled, route).and_then(|a| {
                a.run(
                    ureq::http::Request::builder()
                        .uri(url)
                        .header("User-Agent", format!("{USER_AGENT}/{}", crate::version()))
                        .body(())?,
                )
            });
            if attempt.is_ok() && bundled && !USE_BUNDLED.swap(true, Ordering::Relaxed) {
                // the bundled roots worked where the system's did not: later downloads (and calls) start with them, as call_status does
                tracing::info!(target: "download", url = %url, "call.bundled_roots");
            }
            match attempt {
                Ok(r) if r.status().is_success() => return Ok(r),
                Ok(r) => return Err(format!("{} answered {}", host_of(url), r.status().as_u16())),
                Err(e) => {
                    let d = describe(&e);
                    trust |= trust_error(&d);
                    tracing::warn!(target: "download", url = %url, detail = %d, proxy = route.map(host_of).unwrap_or("none"), "call.failed");
                    details.push(d);
                }
            }
        }
        if trust && !bundled {
            bundled = true;
            continue;
        }
        return Err(details.join("; then without the proxy: "));
    }
}

/// Percent-encoding for a query value or path segment (unreserved characters stay).
pub fn quote(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A short plain-words reason for a failed connection (api.py describe_error).
fn describe(e: &ureq::Error) -> String {
    let text = e.to_string();
    let lower = text.to_ascii_lowercase();
    if trust_error(&text) {
        return format!("the server's certificate was not trusted: {text}");
    }
    match e {
        ureq::Error::Timeout(_) => "timed out".into(),
        ureq::Error::HostNotFound => "name lookup failed".into(),
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused => "connection refused".into(),
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionReset => "connection reset".into(),
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::TimedOut => "timed out".into(),
        _ if lower.contains("tls") || lower.contains("handshake") => format!("the secure connection failed: {text}"),
        _ => text,
    }
}

/// A TLS failure that the bundled roots may fix (the server's certificate was not trusted), as opposed to a refused connection or a timeout.
fn trust_error(detail: &str) -> bool {
    let d = detail.to_ascii_lowercase();
    d.contains("certificate") || d.contains("unknownissuer") || d.contains("unknown issuer")
}

/// The system proxy for https: `HTTPS_PROXY` / `HTTP_PROXY` (any case), else on Windows the Internet Settings of the user (what Python's
/// urllib uses, which the FH2MP launcher followed). -> a proxy URL, or None.
pub fn system_proxy() -> Option<String> {
    for k in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"] {
        if let Ok(v) = std::env::var(k)
            && !v.trim().is_empty()
        {
            return Some(with_scheme(v.trim()));
        }
    }
    windows_proxy().map(|p| with_scheme(&p))
}

fn with_scheme(p: &str) -> String {
    if p.contains("://") { p.to_string() } else { format!("http://{p}") }
}

/// `ProxyServer` as Windows stores it: `host:port`, or `http=h:p;https=h:p;...` per protocol. -> the one for https (else http).
pub fn pick_windows_proxy(server: &str) -> Option<String> {
    let server = server.trim();
    if server.is_empty() {
        return None;
    }
    if !server.contains('=') {
        return Some(server.to_string());
    }
    let mut by = std::collections::HashMap::new();
    for part in server.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            by.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    by.remove("https").or_else(|| by.remove("http")).filter(|v| !v.is_empty())
}

#[cfg(windows)]
fn windows_proxy() -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\0"
        .encode_utf16()
        .collect();
    let enable: Vec<u16> = "ProxyEnable\0".encode_utf16().collect();
    let server: Vec<u16> = "ProxyServer\0".encode_utf16().collect();
    // SAFETY: NUL-terminated names; the output buffers are as large as the sizes passed.
    unsafe {
        let mut on: u32 = 0;
        let mut size = 4u32;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            enable.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut on as *mut u32).cast(),
            &mut size,
        ) != 0
            || on == 0
        {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            server.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        ) != 0
        {
            return None;
        }
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        pick_windows_proxy(&String::from_utf16_lossy(&buf[..n]))
    }
}

#[cfg(not(windows))]
fn windows_proxy() -> Option<String> {
    None
}

/// '' or a sentence about the computer's clock. A certificate that "has expired" is nearly always a wrong clock; the server's plain-HTTP
/// answer carries a Date header, which needs no certificate, so it is compared with the local time.
pub fn clock_hint(base: &str) -> String {
    let url = format!("http://{}/", host_of(base));
    let Ok(agent) = Api::agent(Timeout::Whole(Duration::from_secs(6)), true, None) else {
        return String::new();
    };
    let Ok(resp) = agent.run(ureq::http::Request::builder().method("HEAD").uri(&url).body(()).expect("request")) else {
        return String::new();
    };
    let Some(stamp) = resp.headers().get("date").and_then(|d| d.to_str().ok()) else {
        return String::new();
    };
    let Ok(server) = chrono::DateTime::parse_from_rfc2822(stamp) else {
        return String::new();
    };
    skew_text(chrono::Utc::now(), server.with_timezone(&chrono::Utc))
}

/// The sentence for a clock `now` against the server's `server` time; '' within 10 minutes.
pub fn skew_text(now: chrono::DateTime<chrono::Utc>, server: chrono::DateTime<chrono::Utc>) -> String {
    let skew = (now - server).num_seconds();
    if skew.abs() < 600 {
        return String::new();
    }
    let mins = skew.abs() / 60;
    let span = if mins >= 2880 {
        format!("{} days", mins / 1440)
    } else if mins >= 120 {
        format!("{} hours", mins / 60)
    } else {
        format!("{mins} minutes")
    };
    format!(
        "; your computer's clock is about {span} {} the server's (it says {} UTC, the server {} UTC): set the date and time automatically",
        if skew > 0 { "ahead of" } else { "behind" },
        now.format("%Y-%m-%d %H:%M"),
        server.format("%Y-%m-%d %H:%M")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The session token goes only to this server, in its own header when it names one; an absolute address (the website, a picture's
    /// host) never gets it, Bearer or otherwise.
    #[test]
    fn the_token_goes_only_to_this_server() {
        let bearer = ("Authorization".to_string(), "Bearer t0k".to_string());
        assert_eq!(token_header(None, true, Some("t0k")), Some(bearer));
        assert_eq!(
            token_header(Some("X-FH2MP-Token"), true, Some("t0k")),
            Some(("X-FH2MP-Token".into(), "t0k".into()))
        );
        assert_eq!(token_header(None, false, Some("t0k")), None);
        assert_eq!(token_header(Some("X-FH2MP-Token"), false, Some("t0k")), None);
        assert_eq!(token_header(None, true, None), None);
    }

    /// The avatar calls against FH2MP's contract (testdata/avatar_api.json, copied at proto/FH2MP_COMMIT): every save the contract's run
    /// makes is the body avatar_request builds from its parts, and every avatar it reads back reads.
    #[test]
    fn the_avatar_calls_are_fh2mps_contract() {
        use base64::Engine;
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/avatar_api.json");
        let doc: Value = serde_json::from_slice(&std::fs::read(p).expect("testdata/avatar_api.json")).unwrap();
        let b = base64::engine::general_purpose::STANDARD;
        let (mut saves, mut reads) = (0, 0);
        for step in doc["run"]["steps"].as_array().unwrap() {
            let (rq, rs) = (&step["request"], &step["response"]);
            if rq["method"] == "PUT" && rq["path"] == "/v1/me/avatar" && rs["status"] == 200 {
                let j = &rq["json"];
                let manifest = b.decode(j["manifest"].as_str().unwrap()).unwrap();
                let body = b.decode(j["body"].as_str().unwrap()).unwrap();
                let sent = avatar_request(&manifest, j["colours"].as_str().unwrap_or(""), &body);
                for k in ["manifest", "colours", "body"].into_iter().filter(|k| !j[*k].is_null()) {
                    assert_eq!(sent[k], j[k], "{}: {k}", step["note"]);
                }
                assert!(rs["json"]["version"].as_f64().is_some());
                saves += 1;
            }
            let path = rq["path"].as_str().unwrap_or("").split('?').next().unwrap_or("");
            let read = path.starts_with("/v1/avatar/") && !path.ends_with(".png");
            if rq["method"] == "GET" && read && rs["status"] == 200 {
                let a = AvatarOf::from_json(&rs["json"]).expect("the avatar reads");
                assert_eq!(Some(a.version), rs["json"]["version"].as_f64());
                reads += 1;
            }
        }
        assert!(saves > 0 && reads > 0, "the run saves and reads avatars");
    }

    /// The refusals the old launcher answered with their own way out (main_window.py on_play's fail) keep their name through Play; the
    /// codes are the FH2MP server's (auth.go unknown_account, lsp/launcher.go launcher_too_old).
    #[test]
    fn a_sign_in_refusal_keeps_the_name_the_dash_answers() {
        let refused = |code: &str| ApiError::Refused {
            status: 404,
            code: code.into(),
            message: "x".into(),
        };
        assert_eq!(sign_in_code(&refused("unknown_account")), "unknown_account");
        assert_eq!(sign_in_code(&refused("launcher_too_old")), "launcher_outdated");
        assert_eq!(sign_in_code(&refused("banned")), "banned");
        assert_eq!(sign_in_code(&ApiError::Unreachable { detail: "x".into() }), "unreachable");
        assert_eq!(sign_in_code(&refused("invalid_signature")), "sign_in");
    }

    #[test]
    fn plain_http_only_for_this_computer_or_when_allowed() {
        assert!(Api::new("http://127.0.0.1:5180", false).is_ok());
        assert!(Api::new("http://localhost:5180/", false).is_ok());
        assert!(Api::new("http://dev-api.forza.scuffed.af", false).is_err());
        assert!(Api::new("http://dev-api.forza.scuffed.af", true).is_ok());
        assert!(Api::new("ftp://example.org", true).is_err());
        assert!(Api::new("https://", false).is_err());
        assert_eq!(
            Api::new("https://api.forza.scuffed.af/", false).unwrap().base(),
            "https://api.forza.scuffed.af"
        );
        assert_eq!(Api::from_settings("", "dev", false).unwrap().base(), API_DEV);
    }

    #[test]
    fn error_codes_and_player_texts_as_the_python_launcher_had_them() {
        let e = ApiError::Refused {
            status: 401,
            code: "token_expired".into(),
            message: "x".into(),
        };
        assert_eq!(
            (e.code(), e.status(), friendly(&e).as_str()),
            ("token_expired", 401, "Session expired. Press Play.")
        );
        let u = ApiError::Unreachable { detail: "timed out".into() };
        assert_eq!(
            (u.code(), friendly(&u).as_str(), u.uncertain()),
            ("unreachable", "Can't reach the server. (timed out)", true)
        );
        let other = ApiError::Refused {
            status: 400,
            code: "bad_gamertag".into(),
            message: "a gamertag has 3 to 15 characters".into(),
        };
        assert_eq!(friendly(&other), "a gamertag has 3 to 15 characters");
        assert!(!other.uncertain());
    }

    #[test]
    fn windows_proxy_settings() {
        assert_eq!(pick_windows_proxy("10.0.0.1:8080").as_deref(), Some("10.0.0.1:8080"));
        assert_eq!(pick_windows_proxy("http=a:1;https=b:2;ftp=c:3").as_deref(), Some("b:2"));
        assert_eq!(pick_windows_proxy("http=a:1;socks=s:9").as_deref(), Some("a:1"));
        assert_eq!(pick_windows_proxy("socks=s:9"), None);
        assert_eq!(pick_windows_proxy(""), None);
    }

    #[test]
    fn clock_sentence() {
        let server = chrono::DateTime::parse_from_rfc2822("Sun, 15 Nov 2026 12:00:00 GMT").unwrap().to_utc();
        assert_eq!(skew_text(server + chrono::Duration::minutes(5), server), "");
        let t = skew_text(server - chrono::Duration::days(3), server);
        assert!(t.contains("about 3 days behind the server's") && t.contains("2026-11-15 12:00"), "{t}");
        assert!(skew_text(server + chrono::Duration::hours(5), server).contains("5 hours ahead"));
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("Pixel Wolf"), "Pixel%20Wolf");
        assert_eq!(quote("a/b?c"), "a%2Fb%3Fc");
    }
}

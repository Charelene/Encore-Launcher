//! The FH2MP service's HTTP API (`/v1/...`), called as the Python launcher calls it (launcher/fh2mp_launcher/api.py): JSON in and out, the
//! run id in `X-FH2MP-Run`, the session token as `Authorization: Bearer`, refusals as `{"error": <code>, "message": <text>}`. Connections are
//! IPv4 only. The system's certificate store is tried first; when it does not trust the server (an AppImage's OpenSSL without the distro's
//! store, a security suite's broken root), the bundled roots are tried, and kept for every later call when they worked.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ureq::config::IpFamily;
use ureq::tls::{RootCerts, TlsConfig};

/// The public server and the test stack (different database, different accounts).
pub const API_STABLE: &str = "https://api.forza.scuffed.af";
pub const API_DEV: &str = "https://dev-api.forza.scuffed.af";
/// What the server's logs have always seen from the launcher.
pub const USER_AGENT: &str = "FH2MP-Launcher";
/// A call slower than this is logged.
const SLOW_CALL: Duration = Duration::from_secs(5);

static USE_BUNDLED: AtomicBool = AtomicBool::new(false);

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
}

impl ApiError {
    /// The server's error name; `unreachable` and `bad_response` for the other two, as api.py named them.
    pub fn code(&self) -> &str {
        match self {
            ApiError::Refused { code, .. } => code,
            ApiError::Unreachable { .. } => "unreachable",
            ApiError::BadResponse => "bad_response",
        }
    }

    pub fn status(&self) -> u16 {
        if let ApiError::Refused { status, .. } = self { *status } else { 0 }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Refused { status, code, message } if message.is_empty() => write!(f, "server answered {status} ({code})"),
            ApiError::Refused { message, .. } => f.write_str(message),
            ApiError::Unreachable { detail } => write!(f, "cannot reach the server ({detail})"),
            ApiError::BadResponse => f.write_str("the server sent something unexpected"),
        }
    }
}

impl std::error::Error for ApiError {}

/// One server.
#[derive(Clone, Debug)]
pub struct Api {
    base: String,
    timeout: Duration,
    run: String,
}

fn is_local(host: &str) -> bool {
    host == "localhost" || host == "::1" || host == "[::1]" || host.starts_with("127.")
}

impl Api {
    /// `base` is the server's address (`https://...`). Plain `http` is only accepted for this computer or with `allow_insecure` (testing):
    /// the sign-in would travel in the clear.
    pub fn new(base: &str, allow_insecure: bool) -> Result<Api, String> {
        let base = base.trim_end_matches('/').to_string();
        let (scheme, rest) = base.split_once("://").ok_or_else(|| format!("not a server address: {base:?}"))?;
        let host = rest.split(['/', '?']).next().unwrap_or("");
        let host = host
            .rsplit_once(':')
            .filter(|(h, p)| !h.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
            .map_or(host, |(h, _)| h);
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
        })
    }

    /// The channel's own server: `dev` is the test stack.
    pub fn for_channel(dev: bool) -> Api {
        Api::new(if dev { API_DEV } else { API_STABLE }, false).expect("built-in server addresses are valid")
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The run id that ties this game start's log lines together on both sides (logs.rs).
    pub fn with_run(mut self, run: impl Into<String>) -> Self {
        self.run = run.into();
        self
    }

    fn agent(&self, bundled: bool, timeout: Duration) -> ureq::Agent {
        let roots = if bundled { RootCerts::WebPki } else { RootCerts::PlatformVerifier };
        ureq::Agent::config_builder()
            .ip_family(IpFamily::Ipv4Only)
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .tls_config(TlsConfig::builder().root_certs(roots).build())
            .build()
            .into()
    }

    /// One call. `path` is `/v1/...` on this server, or an absolute `https://` address (the website, a picture), which gets no run id.
    /// -> the body, at most `limit` bytes.
    pub fn call(&self, method: &str, path: &str, body: Option<(&[u8], &str)>, token: Option<&str>, limit: u64) -> Result<Vec<u8>, ApiError> {
        let ours = !path.starts_with("https://");
        let url = if ours { format!("{}{path}", self.base) } else { path.to_string() };
        let where_ = path.split('?').next().unwrap_or(path).to_string();
        let t0 = Instant::now();
        let mut bundled = USE_BUNDLED.load(Ordering::Relaxed);
        loop {
            match self.once(method, &url, ours, body, token, limit, bundled) {
                Ok((status, payload)) => {
                    let took = t0.elapsed();
                    if took >= SLOW_CALL {
                        tracing::warn!(target: "api", method, path = %where_, elapsed_ms = took.as_millis() as u64, "api.slow");
                    }
                    if bundled && !USE_BUNDLED.swap(true, Ordering::Relaxed) {
                        tracing::warn!(target: "api", method, path = %where_, how = "bundled root certificates",
                            effect = "the system certificate store is not used from now on", "api.recovered");
                    }
                    if (200..300).contains(&status) {
                        tracing::trace!(target: "api", method, path = %where_, bytes = payload.len(), elapsed_ms = took.as_millis() as u64, "api.ok");
                        return Ok(payload);
                    }
                    let (code, message) = match serde_json::from_slice::<serde_json::Value>(&payload) {
                        Ok(v) => (
                            v.get("error").and_then(|e| e.as_str()).unwrap_or("http_error").to_string(),
                            v.get("message").and_then(|m| m.as_str()).unwrap_or("").to_string(),
                        ),
                        Err(_) => ("http_error".to_string(), format!("server answered {status}")),
                    };
                    if status == 404 {
                        tracing::info!(target: "api", method, path = %where_, status, error = %code, "api.http_error");
                    } else {
                        tracing::warn!(target: "api", method, path = %where_, status, error = %code, "api.http_error");
                    }
                    return Err(ApiError::Refused { status, code, message });
                }
                Err(e) => {
                    let detail = e.to_string();
                    tracing::warn!(target: "api", method, path = %where_, error = %detail, bundled_roots = bundled, "call.failed");
                    if !bundled && trust_error(&detail) {
                        bundled = true; // the system store may be the problem: once more with the bundled roots
                        continue;
                    }
                    return Err(ApiError::Unreachable { detail });
                }
            }
        }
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
        bundled: bool,
    ) -> Result<(u16, Vec<u8>), ureq::Error> {
        let mut req = ureq::http::Request::builder()
            .method(method)
            .uri(url)
            .header("User-Agent", format!("{USER_AGENT}/{}", crate::version()));
        if ours && !self.run.is_empty() {
            req = req.header("X-FH2MP-Run", &self.run);
        }
        if let Some(t) = token {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        let agent = self.agent(bundled, self.timeout);
        let resp = match body {
            Some((data, ctype)) => agent.run(req.header("Content-Type", ctype).body(data.to_vec())?)?,
            None => agent.run(req.body(())?)?,
        };
        let status = resp.status().as_u16();
        let payload = resp.into_body().with_config().limit(limit).read_to_vec()?;
        Ok((status, payload))
    }

    /// GET of a JSON document on this server.
    pub fn get_json(&self, path: &str) -> Result<serde_json::Value, ApiError> {
        let raw = self.call("GET", path, None, None, 4_000_000)?;
        serde_json::from_slice(if raw.is_empty() { b"{}" } else { &raw }).map_err(|_| ApiError::BadResponse)
    }

    /// `/v1/status`.
    pub fn status(&self) -> Result<serde_json::Value, ApiError> {
        self.get_json("/v1/status")
    }

    /// `/v1/launcher/config`: env, motd, links, minLauncher, minShim, the game server's address, maintenance.
    pub fn config(&self) -> Result<serde_json::Value, ApiError> {
        self.get_json("/v1/launcher/config")
    }
}

/// A TLS failure that the bundled roots may fix (the server's certificate was not trusted), as opposed to a refused connection or a timeout.
fn trust_error(detail: &str) -> bool {
    let d = detail.to_ascii_lowercase();
    d.contains("certificate") || d.contains("unknownissuer") || d.contains("unknown issuer")
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn error_codes_as_the_python_launcher_named_them() {
        let e = ApiError::Refused {
            status: 401,
            code: "token_expired".into(),
            message: "Session expired.".into(),
        };
        assert_eq!(
            (e.code(), e.status(), e.to_string()),
            ("token_expired", 401, "Session expired.".to_string())
        );
        assert_eq!(ApiError::Unreachable { detail: "timed out".into() }.code(), "unreachable");
        assert_eq!(ApiError::BadResponse.code(), "bad_response");
    }
}

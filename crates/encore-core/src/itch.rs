//! Downloading Azimuth from itch.io through itch.io's own downloader, butler (launcher/fh2mp_launcher/itch.py): its daemon over stdio
//! (JSON-RPC), the player's sign-in in the browser with PKCE and a loopback callback. The player's itch.io credentials stay in butler's
//! own database in `<config>/itch`; nothing of them is logged (the callback carries the authorization code, butler's replies signed URLs).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::download::{self, Entry, sha256_bytes, sha256_file};
use crate::paths::atomic_write;

pub const VERSION: &str = "15.32.0";
/// Azimuth's page on itch.io (almost-there-games.itch.io/azimuth).
pub const GAME_ID: u64 = 5100516;
pub const CLIENT_ID: &str = "02819c7d7be9395c90106e73a9ce878a";
/// butler's release zips: (size, SHA-256).
pub const PIN_LINUX: (u64, &str) = (10599491, "5db7b053fc9b578b86ffaf3520a12b952eb95c9225171cc5720dfbc9fe4574b3");
pub const PIN_WINDOWS: (u64, &str) = (10682772, "3b5b0ecbdc881fb5394a9094bce13dfcfc602e9c586224b44adc9f859eaf1222");
const CALLBACK_PORT: u16 = 34567;
const BUTLER_FILES: [&str; 6] = ["butler", "butler.exe", "7z.so", "libc7zip.so", "7z.dll", "c7zip.dll"];

#[derive(Debug, Clone, PartialEq)]
pub struct ItchError(pub String);

impl std::fmt::Display for ItchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ItchError {}

fn fail(s: impl Into<String>) -> ItchError {
    ItchError(s.into())
}

/// The OAuth client: `FH2MP_ITCH_CLIENT_ID` for tests, else the launcher's.
pub fn client_id() -> String {
    std::env::var("FH2MP_ITCH_CLIENT_ID")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| CLIENT_ID.into())
}

fn token(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("the system's random source");
    URL_SAFE_NO_PAD.encode(b)
}

/// application/x-www-form-urlencoded, as Python's urlencode writes it.
pub fn form_encode(pairs: &[(&str, &str)]) -> String {
    let enc = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => (b as char).to_string(),
                b' ' => "+".into(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

fn form_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() => {
                let hex = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
                out.push(hex(b[i + 1]) << 4 | hex(b[i + 2]));
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// {name: [values]} of a query string (at most 20 fields, as the Python launcher).
pub fn parse_query(q: &str) -> Option<BTreeMap<String, Vec<String>>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (n, part) in q.split('&').filter(|p| !p.is_empty()).enumerate() {
        if n >= 20 {
            return None;
        }
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        out.entry(form_decode(k)).or_default().push(form_decode(v));
    }
    Some(out)
}

/// What one request to the loopback callback says.
#[derive(Debug, PartialEq)]
pub enum Callback {
    Code(String),
    Denied,
    Invalid,
}

/// Judges one callback request: the path, a Host naming this listener, exactly one state equal to ours, then exactly one code or one error.
pub fn judge(request_target: &str, host: Option<&str>, port: u16, state: &str) -> Callback {
    if request_target.len() > 8192 {
        return Callback::Invalid;
    }
    let (path, query) = request_target.split_once('?').unwrap_or((request_target, ""));
    let Some(q) = parse_query(query) else { return Callback::Invalid };
    let empty = vec![];
    let got_state = q.get("state").unwrap_or(&empty);
    let valid = path == "/callback"
        && host == Some(format!("127.0.0.1:{port}").as_str())
        && got_state.len() == 1
        && constant_eq(got_state[0].as_bytes(), state.as_bytes());
    let (code, error) = (q.get("code").unwrap_or(&empty), q.get("error").unwrap_or(&empty));
    if valid && code.len() == 1 && !code[0].is_empty() && error.is_empty() {
        Callback::Code(code[0].clone())
    } else if valid && error.len() == 1 && !error[0].is_empty() && code.is_empty() {
        Callback::Denied
    } else {
        Callback::Invalid
    }
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A loopback listener that takes the port alone (on Windows a second listener could otherwise claim the same callback).
fn listen(port: u16) -> std::io::Result<TcpListener> {
    let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, Some(socket2::Protocol::TCP))?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::{SO_EXCLUSIVEADDRUSE, SOL_SOCKET, setsockopt};
        let on: i32 = 1;
        // SAFETY: a valid socket, a 4-byte option.
        if unsafe { setsockopt(s.as_raw_socket() as usize, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (&on as *const i32).cast(), 4) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    #[cfg(not(windows))]
    s.set_reuse_address(true)?;
    s.bind(&SocketAddr::from(([127, 0, 0, 1], port)).into())?;
    s.listen(8)?;
    Ok(s.into())
}

/// One short-lived loopback callback, with a fresh PKCE verifier and state for every attempt.
pub struct BrowserLogin {
    listener: TcpListener,
    pub verifier: String,
    state: String,
    pub redirect_uri: String,
    /// The page the player signs in on.
    pub url: String,
}

impl BrowserLogin {
    pub fn new(client: &str) -> Result<BrowserLogin, ItchError> {
        let listener = listen(CALLBACK_PORT)
            .or_else(|_| listen(0))
            .map_err(|e| fail(format!("no loopback port for the itch.io sign-in: {e}")))?;
        listener.set_nonblocking(true).map_err(|e| fail(e.to_string()))?;
        let port = listener.local_addr().map_err(|e| fail(e.to_string()))?.port();
        let verifier = token(64);
        let state = token(32);
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let url = format!(
            "https://itch.io/user/oauth?{}",
            form_encode(&[
                ("client_id", client),
                ("redirect_uri", &redirect_uri),
                ("response_type", "code"),
                ("scope", "profile:me profile:owned game:view:uploads"),
                ("state", &state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
            ])
        );
        Ok(BrowserLogin {
            listener,
            verifier,
            state,
            redirect_uri,
            url,
        })
    }

    pub fn port(&self) -> u16 {
        self.listener.local_addr().map(|a| a.port()).unwrap_or(0)
    }

    /// Waits for the browser's callback. -> the authorization code.
    pub fn wait(&self, cancelled: &dyn Fn() -> bool, timeout: Duration) -> Result<String, ItchError> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancelled() {
                return Err(fail("Sign-in cancelled."));
            }
            if Instant::now() >= deadline {
                return Err(fail("itch.io sign-in timed out. Select Login with itch.io to try again."));
            }
            match self.listener.accept() {
                Ok((conn, _)) => match self.answer(conn) {
                    Callback::Code(c) => return Ok(c),
                    Callback::Denied => return Err(fail("itch.io sign-in was declined. You can try again or use the manual ZIP option.")),
                    Callback::Invalid => {}
                },
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(200)),
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    }

    fn answer(&self, conn: TcpStream) -> Callback {
        let _ = conn.set_nonblocking(false);
        let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = conn.set_write_timeout(Some(Duration::from_secs(2)));
        let mut reader = BufReader::new(conn.take(16 * 1024));
        let mut first = String::new();
        if reader.read_line(&mut first).is_err() {
            return Callback::Invalid;
        }
        let mut host = None;
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) if line.trim().is_empty() => break,
                Ok(_) => {
                    if let Some((k, v)) = line.split_once(':')
                        && k.eq_ignore_ascii_case("host")
                    {
                        host = Some(v.trim().to_string());
                    }
                }
            }
        }
        let mut parts = first.split_whitespace();
        let verdict = match (parts.next(), parts.next()) {
            (Some("GET"), Some(target)) => judge(target, host.as_deref(), self.port(), &self.state),
            _ => Callback::Invalid,
        };
        let valid = verdict != Callback::Invalid;
        let body = if valid {
            "You can return to Encore."
        } else {
            "Invalid sign-in callback. Return to the itch.io sign-in page."
        };
        let head = format!(
            "HTTP/1.0 {}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\n\r\n",
            if valid { "200 OK" } else { "400 Bad Request" },
            body.len()
        );
        let mut conn = reader.into_inner().into_inner();
        let _ = conn.write_all(head.as_bytes()).and_then(|_| conn.write_all(body.as_bytes()));
        verdict
    }
}

/// butler for this system, downloaded once into `<cache>/butler/<version>` and checked. -> its path.
pub fn binary(cache: &Path, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<PathBuf, ItchError> {
    let (system, (size, sha)) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => ("windows", PIN_WINDOWS),
        ("linux", "x86_64") => ("linux", PIN_LINUX),
        _ => return Err(fail("Automatic itch downloads require Windows or Linux x64. Use the manual ZIP option.")),
    };
    let name = format!("butler-{system}-amd64.zip");
    let e = Entry {
        name: name.clone(),
        sha256: sha.into(),
        size,
    };
    let zip = download::fetch(
        &format!("https://github.com/itchio/butler/releases/download/v{VERSION}/{name}"),
        &e,
        &cache.join("butler"),
        progress,
        cancelled,
    )
    .map_err(|e| fail(e.to_string()))?;
    let folder = cache.join("butler").join(VERSION);
    std::fs::create_dir_all(&folder).map_err(|e| fail(e.to_string()))?;
    let mut z = zip::ZipArchive::new(std::fs::File::open(&zip).map_err(|e| fail(e.to_string()))?).map_err(|e| fail(e.to_string()))?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| fail(e.to_string()))?;
        if f.is_dir() {
            continue;
        }
        let full = f.name().map_err(|e| fail(e.to_string()))?.to_string();
        let leaf = full.rsplit('/').next().unwrap_or("").to_string();
        if !BUTLER_FILES.contains(&leaf.as_str()) {
            return Err(fail("Unexpected file in the butler package."));
        }
        let mut data = Vec::new();
        f.read_to_end(&mut data).map_err(|e| fail(e.to_string()))?;
        let target = folder.join(&leaf);
        if sha256_file(&target).ok() != Some(sha256_bytes(&data)) {
            atomic_write(&target, &data, 0o700, false).map_err(|e| fail(e.to_string()))?;
        }
    }
    Ok(folder.join(if system == "windows" { "butler.exe" } else { "butler" }))
}

/// butler's daemon on stdio.
pub struct Butler {
    process: Child,
    stdin: ChildStdin,
    messages: Receiver<Option<Value>>,
    request_id: u64,
}

impl Butler {
    /// Starts the daemon with its database in `<config>/itch`.
    pub fn start(config: &Path, cache: &Path, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Butler, ItchError> {
        let folder = config.join("itch");
        std::fs::create_dir_all(&folder).map_err(|e| fail(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
        }
        let exe = binary(cache, progress, cancelled)?;
        let mut cmd = Command::new(exe);
        cmd.args(["--json", "--dbpath"])
            .arg(folder.join("butler.db"))
            .args(["daemon", "--transport", "stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env_clear()
            .envs(crate::launch::host_env());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut process = cmd.spawn().map_err(|e| fail(format!("itch downloader could not start: {e}")))?;
        let stdin = process.stdin.take().expect("piped");
        let stdout = process.stdout.take().expect("piped");
        let (tx, messages) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && tx.send(Some(v)).is_err()
                {
                    return;
                }
            }
            let _ = tx.send(None);
        });
        Ok(Butler {
            process,
            stdin,
            messages,
            request_id: 0,
        })
    }

    fn send(&mut self, v: &Value) -> Result<(), ItchError> {
        let mut line = serde_json::to_vec(v).expect("json");
        line.push(b'\n');
        self.stdin
            .write_all(&line)
            .and_then(|_| self.stdin.flush())
            .map_err(|_| fail("itch downloader closed unexpectedly. Retry or use the manual ZIP option."))
    }

    /// One JSON-RPC call; butler's own requests are refused, its Progress notifications go to `progress`.
    pub fn call(
        &mut self,
        method: &str,
        params: Value,
        progress: &mut dyn FnMut(u64, u64),
        cancelled: &dyn Fn() -> bool,
        timeout: Duration,
    ) -> Result<Value, ItchError> {
        self.request_id += 1;
        let id = self.request_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if cancelled() {
                self.close();
                return Err(fail("Setup cancelled."));
            }
            let msg = match self.messages.recv_timeout(Duration::from_millis(200)) {
                Ok(Some(m)) => m,
                Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                    return Err(fail("itch downloader closed unexpectedly. Retry or use the manual ZIP option."));
                }
                Err(RecvTimeoutError::Timeout) => continue,
            };
            if msg["id"].as_u64() == Some(id) && (msg.get("result").is_some() || msg.get("error").is_some()) {
                if !msg["error"].is_null() {
                    // butler's replies are never logged: they may hold credentials or signed URLs
                    return Err(fail(format!("itch.io could not complete {method}. Retry or use the manual ZIP option.")));
                }
                return Ok(if msg["result"].is_null() { json!({}) } else { msg["result"].clone() });
            }
            let name = msg["method"].as_str().unwrap_or("");
            if name == "Progress" {
                progress((msg["params"]["progress"].as_f64().unwrap_or(0.0) * 100.0) as u64, 100);
            }
            if msg.get("id").is_some() && !name.is_empty() {
                self.send(&json!({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "Unsupported request"}}))?;
            }
        }
        self.close();
        Err(fail("itch.io timed out. Retry or use the manual ZIP option."))
    }

    fn quick(&mut self, method: &str, params: Value, cancelled: &dyn Fn() -> bool) -> Result<Value, ItchError> {
        self.call(method, params, &mut |_, _| {}, cancelled, Duration::from_secs(900))
    }

    /// The saved itch.io profile, else a browser sign-in: `open(url)` shows the player the sign-in page. -> the profile.
    pub fn login(&mut self, open: &mut dyn FnMut(&str), cancelled: &dyn Fn() -> bool) -> Result<Value, ItchError> {
        let profiles = self.quick("Profile.List", json!({}), cancelled)?;
        if let Some(p) = profiles["profiles"].as_array().and_then(|a| a.first()) {
            let id = p["id"].clone();
            return Ok(self.quick("Profile.UseSavedLogin", json!({"profileId": id}), cancelled)?["profile"].clone());
        }
        let client = client_id();
        let login = BrowserLogin::new(&client)?;
        open(&login.url);
        let code = login.wait(cancelled, Duration::from_secs(300))?;
        let r = self.quick(
            "Profile.LoginWithOAuthCode",
            json!({"code": code, "codeVerifier": login.verifier, "redirectUri": login.redirect_uri, "clientId": client}),
            cancelled,
        )?;
        Ok(r["profile"].clone())
    }

    /// Downloads the official Azimuth Windows ZIP into `destination` and packs what butler unpacked into `destination/azimuth.zip`, for the
    /// same checks and install as a ZIP the player picked. -> that zip.
    pub fn download(
        &mut self,
        profile: &Value,
        destination: &Path,
        progress: &mut dyn FnMut(u64, u64),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<PathBuf, ItchError> {
        // the scoped token can list and download uploads but not read the game's metadata: the target is fixed
        let game = json!({"id": GAME_ID, "title": "Azimuth", "url": "https://almost-there-games.itch.io/azimuth", "type": "default"});
        let uploads = self.quick("Fetch.GameUploads", json!({"gameId": GAME_ID, "fresh": true}), cancelled)?;
        let ours: Vec<&Value> = uploads["uploads"]
            .as_array()
            .map(|a| a.iter().filter(|u| u["filename"] == "azimuth-windows.zip").collect())
            .unwrap_or_default();
        if ours.len() != 1 {
            return Err(fail(
                "The official Azimuth Windows ZIP was not found on itch.io. Use the manual download option.",
            ));
        }
        let staging = destination.join("staging");
        let target = destination.join("azimuth");
        let item = self.quick(
            "Install.Queue",
            json!({"game": game, "upload": ours[0], "profileId": profile["id"], "noCave": true, "installFolder": target, "stagingFolder": staging, "ignoreInstallers": true}),
            cancelled,
        )?;
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).expect("the system's random source");
        self.call(
            "Install.Perform",
            json!({"id": download::hex(&id), "stagingFolder": item["stagingFolder"]}),
            progress,
            cancelled,
            Duration::from_secs(900),
        )?;
        let archive = destination.join("azimuth.zip");
        pack(&target, &archive)?;
        Ok(archive)
    }

    pub fn close(&mut self) {
        if matches!(self.process.try_wait(), Ok(None)) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

impl Drop for Butler {
    fn drop(&mut self) {
        self.close();
    }
}

/// Packs a folder into a zip (deflate); symbolic links are refused, butler's `.itch` folder at the top is left out.
pub fn pack(folder: &Path, archive: &Path) -> Result<(), ItchError> {
    let file = std::fs::File::create(archive).map_err(|e| fail(e.to_string()))?;
    let mut z = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&dir).map_err(|e| fail(e.to_string()))?.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let ft = std::fs::symlink_metadata(&p).map_err(|e| fail(e.to_string()))?.file_type();
            if ft.is_symlink() {
                return Err(fail("Unexpected symbolic link in the Azimuth download."));
            }
            if ft.is_dir() {
                if !(dir == folder && e.file_name() == ".itch") {
                    stack.push(p);
                }
                continue;
            }
            let rel = p.strip_prefix(folder).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            z.start_file(rel, opts).map_err(|e| fail(e.to_string()))?;
            let data = std::fs::read(&p).map_err(|e| fail(e.to_string()))?;
            z.write_all(&data).map_err(|e| fail(e.to_string()))?;
        }
    }
    z.finish().map_err(|e| fail(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_callback_takes_only_our_state_on_our_host() {
        let ok = judge("/callback?code=abc&state=S1", Some("127.0.0.1:34567"), 34567, "S1");
        assert_eq!(ok, Callback::Code("abc".into()));
        assert_eq!(
            judge("/callback?error=access_denied&state=S1", Some("127.0.0.1:34567"), 34567, "S1"),
            Callback::Denied
        );
        for (t, h) in [
            ("/callback?code=abc&state=S2", "127.0.0.1:34567"),
            ("/callback?code=abc&state=S1&state=S1", "127.0.0.1:34567"),
            ("/callback?code=abc&state=S1", "localhost:34567"),
            ("/other?code=abc&state=S1", "127.0.0.1:34567"),
            ("/callback?code=abc&error=x&state=S1", "127.0.0.1:34567"),
            ("/callback?code=&state=S1", "127.0.0.1:34567"),
        ] {
            assert_eq!(judge(t, Some(h), 34567, "S1"), Callback::Invalid, "{t} {h}");
        }
        let many = format!("/callback?{}", (0..21).map(|i| format!("k{i}=v")).collect::<Vec<_>>().join("&"));
        assert_eq!(judge(&many, Some("127.0.0.1:34567"), 34567, "S1"), Callback::Invalid);
    }

    #[test]
    fn query_strings_decode_like_python() {
        let q = parse_query("a=b+c&d=%2F%3d&e").unwrap();
        assert_eq!(q["a"], vec!["b c"]);
        assert_eq!(q["d"], vec!["/="]);
        assert_eq!(q["e"], vec![""]);
        assert_eq!(
            form_encode(&[("scope", "profile:me game:view"), ("r", "http://127.0.0.1:1/cb")]),
            "scope=profile%3Ame+game%3Aview&r=http%3A%2F%2F127.0.0.1%3A1%2Fcb"
        );
    }

    #[test]
    fn a_real_browser_callback_on_loopback() {
        let login = BrowserLogin::new("client").unwrap();
        assert!(
            login
                .url
                .starts_with("https://itch.io/user/oauth?client_id=client&redirect_uri=http%3A%2F%2F127.0.0.1%3A")
        );
        assert!(login.url.contains("code_challenge_method=S256"));
        let state = login.state.clone();
        let port = login.port();
        let t = std::thread::spawn(move || {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "GET /callback?code=xyz&state={state} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
            let mut r = String::new();
            s.read_to_string(&mut r).unwrap();
            r
        });
        assert_eq!(login.wait(&|| false, Duration::from_secs(10)).unwrap(), "xyz");
        assert!(t.join().unwrap().starts_with("HTTP/1.0 200"));
    }

    #[test]
    fn packing_leaves_out_itch_metadata() {
        let d = std::env::temp_dir().join(format!("encore-itch-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src/.itch")).unwrap();
        std::fs::create_dir_all(d.join("src/data/bin")).unwrap();
        std::fs::write(d.join("src/azimuth.exe"), b"exe").unwrap();
        std::fs::write(d.join("src/data/bin/a.dll"), b"dll").unwrap();
        std::fs::write(d.join("src/.itch/receipt"), b"r").unwrap();
        pack(&d.join("src"), &d.join("a.zip")).unwrap();
        let z = zip::ZipArchive::new(std::fs::File::open(d.join("a.zip")).unwrap()).unwrap();
        let mut names: Vec<String> = z.file_names().map(|n| n.unwrap().to_string()).collect();
        names.sort();
        assert_eq!(names, ["azimuth.exe", "data/bin/a.dll"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}

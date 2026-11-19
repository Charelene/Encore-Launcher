//! `<cache>/launcher.log`: what the launcher did and why, for a player to send and for the crash report. The same line shape as the FH2MP
//! launcher's (launcher/fh2mp_launcher/logs.py) and the server's, so one `grep` reads all of them:
//!
//! `2026-11-01T23:45:01.123-0500 WARN play play.blocked run=ab12cd34 code=no_shim elapsed_ms=12`
//!
//! time, level, subsystem, a stable event name, then key=value fields. Every line goes through `tracing`: the subsystem is the event's
//! `target`, the event name its message. ERROR an operation failed unexpectedly; WARN degraded or refused; INFO lifecycle and state; DEBUG
//! detail, off by default; TRACE every API call. `FH2MP_LOG_LEVEL=DEBUG` raises everything, `FH2MP_LOG_SUB="api=DEBUG,chat=TRACE"` one
//! subsystem (the server's variable names).
//!
//! run=: every Play makes a run id (`new_run`). It goes to the server on API calls (`X-FH2MP-Run`) and to the shim in the session file, so
//! `grep <run>` over launcher.log, fh2mp.log and the server's logs follows one game start.
//!
//! Nothing here fails the launcher. Tokens, keys and the home folder never reach the file: `scrub` runs on every line.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use regex::Regex;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::prelude::*;

/// Then the file becomes launcher.log.1.
pub const MAX_BYTES: u64 = 200_000;

static RUN: Mutex<String> = Mutex::new(String::new());
static FILE: OnceLock<PathBuf> = OnceLock::new();
static WRITE: Mutex<()> = Mutex::new(());
static EVERY: OnceLock<Mutex<HashMap<String, (Instant, u64)>>> = OnceLock::new();

fn random_run() -> String {
    let mut b = [0u8; 4];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The current run id (this launcher process's until the first Play).
pub fn run() -> String {
    let mut r = RUN.lock().unwrap_or_else(|e| e.into_inner());
    if r.is_empty() {
        *r = random_run();
    }
    r.clone()
}

/// A new id for a game start. -> the id.
pub fn new_run() -> String {
    let id = random_run();
    *RUN.lock().unwrap_or_else(|e| e.into_inner()) = id.clone();
    id
}

fn secrets() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(fh2\.[A-Za-z0-9_\-]{8,}|Bearer\s+\S+|X-FH2MP-Token\S*\s*[:=]\s*\S+|(?:token|secret|password|private[_ ]?key|seed)\s*[=:]\s*\S+)",
        )
        .expect("valid pattern")
    })
}

/// Tokens and keys out, the home folder as `~`.
pub fn scrub(text: &str) -> String {
    let mut out = secrets().replace_all(text, "<redacted>").into_owned();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = home.to_string_lossy().into_owned();
        if home.len() > 3 {
            out = out
                .replace(&home, "~")
                .replace(&home.replace('\\', "/"), "~")
                .replace(&home.replace('/', "\\"), "~");
        }
    }
    out
}

/// `k=v`, quoted as Python's repr quotes (`'two words'`) when the value is empty or has spaces or quotes.
pub fn kv_value(v: &str) -> String {
    if v.is_empty() || v.chars().any(|c| matches!(c, ' ' | '\t' | '\n' | '\'' | '"')) {
        format!("'{}'", v.replace('\\', "\\\\").replace('\'', "\\'").replace('\n', "\\n"))
    } else {
        v.to_string()
    }
}

/// A repeating condition (a poll failing): `Some(lines it stood in for)` at most once per `interval` per key, `None` in between.
pub fn every(interval: Duration, key: &str) -> Option<u64> {
    let map = EVERY.get_or_init(|| Mutex::new(HashMap::new()));
    let mut m = map.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if let Some((next, skipped)) = m.get_mut(key)
        && now < *next
    {
        *skipped += 1;
        return None;
    }
    if m.len() > 512 {
        m.clear();
    }
    let skipped = m.insert(key.to_string(), (now + interval, 0)).map_or(0, |(_, s)| s);
    Some(skipped)
}

const LEVELS: [(&str, Level); 5] = [
    ("TRACE", Level::TRACE),
    ("DEBUG", Level::DEBUG),
    ("INFO", Level::INFO),
    ("WARN", Level::WARN),
    ("ERROR", Level::ERROR),
];

fn parse_level(s: &str) -> Option<Level> {
    LEVELS.iter().find(|(n, _)| n.eq_ignore_ascii_case(s.trim())).map(|(_, l)| *l)
}

/// Which lines are written: `base` for every subsystem, `subs` per subsystem.
#[derive(Clone, Debug)]
pub struct Filter {
    base: Level,
    subs: HashMap<String, Level>,
}

impl Filter {
    pub fn parse(level: &str, subs: &str) -> Filter {
        let base = parse_level(level).unwrap_or(Level::INFO);
        let subs = subs
            .split(',')
            .filter_map(|item| {
                let (name, lv) = item.split_once('=')?;
                Some((name.trim().to_string(), parse_level(lv)?)).filter(|(n, _)| !n.is_empty())
            })
            .collect();
        Filter { base, subs }
    }

    pub fn from_env() -> Filter {
        Filter::parse(
            &std::env::var("FH2MP_LOG_LEVEL").unwrap_or_default(),
            &std::env::var("FH2MP_LOG_SUB").unwrap_or_default(),
        )
    }

    /// `level` is enabled for `sub` (Level orders TRACE as the most verbose).
    pub fn enabled(&self, level: &Level, sub: &str) -> bool {
        level <= self.subs.get(sub).unwrap_or(&self.base)
    }
}

/// The subsystem of a `tracing` target: ours are short names (`api`, `play`); a library's module path becomes its crate (`fh2mp_mtproto`).
fn sub_of(target: &str) -> &str {
    target.split("::").next().unwrap_or(target)
}

#[derive(Default)]
struct Fields {
    message: String,
    rest: String,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            let _ = write!(self.rest, " {}={}", field.name(), kv_value(value));
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let s = format!("{value:?}");
        if field.name() == "message" {
            self.message = s;
        } else {
            let _ = write!(self.rest, " {}={}", field.name(), kv_value(&s));
        }
    }
}

/// One line as written to the file (without the newline).
pub fn line(stamp: &str, level: &Level, target: &str, name: &str, fields: &str) -> String {
    let lv = match *level {
        Level::TRACE => "TRACE",
        Level::DEBUG => "DEBUG",
        Level::INFO => "INFO",
        Level::WARN => "WARN",
        Level::ERROR => "ERROR",
    };
    let name = if name.is_empty() { "-" } else { name };
    scrub(&format!("{stamp} {lv} {} {name} run={}{fields}", sub_of(target), run()))
}

fn write_line(text: &str) {
    let Some(path) = FILE.get() else { return };
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let mut old = path.clone().into_os_string();
        old.push(".1");
        let _ = fs::rename(path, old);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{text}");
    }
}

/// Asks the system to put launcher.log on disk now: for the few lines that must survive a frozen PC being reset.
pub fn sync() {
    if let Some(path) = FILE.get() {
        let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(f) = OpenOptions::new().append(true).open(path) {
            let _ = f.sync_all();
        }
    }
}

struct FileLayer {
    filter: Filter,
}

impl<S: Subscriber> Layer<S> for FileLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        if !self.filter.enabled(meta.level(), sub_of(meta.target())) {
            return;
        }
        let mut f = Fields::default();
        event.record(&mut f);
        let stamp = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f%z").to_string();
        write_line(&line(&stamp, meta.level(), meta.target(), &f.message, &f.rest));
    }
}

/// The lines `f` logs on this thread, as launcher.log has them (with `-` for the time), at every level. For tests.
#[cfg(test)]
pub(crate) fn lines_of(f: impl FnOnce()) -> Vec<String> {
    use std::sync::Arc;
    struct Capture(Arc<Mutex<Vec<String>>>);
    impl<S: Subscriber> Layer<S> for Capture {
        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            let meta = event.metadata();
            let mut f = Fields::default();
            event.record(&mut f);
            let l = line("-", meta.level(), meta.target(), &f.message, &f.rest);
            self.0.lock().unwrap_or_else(|e| e.into_inner()).push(l);
        }
    }
    // a second dispatcher for good: while there is only one, a callsite first reached on another test's thread takes that thread's (none)
    // for its interest, and the line is lost here
    static OTHER: OnceLock<tracing::Dispatch> = OnceLock::new();
    OTHER.get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
    let out = Arc::new(Mutex::new(Vec::new()));
    tracing::subscriber::with_default(tracing_subscriber::registry().with(Capture(out.clone())), f);
    std::mem::take(&mut *out.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Starts logging to `<cache dir>/launcher.log` (and to stderr too when `stderr`), records what is needed to read every later line, and
/// sends panics to the file. Call once, first thing.
pub fn start(dev: bool, stderr: bool) {
    let dir = crate::paths::cache_dir(dev);
    let _ = fs::create_dir_all(&dir);
    let _ = FILE.set(dir.join("launcher.log"));
    let filter = Filter::from_env();
    let console = stderr.then(|| {
        tracing_subscriber::fmt::layer()
            .with_writer(std::io::stderr)
            .with_filter(tracing_subscriber::EnvFilter::try_from_env("ENCORE_LOG").unwrap_or_else(|_| "warn".into()))
    });
    let _ = tracing_subscriber::registry()
        .with(FileLayer { filter: filter.clone() })
        .with(console)
        .try_init();
    tracing::info!(target: "launcher", version = %crate::version(), os = std::env::consts::OS, arch = std::env::consts::ARCH,
        dev = dev.then_some(true), "launcher.start");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("").to_string();
        tracing::error!(target: "launcher", error = %what, at = %at, thread = %thread, "launcher.panic");
        sync();
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_shape_as_the_python_launcher_wrote_it() {
        let l = line(
            "2026-11-01T23:45:01.123-0500",
            &Level::WARN,
            "play",
            "play.blocked",
            " code=no_shim elapsed_ms=12",
        );
        let run = run();
        assert_eq!(
            l,
            format!("2026-11-01T23:45:01.123-0500 WARN play play.blocked run={run} code=no_shim elapsed_ms=12")
        );
        assert_eq!(sub_of("fh2mp_mtproto::client"), "fh2mp_mtproto");
    }

    #[test]
    fn values_with_spaces_are_quoted_like_python_repr() {
        assert_eq!(kv_value("plain"), "plain");
        assert_eq!(kv_value(""), "''");
        assert_eq!(kv_value("two words"), "'two words'");
        assert_eq!(kv_value("it's"), r"'it\'s'");
    }

    #[test]
    fn secrets_never_reach_the_file() {
        // the values of launcher/tests/test_logs.py (line 71)
        let text = scrub("detail='token=fh2.AbCdEfGhIjKlMnOp' header='Bearer abc.def' raw=fh2.AbCdEfGhIjKlMnOp key='seed: c2VjcmV0'");
        for secret in ["AbCdEfGhIjKlMnOp", "abc.def", "c2VjcmV0"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        // a field named like replacing_session= stays readable (test_logs.py line 179)
        assert_eq!(
            scrub("replacing_session=true game_running=true"),
            "replacing_session=true game_running=true"
        );
    }

    #[test]
    fn levels_per_subsystem() {
        let f = Filter::parse("INFO", "api=TRACE, tunnel = debug ,bad=LOUD");
        assert!(f.enabled(&Level::TRACE, "api"));
        assert!(f.enabled(&Level::DEBUG, "tunnel") && !f.enabled(&Level::TRACE, "tunnel"));
        assert!(!f.enabled(&Level::DEBUG, "play") && f.enabled(&Level::INFO, "play"));
        assert!(!f.enabled(&Level::DEBUG, "bad"));
        assert!(Filter::parse("debug", "").enabled(&Level::DEBUG, "x"));
    }

    #[test]
    fn every_counts_what_it_stood_in_for() {
        let k = "test-every";
        assert_eq!(every(Duration::from_secs(60), k), Some(0));
        assert_eq!(every(Duration::from_secs(60), k), None);
        assert_eq!(every(Duration::from_secs(60), k), None);
        assert_eq!(every(Duration::ZERO, "test-every-zero"), Some(0));
        assert_eq!(every(Duration::ZERO, "test-every-zero"), Some(0));
    }
}

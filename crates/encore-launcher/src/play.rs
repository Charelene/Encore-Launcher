//! Play olet exit = watch(&mut f, &mut |d| clock.set(clock.get() + d), &mut |n| notes.push(n), &mut |_| {}, run); a thread of its own: every step of the game pack's Play (reported to the dash as it goes, cancellable until the sign-in), then
//! the game, watched until it has ended (its session file kept fresh, its end written down), then the pack's clean-up, and what to tell
//! the player about how it ended (main_window.py _tick). Also the crash report offer for whichever game crashed.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use eframe::egui;
use encore_core::crashreport::{self, Crash, Report};
use encore_core::link_wire::Discovery;
use encore_core::session::{self, GameRun};
use encore_core::steps::Steps;
use serde_json::Value;

use crate::details::Game;

/// What Play Game is doing, shared with its thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    Idle,
    Starting,
    Running,
}

/// What the Play thread tells the dash.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayMsg {
    /// A step begins (encore_core::steps).
    Step(Game, &'static str),
    /// A download of the current step: (done, total) bytes.
    Bytes(Game, u64, u64),
    /// The game started; the notes are for the player.
    Running(Game, Vec<String>),
    /// Play stopped before the game ran: the pack's code for it (`cancelled` when the player cancelled) and its message.
    Failed(Game, &'static str, String),
    /// While the game runs: the shim's note that online never started in this run (main_window.py _tick).
    OnlineNote(Game, String),
    /// While the game runs: what the player is doing in it, as its shim reports it (a change only), and whether that is in an online
    /// session.
    Activity(Game, encore_core::activity::Activity, bool),
    /// The game ended and Play has cleaned up after it; how it ended, when the player should hear about it.
    Ended(Game, Option<Exit>),
}

/// How a game ended, when that is worth telling the player (main_window.py _tick, in its order).
#[derive(Clone, Debug, PartialEq)]
pub enum Exit {
    /// The memory watch ended it (its opt-in kill mode): how much the game grew, in how long, and the RAM that was left.
    MemoryStop { grew_gb: f64, seconds: f64, free_gb: f64 },
    /// It stopped at Azimuth's graphics check soon after it started: the advice (launch::gpu_check_advice).
    GpuCheck(String),
    /// It closed soon after it started, with this exit code.
    ClosedAtOnce(i32),
}

/// The game a Play started, as the watch sees it.
pub trait Session {
    fn running(&mut self) -> bool;
    /// Keeps the session file fresh (the game's side takes one older than 30 minutes for a leftover).
    fn touch(&self);
    fn exit_code(&mut self) -> Option<i32>;
    /// The game ended (its exit code): written down for Game Details and the crash report. -> the memory watch's stop, when it ended the
    /// game.
    fn exited(&mut self, code: Option<i32>) -> Option<Value>;
    /// The pack's clean-up after the game.
    fn after(&mut self);
    /// Whether Azimuth's last session stopped at its graphics check, a session begun after `since`.
    fn gpu_stopped(&self, since: SystemTime) -> bool;
    /// While the game runs: the shim's note that online never started, read once ("" when none).
    fn online_note(&mut self) -> String {
        String::new()
    }
    /// While the game runs: what the player is doing now, as the game's shim reports it; a report older than `since` (an earlier game's)
    /// is none.
    fn activity(&mut self, since: SystemTime) -> Option<(encore_core::activity::Activity, bool)> {
        let _ = since;
        None
    }
}

impl Session for encore_fh2::play::Fh2 {
    fn running(&mut self) -> bool {
        self.game_running()
    }
    fn touch(&self) {
        self.touch_session()
    }
    fn exit_code(&mut self) -> Option<i32> {
        encore_fh2::play::Fh2::exit_code(self)
    }
    fn exited(&mut self, code: Option<i32>) -> Option<Value> {
        self.note_game_exit(code)
    }
    fn after(&mut self) {
        self.after_game()
    }
    fn gpu_stopped(&self, since: SystemTime) -> bool {
        encore_core::launch::gpu_check_failure(&self.folder(), since)
    }
    fn online_note(&mut self) -> String {
        self.online_setup_note()
    }
    fn activity(&mut self, since: SystemTime) -> Option<(encore_core::activity::Activity, bool)> {
        let r = encore_fh2::activity::read(&self.folder(), since)?;
        Some((encore_fh2::activity::activity(&r)?, encore_fh2::activity::in_session(&r)))
    }
}

impl Session for encore_fh3::play::Fh3 {
    fn running(&mut self) -> bool {
        self.game_running()
    }
    fn touch(&self) {
        self.touch_session()
    }
    fn exit_code(&mut self) -> Option<i32> {
        encore_fh3::play::Fh3::exit_code(self)
    }
    fn exited(&mut self, code: Option<i32>) -> Option<Value> {
        self.note_game_exit(code)
    }
    fn after(&mut self) {
        self.after_game()
    }
    fn gpu_stopped(&self, since: SystemTime) -> bool {
        encore_core::launch::gpu_check_failure(&self.folder(), since)
    }
}

/// How often the watch looks at the game.
pub const POLL: Duration = Duration::from_secs(2);
/// How often the session file is touched while the game runs (main_window.py _tick: every 60 one-second ticks).
pub const TOUCH_EVERY: Duration = Duration::from_secs(60);
/// A game that ends sooner than this after Play started it closed "right away" (main_window.py _tick: 25 s).
pub const QUICK: Duration = Duration::from_secs(25);
/// How long the game has to be gone before it has ended. The clean-up ends the game's server session and removes its session file, so an
/// end called too soon leaves a game that still runs with a dead token: its Guide, invites and requests are refused 401 (prod 2026-11-22,
/// xMissVeronicax: a launcher sign-in at 22:03:10 replaced the token her game still used at 22:03:14 and 22:03:38). Azimuth starts the
/// game in a new process after its own window, so the old one can be gone for a while before the new one is there.
pub const GONE_FOR: Duration = Duration::from_secs(20);

/// Watches the game until it has ended: the session file touched every minute, the shim's online note passed on as it comes, an end that
/// lasts `GONE_FOR` (a game that restarts itself starts its new process a while after the old one ended; main_window.py waited three
/// one-second ticks), then the end written down and the pack's clean-up. `run` counts the game as running for the launcher's sign-ins
/// (encore_core::session) until it has ended, however it ended; the clean-up already sees it ended. -> how it ended, when that is worth
/// telling.
pub fn watch(
    s: &mut dyn Session,
    sleep: &mut dyn FnMut(Duration),
    note: &mut dyn FnMut(String),
    act: &mut dyn FnMut((encore_core::activity::Activity, bool)),
    run: GameRun<'_>,
) -> Option<Exit> {
    // the graphics check counts from a little before the game started (main_window.py: _launched_at - 5)
    let since = SystemTime::now() - Duration::from_secs(5);
    let (mut since_touch, mut ran) = (Duration::ZERO, Duration::ZERO);
    let mut doing = None;
    loop {
        while s.running() {
            sleep(POLL);
            ran += POLL;
            since_touch += POLL;
            if since_touch >= TOUCH_EVERY {
                since_touch = Duration::ZERO;
                s.touch();
            }
            let n = s.online_note();
            if !n.is_empty() {
                note(n);
            }
            let now = s.activity(since);
            if now.is_some() && now != doing {
                act(now.clone().unwrap_or_default());
                doing = now;
            }
        }
        // gone: looked at again until it has been gone for GONE_FOR; a look that finds it again watches on. The wait does not count
        // towards how long it ran (QUICK).
        let mut gone = Duration::ZERO;
        let mut back = false;
        while gone < GONE_FOR {
            sleep(POLL);
            gone += POLL;
            if s.running() {
                back = true;
                break;
            }
        }
        if !back {
            break;
        }
        ran += gone;
    }
    // the game has ended: a sign-in no longer ends a session it holds (Forza Horizon 2's clean-up ends that session itself)
    drop(run);
    let code = s.exit_code();
    let stopped = s.exited(code);
    s.after();
    let quick = ran < QUICK;
    exit_of(
        stopped.as_ref(),
        quick,
        quick && s.gpu_stopped(since),
        encore_core::launch::gpu_check_advice(),
        code,
    )
}

/// What to say about how the game ended (main_window.py _tick, in its order): the memory watch's stop; a quick stop at the graphics check,
/// with its advice (none on Windows, where Azimuth says it itself); a quick close with an error code; else nothing.
pub fn exit_of(stopped: Option<&Value>, quick: bool, gpu_stop: bool, gpu_advice: &str, code: Option<i32>) -> Option<Exit> {
    if let Some(s) = stopped {
        let gb = |k: &str| s[k].as_f64().unwrap_or(0.0) / 1024.0;
        return Some(Exit::MemoryStop {
            grew_gb: gb("grew_mb"),
            seconds: s["seconds"].as_f64().unwrap_or(0.0),
            free_gb: gb("free_mb"),
        });
    }
    if gpu_stop {
        return (!gpu_advice.is_empty()).then(|| Exit::GpuCheck(gpu_advice.to_string()));
    }
    match code {
        Some(c) if quick && c != 0 => Some(Exit::ClosedAtOnce(c)),
        _ => None,
    }
}

/// Play (online, or offline for Forza Horizon 2; `window`: Azimuth's own window first) on a thread of its own. `cancel` set before the
/// sign-in stops it. `chat_link`: the dash's chat link, which Forza Horizon 2's online Play hands the in-game Guide.
#[allow(clippy::too_many_arguments)]
pub fn start(
    game: Game,
    offline: bool,
    window: bool,
    dev: bool,
    state: Arc<Mutex<PlayState>>,
    tx: Sender<PlayMsg>,
    cancel: Arc<AtomicBool>,
    chat_link: Option<Discovery>,
    ctx: egui::Context,
) {
    let set = {
        let ctx = ctx.clone();
        move |s: PlayState| {
            *state.lock().unwrap_or_else(|e| e.into_inner()) = s;
            ctx.request_repaint();
        }
    };
    set(PlayState::Starting);
    std::thread::spawn(move || {
        let send = {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            move |m: PlayMsg| {
                let _ = tx.send(m);
                ctx.request_repaint();
            }
        };
        let steps = {
            let (s1, s2) = (send.clone(), send.clone());
            Steps::new(move |id| s1(PlayMsg::Step(game, id)), move |d, t| s2(PlayMsg::Bytes(game, d, t)), cancel)
        };
        let mut sleep = |d: Duration| std::thread::sleep(d);
        let mut note = |n: String| send(PlayMsg::OnlineNote(game, n));
        let mut act = |(a, s): (encore_core::activity::Activity, bool)| send(PlayMsg::Activity(game, a, s));
        let r = match game {
            Game::Fh2 => crate::cli::fh2(dev, &[]).map_err(|e| ("setup", e)).and_then(|mut f| {
                f.steps = steps;
                f.chat_link = chat_link;
                let notes = if offline {
                    f.play_offline(window)
                } else if f.identity.is_none() {
                    return Err(("no_key", "No account key on this PC.".to_string()));
                } else {
                    f.play(window)
                };
                let notes = notes.map_err(|b| (b.code, b.message))?;
                let run = running(&set, &send, game, notes);
                Ok(watch(&mut f, &mut sleep, &mut note, &mut act, run))
            }),
            Game::Fh3 => crate::cli::fh3(dev, &[]).map_err(|e| ("setup", e)).and_then(|mut f| {
                f.steps = steps;
                if f.identity.is_none() {
                    return Err(("no_key", "No account key on this PC.".to_string()));
                }
                let notes = f.play(window).map_err(|b| (b.code, b.message))?;
                let run = running(&set, &send, game, notes);
                Ok(watch(&mut f, &mut sleep, &mut note, &mut act, run))
            }),
        };
        set(PlayState::Idle);
        match r {
            Ok(exit) => {
                if let Some(x) = &exit {
                    tracing::info!(target: "play", game = game.id(), exit = ?x, "play.ended_badly");
                }
                send(PlayMsg::Ended(game, exit))
            }
            Err((code, e)) => {
                tracing::warn!(target: "play", game = game.id(), offline, window, code, error = %e, "play.blocked");
                send(PlayMsg::Failed(game, code, e));
            }
        }
    });
}

/// The game's process started (online or offline): from now until `watch` has seen it end, no sign-in but Play's (encore_core::session),
/// which would end the session the game holds.
fn running(set: &impl Fn(PlayState), send: &impl Fn(PlayMsg), game: Game, notes: Vec<String>) -> GameRun<'static> {
    let run = session::global().game_started();
    for n in &notes {
        tracing::info!(target: "play", note = %n, "note");
    }
    set(PlayState::Running);
    send(PlayMsg::Running(game, notes));
    run
}

/// Which game a crash belongs to: the game the FH2 Mod Platform saw Azimuth start (`started`, "" when it did not log one), else the
/// package of the session's game folder (Anthem: Forza Horizon 2, Opus: Forza Horizon 3). Azimuth started outside Encore can run another
/// title than the one Encore last played (#550, #571), so with neither known the crash is not offered while Encore reports both games.
/// None: not Encore's to report: another game (#470), Forza Horizon 2 while the FH2MP launcher keeps it (details::FH2_ON), or unknown.
pub fn crash_owner(started: &str, package: &str, fh2_on: bool) -> Option<Game> {
    match (started, package) {
        ("Forza Horizon 3", _) => Some(Game::Fh3),
        ("Forza Horizon 2", _) => fh2_on.then_some(Game::Fh2),
        ("", p) if p == encore_fh3::PACKAGE => Some(Game::Fh3),
        ("", p) if p == encore_fh2::PACKAGE => fh2_on.then_some(Game::Fh2),
        ("", "") => (!fh2_on).then_some(Game::Fh3),
        _ => None,
    }
}

/// A crash to offer a report for (crashreport.py check + build), with its game, or None (not in offline mode). Every Azimuth folder of
/// Encore's games is looked at; a crash that is not Encore's to report (`crash_owner`) counts as answered.
pub fn crash_offer(dev: bool, now: f64) -> Option<(Game, Crash, Report)> {
    let mut f3 = crate::cli::fh3(dev, &[]).ok()?;
    if f3.settings.offline_mode {
        return None;
    }
    let fh2_on = crate::details::fh2_on();
    let mut folders = vec![f3.folder()];
    let shared = PathBuf::from(&f3.settings.azimuth_dir);
    if !shared.as_os_str().is_empty() && !folders.contains(&shared) {
        folders.push(shared);
    }
    // the FH2 Mod Platform's own reports count only where Encore reports Forza Horizon 2's crashes
    let mod_crashes = if fh2_on { encore_fh2::play::MOD_CRASHES } else { "" };
    let (config, dev_run) = (f3.config_dir.clone(), f3.dev);
    for folder in folders.iter().filter(|f| f.is_dir()) {
        let Some(mut crash) = crashreport::check_in(&mut f3.settings, folder, &config, dev_run, now, mod_crashes) else {
            continue;
        };
        let package = encore_core::azimuth::package_identity(&encore_core::azimuth::game_dir(&crash.game)).0;
        let started = encore_fh2::play::platform_started(folder, crash.when);
        let owner = crash_owner(&started, &package, fh2_on);
        let line: String = crash.line.chars().take(160).collect();
        match owner {
            Some(Game::Fh3) => {
                tracing::info!(target: "crash", game = "fh3", line = %line, dump = crash.dump.is_some(), "crash.found");
                f3.fh3.azimuth_dir = folder.display().to_string();
                let report = f3.crash_report(&mut crash);
                return Some((Game::Fh3, crash, report));
            }
            Some(Game::Fh2) => {
                tracing::info!(target: "crash", game = "fh2", line = %line, dump = crash.dump.is_some(), "crash.found");
                let mut f2 = crate::cli::fh2(dev, &[]).ok()?;
                f2.settings.azimuth_dir = folder.display().to_string();
                let report = f2.crash_report(&mut crash);
                return Some((Game::Fh2, crash, report));
            }
            None => {
                tracing::info!(target: "crash", started = %started, package = %package, line = %line, then = "not offered", "crash.other_game");
                crashreport::handled(&mut f3.settings, &config, dev_run, &crash);
            }
        }
    }
    None
}

/// When Encore starts and when it closes: the session files an earlier Play left go, for each game Encore runs, unless a game of that
/// Azimuth folder runs (core.py clear_leftover_session).
pub fn clear_leftover_sessions(dev: bool) {
    if let Ok(mut f) = crate::cli::fh3(dev, &[]) {
        f.clear_leftover_session();
    }
    if crate::details::fh2_on()
        && let Ok(mut f) = crate::cli::fh2(dev, &[])
    {
        f.clear_leftover_session();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A game that runs for `polls` looks (and is gone for `gone_looks` looks from `gone_at`, as a game restarting itself is), on a fake
    /// clock.
    struct Fake {
        polls: u32,
        gone_at: Option<u32>,
        gone_looks: u32,
        looked: u32,
        clock: Rc<Cell<Duration>>,
        touches: RefCell<Vec<Duration>>,
        exited: Vec<Option<i32>>,
        after: u32,
        code: Option<i32>,
        gpu: bool,
        stopped: Option<Value>,
        note_at: Option<u32>,
        /// The launcher's sessions the watch counts the game in; whether they had it running at each look, and at the clean-up.
        sessions: &'static session::Sessions,
        flagged: Vec<bool>,
        flagged_after: Option<bool>,
    }

    impl Session for Fake {
        fn running(&mut self) -> bool {
            self.looked += 1;
            self.flagged.push(self.sessions.game_running());
            let gone = self.gone_at.is_some_and(|g| (g..g + self.gone_looks).contains(&self.looked));
            !gone && self.looked <= self.polls
        }
        fn touch(&self) {
            self.touches.borrow_mut().push(self.clock.get());
        }
        fn exit_code(&mut self) -> Option<i32> {
            self.code
        }
        fn exited(&mut self, code: Option<i32>) -> Option<Value> {
            self.exited.push(code);
            self.stopped.clone()
        }
        fn after(&mut self) {
            self.after += 1;
            self.flagged_after = Some(self.sessions.game_running());
        }
        fn gpu_stopped(&self, _since: SystemTime) -> bool {
            self.gpu
        }
        fn online_note(&mut self) -> String {
            if self.note_at == Some(self.looked) {
                "no live config".into()
            } else {
                String::new()
            }
        }
    }

    fn fake(polls: u32, gone_at: Option<u32>) -> Fake {
        Fake {
            polls,
            gone_at,
            gone_looks: 1,
            looked: 0,
            clock: Rc::new(Cell::new(Duration::ZERO)),
            touches: RefCell::new(vec![]),
            exited: vec![],
            after: 0,
            code: Some(0),
            gpu: false,
            stopped: None,
            note_at: None,
            sessions: Box::leak(Box::new(session::Sessions::new())),
            flagged: vec![],
            flagged_after: None,
        }
    }

    fn run_fake(mut f: Fake) -> (Fake, Option<Exit>, Vec<String>) {
        let clock = f.clock.clone();
        let mut notes = vec![];
        let run = f.sessions.game_started();
        let exit = watch(&mut f, &mut |d| clock.set(clock.get() + d), &mut |n| notes.push(n), &mut |_| {}, run);
        (f, exit, notes)
    }

    fn run(polls: u32, gone_at: Option<u32>) -> Fake {
        run_fake(fake(polls, gone_at)).0
    }

    /// The dash's Play loop: the session file is touched every minute while the game runs (core.py touch_session, main_window.py every
    /// 60 s), and the end is written down once (note_game_exit, Game Details' Last played) before the clean-up. Before the fix the loop
    /// did neither.
    #[test]
    fn the_session_is_touched_every_minute_and_the_end_is_written_down_once() {
        // 200 s of game: 100 looks 2 s apart
        let f = run(100, None);
        let secs: Vec<u64> = f.touches.borrow().iter().map(|d| d.as_secs()).collect();
        assert_eq!(secs, [60, 120, 180]);
        assert_eq!(f.exited, [Some(0)], "the end is written down once");
        assert_eq!(f.after, 1);
    }

    /// A game that restarts itself is gone for a moment: one look without it is not its end.
    #[test]
    fn a_game_gone_for_one_look_is_not_over() {
        let f = run(10, Some(5));
        assert!(f.looked > 10, "watched on past the restart: {} looks", f.looked);
        assert_eq!((f.exited.len(), f.after), (1, 1));
    }

    /// Azimuth's window starts the game in a new process, and the old one can be gone for longer than a look before the new one is there.
    /// 18 s without it is not its end; the session stays the game's (prod 2026-11-22: an end called after one 2 s look ended the session
    /// a running game held, and its Guide and invites were refused 401). Before the fix the second look without it ended it.
    #[test]
    fn a_game_gone_for_eighteen_seconds_is_not_over() {
        let mut f = fake(20, Some(5));
        f.gone_looks = 9;
        let (f, _, _) = run_fake(f);
        assert!(f.looked > 20, "watched on past the restart: {} looks", f.looked);
        assert_eq!((f.exited.len(), f.after), (1, 1));
        assert_eq!(f.flagged[..20].iter().filter(|r| !**r).count(), 0, "running for the sign-ins all along");
    }

    /// A game that is gone for good has ended once it has been gone for GONE_FOR, and the clean-up runs once.
    #[test]
    fn a_game_gone_for_good_ends_after_twenty_seconds() {
        let f = run(10, None);
        let gone_looks = f.looked - 10;
        assert_eq!(
            Duration::from_secs(2) * (gone_looks - 1),
            GONE_FOR,
            "{gone_looks} looks after the last one that found it"
        );
        assert_eq!((f.exited.len(), f.after), (1, 1));
        assert_eq!(f.clock.get(), POLL * 10 + GONE_FOR);
    }

    /// main_window.py _tick: a game that closed within 25 s with an error code is told; one that ran longer, or ended with 0, is not.
    /// Before the fix the dash said nothing after any game.
    #[test]
    fn a_game_that_closed_right_away_with_an_error_is_told() {
        let mut f = fake(3, None);
        f.code = Some(-1073741819);
        assert_eq!(run_fake(f).1, Some(Exit::ClosedAtOnce(-1073741819)), "8 s with 0xc0000005");
        let mut f = fake(3, None);
        f.code = Some(0);
        assert_eq!(run_fake(f).1, None, "closed by the player");
        let mut f = fake(30, None);
        f.code = Some(1);
        assert_eq!(run_fake(f).1, None, "a minute of play is not right away");
    }

    /// The memory watch's stop comes first, then the graphics check (its advice only where there is one), then the quick close.
    #[test]
    fn how_a_game_ended_is_told_in_the_old_launchers_order() {
        let stop = json!({"grew_mb": 3584, "seconds": 9.5, "free_mb": 512});
        assert_eq!(
            exit_of(Some(&stop), true, true, "advice", Some(-1073741801)),
            Some(Exit::MemoryStop {
                grew_gb: 3.5,
                seconds: 9.5,
                free_gb: 0.5
            })
        );
        assert_eq!(exit_of(None, true, true, "use Steam", Some(1)), Some(Exit::GpuCheck("use Steam".into())));
        assert_eq!(exit_of(None, true, true, "", Some(1)), None, "Windows: Azimuth tells the player itself");
        let mut f = fake(2, None);
        (f.gpu, f.code) = (true, Some(1));
        let want = if cfg!(windows) {
            None
        } else {
            Some(Exit::GpuCheck(encore_core::launch::gpu_check_advice().into()))
        };
        assert_eq!(run_fake(f).1, want);
    }

    /// The game counts as running for the launcher's sign-ins from its start until the watch has seen it end, whether it ran long, closed
    /// at once with an error, restarted itself or was stopped by the memory watch; the clean-up after it (where Forza Horizon 2 ends its
    /// session) sees it ended. Before the fix nothing knew a game ran, and a friends refresh signed in and ended the game's session.
    #[test]
    fn the_game_counts_as_running_until_it_has_ended() {
        let mut quick = fake(3, None);
        quick.code = Some(-1073741819);
        let mut stopped = fake(10, None);
        stopped.stopped = Some(json!({"grew_mb": 3584, "seconds": 9.5, "free_mb": 512}));
        for f in [fake(100, None), quick, fake(10, Some(5)), stopped] {
            let (f, _, _) = run_fake(f);
            assert!(!f.flagged.is_empty() && f.flagged.iter().all(|r| *r), "{:?}", f.flagged);
            assert_eq!(f.flagged_after, Some(false));
            assert!(!f.sessions.game_running());
        }
    }

    /// The shim's note that online never started reaches the dash while the game still runs (main_window.py _tick).
    #[test]
    fn the_online_note_is_passed_on_while_the_game_runs() {
        let mut f = fake(10, None);
        f.note_at = Some(4);
        let (_, _, notes) = run_fake(f);
        assert_eq!(notes, ["no live config"]);
    }

    /// The crash of a Forza Horizon 3 session is Forza Horizon 3's to offer. Before the fix only Forza Horizon 2's offer looked, took it
    /// for another game's (#470) and counted it as answered: no FH3 crash was ever offered.
    #[test]
    fn a_crash_goes_to_the_game_whose_session_crashed() {
        assert_eq!(crash_owner("", "Opus", false), Some(Game::Fh3));
        assert_eq!(crash_owner("", "Opus", true), Some(Game::Fh3));
        assert_eq!(crash_owner("", "Anthem", true), Some(Game::Fh2));
        assert_eq!(
            crash_owner("", "Anthem", false),
            None,
            "the FH2MP launcher reports Forza Horizon 2's crashes"
        );
        assert_eq!(crash_owner("", "", false), Some(Game::Fh3), "Encore reports only Forza Horizon 3");
        assert_eq!(crash_owner("", "SomeOtherGame", true), None);
    }

    /// #550, #571 (report bbdc69392c1c1642): Azimuth started outside Encore ran Forza Horizon 3 in the folder Encore had last played
    /// Forza Horizon 2 from, and the session left no settings line. The platform's line decides; with no evidence nothing is offered.
    #[test]
    fn the_platform_line_decides_and_last_played_never_does() {
        let log = "05:18:48.955 game folder I:\\Games\\Forza Horizon 2\\Anthem_1.0.0.64_x64__8wekyb3d8bbwe\\Mount\n\
                   05:18:51.392 game: Azimuth started Forza Horizon 3 (title 4ce1dfab), not Forza Horizon 2. The platform and its mods leave it alone\n";
        let started = encore_fh2::play::started_in(log);
        assert_eq!(started, "Forza Horizon 3");
        assert_eq!(crash_owner(&started, "", true), Some(Game::Fh3));
        assert_eq!(
            crash_owner(&started, "Anthem", true),
            Some(Game::Fh3),
            "the platform saw the game that ran"
        );
        let fh2 = encore_fh2::play::started_in("05:03:36.719 game: Azimuth started Forza Horizon 2 (the 24 Nov 2015 exe the mods are made for)");
        assert_eq!(crash_owner(&fh2, "", true), Some(Game::Fh2));
        assert_eq!(crash_owner(&fh2, "", false), None);
        assert_eq!(crash_owner("", "", true), None, "no evidence while Encore reports both games");
        assert_eq!(crash_owner("Forza Motorsport 5", "Anthem", true), None);
    }
}

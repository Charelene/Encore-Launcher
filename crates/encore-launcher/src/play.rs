//! Play on a thread of its own: every step of the game pack's Play (reported to the dash as it goes, cancellable until the sign-in), then
//! the game, watched until it has ended (its session file kept fresh, its end written down), then the pack's clean-up.

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use encore_core::steps::Steps;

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
    /// The game ended and Play has cleaned up after it.
    Ended(Game),
}

/// The game a Play started, as the watch sees it.
pub trait Session {
    fn running(&mut self) -> bool;
    /// Keeps the session file fresh (the game's side takes one older than 30 minutes for a leftover).
    fn touch(&self);
    fn exit_code(&mut self) -> Option<i32>;
    /// The game ended (its exit code): written down for Game Details and the crash report.
    fn exited(&mut self, code: Option<i32>);
    /// The pack's clean-up after the game.
    fn after(&mut self);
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
    fn exited(&mut self, code: Option<i32>) {
        self.note_game_exit(code)
    }
    fn after(&mut self) {
        self.after_game()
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
    fn exited(&mut self, code: Option<i32>) {
        self.note_game_exit(code)
    }
    fn after(&mut self) {
        self.after_game()
    }
}

/// How often the watch looks at the game.
pub const POLL: Duration = Duration::from_secs(2);
/// How often the session file is touched while the game runs (main_window.py _tick: every 60 one-second ticks).
pub const TOUCH_EVERY: Duration = Duration::from_secs(60);

/// Watches the game until it has ended: the session file touched every minute, an end that lasts two looks (a game that restarts itself
/// starts its new process a moment after the old one ended; main_window.py waited three one-second ticks), then the end written down and
/// the pack's clean-up.
pub fn watch(s: &mut dyn Session, sleep: &mut dyn FnMut(Duration)) {
    let mut since_touch = Duration::ZERO;
    loop {
        while s.running() {
            sleep(POLL);
            since_touch += POLL;
            if since_touch >= TOUCH_EVERY {
                since_touch = Duration::ZERO;
                s.touch();
            }
        }
        sleep(POLL);
        if !s.running() {
            break;
        }
    }
    let code = s.exit_code();
    s.exited(code);
    s.after();
}

/// Play (online, or offline for Forza Horizon 2; `window`: Azimuth's own window first) on a thread of its own. `cancel` set before the
/// sign-in stops it.
#[allow(clippy::too_many_arguments)]
pub fn start(
    game: Game,
    offline: bool,
    window: bool,
    dev: bool,
    state: Arc<Mutex<PlayState>>,
    tx: Sender<PlayMsg>,
    cancel: Arc<AtomicBool>,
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
        let r = match game {
            Game::Fh2 => crate::cli::fh2(dev, &[]).map_err(|e| ("setup", e)).and_then(|mut f| {
                f.steps = steps;
                let notes = if offline {
                    f.play_offline(window).map(|_| Vec::new())
                } else if f.identity.is_none() {
                    return Err(("no_key", "No account key on this PC.".to_string()));
                } else {
                    f.play(window)
                };
                let notes = notes.map_err(|b| (b.code, b.message))?;
                running(&set, &send, game, notes);
                watch(&mut f, &mut sleep);
                Ok(())
            }),
            Game::Fh3 => crate::cli::fh3(dev, &[]).map_err(|e| ("setup", e)).and_then(|mut f| {
                f.steps = steps;
                if f.identity.is_none() {
                    return Err(("no_key", "No account key on this PC.".to_string()));
                }
                let notes = f.play(window).map_err(|b| (b.code, b.message))?;
                running(&set, &send, game, notes);
                watch(&mut f, &mut sleep);
                Ok(())
            }),
        };
        set(PlayState::Idle);
        match r {
            Ok(()) => send(PlayMsg::Ended(game)),
            Err((code, e)) => {
                tracing::warn!(target: "play", game = game.id(), offline, window, code, error = %e, "play.blocked");
                send(PlayMsg::Failed(game, code, e));
            }
        }
    });
}

fn running(set: &impl Fn(PlayState), send: &impl Fn(PlayMsg), game: Game, notes: Vec<String>) {
    for n in &notes {
        tracing::info!(target: "play", note = %n, "note");
    }
    set(PlayState::Running);
    send(PlayMsg::Running(game, notes));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A game that runs for `polls` looks (and is gone for one look at `gone_at`, as a game restarting itself is), on a fake clock.
    struct Fake {
        polls: u32,
        gone_at: Option<u32>,
        looked: u32,
        clock: Rc<Cell<Duration>>,
        touches: RefCell<Vec<Duration>>,
        exited: Vec<Option<i32>>,
        after: u32,
    }

    impl Session for Fake {
        fn running(&mut self) -> bool {
            self.looked += 1;
            self.gone_at != Some(self.looked) && self.looked <= self.polls
        }
        fn touch(&self) {
            self.touches.borrow_mut().push(self.clock.get());
        }
        fn exit_code(&mut self) -> Option<i32> {
            Some(0)
        }
        fn exited(&mut self, code: Option<i32>) {
            self.exited.push(code);
        }
        fn after(&mut self) {
            self.after += 1;
        }
    }

    fn run(polls: u32, gone_at: Option<u32>) -> Fake {
        let clock = Rc::new(Cell::new(Duration::ZERO));
        let mut f = Fake {
            polls,
            gone_at,
            looked: 0,
            clock: clock.clone(),
            touches: RefCell::new(vec![]),
            exited: vec![],
            after: 0,
        };
        watch(&mut f, &mut |d| clock.set(clock.get() + d));
        f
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
}

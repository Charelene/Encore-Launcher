//! What the dash shows over its screens and what it tells the player outside them:
//!
//! - the in-game Guide's message box (msgbox.rs, ported), one at a time, queued: Play's refusals (never in Home's caption), "launcher
//!   too old" with Update Encore, the maintenance text before Play, the crash report offer after a crashed game (and at start, for a
//!   crash while Encore was closed: main_window.py _check_crash), and the server's notices;
//! - the in-game Guide's Xbox 360 notification (toast.rs, ported), queued as the Guide queues its toasts: Play's notes (what Play
//!   installed or changed), what Repair installed, a sent crash report;
//! - Play's progress scene (progress.rs) while Play prepares, B cancelling it before the sign-in;
//! - what the servers say (notices.rs): the players online under the game's name on Home (the hub slot's `_descHero` second line), the
//!   Website and Patreon links (Settings > Servers), the message of the day and the hotfix notice.
//!
//! Server notices are message boxes, not notifications: the operator's message of the day runs to 500 characters (native lsp ops.go),
//! the notification holds two lines, each cut at 373 of the 360's units (achievements.cpp draw_ach_toast_360), while the message box
//! wraps its text over the blade (guide.cpp draw_box). Each is shown once per new text (Settings::notices_seen, written when the player
//! answers the box).

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use encore_core::crashreport::{self, Crash, Report};
use encore_core::i18n::FluentValue;
use encore_core::settings::Settings;

use super::{Dash, Fade};
use crate::art::Surface;
use crate::details::Game;
use crate::guideui as gui;
use crate::msgbox::{Answer, MessageBox};
use crate::notices::{self, Info};
use crate::pad::PadEvent;
use crate::play::{self, PlayMsg, PlayState};
use crate::progress::Progress;
use crate::screen::Screen;
use crate::toast::{ToastKind, Toasts};

/// What the crash threads report.
enum CrashMsg {
    Found(Box<Option<(Game, Crash, Report)>>),
    Sent(Result<(), String>),
}

pub struct Flow {
    boxes: VecDeque<MessageBox>,
    pub toasts: Toasts,
    play_tx: Sender<PlayMsg>,
    play_rx: Receiver<PlayMsg>,
    /// Set by B on Play's progress; Play stops at its next step.
    cancel: Arc<AtomicBool>,
    /// What the servers said last.
    pub info: Info,
    info_tx: Sender<Info>,
    info_rx: Receiver<Info>,
    /// The crash whose report is offered: its game, and the report as it will be sent.
    crash: Option<(Game, Crash, Report)>,
    /// The player said yes to closing Encore while a game runs.
    pub close_ok: bool,
    crash_tx: Sender<CrashMsg>,
    crash_rx: Receiver<CrashMsg>,
    /// The dash's clock at the last frame (seconds): the box's and the toast's motion run on it.
    clock: f64,
    /// The Discord Rich Presence setting (presence.rs).
    pub discord: bool,
    /// The last Play asked for offline.
    play_offline: bool,
    /// The game running: since when (seconds since 1970), offline or not.
    playing: Option<(Game, i64, bool)>,
    /// What the player is doing in the running game, as its shim reports it, and whether in an online session.
    doing: Option<(encore_core::activity::Activity, bool)>,
}

impl Flow {
    pub fn new(discord: bool) -> Flow {
        let (play_tx, play_rx) = channel();
        let (info_tx, info_rx) = channel();
        let (crash_tx, crash_rx) = channel();
        Flow {
            boxes: VecDeque::new(),
            toasts: Toasts::default(),
            play_tx,
            play_rx,
            cancel: Arc::new(AtomicBool::new(false)),
            info: Info::default(),
            info_tx,
            info_rx,
            crash: None,
            close_ok: false,
            crash_tx,
            crash_rx,
            clock: 0.0,
            discord,
            play_offline: false,
            playing: None,
            doing: None,
        }
    }

    /// A message box is up (it takes the pad, the keys and the mouse).
    pub fn box_up(&self) -> bool {
        !self.boxes.is_empty()
    }

    /// The button of the box up under (x, y).
    pub fn box_hit(&self, x: f32, y: f32) -> Option<usize> {
        self.boxes.front().and_then(|b| b.hit(x, y))
    }

    /// Queues a box; one with the same tag and text already waiting is not queued twice.
    pub fn raise(&mut self, b: MessageBox) {
        if self.boxes.iter().any(|q| q.tag == b.tag && q.text == b.text) {
            return;
        }
        tracing::info!(target: "dash", tag = %b.tag, title = %b.title, "msgbox.raised");
        self.boxes.push_back(b);
    }
}

/// A note of Play as a toast: its first letter in capitals.
fn sentence(n: &str) -> String {
    let mut c = n.trim().chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

impl Dash {
    fn tr(&self, id: &str) -> String {
        self.strings.tr(id)
    }

    fn legend_words(&self) -> [String; 2] {
        [self.tr("button-select"), self.tr("button-back")]
    }

    /// A box with the given buttons (message ids).
    pub(super) fn message(&self, tag: &str, title: String, text: String, buttons: &[&str]) -> MessageBox {
        MessageBox::new(tag, title, text, buttons.iter().map(|b| self.tr(b)).collect(), self.legend_words())
    }

    /// The threads that run beside the dash: the servers' word every 30 s, a crash from while Encore was closed, and the session files an
    /// earlier Play left (main_window.py __init__: clear_leftover_session).
    pub(super) fn start_flow(&mut self, ctx: &egui::Context) {
        let wake = ctx.clone();
        notices::start(self.dev, self.flow.info_tx.clone(), move || wake.request_repaint());
        let dev = self.dev;
        std::thread::spawn(move || play::clear_leftover_sessions(dev));
        self.start_community(ctx);
        self.check_crash(ctx);
    }

    /// `--screen msgbox[:n]`, `exit-memory`, `exit-quick`, `online-note`, `close`, `new-server`, `toast`, `progress`, `running`, `online`
    /// (screenshots): the boxes, the toast, Play's progress, the running
    /// state, or Home with its players online.
    pub(super) fn demo(&mut self, name: &str) {
        let g = self.home_game();
        match name {
            n if n.starts_with("msgbox") => {
                let n: usize = n.strip_prefix("msgbox:").and_then(|n| n.parse().ok()).unwrap_or(2);
                let buttons = ["button-yes", "button-no", "button-try-again"];
                // the crash offer as a crash RTSS caused shows it (a known cause's hint under the question)
                let text = format!("{}\n\n{}", self.tr("crash-question"), crashreport::RTSS.2);
                let b = self.message("demo", self.tr("crash-title"), text, &buttons[..n.clamp(1, 3)]);
                self.flow.raise(b);
            }
            // Settings > Account's question before the recovery code
            "recovery-question" => self.account_flow(crate::screens::AccountFlow::AskCode),
            // Copy a Save's box over its second list (dash.rs copy_lists built the lists): as that list's row asks it
            n if n.starts_with("details:saves:ask:") => {
                let row = n.split(':').nth(4).and_then(|v| v.parse().ok()).unwrap_or(0);
                let c = crate::screens::Ctx {
                    dev: self.dev,
                    strings: &self.strings,
                    update: None,
                };
                let s = crate::details::load_settings(self.dev);
                let asked = self
                    .stack
                    .last()
                    .and_then(Screen::form)
                    .and_then(|f| crate::screens::copy_pick(&c, &s, f, row));
                if let Some(crate::screens::Outcome::SaveCopy(a)) = asked {
                    self.ask_copy(a);
                }
            }
            // the boxes about a game: its memory stopped (the longest text), online not started, the close question, a new server
            "exit-memory" => self.ended_badly(
                g,
                play::Exit::MemoryStop {
                    grew_gb: 3.5,
                    seconds: 9.0,
                    free_gb: 0.4,
                },
            ),
            "exit-quick" => self.ended_badly(g, play::Exit::ClosedAtOnce(-1073741819)),
            "online-note" => {
                let b = self.message(
                    &format!("logs:{}", g.id()),
                    g.name().to_string(),
                    self.tr("online-not-started"),
                    &["button-open-logs", "button-ok"],
                );
                self.flow.raise(b);
            }
            "close" => {
                self.closing(true);
            }
            "new-server" => self.play_refused(g, "unknown_account", String::new()),
            // the in-game Guide over the dash (dash/guide.rs), as Y or the tiles open it
            "guide-friends" => {
                self.guide_open(super::guide::Open::Friends);
            }
            "guide-messages" => {
                self.guide_open(super::guide::Open::Messages);
            }
            "guide-lobbies" => {
                self.guide_open(super::guide::Open::Lobbies(self.selected));
            }
            "lobbies" | "lobby" | "lobby-players" | "lobby-held" | "fh2-lobbies" | "fh2-lobby" | "fh2-lobby-players" | "fh2-lobby-held" => {
                self.demo_lobbies(name)
            }
            "toast" => self
                .flow
                .toasts
                .push(ToastKind::Info, g.name(), "FH2MP shim 1.4.4 installed.", gui::I_SETTINGS),
            "progress" | "running" => {
                let mut p = Progress::new(g, g.name().to_string(), self.step_text(g, encore_core::steps::AZIMUTH));
                p.begin(encore_core::steps::SHIM, self.step_text(g, encore_core::steps::SHIM));
                p.bytes(2, 5);
                if name == "progress" {
                    self.hub.skip_intro();
                    self.stack.push(Screen::Progress(Box::new(p)));
                } else {
                    *self.play.lock().unwrap_or_else(|e| e.into_inner()) = PlayState::Running;
                }
            }
            _ => {}
        }
        // the servers' word as a screenshot shows it
        self.flow.info.online = [Some(23), Some(4)];
    }

    /// What step `id` of Play is called.
    pub(super) fn step_text(&self, g: Game, id: &str) -> String {
        use encore_core::steps as st;
        match id {
            st::AZIMUTH => self.tr("play-step-azimuth"),
            st::SERVER => self.tr("play-step-server"),
            st::SHIM => self.strings.tr_args("play-step-shim", &[("part", FluentValue::from(g.shim_part()))]),
            st::ADDONS => self.tr("play-step-addons"),
            st::PROTON => self.tr(if cfg!(target_os = "macos") {
                "play-step-crossover"
            } else {
                "play-step-proton"
            }),
            st::SIGN_IN => self.tr("play-step-signin"),
            st::CARS => self.tr("play-step-cars"),
            _ => self.strings.tr_args("play-step-starting", &[("game", FluentValue::from(g.name()))]),
        }
    }

    /// What Discord's card says now (presence.rs): the game running and what the player is doing in it, else the avatar editor or the
    /// launcher. What the game's shim reports comes first (its own rich presence and the place: "Painting in Nice"); before it says
    /// anything (its title screens, a game without a reporter), what the server says, else what Encore knows itself: Offline for an
    /// offline Play, Free Roaming or Road Tripping from Forza Horizon 2's lobby, else Online. The lobby's "(6 of 12)" only while the
    /// game says it is in an online session.
    pub(super) fn presence(&self) -> crate::presence::Input {
        use crate::presence::{Input, Party, Where};
        use encore_core::activity::Activity;
        let Some((game, since, offline)) = self.flow.playing else {
            let mut i = Input::launcher(self.flow.discord);
            if matches!(self.stack.last(), Some(Screen::Avatar(_))) {
                i.at = Where::AvatarEditor;
            }
            return i;
        };
        let me = self.community.data.as_ref().map(|d| &d.me);
        let reported = self.flow.doing.as_ref().filter(|(a, _)| a.game == game.id());
        // the community server's lobbies are Forza Horizon 2's hub lobbies
        let lobby = me
            .and_then(|m| m.lobby.as_ref())
            .filter(|_| !offline && game == Game::Fh2 && reported.is_none_or(|(_, session)| *session));
        let activity = if let Some((a, _)) = reported {
            a.clone()
        } else if offline {
            Activity::new(game.id(), "offline", "")
        } else {
            me.and_then(|m| m.activity.clone())
                .filter(|a| a.game == game.id())
                .or_else(|| lobby.map(|l| Activity::new(game.id(), if l.kind == "roadtrip" { "roadtrip" } else { "freeroam" }, "")))
                .unwrap_or_else(|| Activity::new(game.id(), "online", ""))
        };
        Input {
            on: self.flow.discord,
            at: Where::Playing { game, since },
            activity: Some(activity),
            party: lobby.map(|l| Party {
                id: l.id.clone(),
                size: l.players,
                capacity: l.capacity,
            }),
        }
    }

    /// Play: the maintenance text first when the server has one (online only), else Play's progress over the screen and Play on its
    /// thread.
    pub(super) fn begin_play(&mut self, g: Game, offline: bool, window: bool, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let maintenance = self.flow.info.maintenance[notices::index(g)].clone();
        if !offline && !maintenance.is_empty() {
            let b = self.message("maintenance", self.tr("maintenance-title"), maintenance, &["button-ok"]);
            self.flow.raise(b);
            return;
        }
        self.flow.cancel.store(false, Ordering::Relaxed);
        self.flow.play_offline = offline;
        let first = self.step_text(g, encore_core::steps::AZIMUTH);
        self.open(Screen::Progress(Box::new(Progress::new(g, g.name().to_string(), first))));
        play::start(
            g,
            offline,
            window,
            self.dev,
            self.play.clone(),
            self.flow.play_tx.clone(),
            self.flow.cancel.clone(),
            self.chat_link(),
            ctx.clone(),
        );
    }

    /// B on Play's progress: Play stops at its next step, if it still can.
    pub(super) fn cancel_play(&mut self) {
        if let Some(Screen::Progress(p)) = self.stack.last_mut()
            && p.cancel()
        {
            self.flow.cancel.store(true, Ordering::Relaxed);
            self.sounds.play("cue/snd_buttonback"); // legend_B
            tracing::info!(target: "play", game = p.game.id(), "play.cancel_asked");
        }
    }

    /// Play's progress goes, the way a screen goes back (without B's sound: Play moved on by itself).
    fn close_progress(&mut self) {
        if matches!(self.stack.last(), Some(Screen::Progress(_))) {
            let f = self.stack.pop();
            self.fade = Some(Fade {
                t: 0.0,
                leaving: f,
                forward: false,
            });
        } else {
            self.stack.retain(|s| !matches!(s, Screen::Progress(_)));
        }
    }

    /// The second line under the game's name on Home: running, while the game Encore started for it runs; else its players online.
    pub(super) fn caption_second_line(&self, g: Game) -> String {
        let running = matches!(*self.play.lock().unwrap_or_else(|e| e.into_inner()), PlayState::Running);
        if running && g == self.selected {
            return self.tr("state-running");
        }
        match self.flow.info.online[notices::index(g)] {
            Some(n) => self.strings.tr_args("players-online", &[("count", FluentValue::from(n))]),
            None => String::new(),
        }
    }

    /// A button or key while a box is up: it is the box's. -> whether a box took it.
    pub(super) fn flow_pad(&mut self, e: PadEvent) -> bool {
        match self.flow.boxes.front_mut() {
            Some(b) => {
                b.pad(e, self.flow.clock);
                true
            }
            None => false,
        }
    }

    pub(super) fn flow_mouse(&mut self, i: usize, moved: bool, clicked: bool) {
        if let Some(b) = self.flow.boxes.front_mut() {
            if moved {
                b.set_focus(i, self.flow.clock);
            }
            if clicked {
                b.click(i, self.flow.clock);
            }
        }
    }

    pub(super) fn flow_draw(&self, s: &Surface) {
        if let Some(b) = self.flow.boxes.front() {
            b.draw(s, self.flow.clock, self.theme.encore.then_some(&self.theme.guide));
        }
        self.flow.toasts.draw(s, self.flow.clock);
    }

    /// Looks for a crash of Encore's games to offer a report for, on a thread (not in offline mode, not while a game runs).
    fn check_crash(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let (dev, tx, wake) = (self.dev, self.flow.crash_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64());
            let found = play::crash_offer(dev, now);
            let _ = tx.send(CrashMsg::Found(Box::new(found)));
            wake.request_repaint();
        });
    }

    /// Sends the offered report on a thread, to the FH2MP server (it takes every game's reports).
    fn send_crash(&mut self, ctx: &egui::Context) {
        let Some((_, _, report)) = &self.flow.crash else { return };
        let (payload, dev, tx, wake) = (report.payload(), self.dev, self.flow.crash_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = crate::cli::fh3(dev, &[])
                .and_then(|f| f.accounts().map_err(|b| b.message))
                .and_then(|api| api.crash_report(&payload).map_err(|e| encore_core::api::friendly(&e)));
            match &r {
                Ok(v) => tracing::info!(target: "crash", id = %v["id"], "crash.report_sent"),
                Err(e) => tracing::warn!(target: "crash", error = %e, "crash.report_not_sent"),
            }
            let _ = tx.send(CrashMsg::Sent(r.map(|_| ())));
            wake.request_repaint();
        });
    }

    /// The offered crash was answered (sent, or not): nothing up to it is offered again, and its report goes.
    fn crash_handled(&mut self) {
        if let Some((_, c, _)) = self.flow.crash.take() {
            self.save_crash_handled(&c);
        }
    }

    /// Saves that the player answered the offer for `c` (crashreport::handled); its report stays.
    fn save_crash_handled(&self, c: &Crash) {
        let dir = encore_core::paths::config_dir(self.dev);
        let mut s = Settings::load(&dir, None, self.dev);
        crashreport::handled(&mut s, &dir, self.dev, c);
    }

    /// Play refused (`code`, `message`; nothing when the player cancelled).
    fn play_refused(&mut self, g: Game, code: &str, message: String) {
        let b = match code {
            "cancelled" => return,
            "launcher_outdated" if self.update_row.is_some() => {
                self.message("update", self.tr("update-title"), message, &["button-update", "button-ok"])
            }
            "launcher_outdated" => self.message("refused", self.tr("update-title"), message, &["button-ok"]),
            "maintenance" => self.message("refused", self.tr("maintenance-title"), message, &["button-ok"]),
            // the key is this PC's, the server has no account for it (a new server, a reset realm): a gamertag for the same key
            // (main_window.py _signup_existing)
            "unknown_account" => self.message(
                "new-server",
                self.tr("new-server-title"),
                self.tr("new-server-text"),
                &["button-pick-gamertag", "button-cancel"],
            ),
            _ => self.message("refused", g.name().to_string(), message, &["button-ok"]),
        };
        self.flow.raise(b);
    }

    /// How the game ended, when that is worth a box (main_window.py _tick): with the button to its logs.
    fn ended_badly(&mut self, g: Game, exit: play::Exit) {
        let n = |v: f64| FluentValue::from(format!("{v:.1}"));
        let text = match exit {
            play::Exit::MemoryStop { grew_gb, seconds, free_gb } => self.strings.tr_args(
                "exit-memory-stop",
                &[
                    ("grew", n(grew_gb)),
                    ("seconds", FluentValue::from(format!("{seconds:.0}"))),
                    ("free", n(free_gb)),
                ],
            ),
            play::Exit::GpuCheck(advice) => advice,
            play::Exit::ClosedAtOnce(code) => self
                .strings
                .tr_args("exit-closed-at-once", &[("code", FluentValue::from(format!("{:#x}", code as u32)))]),
        };
        let b = self.message(
            &format!("logs:{}", g.id()),
            g.name().to_string(),
            text,
            &["button-open-logs", "button-ok"],
        );
        self.flow.raise(b);
    }

    /// The window is to close (the Exit tile, the window's X, Alt+F4): while a game Encore started runs, only after the player said yes
    /// (main_window.py closeEvent); then the session files an earlier Play left go. -> whether it closes now.
    pub(super) fn closing(&mut self, running: bool) -> bool {
        if running && !self.flow.close_ok {
            let b = self.message("close", self.tr("close-title"), self.tr("close-text"), &["button-yes", "button-no"]);
            self.flow.raise(b);
            return false;
        }
        play::clear_leftover_sessions(self.dev);
        true
    }

    /// A box was answered.
    fn answered(&mut self, tag: &str, text: &str, a: Answer, ctx: &egui::Context) {
        tracing::info!(target: "dash", tag = %tag, answer = ?a, "msgbox.answered");
        match (tag, a) {
            (t, _) if t.starts_with("notice:") => {
                let (kind, text) = (t["notice:".len()..].to_string(), text.to_string());
                if let Err(e) = Settings::edit(&encore_core::paths::config_dir(self.dev), self.dev, |s| {
                    s.notices_seen.insert(kind, text);
                }) {
                    tracing::warn!(target: "settings", error = %e, "settings.not_saved");
                }
            }
            // Yes copies (Copy a Save's lists close onto the Saves page, where the copy is told); No changes nothing
            ("save-copy" | "save-admin", Answer::Button(b)) => {
                let wake = ctx.clone();
                if self.copier.answer(b == 0, tag == "save-admin", move || wake.request_repaint()) {
                    self.close_copy_lists();
                }
            }
            // Yes (Try again): the answer is saved now, so a send still running when Encore closes does not bring the offer back at the
            // next start; the report stays for Try again until it is sent or cancelled
            ("crash" | "crash-failed", Answer::Button(0)) => {
                if let Some((_, c, _)) = &self.flow.crash {
                    self.save_crash_handled(c);
                }
                self.send_crash(ctx)
            }
            ("crash" | "crash-failed", _) => self.crash_handled(),
            ("new-server", Answer::Button(0)) => self.account_flow(crate::screens::AccountFlow::Create),
            ("close", Answer::Button(0)) => {
                self.flow.close_ok = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            (t, Answer::Button(0)) if t.starts_with("logs:") => {
                let g = Game::from_id(&t["logs:".len()..]);
                let settings = crate::details::load_settings(self.dev);
                super::reveal(&encore_core::crashreport::logs_dir(&crate::details::folder(g, &settings, self.dev)));
            }
            // the Lobbies' Y: the kind of a new lobby (dash/community.rs)
            (t, Answer::Button(b)) if t.starts_with("new-lobby:") => self.new_lobby_answer(t, b),
            ("update", Answer::Button(0)) => self.update_from_box(ctx),
            // Settings > Account > Recovery Code: Yes shows the code
            ("recovery-code", Answer::Button(0)) => self.account_flow(crate::screens::AccountFlow::ShowCode),
            // the social page's avatar: Yes opens the avatar editor
            ("avatar-open", Answer::Button(0)) => self.avatar_open(ctx),
            _ => {}
        }
    }

    /// Update Encore from the box: Settings > Preferences opens (its Update Encore row shows the download) and the update starts.
    fn update_from_box(&mut self, ctx: &egui::Context) {
        let c = crate::screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
            update: self.update_row.clone(),
        };
        let Some(f) = crate::screens::for_tile(&c, "system") else { return };
        let row = f.rows.iter().position(|r| r.key == "update").unwrap_or(usize::MAX);
        self.open(Screen::Form(Box::new(f)));
        self.self_update(row, ctx);
    }

    /// Everything the flow's threads reported, the box and the toasts moving. -> whether something moves.
    pub(super) fn flow_logic(&mut self, ctx: &egui::Context) -> bool {
        let clock = ctx.input(|i| i.time);
        self.flow.clock = clock;
        let msgs: Vec<PlayMsg> = self.flow.play_rx.try_iter().collect();
        for m in msgs {
            match m {
                PlayMsg::Step(g, id) => {
                    let text = self.step_text(g, id);
                    for sc in self.stack.iter_mut() {
                        if let Screen::Progress(p) = sc {
                            p.begin(id, text.clone());
                        }
                    }
                }
                PlayMsg::Bytes(_, done, total) => {
                    for sc in self.stack.iter_mut() {
                        if let Screen::Progress(p) = sc {
                            p.bytes(done, total);
                        }
                    }
                }
                PlayMsg::Running(g, notes) => {
                    self.flow.playing = Some((g, crate::presence::now(), self.flow.play_offline));
                    self.flow.doing = None;
                    self.close_progress();
                    // Play's notes are only what the player must know or act on (a warning, a failure, something that did not install, a
                    // feature turned off): the Guide's red warning toast, as its own "Online play is off" is. What Play did by itself
                    // (an install, a setting put right) is in the log and not here (encore-fh2 and encore-fh3 play.rs done_quietly).
                    for n in notes {
                        self.flow.toasts.push(ToastKind::Warning, g.name(), sentence(&n), gui::I_WARNING);
                    }
                }
                PlayMsg::Failed(g, code, message) => {
                    self.close_progress();
                    self.play_refused(g, code, message);
                }
                PlayMsg::Activity(g, a, session) => {
                    tracing::info!(target: "play", game = g.id(), action = %a.action, place = %a.place, session, "play.activity");
                    self.flow.doing = Some((a, session));
                }
                PlayMsg::OnlineNote(g, _) => {
                    let b = self.message(
                        &format!("logs:{}", g.id()),
                        g.name().to_string(),
                        self.tr("online-not-started"),
                        &["button-open-logs", "button-ok"],
                    );
                    self.flow.raise(b);
                }
                PlayMsg::Ended(g, exit) => {
                    self.flow.playing = None;
                    self.flow.doing = None;
                    if let Some(x) = exit {
                        self.ended_badly(g, x);
                    }
                    self.check_crash(ctx);
                }
            }
        }
        if let Ok(info) = self.flow.info_rx.try_recv() {
            let mut info = info;
            // the latest of several
            while let Ok(i) = self.flow.info_rx.try_recv() {
                info = i;
            }
            notices::set_links(&info);
            if info.hotfix.is_none() {
                info.hotfix = self.flow.info.hotfix.take();
            }
            // the announcements are read in Home > News and on the social page (no box at start: the user's call)
            self.flow.info = info;
            self.refresh_news();
        }
        self.save_results();
        self.picture_results();
        let crash: Vec<CrashMsg> = self.flow.crash_rx.try_iter().collect();
        for m in crash {
            match m {
                CrashMsg::Found(found) => {
                    if let Some((g, c, r)) = *found
                        && self.flow.crash.is_none()
                    {
                        let mut text = self.tr(if g == Game::Fh3 { "crash-question-fh3" } else { "crash-question" });
                        if !r.hint.is_empty() {
                            text = format!("{text}\n\n{}", r.hint);
                        }
                        self.flow.crash = Some((g, c, r));
                        let b = self.message("crash", self.tr("crash-title"), text, &["button-yes", "button-no"]);
                        self.flow.raise(b);
                    }
                }
                CrashMsg::Sent(Ok(())) => {
                    self.crash_handled();
                    self.flow
                        .toasts
                        .push(ToastKind::Info, self.tr("crash-title"), self.tr("crash-sent"), gui::I_FLAG);
                }
                CrashMsg::Sent(Err(e)) => {
                    let text = self.strings.tr_args("crash-not-sent", &[("error", FluentValue::from(e))]);
                    let b = self.message("crash-failed", self.tr("crash-title"), text, &["button-try-again", "button-cancel"]);
                    self.flow.raise(b);
                }
            }
        }
        let mut moving = false;
        if let Some(b) = self.flow.boxes.front_mut() {
            moving |= b.tick(clock);
            for s in std::mem::take(&mut b.sounds) {
                self.sounds.play(&s);
            }
            // an answered box goes at once (guide.cpp box_done); the next one waiting opens
            if let Some(a) = b.take_answer() {
                let (tag, text) = (b.tag.clone(), b.text.clone());
                self.answered(&tag, &text, a, ctx);
                self.flow.boxes.pop_front();
                moving = true;
            }
        }
        // the Encore theme's toasts are the FH2MP Guide's own (toast.rs draw_encore), in its colours
        self.flow.toasts.encore = self.theme.encore.then_some(self.theme.guide);
        moving |= self.flow.toasts.tick(clock);
        for s in std::mem::take(&mut self.flow.toasts.sounds) {
            self.sounds.play(&s);
        }
        if self.flow.toasts.showing().is_some() {
            ctx.request_repaint();
        }
        moving
    }
}

impl Dash {
    /// Game Details' save tiles: Backups opens the backups' folder; Import and Export ask first (the copy replaces a profile; both sides
    /// are backed up before it). Nothing to copy (no account, the account's own save in focus): the inactive sound.
    pub(super) fn save_tile(&mut self, g: Game, a: crate::details::Act) {
        use crate::details::Act;
        let Some(Screen::Details(d)) = self.stack.last() else { return };
        if a == Act::Backups {
            super::reveal(&d.backups_dir());
            return;
        }
        let Some((from, to, name)) = d.save_copy(a) else {
            self.sounds.play("xam/btn_InactiveSelect");
            return;
        };
        let (title, text) = if a == Act::ImportSave {
            (
                self.tr("tile-import-save"),
                self.strings.tr_args("save-import-question", &[("name", FluentValue::from(name))]),
            )
        } else {
            (self.tr("tile-export-save"), self.tr("save-export-question"))
        };
        self.copier.asked = Some((from, to, g));
        let b = self.message("save-copy", title, text, &["button-yes", "button-no"]);
        self.flow.raise(b);
    }

    /// Copy a Save's second list chose where: the Guide's Yes / No box names what is copied where (the save manager's "Replace
    /// destination save?"); Yes copies as Import and Export do.
    pub(super) fn ask_copy(&mut self, a: crate::savecopy::Ask) {
        let text = self.strings.tr_args(
            "save-copy-question",
            &[("from", FluentValue::from(a.from_name)), ("to", FluentValue::from(a.to_name))],
        );
        self.copier.asked = Some((a.from, a.to, a.game));
        let b = self.message("save-copy", self.tr("row-copy-save"), text, &["button-yes", "button-no"]);
        self.flow.raise(b);
    }

    /// Copy a Save's lists close (the copy was said yes to), back onto the Saves page under them.
    fn close_copy_lists(&mut self) {
        if let Some(leaving) = super::close_copy_lists(&mut self.stack) {
            self.fade = Some(Fade {
                t: 0.0,
                leaving: Some(leaving),
                forward: false,
            });
        }
    }

    /// A copy came back: a notification and the saves read again; a refusal Windows would let an administrator past offers that.
    fn save_results(&mut self) {
        let Some((done, game)) = self.copier.done() else {
            return;
        };
        match done {
            crate::savecopy::Done::Copied => {
                if let Some(g) = game {
                    let strings = &self.strings;
                    for sc in self.stack.iter_mut() {
                        if let Screen::Details(d) = sc
                            && d.game == g
                        {
                            d.reload_saves(strings);
                        }
                    }
                }
                let title = self.tr("save-copied");
                self.flow.toasts.push(ToastKind::Saving, title, "", gui::I_SETTINGS);
            }
            crate::savecopy::Done::Refused { cause, admin: true } => {
                let text = format!("{}\n{cause}", self.tr("save-admin-question"));
                let b = self.message("save-admin", self.tr("save-refused-title"), text, &["button-try-admin", "button-cancel"]);
                self.flow.raise(b);
            }
            crate::savecopy::Done::Refused { cause, admin: false } => {
                let b = self.message("save-failed", self.tr("save-refused-title"), cause, &["button-ok"]);
                self.flow.raise(b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_of_the_boxes_toasts_and_progress_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        for id in [
            "state-running",
            "players-online",
            "play-step-azimuth",
            "play-step-server",
            "play-step-shim",
            "play-step-addons",
            "play-step-signin",
            "play-step-cars",
            "play-step-starting",
            "button-cancel",
            "button-ok",
            "button-yes",
            "button-no",
            "button-try-again",
            "button-select",
            "button-back",
            "button-update",
            "crash-title",
            "crash-question",
            "crash-question-fh3",
            "crash-not-sent",
            "crash-sent",
            "notice-title",
            "maintenance-title",
            "update-title",
            "new-server-title",
            "new-server-text",
            "button-pick-gamertag",
            "exit-memory-stop",
            "exit-closed-at-once",
            "online-not-started",
            "button-open-logs",
            "close-title",
            "close-text",
        ] {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }

    #[test]
    fn notes_read_as_sentences() {
        assert_eq!(sentence("kept your progress: Azimuth default"), "Kept your progress: Azimuth default");
        assert_eq!(sentence("  "), "");
    }

    #[test]
    fn a_box_already_waiting_is_not_queued_twice() {
        let mut f = Flow::new(true);
        let b = || {
            MessageBox::new(
                "notice:motd",
                "FH2MP",
                "Voice chat is here.",
                vec!["OK".into()],
                [String::new(), String::new()],
            )
        };
        f.raise(b());
        f.raise(b());
        assert_eq!(f.boxes.len(), 1);
        assert!(f.box_up());
    }
}

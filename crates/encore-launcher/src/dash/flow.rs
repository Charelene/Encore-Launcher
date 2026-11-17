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
    Found(Box<Option<(Crash, Report)>>),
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
    /// The crash whose report is offered, with the report as it will be sent.
    crash: Option<(Crash, Report)>,
    crash_tx: Sender<CrashMsg>,
    crash_rx: Receiver<CrashMsg>,
    /// The dash's clock at the last frame (seconds): the box's and the toast's motion run on it.
    clock: f64,
}

impl Flow {
    pub fn new() -> Flow {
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
            crash_tx,
            crash_rx,
            clock: 0.0,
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

    /// The threads that run beside the dash: the servers' word every 30 s, and a crash from while Encore was closed.
    pub(super) fn start_flow(&mut self, ctx: &egui::Context) {
        let wake = ctx.clone();
        notices::start(self.dev, self.flow.info_tx.clone(), move || wake.request_repaint());
        self.check_crash(ctx);
    }

    /// `--screen msgbox[:n]`, `toast`, `progress`, `running`, `online` (screenshots): the box, the toast, Play's progress, the running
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
            st::SIGN_IN => self.tr("play-step-signin"),
            st::CARS => self.tr("play-step-cars"),
            _ => self.strings.tr_args("play-step-starting", &[("game", FluentValue::from(g.name()))]),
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
            b.draw(s, self.flow.clock);
        }
        self.flow.toasts.draw(s, self.flow.clock);
    }

    /// Looks for a crash of Forza Horizon 2 to offer a report for, on a thread (not in offline mode, not while a game runs).
    fn check_crash(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let (dev, tx, wake) = (self.dev, self.flow.crash_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = crate::cli::fh2(dev, &[]).ok().and_then(|mut f| {
                if f.settings.offline_mode {
                    return None;
                }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0.0, |d| d.as_secs_f64());
                f.crash_offer(now)
            });
            let _ = tx.send(CrashMsg::Found(Box::new(found)));
            wake.request_repaint();
        });
    }

    /// Sends the offered report on a thread.
    fn send_crash(&mut self, ctx: &egui::Context) {
        let Some((_, report)) = &self.flow.crash else { return };
        let (payload, dev, tx, wake) = (report.payload(), self.dev, self.flow.crash_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = crate::cli::fh2(dev, &[])
                .and_then(|f| f.api().map_err(|b| b.message))
                .and_then(|api| api.crash_report(&payload).map_err(|e| encore_core::api::friendly(&e)));
            match &r {
                Ok(v) => tracing::info!(target: "crash", id = %v["id"], "crash.report_sent"),
                Err(e) => tracing::warn!(target: "crash", error = %e, "crash.report_not_sent"),
            }
            let _ = tx.send(CrashMsg::Sent(r.map(|_| ())));
            wake.request_repaint();
        });
    }

    /// The offered crash was answered (sent, or not): nothing up to it is offered again.
    fn crash_handled(&mut self) {
        if let Some((c, _)) = self.flow.crash.take() {
            let dir = encore_core::paths::config_dir(self.dev);
            let mut s = Settings::load(&dir, None, self.dev);
            crashreport::handled(&mut s, &dir, self.dev, &c);
        }
    }

    /// Play refused (`code`, `message`; nothing when the player cancelled).
    fn play_refused(&mut self, g: Game, code: &str, message: String) {
        let b = match code {
            "cancelled" => return,
            "launcher_outdated" if self.update.is_some() => self.message("update", self.tr("update-title"), message, &["button-update", "button-ok"]),
            "launcher_outdated" => self.message("refused", self.tr("update-title"), message, &["button-ok"]),
            "maintenance" => self.message("refused", self.tr("maintenance-title"), message, &["button-ok"]),
            _ => self.message("refused", g.name().to_string(), message, &["button-ok"]),
        };
        self.flow.raise(b);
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
            ("save-copy", Answer::Button(0)) => self.run_save_copy(false, ctx),
            ("save-admin", Answer::Button(0)) => self.run_save_copy(true, ctx),
            ("save-copy" | "save-admin", _) => self.save_copy = None,
            ("crash" | "crash-failed", Answer::Button(0)) => self.send_crash(ctx),
            ("crash" | "crash-failed", _) => self.crash_handled(),
            ("update", Answer::Button(0)) => self.update_from_box(ctx),
            // Settings > Account > Recovery Code: Yes shows the code
            ("recovery-code", Answer::Button(0)) => self.account_flow(crate::screens::AccountFlow::ShowCode),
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
                    self.close_progress();
                    for n in notes {
                        self.flow.toasts.push(ToastKind::Info, g.name(), sentence(&n), gui::I_SETTINGS);
                    }
                }
                PlayMsg::Failed(g, code, message) => {
                    self.close_progress();
                    self.play_refused(g, code, message);
                }
                PlayMsg::Ended(g) => {
                    if g == Game::Fh2 {
                        self.check_crash(ctx);
                    }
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
            // the announcements are read in Home > News (no box at start: the user's call); the tile opens once there is one
            let any = !info.motd.trim().is_empty() || info.hotfix.as_deref().is_some_and(|h| !h.trim().is_empty());
            self.flow.info = info;
            if any {
                self.hub.news_on();
            }
        }
        self.save_results();
        self.picture_results();
        let crash: Vec<CrashMsg> = self.flow.crash_rx.try_iter().collect();
        for m in crash {
            match m {
                CrashMsg::Found(found) => {
                    if let Some((c, r)) = *found
                        && self.flow.crash.is_none()
                    {
                        let mut text = self.tr("crash-question");
                        if !r.hint.is_empty() {
                            text = format!("{text}\n\n{}", r.hint);
                        }
                        self.flow.crash = Some((c, r));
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
        self.save_copy = Some((from, to, g));
        let b = self.message("save-copy", title, text, &["button-yes", "button-no"]);
        self.flow.raise(b);
    }

    /// The copy the box asked about, on a thread (as administrator after Windows refused it).
    fn run_save_copy(&mut self, elevated: bool, ctx: &egui::Context) {
        let Some((from, to, _)) = self.save_copy.clone() else { return };
        let (tx, rx) = channel();
        let wake = ctx.clone();
        crate::savecopy::start(from, to, elevated, tx, move || wake.request_repaint());
        self.save_rx = Some(rx);
    }

    /// A copy came back: a notification and the saves read again; a refusal Windows would let an administrator past offers that.
    fn save_results(&mut self) {
        let Some(done) = self.save_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        self.save_rx = None;
        match done {
            crate::savecopy::Done::Copied => {
                if let Some((_, _, g)) = self.save_copy.take() {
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
                self.save_copy = None;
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
            "crash-not-sent",
            "crash-sent",
            "notice-title",
            "maintenance-title",
            "update-title",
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
        let mut f = Flow::new();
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

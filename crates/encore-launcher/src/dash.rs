//! The dash's window: the 1280 x 720 design surface scaled into it, the backdrop, the hub (hub.rs), the legend, the sounds, and what the
//! pad, the keys and the mouse do. Pictures and sounds come from the 360 asset pack (encore_core::x360): `ENCORE_X360_DIR`, or the cache,
//! or the FH2MP mirror on a thread; until it is there the dash draws without pictures and is silent.
//!
//! Keys: arrows move, Enter or Space is A, Escape is B, Page Up / Page Down are LB / RB, X and Y are X and Y. The mouse focuses what it
//! is over and clicks A.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, FontFamily, Key, epaint::text::FontInsert, epaint::text::InsertFontFamily};
use encore_core::x360::Pack;

use crate::art::{Al, Art, Face, H, R, Surface, W, r, rgb};
use crate::details;
use crate::form::Form;
use crate::hub::{Dir, Hub, Item};
use crate::pad::PadEvent;
use crate::screens;
use crate::sound::Sounds;
use crate::theme::Theme;

/// xur_cook.py: the legend row (LegendScene.xur: origin x 96, the button picture 6 units left of the item, its caption 30 right, 14 pt,
/// white with a 50 % black shadow one unit down and right; the next item 22 units after the caption).
const LEGEND_X: f32 = 96.0;
const LEGEND_Y: f32 = 645.0;
const LEGEND_GLYPH: f32 = 32.0;
const LEGEND_PT: f32 = 14.0;

struct Dash {
    art: Art,
    sounds: Sounds,
    hub: Hub,
    theme: Theme,
    gamertag: String,
    gamerpic: u32,
    screenshot: Option<PathBuf>,
    frames: u32,
    /// The words (labels are message ids, locales/en-US/encore.ftl).
    strings: encore_core::i18n::Strings,
    dev: bool,
    /// The game on Home (Settings::selected_game): what Play Game starts and Y switches.
    selected: Game,
    play: Arc<Mutex<PlayState>>,
    pad: Receiver<PadEvent>,
    pack: Option<Receiver<Result<Pack, String>>>,
    last_pointer: Option<egui::Pos2>,
    /// Wheel movement not yet turned into steps.
    wheel: f32,
    /// The screens open over the hub, the top one in front.
    stack: Vec<Form>,
    fade: Option<Fade>,
    /// `--theme`: that theme whatever the settings say.
    theme_override: Option<String>,
    /// Game Details' threads report here.
    details_tx: std::sync::mpsc::Sender<details::Msg>,
    details_rx: Receiver<details::Msg>,
    /// The server's news headlines for the social page: (title, link).
    news_rx: Receiver<Vec<(String, String)>>,
}

use crate::details::Game;

/// What Play Game is doing, shared with its thread.
#[derive(Clone, PartialEq)]
enum PlayState {
    Idle,
    Starting,
    Running,
    /// Play stopped before the game ran: the reason, for the caption.
    Failed(String),
}

/// Every Play step, then the game; the thread stays while the game runs (FH3's UDP relay lives in it) and cleans up after it.
macro_rules! play_through {
    ($f:expr, $set:expr, $offline:expr) => {{
        let mut f = $f;
        if $offline {
            f.play_offline(false).map_err(|b| b.message)?;
        } else {
            if f.identity.is_none() {
                return Err("No account key on this PC.".to_string());
            }
            for n in f.play(false).map_err(|b| b.message)? {
                tracing::info!(target: "play", note = %n, "note");
            }
        }
        $set(PlayState::Running);
        while f.game_running() {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        f.after_game();
        Ok(())
    }};
}

/// Play (online, or offline for Forza Horizon 2) on a thread of its own.
fn start_play(game: Game, offline: bool, dev: bool, state: Arc<Mutex<PlayState>>, ctx: egui::Context) {
    let set = move |s: PlayState| {
        *state.lock().unwrap_or_else(|e| e.into_inner()) = s;
        ctx.request_repaint();
    };
    set(PlayState::Starting);
    std::thread::spawn(move || {
        let r = (|| -> Result<(), String> {
            match game {
                Game::Fh3 => {
                    let mut f = crate::cli::fh3(dev, &[])?;
                    if f.identity.is_none() {
                        return Err("No account key on this PC.".to_string());
                    }
                    for n in f.play(false).map_err(|b| b.message)? {
                        tracing::info!(target: "play", note = %n, "note");
                    }
                    set(PlayState::Running);
                    while f.game_running() {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                    }
                    f.after_game();
                    Ok(())
                }
                Game::Fh2 => play_through!(crate::cli::fh2(dev, &[])?, set, offline),
            }
        })();
        set(match r {
            Ok(()) => PlayState::Idle,
            Err(e) => {
                tracing::warn!(target: "play", game = game.id(), offline, error = %e, "play.blocked");
                PlayState::Failed(e)
            }
        });
    });
}

/// Options of a run: `--screenshot <file>` draws the dash, saves it and closes; `--theme`, `--page` pick what it shows.
pub struct Options {
    pub dev: bool,
    pub screenshot: Option<PathBuf>,
    pub theme: Option<String>,
    pub page: Option<usize>,
    /// `--screen <tile>`: a settings screen open from the start (`theme`: Preferences > Theme's list).
    pub screen: Option<String>,
}

/// The pack: `ENCORE_X360_DIR`, else the cache if it is complete; else None and `locate` fetches it on a thread.
fn pack_now(dev: bool) -> Option<Pack> {
    if let Some(d) = std::env::var_os("ENCORE_X360_DIR") {
        return Pack::open(std::path::Path::new(&d), false)
            .inspect_err(|e| tracing::warn!(target: "dash", error = %e, "x360.pack_unusable"))
            .ok();
    }
    let dir = encore_core::paths::cache_dir(dev).join("x360").join(encore_core::x360::MANIFEST_SHA256);
    Pack::open(&dir, true).ok()
}

/// Opens the dash.
pub fn run(o: Options) -> eframe::Result {
    let title = if o.dev { "Encore (dev)" } else { "Encore" };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([W, H])
            .with_min_inner_size([640.0, 360.0]),
        ..Default::default()
    };
    let dev = o.dev;
    let config = encore_core::paths::config_dir(dev);
    let settings = encore_core::settings::Settings::load(&config, Some(&encore_core::keystore::config_dir(dev)), dev);
    let strings = encore_core::i18n::Strings::new(&settings.language);
    tracing::info!(target: "i18n", locale = strings.locale, setting = %settings.language, "i18n.locale");
    eframe::run_native(
        title,
        options,
        Box::new(move |cc| {
            let segoe = add_fonts(&cc.egui_ctx);
            let pack = pack_now(dev);
            let pending = if pack.is_none() {
                let (tx, rx) = channel();
                let ctx = cc.egui_ctx.clone();
                let cache = encore_core::paths::cache_dir(dev);
                std::thread::spawn(move || {
                    let r = Pack::locate(&cache, &mut |_, _| {}, &|| false).map_err(|e| e.to_string());
                    if let Err(e) = &r {
                        tracing::warn!(target: "dash", error = %e, effect = "no pictures or sounds", "x360.pack_unavailable");
                    }
                    let _ = tx.send(r);
                    ctx.request_repaint();
                });
                Some(rx)
            } else {
                None
            };
            let (dtx, drx) = channel();
            let (ntx, nrx) = channel();
            {
                let wake = cc.egui_ctx.clone();
                std::thread::spawn(move || {
                    let api = encore_core::api::Api::for_channel(dev);
                    match api.home() {
                        Ok(h) => {
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_or(0.0, |d| d.as_secs_f64());
                            let news: Vec<(String, String)> = encore_core::home::cards(&h, now, "FH2MP", "https://forza.scuffed.af")
                                .into_iter()
                                .filter(|c| c.kind == "news")
                                .map(|c| (c.title, c.url))
                                .collect();
                            let _ = ntx.send(news);
                            wake.request_repaint();
                        }
                        Err(e) => tracing::warn!(target: "dash", error = %e, "dash.home_unavailable"),
                    }
                });
            }
            let (ptx, prx) = channel();
            let wake = cc.egui_ctx.clone();
            crate::pad::start(ptx, move || wake.request_repaint(), move || crate::pad::in_front(title));
            let mut hub = Hub::new(crate::hub::pages());
            if let Some(p) = o.page.filter(|p| *p < hub.pages.len()) {
                hub.set_focus(Item::Tile(p, 0));
                hub.sounds.clear();
                hub.snap_camera();
            }
            let mut stack = Vec::new();
            if let Some(id) = o.screen.as_deref() {
                let c = screens::Ctx { dev, strings: &strings };
                let f = if id == "details" {
                    let g = Game::from_id(&settings.selected_game);
                    let wake = cc.egui_ctx.clone();
                    details::load(g, dev, dtx.clone(), move || wake.request_repaint());
                    Some(details::form(g, &strings))
                } else if id == "theme" {
                    Some(screens::theme_list(&c))
                } else {
                    screens::for_tile(&c, id)
                };
                if let Some(f) = f {
                    stack.push(f);
                }
            }
            Ok(Box::new(Dash {
                art: Art::new(pack.clone(), segoe),
                sounds: Sounds::new(pack, settings.sounds && o.screenshot.is_none()),
                hub,
                theme: Theme::named(o.theme.as_deref().unwrap_or(&settings.theme)),
                gamertag: settings.gamertag.clone(),
                gamerpic: settings.gamerpic,
                screenshot: o.screenshot,
                frames: 0,
                strings,
                dev,
                selected: Game::from_id(&settings.selected_game),
                play: Arc::new(Mutex::new(PlayState::Idle)),
                pad: prx,
                pack: pending,
                last_pointer: None,
                wheel: 0.0,
                stack,
                fade: None,
                theme_override: o.theme.clone(),
                details_tx: dtx,
                details_rx: drx,
                news_rx: nrx,
            }))
        }),
    )
}

/// Segoe UI and Segoe UI Light from Windows, the stand-ins for the 360's Xbox TC and Segoe Xbox Light. -> whether they were found.
fn add_fonts(ctx: &egui::Context) -> bool {
    let dir = std::env::var("WINDIR").map(|w| PathBuf::from(w).join("Fonts")).unwrap_or_default();
    let mut found = true;
    for (file, family) in [("segoeuil.ttf", "light"), ("segoeui.ttf", "regular")] {
        match std::fs::read(dir.join(file)) {
            Ok(bytes) => ctx.add_font(FontInsert::new(
                file,
                egui::FontData::from_owned(bytes),
                vec![InsertFontFamily {
                    family: FontFamily::Name(family.into()),
                    priority: egui::epaint::text::FontPriority::Highest,
                }],
            )),
            Err(_) => found = false,
        }
    }
    found
}

impl Dash {
    fn busy(&self) -> bool {
        matches!(
            *self.play.lock().unwrap_or_else(|e| e.into_inner()),
            PlayState::Starting | PlayState::Running
        )
    }

    /// Y on Home: the other game, remembered in the settings. Not while a game is starting or running.
    fn switch_game(&mut self) {
        if self.busy() {
            return;
        }
        self.selected = if self.selected == Game::Fh2 { Game::Fh3 } else { Game::Fh2 };
        *self.play.lock().unwrap_or_else(|e| e.into_inner()) = PlayState::Idle;
        self.sounds.play("cue/snd_buttonselect"); // legend_Y
        let config = encore_core::paths::config_dir(self.dev);
        let mut s = encore_core::settings::Settings::load(&config, Some(&encore_core::keystore::config_dir(self.dev)), self.dev);
        s.selected_game = self.selected.id().into();
        if let Err(e) = s.save(&config) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
    }

    /// The caption of page `p`'s panel: the selected game's name, or what Play Game is doing.
    fn panel_caption(&self, _p: usize) -> [String; 2] {
        let name = self.selected.name();
        let game = [("game", encore_core::i18n::FluentValue::from(name))];
        let line = match &*self.play.lock().unwrap_or_else(|e| e.into_inner()) {
            PlayState::Idle => name.to_string(),
            PlayState::Starting => self.strings.tr_args("play-starting", &game),
            PlayState::Running => self.strings.tr_args("play-running", &game),
            PlayState::Failed(why) => why.clone(),
        };
        [line, String::new()]
    }

    fn act(&mut self, it: Item, ctx: &egui::Context) {
        match self.hub.tile_id(it) {
            Some("play") if it.page() == 0 => {
                if !self.busy() {
                    start_play(self.selected, false, self.dev, self.play.clone(), ctx.clone());
                }
            }
            Some("exit") => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Some(id) if it.page() == 3 => {
                let c = screens::Ctx {
                    dev: self.dev,
                    strings: &self.strings,
                };
                if let Some(f) = screens::for_tile(&c, id) {
                    self.open(f);
                }
            }
            None if self.hub.news_link(it).is_some() => {
                let url = self.hub.news_link(it).unwrap_or_default().to_string();
                open_link(&url);
            }
            other => tracing::info!(target: "dash", item = ?it, tile = other.unwrap_or("panel"), "dash.no_screen_yet"),
        }
    }

    /// A screen opens over the hub or over another screen (XB360_DASH Navigator::BeginTransition, forward).
    fn open(&mut self, f: Form) {
        self.stack.push(f);
        self.fade = Some(Fade {
            t: 0.0,
            leaving: None,
            forward: true,
        });
    }

    /// Back one screen (the same movement played backwards).
    fn back(&mut self) {
        let Some(f) = self.stack.pop() else { return };
        self.sounds.play("cue/snd_buttonback"); // legend_B
        self.fade = Some(Fade {
            t: 0.0,
            leaving: Some(f),
            forward: false,
        });
    }

    /// After a choice: back to the screen that offered it, rebuilt so it shows the new value, and the dash takes up the new settings.
    fn chosen(&mut self) {
        let mut leaving = None;
        while self
            .stack
            .last()
            .is_some_and(|f| f.tag.starts_with("folder:") || f.tag.starts_with("choice:"))
        {
            let f = self.stack.pop();
            if leaving.is_none() {
                leaving = f;
            }
        }
        self.fade = Some(Fade {
            t: 0.0,
            leaving,
            forward: false,
        });
        self.apply_settings();
        if let Some(top) = self.stack.last() {
            let (tag, focus) = (top.tag.clone(), top.focus);
            let c = screens::Ctx {
                dev: self.dev,
                strings: &self.strings,
            };
            if let Some(mut f) = screens::for_tile(&c, &tag) {
                f.set_focus(focus);
                f.sounds.clear();
                if let Some(last) = self.stack.last_mut() {
                    *last = f;
                }
            }
        }
    }

    fn apply_settings(&mut self) {
        let c = screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
        };
        let s = c.settings();
        if self.theme_override.is_none() {
            self.theme = Theme::named(&s.theme);
        }
        self.sounds.on = s.sounds && self.screenshot.is_none();
        self.gamerpic = s.gamerpic;
        self.gamertag = s.gamertag.clone();
        if encore_core::i18n::pick(&s.language) != self.strings.locale {
            self.strings = encore_core::i18n::Strings::new(&s.language);
        }
    }

    /// X on Home: the game's details; its setup is read on a thread.
    fn open_details(&mut self, g: Game, ctx: &egui::Context) {
        self.sounds.play("cue/snd_buttonselect"); // legend_X
        self.open(details::form(g, &self.strings));
        let wake = ctx.clone();
        details::load(g, self.dev, self.details_tx.clone(), move || wake.request_repaint());
    }

    fn details_row(&mut self, g: Game, row: usize, ctx: &egui::Context) {
        let Some(key) = self.stack.last().and_then(|f| f.rows.get(row)).map(|r| r.key.clone()) else {
            return;
        };
        match key.as_str() {
            "play" | "offline" => {
                if !self.busy() {
                    self.selected = g;
                    start_play(g, key == "offline", self.dev, self.play.clone(), ctx.clone());
                }
            }
            "install" => {
                if let Some(r) = self.stack.last_mut().and_then(|f| f.rows.get_mut(row)) {
                    r.value = Some(
                        self.strings
                            .tr_args("install-progress", &[("percent", encore_core::i18n::FluentValue::from(0))]),
                    );
                    r.enabled = false;
                }
                if let Some(f) = self.stack.last_mut() {
                    f.resync();
                }
                let wake = ctx.clone();
                details::install(g, self.dev, self.details_tx.clone(), move || wake.request_repaint());
            }
            _ => {}
        }
    }

    /// What Game Details' threads found, into its screen if it is open; what Play is doing, into its Play row.
    fn details_messages(&mut self) {
        let msgs: Vec<details::Msg> = self.details_rx.try_iter().collect();
        for m in msgs {
            let g = match &m {
                details::Msg::Status(g, _) | details::Msg::Progress(g, ..) | details::Msg::Installed(g, _) => *g,
            };
            let tag = details::tag(g);
            let Some(f) = self.stack.iter_mut().find(|f| f.tag == tag) else {
                continue;
            };
            match m {
                details::Msg::Status(_, lines) => details::set_status(f, &lines, &self.strings),
                details::Msg::Progress(_, done, total) => {
                    let pct = (done * 100).checked_div(total).unwrap_or(0) as i64;
                    if let Some(r) = f.rows.iter_mut().find(|r| r.key == "install") {
                        r.value = Some(
                            self.strings
                                .tr_args("install-progress", &[("percent", encore_core::i18n::FluentValue::from(pct))]),
                        );
                    }
                }
                details::Msg::Installed(_, r) => {
                    if let Some(row) = f.rows.iter_mut().find(|r| r.key == "install") {
                        row.enabled = true;
                        row.value = Some(match r {
                            Ok(notes) if notes.is_empty() => self.strings.tr("install-done"),
                            Ok(notes) => notes.join(" "),
                            Err(e) => e,
                        });
                    }
                    f.resync();
                }
            }
        }
        let caption = self.panel_caption(0)[0].clone();
        let idle = matches!(*self.play.lock().unwrap_or_else(|e| e.into_inner()), PlayState::Idle);
        if let Some(f) = self.stack.last_mut()
            && f.tag.starts_with("details:")
            && let Some(r) = f.rows.iter_mut().find(|r| r.key == "play")
        {
            r.value = (!idle).then_some(caption);
        }
    }

    fn input(&mut self, ctx: &egui::Context, pointer: Option<egui::Pos2>, hit: Hit, clicked: bool) {
        let mut events: Vec<PadEvent> = self.pad.try_iter().collect();
        ctx.input(|i| {
            for (k, e) in [
                (Key::ArrowUp, PadEvent::Up),
                (Key::ArrowDown, PadEvent::Down),
                (Key::ArrowLeft, PadEvent::Left),
                (Key::ArrowRight, PadEvent::Right),
                (Key::Enter, PadEvent::A),
                (Key::Space, PadEvent::A),
                (Key::Escape, PadEvent::B),
                (Key::Backspace, PadEvent::B),
                (Key::X, PadEvent::X),
                (Key::Y, PadEvent::Y),
                (Key::PageUp, PadEvent::Lb),
                (Key::PageDown, PadEvent::Rb),
                (Key::Q, PadEvent::Lb),
                (Key::E, PadEvent::Rb),
            ] {
                if i.key_pressed(k) {
                    events.push(e);
                }
            }
            // the mouse's right button and its back button are B
            if self.screenshot.is_none() && (i.pointer.secondary_clicked() || i.pointer.button_clicked(egui::PointerButton::Extra1)) {
                events.push(PadEvent::B);
            }
            // the wheel: one step per notch; on the hub it slides the pages (up = left), in a list it moves the focus
            if self.screenshot.is_none() {
                for ev in &i.raw.events {
                    if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                        let k = match unit {
                            egui::MouseWheelUnit::Line => WHEEL_NOTCH,
                            egui::MouseWheelUnit::Page => WHEEL_NOTCH * 3.0,
                            egui::MouseWheelUnit::Point => 1.0,
                        };
                        self.wheel += k * if delta.y.abs() >= delta.x.abs() { -delta.y } else { delta.x };
                    }
                }
            }
        });
        while self.wheel.abs() >= WHEEL_NOTCH {
            let fwd = self.wheel > 0.0;
            self.wheel -= WHEEL_NOTCH.copysign(self.wheel);
            events.push(match (self.stack.is_empty(), fwd) {
                (true, true) => PadEvent::Rb,
                (true, false) => PadEvent::Lb,
                (false, true) => PadEvent::Down,
                (false, false) => PadEvent::Up,
            });
        }
        for e in events {
            if let Some(f) = self.stack.last_mut() {
                match e {
                    PadEvent::Up => f.step(false),
                    PadEvent::Down => f.step(true),
                    PadEvent::A => f.press(),
                    PadEvent::B => self.back(),
                    PadEvent::X if f.tag.starts_with("folder:") => {
                        let c = screens::Ctx {
                            dev: self.dev,
                            strings: &self.strings,
                        };
                        if let screens::Outcome::Back = screens::choose_folder(&c, f) {
                            self.sounds.play("cue/snd_buttonselect"); // legend_X
                            self.chosen();
                        }
                    }
                    _ => {}
                }
                continue;
            }
            match e {
                PadEvent::Up => self.hub.go(Dir::Up),
                PadEvent::Down => self.hub.go(Dir::Down),
                PadEvent::Left => self.hub.go(Dir::Left),
                PadEvent::Right => self.hub.go(Dir::Right),
                PadEvent::Lb => self.hub.shoulder(false),
                PadEvent::Rb => self.hub.shoulder(true),
                PadEvent::A => self.hub.press(),
                PadEvent::Y if self.hub.focus.page() == 0 => self.switch_game(),
                PadEvent::X if self.hub.focus.page() == 0 => self.open_details(self.selected, ctx),
                _ => {}
            }
        }
        // the mouse: what it moves onto takes the focus, a click on the focused item is A
        if let Some(pos) = pointer.filter(|_| self.screenshot.is_none()) {
            let moved = self.last_pointer.is_some_and(|l| l != pos);
            self.last_pointer = Some(pos);
            match (hit, self.stack.last_mut()) {
                (Hit::Row(i), Some(f)) => {
                    if moved {
                        f.set_focus(i);
                    }
                    if clicked && f.focus == i {
                        f.press();
                    }
                }
                (Hit::Hub(h), None) => {
                    if moved {
                        self.hub.set_focus(h);
                    }
                    if clicked && h == self.hub.focus {
                        self.hub.press();
                    }
                }
                _ => {}
            }
        }
    }

    fn legend(&self, s: &Surface) {
        let items = match self.stack.last() {
            Some(f) => f.legend.clone(),
            None => self.hub.legend(),
        };
        let mut x = LEGEND_X;
        for (pic, id) in items {
            let label = self.strings.tr(id);
            s.image(pic, r(x - 6.0, LEGEND_Y, LEGEND_GLYPH, LEGEND_GLYPH), rgb(255, 255, 255), 1.0);
            let w = s.text(
                &label,
                r(x + 30.0, LEGEND_Y, 512.0, LEGEND_GLYPH),
                LEGEND_PT,
                Face::Regular,
                self.theme.legend,
                [15, 15, 15, 127],
                Al::Start,
                Al::Center,
                1.0,
            );
            x += 30.0 + w + 22.0;
        }
    }
}

/// Wheel movement (points) that makes one step: a notch of a Windows mouse wheel.
const WHEEL_NOTCH: f32 = 50.0;

/// What the pointer is over.
#[derive(Clone, Copy)]
enum Hit {
    None,
    Hub(Item),
    Row(usize),
}

/// A screen change in flight, as XB360_DASH's Navigator plays one: `t` 0 -> 1 over 0.28 s, smoothstepped; the shallower of the two
/// screens (the hub is the shallowest) moves toward the viewer to 1.12 and fades, the deeper one only fades; going back is the same
/// movement backwards. `leaving`: the screen going away when going back.
struct Fade {
    t: f32,
    leaving: Option<Form>,
    forward: bool,
}

const TRANSITION_SECONDS: f32 = 0.28;
const TRANSITION_ZOOM: f32 = 1.12;

/// One screen of a transition: the hub or a form.
#[derive(Clone, Copy)]
enum Layer<'a> {
    Hub,
    Form(&'a Form),
}

/// Opens a news link in the browser (https only, as the server's cards carry).
fn open_link(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let r = if cfg!(windows) {
        std::process::Command::new("explorer").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = r {
        tracing::warn!(target: "dash", error = %e, "dash.link_not_opened");
    }
}

impl eframe::App for Dash {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = if self.theme.glass {
            Color32::BLACK
        } else {
            Color32::from_rgb(0x15, 0x16, 0x1f)
        };
        c.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.pack
            && let Ok(r) = rx.try_recv()
        {
            self.pack = None;
            if let Ok(p) = r {
                self.art = Art::new(Some(p.clone()), self.art.segoe);
                let on = self.sounds.on;
                self.sounds = Sounds::new(Some(p), on);
            }
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let mut moving = self.hub.tick(dt);
        for name in std::mem::take(&mut self.hub.sounds) {
            self.sounds.play(&name);
        }
        if let Some(it) = self.hub.activated.take() {
            self.act(it, ctx);
        }
        if let Some(f) = self.stack.last_mut() {
            moving |= f.tick(dt);
            let sounds = std::mem::take(&mut f.sounds);
            let done = f.activated.take();
            for name in sounds {
                self.sounds.play(&name);
            }
            let details = self.stack.last().and_then(|f| f.tag.strip_prefix("details:").map(Game::from_id));
            if let (Some(row), Some(g)) = (done, details) {
                self.details_row(g, row, ctx);
            } else if let Some(row) = done {
                let c = screens::Ctx {
                    dev: self.dev,
                    strings: &self.strings,
                };
                let outcome = match self.stack.last() {
                    Some(f) => screens::act(&c, f, row),
                    None => screens::Outcome::Nothing,
                };
                match outcome {
                    screens::Outcome::Open(next) => self.open(*next),
                    screens::Outcome::Back => self.chosen(),
                    screens::Outcome::Nothing => {}
                }
            }
        }
        self.details_messages();
        if let Ok(news) = self.news_rx.try_recv() {
            self.hub.set_news(news);
        }
        if let Some(fd) = &mut self.fade {
            fd.t += dt / TRANSITION_SECONDS;
            moving = true;
            if fd.t >= 1.0 {
                self.fade = None;
            }
        }
        if moving || self.busy() || self.pack.is_some() {
            ctx.request_repaint();
        }
        if let Some(path) = self.screenshot.clone() {
            self.frames += 1;
            // the hub's arrival (46 frames) has played out
            if self.frames == 90 {
                let c = ctx.clone();
                ctx.request_screenshot(move |image| {
                    save_png(&path, &image);
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                    c.request_repaint();
                });
            } else if self.frames < 90 {
                ctx.request_repaint();
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let full = ui.max_rect();
        let sc = (full.width() / W).min(full.height() / H);
        let origin = full.center() - egui::Vec2::new(W, H) * sc / 2.0;
        let surface = egui::Rect::from_min_size(origin, egui::Vec2::new(W, H) * sc);
        let ctx = ui.ctx().clone();
        let (pointer, clicked) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_clicked()));
        let hit = {
            let s = Surface {
                p: ui.painter().with_clip_rect(surface),
                origin,
                s: sc,
                art: &self.art,
                ctx: ctx.clone(),
            };
            s.gradient(R { x: 0.0, y: 0.0, w: W, h: H }, &self.theme.backdrop, -90.0, 1.0);
            // the canvas's vignette over the backdrop: clear to half way, black at 38 % at the far corners, about (640, 396)
            s.radial(
                R {
                    x: 640.0 - 905.0,
                    y: 396.0 - 560.0,
                    w: 1810.0,
                    h: 1120.0,
                },
                &[(0.0, [0, 0, 0, 0]), (0.5, [0, 0, 0, 0]), (1.0, [0, 0, 0, 97])],
                1.0,
            );
            let tr = |id: &str| self.strings.tr(id);
            let caption = |p: usize| self.panel_caption(p);
            let current = self.stack.last().map(Layer::Form).unwrap_or(Layer::Hub);
            let draw = |l: Layer, scale: f32, alpha: f32| match l {
                Layer::Hub => self
                    .hub
                    .draw(&s, &self.theme, &tr, &self.gamertag, self.gamerpic, &caption, (scale, alpha)),
                Layer::Form(f) => f.draw(&s.zoomed(scale), &self.theme, alpha),
            };
            match &self.fade {
                Some(fd) => {
                    let t = fd.t.clamp(0.0, 1.0);
                    let e = t * t * (3.0 - 2.0 * t);
                    let outgoing = match &fd.leaving {
                        Some(f) => Layer::Form(f),
                        None if self.stack.len() >= 2 => Layer::Form(&self.stack[self.stack.len() - 2]),
                        None => Layer::Hub,
                    };
                    let (shallow, deep) = if fd.forward { (outgoing, current) } else { (current, outgoing) };
                    let zoom = if fd.forward {
                        1.0 + (TRANSITION_ZOOM - 1.0) * e
                    } else {
                        TRANSITION_ZOOM - (TRANSITION_ZOOM - 1.0) * e
                    };
                    let (sa, da) = if fd.forward { (1.0 - e, e) } else { (e, 1.0 - e) };
                    draw(deep, 1.0, da);
                    draw(shallow, zoom, sa);
                }
                None => draw(current, 1.0, 1.0),
            }
            self.legend(&s);
            match pointer.map(|p| s.design(p)) {
                Some((x, y)) => match self.stack.last() {
                    Some(f) => f.hit(x, y).map(Hit::Row).unwrap_or(Hit::None),
                    None => self.hub.hit(&s, &tr, x, y).map(Hit::Hub).unwrap_or(Hit::None),
                },
                None => Hit::None,
            }
        };
        self.input(&ctx, pointer, hit, clicked);
    }
}

fn save_png(path: &std::path::Path, image: &Arc<egui::ColorImage>) {
    let [w, h] = image.size;
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    match image::RgbaImage::from_raw(w as u32, h as u32, bytes).map(|img| img.save(path)) {
        Some(Ok(())) => eprintln!("saved {}", path.display()),
        Some(Err(e)) => eprintln!("could not save {}: {e}", path.display()),
        None => eprintln!("could not save {}: the picture has the wrong size", path.display()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_word_on_the_dash_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        let mut used: Vec<&str> = vec![
            "button-select",
            "button-game-details",
            "button-switch-game",
            "play-starting",
            "play-running",
        ];
        for p in crate::hub::pages() {
            used.push(p.name);
            used.extend(p.tiles.iter().map(|t| t.label));
        }
        for id in used {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }
}

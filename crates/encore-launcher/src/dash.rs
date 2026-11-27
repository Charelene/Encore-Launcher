//! The dash's window: the 1280 x 720 design surface scaled into it, the backdrop, the hub (hub.rs), the legend, the sounds, and what the
//! pad, the keys and the mouse do. Pictures and sounds come from the 360 asset pack (encore_core::x360): `ENCORE_X360_DIR`, or the cache,
//! or the FH2MP mirror on a thread; until it is there the dash draws without pictures and is silent.
//!
//! Keys: arrows move, Enter or Space is A, Escape is B, Page Up / Page Down are LB / RB, X and Y are X and Y. The mouse focuses what it
//! is over and clicks A; the window has no frame of its own (window.rs).

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, FontFamily, Key, epaint::text::FontInsert, epaint::text::InsertFontFamily};
use encore_core::x360::Pack;

use crate::art::{Al, Art, Face, H, R, Surface, W, r, rgb};
use crate::details;
use crate::details::Game;
use crate::games::Games;
use crate::hub::{Dir, Hub, Item};
use crate::pad::PadEvent;
use crate::play::PlayState;
use crate::screen::Screen;
use crate::screens;
use crate::sound::Sounds;
use crate::theme::Theme;
use crate::updater::Status;
use crate::window;
use encore_core::i18n::FluentValue;
use encore_core::instance::{Request, Server};
use encore_core::selfupdate::{self, InstallError};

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
    /// The art pack being fetched (art_fetch): true once its pictures are in the cache.
    art_rx: Option<Receiver<bool>>,
    /// The account key being read (read_key): whether there is one; when it was asked for; whether the wait was told; whether the first
    /// run may open when there is none (no screen was asked for at the start).
    key_rx: Option<Receiver<Result<bool, String>>>,
    /// Azimuth being installed (install_azimuth): the folder it went into, or why it did not.
    az_rx: Option<Receiver<Result<String, String>>>,
    /// The first run's setup page opened a list over itself (canvas A0): it reads the settings again once it is back on top.
    flow_waits: bool,
    /// The game the first run's Ready page started, once the flow has closed.
    play_after_flow: Option<Game>,
    key_asked: std::time::Instant,
    key_wait_told: bool,
    first_run_ok: bool,
    last_pointer: Option<egui::Pos2>,
    /// Wheel movement not yet turned into steps.
    wheel: f32,
    /// The screens open over the hub, the top one in front.
    stack: Vec<Screen>,
    fade: Option<Fade>,
    /// `--theme`, `--dash`: that colour and that theme whatever the settings say.
    theme_override: Option<String>,
    dash_override: Option<String>,
    /// Game Details' threads report here.
    details_tx: std::sync::mpsc::Sender<details::Msg>,
    details_rx: Receiver<details::Msg>,
    /// The server's posts (home.rs cards of kind "news"; a picture, when there is one, downloaded and named by its file).
    feed_rx: Receiver<crate::feed::Sources>,
    /// What the servers last said for Home (feed.rs): its carousel and its News.
    feed: crate::feed::Sources,
    /// The items Home > News listed when it opened: its rows read these, whatever a refresh brought since.
    news_shown: Vec<encore_core::home::Card>,
    /// Home's carousel: what is current (feed::spots); empty until the feed came, when the carousel shows the installed games.
    spots: Vec<crate::feed::Spot>,
    /// Every post the server gave, for Home > News and the social page.
    news: Vec<encore_core::home::Card>,
    /// The installed games (Home's carousel until the feed came); the games page's: (name, art id) of every title with a splash.
    /// The input clock at the last frame (seconds), for the carousels' real time.
    clock: Option<f64>,
    home_games: Vec<Game>,
    all_titles: Vec<(&'static str, &'static str)>,
    /// Setup reads still running (a screenshot waits for them, up to 10 s).
    loading: usize,
    started: std::time::Instant,
    shot: bool,
    /// `ENCORE_FRAME_STATS`: frame times to the log (FrameStats).
    stats: Option<FrameStats>,
    /// The hub's pictures are still to be loaded (Hub::pictures).
    preload: bool,
    /// The window's own frame: a drag on its top band.
    window: window::State,
    /// `--hover`: a window button drawn lit.
    hover: Option<window::Button>,
    /// Full screen as the settings want it, to be applied on the next frame (the setting changed, or F11 / Alt+Enter).
    fullscreen: Option<bool>,
    /// Encore's own update (updater.rs, shared with the window around both dashes), the Update Encore row it makes (Settings > System),
    /// and the version a notification already announced, or whose failure a note already showed.
    updater: Option<crate::updater::Updater>,
    update_row: Option<screens::UpdateRow>,
    update_told: Option<String>,
    /// The save manager: the copy a box asks about, and the copy running.
    copier: crate::savecopy::Copier,
    /// The gamer picture being uploaded or removed, and the picture's version last drawn (art::PICTURE_VERSION).
    pic_rx: Option<Receiver<crate::account::Done>>,
    pic_seen: u32,
    /// The avatar editor's pack and data being read for it (avatar.rs): the editor opens when they are there.
    avatar_rx: Option<Receiver<crate::avatar::Msg>>,
    /// The editor's splash while its load runs, for a loading screen opened again (after B) before that load is done.
    avatar_splash: Option<encore_avatar::editor::ui::Splash>,
    /// A saved avatar's upload to the account (avatar.rs).
    avatar_up: Option<Receiver<crate::account::Done>>,
    /// The account the dash is for (settings), whose saved avatar the social page draws.
    xuid: u64,
    /// (account, avatar::PICTURE_VERSION) the social page's avatar was last looked up for.
    avatar_seen: Option<(u64, u32)>,
    /// The social page's live avatar (liveavatar.rs), for the (account, version) in `live_for`; R3 as last read.
    live: Option<crate::liveavatar::Live>,
    live_for: Option<(u64, u32)>,
    r3_down: bool,
    /// The 360's system boxes and notifications over everything, Play's progress, what the servers say (dash/flow.rs).
    flow: flow::Flow,
    /// The `dash` and language settings as last read: the window switches to the Xbox One dash on the one (Both), looks up the
    /// system's fonts for the other.
    dash_style: String,
    language: String,
    /// The community thread (the Guide's chat link, the Lobbies' lobbies) and what it last read (dash/community.rs).
    community: community::State,
    /// The in-game Guide over the dash (dash/guide.rs; Windows), which has Friends, Messages and players' cards there.
    guide: Option<guide::Host>,
}

mod community;
mod flow;
mod guide;

/// `ENCORE_FRAME_STATS=1`: one `dash.frame_stats` line a second in launcher.log, with the frames drawn in it, the time between them and
/// the time the dash spent on them (eframe's cpu_usage: the frame without the wait for the display). `=walk`: the hub's focus also steps
/// right every 0.4 s and back when it can go no further, so the numbers cover tiles changing focus and the pages sliding.
struct FrameStats {
    walk: bool,
    last: std::time::Instant,
    since: std::time::Instant,
    frames: u32,
    gaps: Vec<f32>,
    cpu: Vec<f32>,
    step: f32,
    right: bool,
}

impl FrameStats {
    fn from_env() -> Option<FrameStats> {
        let v = std::env::var("ENCORE_FRAME_STATS").ok()?;
        let now = std::time::Instant::now();
        Some(FrameStats {
            walk: v == "walk",
            last: now,
            since: now,
            frames: 0,
            gaps: Vec::new(),
            cpu: Vec::new(),
            step: 0.0,
            right: true,
        })
    }

    fn frame(&mut self, cpu: Option<f32>) {
        let now = std::time::Instant::now();
        self.gaps.push((now - self.last).as_secs_f32() * 1000.0);
        self.cpu.extend(cpu.map(|c| c * 1000.0));
        self.last = now;
        self.frames += 1;
        if (now - self.since).as_secs_f32() < 1.0 {
            return;
        }
        let stat = |v: &mut Vec<f32>| -> (f32, f32, f32) {
            if v.is_empty() {
                return (0.0, 0.0, 0.0);
            }
            v.sort_by(f32::total_cmp);
            let mean = v.iter().sum::<f32>() / v.len() as f32;
            (mean, v[(v.len() * 95 / 100).min(v.len() - 1)], v[v.len() - 1])
        };
        let (gap_mean, gap_p95, gap_max) = stat(&mut self.gaps);
        let (cpu_mean, cpu_p95, cpu_max) = stat(&mut self.cpu);
        tracing::info!(target: "dash", frames = self.frames, gap_mean_ms = gap_mean, gap_p95_ms = gap_p95, gap_max_ms = gap_max,
            cpu_mean_ms = cpu_mean, cpu_p95_ms = cpu_p95, cpu_max_ms = cpu_max, walk = self.walk, "dash.frame_stats");
        self.since = now;
        self.frames = 0;
        self.gaps.clear();
        self.cpu.clear();
    }
}

/// Options of a run: `--screenshot <file>` draws the dash, saves it and closes; `--theme`, `--page` pick what it shows.
pub struct Options {
    pub dev: bool,
    pub screenshot: Option<PathBuf>,
    pub theme: Option<String>,
    pub page: Option<usize>,
    /// `--screen <tile>`: a settings screen open from the start; `theme`, `type`, `color` (Preferences' lists), `mygames`, `details`,
    /// `details:<page>` (options, saves, setup; FH2's `mods[:installed|browse[:<row>[:act]]]`); `msgbox`, `msgbox:<1-3 buttons>`, `toast`,
    /// `progress`, `running`, `online` (dash/flow.rs, for screenshots).
    pub screen: Option<String>,
    /// `--size <w>x<h>`: the window's size in points (1280 x 720 otherwise).
    pub size: Option<[f32; 2]>,
    /// `--hover min|max|close` (screenshots): that window button drawn lit; `--maximized`: the window opens maximized.
    pub hover: Option<window::Button>,
    pub maximized: bool,
    /// `--carousel <n>` (screenshots): every carousel on its n-th picture.
    pub carousel: Option<usize>,
    /// `--hold <seconds>` (screenshots): the Guide's hold ring drawn as Start held that long (pad::hold_for_screenshot).
    pub hold: Option<f32>,
    /// This Encore is the one of its channel (main.rs): later starts hand their request to it.
    pub instance: Option<Server>,
    /// `--dash 360|xb1|encore` (`--xb1` is `--dash xb1`): that theme whatever the `dash` setting says; xb1 is the Xbox One dash (xb1.rs).
    pub dash: Option<String>,
    /// Encore's own update (updater.rs): started with the window, whichever dash shows.
    pub updater: Option<crate::updater::Updater>,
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

/// The window's and the taskbar's icon: the logo the exe's icon is made from (assets/fh2mp-color-E.svg, rendered at 512).
const ICON_PNG: &[u8] = include_bytes!("../../../assets/fh2mp-color-E.png");

/// Opens the dash.
pub fn run(mut o: Options) -> eframe::Result {
    let instance = o.instance.take();
    let title = if o.dev { "Encore (dev)" } else { "Encore" };
    let icon = eframe::icon_data::from_png_bytes(ICON_PNG)
        .inspect_err(|e| tracing::warn!(target: "dash", error = %e, "window.icon_unusable"))
        .unwrap_or_default();
    let dev = o.dev;
    let config = encore_core::paths::config_dir(dev);
    let settings = encore_core::settings::Settings::load(&config, Some(&encore_core::keystore::config_dir(dev)), dev);
    // full screen as last chosen, and always in Steam's Gaming Mode (a screenshot run keeps its window)
    let gaming = crate::window::gaming_mode();
    let fullscreen = o.screenshot.is_none() && (settings.fullscreen || gaming);
    if gaming {
        tracing::info!(target: "dash", "dash.gaming_mode");
    }
    if o.screenshot.is_none() {
        crate::desktop::install_entry(o.dev, ICON_PNG);
    }
    let size = o.size.unwrap_or([W, H]);
    let mut viewport = egui::ViewportBuilder::default();
    // a screenshot run draws far outside every screen and has no taskbar button: it never shows on the player's desktop
    if o.screenshot.is_some() {
        viewport = viewport.with_position([-32000.0, -32000.0]).with_taskbar(false);
    }
    // A window born full screen is given no size: egui-winit applies a builder's size once more after winit has made the window
    // (apply_viewport_builder_to_window), and on Windows that shrinks the full-screen window back to 1280 x 720 at the screen's
    // corner, still full screen. Both::logic gives it the dash's size the first time it leaves full screen.
    if !fullscreen {
        viewport = viewport.with_inner_size(size);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title(title)
            .with_icon(icon)
            // Wayland: the menu entry (desktop.rs) this window belongs to
            .with_app_id(crate::desktop::app_id(o.dev))
            // no frame: the dash draws its own minimize, maximize and close, and is moved and resized from its own area
            .with_decorations(false)
            .with_maximized(o.maximized)
            .with_fullscreen(fullscreen)
            .with_min_inner_size([640.0, 360.0]),
        ..Default::default()
    };
    // the player's own picture, as last downloaded or uploaded (account.rs keeps it)
    let own = config.join("gamerpic.png");
    crate::art::OWN_PICTURE.store(own.is_file(), std::sync::atomic::Ordering::Relaxed);
    let _ = crate::art::OWN_PICTURE_PATH.set(own);
    let strings = encore_core::i18n::Strings::new(&settings.language);
    tracing::info!(target: "i18n", locale = strings.locale, setting = %settings.language, "i18n.locale");
    eframe::run_native(
        title,
        options,
        Box::new(move |cc| {
            // the avatar editor draws its avatar with the window's own wgpu renderer (avatar.rs)
            crate::avatar::set_render_state(cc.wgpu_render_state.as_ref());
            system_fonts(&cc.egui_ctx, &settings.language);
            // Encore's own update runs beside whichever dash shows (not for screenshots)
            let mut o = o;
            let mark_started = o.screenshot.is_none();
            o.updater = (mark_started && selfupdate::supported()).then(|| crate::updater::Updater::start(dev, cc.egui_ctx.clone()));
            let updater = o.updater.clone();
            let play = Arc::new(Mutex::new(PlayState::Idle));
            if let Some(server) = instance {
                serve_instance(server, cc.egui_ctx.clone(), play.clone());
            }
            let (last, language) = (settings.dash.clone(), settings.language.clone());
            let presence = crate::presence::Presence::start(&language, mark_started);
            let shell = if o.dash.as_deref().unwrap_or(&settings.dash) == "xb1" {
                let segoe = add_fonts(&cc.egui_ctx);
                // ENCORE_XB1_SCREEN=settings[/<category>[/<page>[/<row>]]] opens on Settings (for screenshots)
                let open = std::env::var("ENCORE_XB1_SCREEN").unwrap_or_default();
                Shell::Xb1(Box::new(crate::xb1::Dash::new(
                    settings,
                    config,
                    segoe,
                    o.screenshot.clone(),
                    strings,
                    &open,
                )))
            } else {
                Shell::X360(Box::new(build(&cc.egui_ctx, o, settings, strings, play.clone())))
            };
            Ok(Box::new(Both {
                shell,
                dev,
                play,
                last,
                language,
                windowed: fullscreen.then_some(Windowed { size, seen_full: false }),
                window_logged: None,
                pointer_moved: None,
                updater,
                mark_started,
                guide: None,
                presence,
            }))
        }),
    )
}

/// The 360 dash (the Xbox 360 and Encore themes) with everything it starts: the pack, the threads beside it, the first screen.
fn build(
    ctx: &egui::Context,
    o: Options,
    settings: encore_core::settings::Settings,
    strings: encore_core::i18n::Strings,
    play: Arc<Mutex<PlayState>>,
) -> Dash {
    let dev = o.dev;
    let segoe = add_fonts(ctx);
    let title = if dev { "Encore (dev)" } else { "Encore" };
    // text as XB360_DASH rasterizes it (FontAtlas.cpp, stb_truetype): unhinted, its coverage as the alpha
    ctx.all_styles_mut(|st| {
        st.visuals.text_options.font_hinting = false;
        st.visuals.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Off;
    });
    let pack = pack_now(dev);
    let pending = if pack.is_none() {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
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
        let wake = ctx.clone();
        crate::feed::start(dev, ntx, move || wake.request_repaint());
    }
    let (ptx, prx) = channel();
    let wake = ctx.clone();
    crate::pad::start(ptx, move || wake.request_repaint(), move || crate::pad::in_front(title));
    let theme = Theme::of(o.dash.as_deref().unwrap_or(&settings.dash), o.theme.as_deref().unwrap_or(&settings.theme));
    crate::avatar::set_encore(theme.encore);
    let mut hub = Hub::new(crate::hub::pages(dev));
    if let Some(p) = o.page.filter(|p| *p < hub.pages.len()) {
        hub.start_at(Item::Tile(p, 0));
    }
    let mut stack = Vec::new();
    let mut loading = 0;
    if let Some(id) = o.screen.as_deref() {
        let c = screens::Ctx {
            dev,
            strings: &strings,
            update: None,
        };
        let g = Game::chosen(&settings.selected_game);
        let load = |g: Game| {
            let wake = ctx.clone();
            details::load(g, dev, dtx.clone(), move || wake.request_repaint());
        };
        // `details` or `details:<page>`, or a settings tile
        let sc = if let Some(page) = id.strip_prefix("details") {
            // `details:mods[:installed|browse[:<row>[:act]]]` and `details:saves:copy|from|to|ask...`: the Mods page and Copy a Save are
            // Forza Horizon 2's, whichever game is chosen
            let id = page.trim_start_matches(':');
            let page = details::Page::named(id);
            let g = if page == details::Page::Mods || details::copy_screen(id) {
                Game::Fh2
            } else {
                g
            };
            load(g);
            loading += 1;
            let mut d = details::Details::new(g, &strings, dev, &settings.gamertag, settings.gamerpic, page);
            d.screen(id);
            stack.push(Screen::Details(Box::new(d)));
            stack.extend(copy_lists(&c, &settings, id));
            None
        } else if matches!(id, "theme" | "type" | "color") {
            Some(Screen::Form(Box::new(screens::theme_list(&c, id))))
        } else if let Some(flow) = sample_flow(id, dev, &strings) {
            // the account flows on the HUD: `firstrun`, `firstrun:<scene>`, `rename`, `showcode` (over Account)
            if matches!(id, "rename" | "showcode") {
                stack.extend(screens::for_tile(&c, "account").map(|f| Screen::Form(Box::new(f))));
            }
            Some(flow)
        } else if id == "recovery-question" {
            stack.extend(screens::for_tile(&c, "account").map(|f| Screen::Form(Box::new(f))));
            None
        } else if id == "gamerpic" {
            Some(Screen::Form(Box::new(screens::gamerpic_grid(&c, &settings))))
        } else if id == "avatar-loading" {
            // the editor's loading screen: its splash, from the pack's first files
            let splash = crate::avatar::splash(ctx, dev).map_err(|e| tracing::warn!(target: "avatar", error = %e, "avatar.no_splash"));
            Some(Screen::Avatar(Box::new(crate::avatar::Avatar::loading(splash.ok()))))
        } else if id == "avatar-editor" {
            // the pack from ENCORE_AVATAR_DIR or the cache, read here: a screenshot waits for nothing else
            match crate::avatar::load(dev, settings.xuid) {
                // made before the dash's own sound: for the rate its output will run at (sound::output_rate)
                Ok(l) => Some(Screen::Avatar(Box::new(crate::avatar::Avatar::new(
                    ctx,
                    l,
                    crate::sound::output_rate(),
                    &settings.gamertag,
                )))),
                Err(e) => {
                    tracing::warn!(target: "avatar", error = %e, "avatar.not_loaded");
                    None
                }
            }
        } else if id == "news" || id.starts_with("reader:") {
            sample_news(&c, id)
        } else if let Some(key) = id.strip_prefix("toggle:") {
            Some(Screen::Form(Box::new(screens::toggle_form(&c, &settings, key))))
        } else {
            screens::for_tile(&c, id).map(|f| Screen::Form(Box::new(f)))
        };
        if let Some(sc) = sc {
            stack.push(sc);
        }
    }
    if !stack.is_empty() {
        hub.skip_intro();
    }
    // the account key is read on a thread once the window is up (read_key): with none on this PC the first run opens then, over Home
    let first_run_ok = stack.is_empty() && o.screenshot.is_none();
    let key_rx = o.screenshot.is_none().then(|| read_key(dev, ctx.clone()));
    if o.screenshot.is_none() {
        crate::sound::fetch_ach_sound(dev);
    }
    let mut dash = Dash {
        art: Art::new(pack.clone(), segoe).with_art_dir(Some(art_dir(dev))),
        sounds: Sounds::new(pack, settings.sounds && o.screenshot.is_none(), dev),
        hub,
        theme,
        gamertag: settings.gamertag.clone(),
        gamerpic: settings.gamerpic,
        screenshot: o.screenshot,
        frames: 0,
        strings,
        dev,
        selected: Game::chosen(&settings.selected_game),
        play,
        pad: prx,
        pack: pending,
        art_rx: art_fetch(dev, ctx.clone()),
        key_rx,
        az_rx: None,
        flow_waits: false,
        play_after_flow: None,
        key_asked: std::time::Instant::now(),
        key_wait_told: false,
        first_run_ok,
        last_pointer: None,
        wheel: 0.0,
        stack,
        fade: None,
        theme_override: o.theme.clone(),
        dash_override: o.dash.clone(),
        details_tx: dtx,
        details_rx: drx,
        feed_rx: nrx,
        feed: crate::feed::Sources::default(),
        news_shown: Vec::new(),
        spots: Vec::new(),
        news: Vec::new(),
        clock: None,
        home_games: Vec::new(),
        all_titles: Vec::new(),
        loading,
        started: std::time::Instant::now(),
        shot: false,
        stats: FrameStats::from_env(),
        preload: true,
        window: window::State::default(),
        hover: o.hover,
        fullscreen: None,
        updater: o.updater.clone(),
        update_row: None,
        update_told: None,
        copier: Default::default(),
        pic_rx: None,
        avatar_rx: None,
        avatar_splash: None,
        avatar_up: None,
        xuid: settings.xuid,
        avatar_seen: None,
        live: None,
        live_for: None,
        r3_down: false,
        pic_seen: 0,
        flow: flow::Flow::new(settings.discord_presence),
        community: community::State::default(),
        guide: guide::start(
            dev,
            &settings,
            o.dash.as_deref().unwrap_or(&settings.dash),
            o.theme.as_deref().unwrap_or(&settings.theme),
        ),
        dash_style: settings.dash.clone(),
        language: settings.language.clone(),
    };
    dash.fill_carousels();
    // `--screen home`: Home with what the servers said on 2026-11-26
    if o.screen.as_deref() == Some("home") {
        dash.feed = crate::feed::sample();
        dash.news = crate::feed::news(&dash.feed, screens::unix_now());
        dash.refresh_news();
        // and the header's counts as a signed-in player's
        dash.hub.status = Some(crate::hub::Status {
            friends_online: 1,
            unread: 0,
            gamerscore: Some(136_779),
        });
    }
    if let Some(n) = o.carousel {
        dash.hub.carousels.values_mut().for_each(|c| c.show(n));
    }
    if let Some(s) = o.hold {
        crate::pad::hold_for_screenshot(s);
    }
    if o.screen.as_deref() == Some("mygames") {
        let g = dash.my_games(None);
        dash.hub.skip_intro();
        dash.stack.push(Screen::MyGames(Box::new(g)));
    }
    if dash.screenshot.is_none() {
        dash.start_flow(ctx);
    } else if let Some(name) = o.screen.as_deref() {
        dash.demo(name);
    }
    dash
}

/// The dash on screen: Encore's (the Xbox 360 and Encore themes) or the Xbox One one (xb1.rs, Trinculo54's).
enum Shell {
    X360(Box<Dash>),
    Xb1(Box<crate::xb1::Dash>),
}

/// Holds whichever dash is showing (Trinculo54's wrapper, from the Xbox One dash's merge): when the `dash` setting is changed to the other
/// one, that dash takes over at once, opened on its own settings, with the settings as they are.
struct Both {
    shell: Shell,
    dev: bool,
    play: Arc<Mutex<PlayState>>,
    /// The `dash` setting as last seen: a change to it is what switches (`--xb1` with "360" saved stays until it is changed).
    last: String,
    /// The Language setting the system's fonts were last looked up for (system_fonts).
    language: String,
    /// A window born full screen has no windowed size of its own (run): it gets this one once it has been full screen and leaves it.
    windowed: Option<Windowed>,
    /// (full screen, the window's size while full screen) as last logged.
    window_logged: Option<(bool, Option<egui::Vec2>)>,
    /// When the mouse last moved (Gaming Mode hides the pointer [`crate::window::POINTER_IDLE`] after it).
    pointer_moved: Option<std::time::Instant>,
    /// Encore's own update (updater.rs), handed to each dash the window switches to.
    updater: Option<crate::updater::Updater>,
    /// The first frame is still to be drawn: then this version is proven for the stub (selfupdate::app_started).
    mark_started: bool,
    /// The Guide over the dash while the Xbox One dash shows: a process starts the Guide once (encore-guide STARTED, dash_host.cpp
    /// g_started), so the 360 dash's is kept here and handed to the next one rather than dropped with it (FH2MP #537: after 360 > Xbox
    /// One > 360 the Guide button did nothing until Encore was started again).
    guide: Option<guide::Host>,
    /// Discord Rich Presence (presence.rs), fed by whichever dash is showing.
    presence: crate::presence::Presence,
}

/// The size a window born full screen gets when it first leaves full screen, in points.
struct Windowed {
    size: [f32; 2],
    /// The window has been seen full screen (on Wayland it may not be on the first frames yet).
    seen_full: bool,
}

impl Both {
    /// The window's own size the first time a window born full screen leaves it, and a log line each time full screen comes or goes
    /// and of the size it settles on.
    fn follow_window(&mut self, ctx: &egui::Context) {
        let (full, inner, monitor) = ctx.input(|i| {
            let v = i.viewport();
            (v.fullscreen.unwrap_or(false), v.inner_rect.map(|r| r.size()), v.monitor_size)
        });
        if let Some(w) = &mut self.windowed {
            if full {
                w.seen_full = true;
            } else if w.seen_full {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(w.size.into()));
                self.windowed = None;
            }
        }
        let now = (full, inner.filter(|_| full));
        if self.window_logged != Some(now) {
            self.window_logged = Some(now);
            let [iw, ih] = inner.map_or([0.0; 2], |s| [s.x, s.y]);
            let [mw, mh] = monitor.map_or([0.0; 2], |s| [s.x, s.y]);
            tracing::info!(target: "dash", full, width = iw, height = ih, screen_width = mw, screen_height = mh, "window.state");
        }
    }

    /// Gaming Mode: the pointer only while the mouse (a Deck's trackpad) is in use. gamescope draws a large default pointer over a window
    /// that shows one, and the pad, which drives the dash there, has no use for it. Called after the dash has drawn, as the dash sets its
    /// own pointer shapes.
    fn follow_pointer(&mut self, ctx: &egui::Context) {
        if !crate::window::gaming_mode() {
            return;
        }
        let now = std::time::Instant::now();
        if ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_pressed()) {
            self.pointer_moved = Some(now);
        }
        match self.pointer_moved.map(|t| now.duration_since(t)) {
            Some(d) if d < crate::window::POINTER_IDLE => ctx.request_repaint_after(crate::window::POINTER_IDLE - d),
            _ => ctx.set_cursor_icon(egui::CursorIcon::None),
        }
    }

    /// (the `dash` setting, the language) as the dash showing has them.
    fn wanted(&self) -> (String, String) {
        match &self.shell {
            Shell::X360(d) => (d.dash_style.clone(), d.language.clone()),
            Shell::Xb1(d) => (d.settings().dash.clone(), d.settings().language.clone()),
        }
    }

    fn follow_settings(&mut self, ctx: &egui::Context) {
        let (dash, language) = self.wanted();
        if language != self.language {
            self.language = language;
            system_fonts(ctx, &self.language);
        }
        if dash == self.last {
            return;
        }
        self.last = dash.clone();
        let to_xb1 = dash == "xb1";
        if to_xb1 == matches!(self.shell, Shell::Xb1(_)) {
            return;
        }
        let config = encore_core::paths::config_dir(self.dev);
        let settings = encore_core::settings::Settings::load(&config, Some(&encore_core::keystore::config_dir(self.dev)), self.dev);
        let strings = encore_core::i18n::Strings::new(&settings.language);
        tracing::info!(target: "dash", dash = %dash, "dash.switched");
        if let Shell::X360(d) = &mut self.shell {
            self.guide = d.guide.take();
        }
        self.shell = if to_xb1 {
            let cats = crate::xb1_settings::categories();
            let open = crate::xb1_settings::find(&cats, "setting-dash").map_or("settings".into(), |(c, p, r)| format!("settings/{c}/{p}/{r}"));
            Shell::Xb1(Box::new(crate::xb1::Dash::new(settings, config, add_fonts(ctx), None, strings, &open)))
        } else {
            let o = Options {
                dev: self.dev,
                screenshot: None,
                theme: None,
                page: Some(3),
                screen: Some("preferences".into()),
                size: None,
                hover: None,
                maximized: false,
                carousel: None,
                hold: None,
                instance: None,
                dash: None,
                updater: self.updater.clone(),
            };
            let (dash, colour) = (settings.dash.clone(), settings.theme.clone());
            let mut d = build(ctx, o, settings, strings, self.play.clone());
            // the Guide this process started, in the new dash's look (build's own start finds it started and makes none)
            if d.guide.is_none() {
                d.guide = self.guide.take();
                d.guide_look(&dash, &colour);
            }
            Shell::X360(Box::new(d))
        };
        ctx.request_repaint();
    }
}

impl eframe::App for Both {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        match &self.shell {
            Shell::X360(d) => d.clear_color(visuals),
            Shell::Xb1(d) => d.clear_color(visuals),
        }
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        match &mut self.shell {
            Shell::X360(d) => d.logic(ctx, frame),
            Shell::Xb1(d) => d.logic(ctx, frame),
        }
        self.follow_settings(ctx);
        self.follow_window(ctx);
        let input = match &self.shell {
            Shell::X360(d) => d.presence(),
            Shell::Xb1(d) => crate::presence::Input::launcher(d.settings().discord_presence),
        };
        self.presence.show(&input, &self.language);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        match &mut self.shell {
            Shell::X360(d) => d.ui(ui, frame),
            Shell::Xb1(d) => d.ui(ui, frame),
        }
        self.follow_settings(ui.ctx());
        self.follow_pointer(ui.ctx());
        if std::mem::take(&mut self.mark_started) {
            // the first frame is drawn: in Setup's layout this version is proven, and older ones are tidied, off the window's thread
            std::thread::spawn(selfupdate::app_started);
        }
    }
}

/// Characters Segoe UI does not have (Japanese, Chinese, Korean, ...) come from the system's own fonts, found as eframe's system font
/// fallback finds them (egui_system_font_provider, the egui project's, MIT / Apache-2.0) but for the launcher's language rather than
/// Windows': Japanese and Chinese share the Han characters and draw them differently, so ja-JP gets a Japanese font and zh-CN a Chinese one.
/// (Trinculo54's, from the translations' merge.)
fn system_fonts(ctx: &egui::Context, language_setting: &str) {
    let locale = encore_core::i18n::locale_for(language_setting);
    ctx.set_font_providers(vec![Arc::new(
        egui_system_font_provider::SystemFontProvider::new().with_locale(Some(locale)),
    )]);
}

/// `--screen` for the account flows (screenshots): `firstrun`, `firstrun:<keyboard|keyboard-typed|keyboard-error|working|code|done>`,
/// `rename`, `showcode`. The code shown is a fresh one that is never saved.
fn sample_flow(id: &str, dev: bool, strings: &encore_core::i18n::Strings) -> Option<Screen> {
    use crate::firstrun::Flow;
    let code = || encore_core::identity::Identity::generate().recovery_code().to_string();
    let f = match id {
        "firstrun" => Flow::sample(dev, strings, "", String::new()),
        "rename" => Flow::rename(dev, strings),
        "showcode" => Flow::show_code(dev, strings, code()),
        _ => Flow::sample(dev, strings, id.strip_prefix("firstrun:")?, code()),
    };
    Some(Screen::Flow(Box::new(f)))
}

/// `--screen news` and `--screen reader:<n>` (screenshots): Home > News and its item `n` with what the server sent on 2026-11-16 (its
/// notice, v1.4.4's notes, the newest Azimuth devlog post), the notes with the FH2 splash from the art folder as their picture.
/// The kind of a carousel item, as its words' message id ends (home-kind-<kind>).
fn spot_kind(c: &encore_core::home::Card) -> &'static str {
    match (c.kind.as_str(), c.tag.as_str()) {
        ("rivals", _) => "rivals",
        ("record", _) => "record",
        ("livery", _) => "livery",
        ("photo", _) => "photo",
        ("notice", _) => "notice",
        (_, "PATCH NOTES") => "patch",
        (_, "AZIMUTH DEVLOG") => "devlog",
        _ => "news",
    }
}

/// `s` on one line, at most `n` characters (an ellipsis where it was cut).
fn one_line(s: &str, n: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= n {
        return flat;
    }
    let cut: String = flat.chars().take(n - 1).collect();
    format!("{}…", cut.trim_end_matches([' ', ',', '.', ';', ':', '·']))
}

fn sample_news(c: &screens::Ctx, id: &str) -> Option<Screen> {
    use encore_core::home::Card;
    let now = screens::unix_now();
    let splash = art_dir(c.dev).join("splash-fh2.webp");
    let posts = [
        Card {
            kind: "news".into(),
            tag: "PATCH NOTES".into(),
            title: "FH2MP v1.4.4 (hotfix)".into(),
            text: "The game freezing right after joining an online Free Roam, on some PCs.".into(),
            url: "https://github.com/Charelene/FH2MP/releases/tag/v1.4.4".into(),
            image: if splash.is_file() { splash.display().to_string() } else { String::new() },
            body: "### Fixed\n\n- **The game freezing right after joining an online Free Roam, on some PCs.** Voice chat opened your speakers and your microphone every time you joined, even with voice chat and the microphone switched off in the Guide's settings. It now opens nothing while voice chat is off, and opens the microphone only when voice chat and the microphone are both on. Turning them on in the Guide's settings opens them at that moment. If your game still freezes on joining, send your logs.\n".into(),
            at: Some(now - 2.0 * 3600.0),
            ..Default::default()
        },
        Card {
            kind: "news".into(),
            tag: "AZIMUTH DEVLOG".into(),
            title: "Beyond the Horizon".into(),
            text: "Hi all, Just a quick update, as it's been two weeks since the last one.".into(),
            url: "https://almost-there-games.itch.io/azimuth/devlog/1771917/beyond-the-horizon".into(),
            body: "Hi all, Just a quick update, as it's been two weeks since the last one. As we kept adding support for more Forza games, Azimuth itself, as a translation layer, has started evolving into something much...".into(),
            at: Some(now - 4.0 * 86400.0),
            ..Default::default()
        },
    ];
    let motd = "Voice chat has been implemented in 1.4.0 and its default setting is set to open mic. If you wish to mute yourself you can do it by holding Guide buttton for 1 second, then Setttings -> Voice -> Microphone Off.";
    let items = screens::news_items(c, &[Some(motd)], &posts);
    let f = match id {
        "news" => screens::news_form(c, &items, now),
        _ => screens::reader(c, items.get(id.strip_prefix("reader:")?.parse::<usize>().ok()?)?, now),
    };
    Some(Screen::Form(Box::new(f)))
}

/// B on the screens: a HUD scene goes back a scene itself (or its blade closes); any other screen closes, uncovering the one under it as
/// it was. -> the screen that closed.
fn step_back(stack: &mut Vec<Screen>) -> Option<Screen> {
    if stack.last_mut().is_some_and(Screen::hud_back) {
        return None;
    }
    stack.pop()
}

/// Copy a Save's lists once the copy is said yes to: both close, down to the screen they were opened over. -> the top one, for the fade.
fn close_copy_lists(stack: &mut Vec<Screen>) -> Option<Screen> {
    let mut top = None;
    while stack.last().is_some_and(|s| screens::is_copy_list(&s.tag())) {
        let s = stack.pop();
        top = top.or(s);
    }
    top
}

/// `--screen details:saves:from[:<row>]`, `details:saves:to:<from row>[:<row>]`, `details:saves:ask:<from row>:<to row>` (screenshots):
/// Copy a Save's lists over Forza Horizon 2's Saves page, as its rows lead to them (the box over them: dash/flow.rs `demo`).
fn copy_lists(c: &screens::Ctx, s: &encore_core::settings::Settings, id: &str) -> Vec<Screen> {
    let p: Vec<&str> = id.split(':').collect();
    let n = |i: usize| p.get(i).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    let (from_row, to_row) = match p.get(1).copied() {
        Some("from") => (n(2), None),
        Some("to" | "ask") => (n(2), Some(n(3))),
        _ => return Vec::new(),
    };
    let settle = |mut f: crate::form::Form, row: usize| {
        f.set_focus(row);
        f.sounds.clear();
        f.snap();
        Screen::Form(Box::new(f))
    };
    let Some(from) = screens::build(c, s, &format!("savefrom:{}", Game::Fh2.id())) else {
        return Vec::new();
    };
    let to = match (to_row, screens::copy_pick(c, s, &from, from_row)) {
        (Some(row), Some(screens::Outcome::Open(f))) => Some(settle(*f, row)),
        _ => None,
    };
    std::iter::once(settle(from, from_row)).chain(to).collect()
}

/// Where cover and key art are: `ENCORE_ART_DIR`, else the art pack's folder in the cache (`<cache>/art/<sha>`, fetched from the mirror
/// by `art_fetch`; the art is never in this repository).
fn art_dir(dev: bool) -> PathBuf {
    std::env::var_os("ENCORE_ART_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| encore_core::x360::ART.dir(&encore_core::paths::cache_dir(dev)))
}

/// The account key read on a thread (main_window.py start, 438-450): a locked system keyring can wait for the player's password, and the
/// window shows meanwhile instead of after it. -> whether there is a key, or why it could not be read.
fn read_key(dev: bool, ctx: egui::Context) -> Receiver<Result<bool, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let r = encore_core::keystore::load(dev).map(|k| k.is_some());
        let _ = tx.send(r);
        ctx.request_repaint();
    });
    rx
}

/// What the key's answer leads to: (the gamer card's texts read, the keyring's failure said, the first run) (main_window.py start:
/// `loaded` goes on to the wizard when there is no identity, `failed` says why and goes on the same way).
fn after_key(r: &Result<bool, String>) -> (bool, Option<String>, bool) {
    match r {
        Ok(true) => (true, None, false),
        Ok(false) => (false, None, true),
        Err(e) => (false, Some(e.clone()), true),
    }
}

/// How long the key may take before the dash says it waits for the keyring (mine: a keyring that answers at once says nothing).
const KEY_WAIT_TOLD_AFTER: std::time::Duration = std::time::Duration::from_millis(300);

/// The art pack fetched from the mirror on a thread when the cache does not hold it complete (not with `ENCORE_ART_DIR`). -> its result.
fn art_fetch(dev: bool, ctx: egui::Context) -> Option<Receiver<bool>> {
    let cache = encore_core::paths::cache_dir(dev);
    if std::env::var_os("ENCORE_ART_DIR").is_some() || Pack::open_as(&encore_core::x360::ART.dir(&cache), Some(&encore_core::x360::ART)).is_ok() {
        return None;
    }
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let r = Pack::fetch(&encore_core::x360::ART, &cache, &mut |_, _| {}, &|| false);
        if let Err(e) = &r {
            tracing::warn!(target: "dash", error = %e, effect = "no game covers or splash screens", "art.unavailable");
        }
        let _ = tx.send(r.is_ok());
        ctx.request_repaint();
    });
    Some(rx)
}

/// The Guide's icon font, as the Guide embeds it (guide/src/assets.cpp).
const MATERIAL_ICONS: &[u8] = include_bytes!("../../../guide/third_party/material-icons/MaterialIcons-Regular.ttf");

/// Segoe UI and Segoe UI Light, the stand-ins for the 360's Xbox TC and Segoe Xbox Light: Windows' own, elsewhere the player's or
/// Selawik's (faces.rs). -> whether they were found.
fn add_fonts(ctx: &egui::Context) -> bool {
    let mut found = true;
    for (file, family) in [("segoeuil.ttf", "light"), ("segoeui.ttf", "regular"), ("seguisb.ttf", "semibold")] {
        match crate::faces::face(file) {
            Some((bytes, source)) => {
                tracing::debug!(target: "dash", file, ?source, "dash.face");
                // the avatar editor's words are in Segoe UI Semibold too (the console's face, as avedit has it)
                if family == "semibold" {
                    encore_avatar::editor::ui::set_face(FontFamily::Name(family.into()));
                }
                ctx.add_font(FontInsert::new(
                    file,
                    egui::FontData::from_owned(bytes),
                    vec![InsertFontFamily {
                        family: FontFamily::Name(family.into()),
                        priority: egui::epaint::text::FontPriority::Highest,
                    }],
                ))
            }
            None => found = false,
        }
    }
    // the Guide's icons (Material Icons, filled; guide/third_party/material-icons, Apache-2.0): the notification's pictures (toast.rs)
    ctx.add_font(FontInsert::new(
        crate::guideui::ICONS,
        egui::FontData::from_static(MATERIAL_ICONS),
        vec![InsertFontFamily {
            family: FontFamily::Name(crate::guideui::ICONS.into()),
            priority: egui::epaint::text::FontPriority::Highest,
        }],
    ));
    // Windows' caption glyphs, for the window's buttons (window.rs)
    if let Some(bytes) = window::icon_font() {
        ctx.add_font(FontInsert::new(
            window::ICON_FAMILY,
            egui::FontData::from_owned(bytes),
            vec![InsertFontFamily {
                family: FontFamily::Name(window::ICON_FAMILY.into()),
                priority: egui::epaint::text::FontPriority::Highest,
            }],
        ));
        window::ICONS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // the FH2MP Guide's bold face (assets.cpp segoeuib.ttf; art.rs Face::Bold), for the keyboard's key badges
    if let Some((bytes, _)) = crate::faces::face("segoeuib.ttf") {
        ctx.add_font(FontInsert::new(
            "segoeuib.ttf",
            egui::FontData::from_owned(bytes),
            vec![InsertFontFamily {
                family: FontFamily::Name("bold".into()),
                priority: egui::epaint::text::FontPriority::Highest,
            }],
        ));
        crate::art::BOLD.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    found
}

/// A game Encore started is starting or running.
fn game_running(play: &Mutex<PlayState>) -> bool {
    matches!(*play.lock().unwrap_or_else(|e| e.into_inner()), PlayState::Starting | PlayState::Running)
}

/// A later start of Encore asked this one for something (main.rs): its window comes to the front, or it closes (`--quit`) when no game
/// it started is running.
fn serve_instance(server: Server, ctx: egui::Context, play: Arc<Mutex<PlayState>>) {
    server.serve(move |r| match r {
        Request::Open(_) => {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
            tracing::info!(target: "instance", reason = "Encore was started again", "instance.focused");
        }
        Request::Quit if game_running(&play) => {
            tracing::warn!(target: "instance", reason = "a game Encore started is running", "instance.quit_refused");
        }
        Request::Quit => {
            tracing::info!(target: "instance", reason = "a later start asked", "instance.quitting");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx.request_repaint();
        }
    });
}

impl Dash {
    /// Play is starting or running a game: nothing else starts.
    fn busy(&self) -> bool {
        game_running(&self.play)
    }

    /// Restart to Update was pressed (row `row` of the top screen): Encore restarts into the version the updater has ready, unless a game
    /// Encore started is running. While it still downloads the press does nothing.
    fn self_update(&mut self, row: usize, ctx: &egui::Context) {
        let Some(updater) = self.updater.clone() else { return };
        if !self.update_row.as_ref().is_some_and(|u| u.ready) {
            self.sounds.play("xam/btn_InactiveFocus");
            return;
        }
        let play = self.play.clone();
        match updater.restart(self.dev, &|| game_running(&play)) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => {
                self.sounds.play("xam/btn_InactiveFocus");
                let note = match e {
                    InstallError::GameRunning => self.strings.tr("update-game-running"),
                    e => e.to_string(),
                };
                if let Some(r) = self.stack.last_mut().and_then(Screen::form_mut).and_then(|f| f.rows.get_mut(row)) {
                    r.note = Some(note);
                }
            }
        }
    }

    /// The Update Encore row from the updater's status: the version's download, then Restart to Update with a notification once it is
    /// ready, or the version with why it failed as the row's note. Open System lists follow: rebuilt when the row comes, goes or turns
    /// into Restart to Update, else only its value moves.
    fn update_status(&mut self) {
        let Some(updater) = &self.updater else { return };
        let mut note = None;
        let row = match updater.status() {
            Status::None => None,
            Status::Downloading { percent, .. } => Some(screens::UpdateRow {
                ready: false,
                value: self
                    .strings
                    .tr_args("install-progress", &[("percent", FluentValue::from(percent as i64))]),
            }),
            Status::Ready(p) => {
                let v = p.update.version;
                if self.update_told.as_deref() != Some(v.as_str()) {
                    self.update_told = Some(v.clone());
                    let title = self.strings.tr("update-title");
                    self.flow
                        .toasts
                        .push(crate::toast::ToastKind::Info, title, v.clone(), crate::guideui::I_SETTINGS);
                }
                Some(screens::UpdateRow { ready: true, value: v })
            }
            Status::Failed { version, error } => {
                if self.update_told.as_deref() != Some(version.as_str()) {
                    self.update_told = Some(version.clone());
                    note = Some(error);
                }
                Some(screens::UpdateRow {
                    ready: false,
                    value: version,
                })
            }
        };
        if row == self.update_row && note.is_none() {
            return;
        }
        let rebuild = row.as_ref().map(|r| r.ready) != self.update_row.as_ref().map(|r| r.ready);
        self.update_row = row;
        if rebuild {
            let c = screens::Ctx {
                dev: self.dev,
                strings: &self.strings,
                update: self.update_row.clone(),
            };
            for sc in self.stack.iter_mut() {
                if sc.tag() == "system"
                    && let Some(focus) = sc.form().map(|f| f.focus)
                    && let Some(mut f) = screens::for_tile(&c, "system")
                {
                    f.set_focus(focus);
                    f.sounds.clear();
                    f.snap();
                    *sc = Screen::Form(Box::new(f));
                }
            }
        }
        for sc in self.stack.iter_mut() {
            if let Some(f) = sc.form_mut().filter(|f| f.tag == "system")
                && let Some(r) = f.rows.iter_mut().find(|r| r.key == "update")
            {
                r.value = self.update_row.as_ref().map(|u| u.value.clone());
                if let Some(n) = &note {
                    r.note = Some(n.clone());
                }
            }
        }
    }

    /// `g` becomes the selected game (what Play Game starts), remembered in the settings.
    fn select(&mut self, g: Game) {
        if g == self.selected || self.busy() {
            return;
        }
        self.selected = g;
        *self.play.lock().unwrap_or_else(|e| e.into_inner()) = PlayState::Idle;
        let config = encore_core::paths::config_dir(self.dev);
        let mut s = encore_core::settings::Settings::load(&config, Some(&encore_core::keystore::config_dir(self.dev)), self.dev);
        s.selected_game = self.selected.id().into();
        if let Err(e) = s.save(&config) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
    }

    /// Home's carousel (feed.rs's items, the installed games until they came) and every title with a splash (the games page's): Forza Horizon 2 and 3 run from the one
    /// Azimuth folder, so both are installed when it is there; with none, Forza Horizon 2 stands alone. Without Forza Horizon 2
    /// (details::FH2_ON), Forza Horizon 3 is always there: its Play sets up Azimuth when there is none.
    fn fill_carousels(&mut self) {
        let c = screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
            update: self.update_row.clone(),
        };
        let folder = c.settings().azimuth_dir;
        let installed = !folder.is_empty() && std::path::Path::new(&folder).join("azimuth.exe").is_file();
        self.home_games = match (details::fh2_on(), installed) {
            (false, _) => vec![Game::Fh3],
            (true, true) => vec![Game::Fh2, Game::Fh3],
            (true, false) => vec![Game::Fh2],
        };
        let splash = |id: &str| format!("art:splash-{id}");
        let has = |id: &str| {
            self.art
                .art_dir
                .as_ref()
                .is_some_and(|d| ["webp", "png", "jpg"].iter().any(|e| d.join(format!("splash-{id}.{e}")).is_file()))
        };
        self.all_titles = crate::games::titles()
            .into_iter()
            .filter(|t| has(t.art))
            .map(|t| (t.name, t.art))
            .collect();
        // Home: what is current (feed.rs); until the servers have said anything, the installed games
        let home = if self.spots.is_empty() {
            self.home_games.iter().map(|g| splash(g.id())).collect()
        } else {
            self.spots.iter().map(|s| s.picture.clone()).collect()
        };
        let all = self.all_titles.iter().map(|(_, a)| splash(a)).collect();
        self.hub.carousels.entry(0).or_default().set_items(home);
        self.hub.carousels.entry(2).or_default().set_items(all);
    }

    /// Start: the selected game.
    fn play_selected(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let g = self.selected;
        self.begin_play(g, false, false, ctx);
    }

    /// Whether the carousel picture `name` (`file:<path>`, `art:<name>`) is on this PC.
    fn picture_here(&self, name: &str) -> bool {
        if let Some(path) = name.strip_prefix("file:") {
            return std::path::Path::new(path).is_file();
        }
        let Some(art) = name.strip_prefix("art:") else { return false };
        self.art
            .art_dir
            .as_ref()
            .is_some_and(|d| ["webp", "png", "jpg"].iter().any(|e| d.join(format!("{art}.{e}")).is_file()))
    }

    /// The item Home's carousel shows, once the feed has come.
    fn home_spot(&self) -> Option<&crate::feed::Spot> {
        let i = self.hub.carousels.get(&0).map_or(0, |c| c.shown());
        self.spots.get(i)
    }

    /// The game Home's carousel shows (X opens its Game Details): the shown item's game, the shown game before the feed came, else the
    /// selected one.
    fn home_game(&self) -> Game {
        if !self.spots.is_empty() {
            return self.home_spot().and_then(|s| s.game).unwrap_or(self.selected);
        }
        let i = self.hub.carousels.get(&0).map_or(0, |c| c.shown());
        self.home_games.get(i).copied().unwrap_or(self.selected)
    }

    /// The caption of page `p`'s panel: [first line, second line, the game it is from]. On Home, the shown item: its title, what it is and
    /// its line, and its game (before the feed came: the shown game's name and dash/flow.rs's line, the game running or its players
    /// online).
    fn panel_caption(&self, p: usize) -> [String; 3] {
        if p == 2 {
            let i = self.hub.carousels.get(&2).map_or(0, |c| c.shown());
            return [
                self.all_titles.get(i).map(|t| t.0).unwrap_or_default().to_string(),
                String::new(),
                String::new(),
            ];
        }
        if let Some(s) = self.home_spot() {
            let c = &s.card;
            let what = self.strings.tr(&format!("home-kind-{}", spot_kind(c)));
            let line = if c.kind == "rivals" || c.kind == "record" {
                // a Rivals event and a record read better with the game's players online after them
                let online = s.game.map(|g| self.caption_second_line(g)).unwrap_or_default();
                [what, c.text.clone(), online]
                    .into_iter()
                    .filter(|x| !x.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                [what, c.text.clone()]
                    .into_iter()
                    .filter(|x| !x.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ")
            };
            let badge = s.game.map(|g| g.name().to_string()).unwrap_or_else(|| "Azimuth".into());
            return [one_line(&c.title, 56), one_line(&line, 64), badge];
        }
        let g = self.home_game();
        [g.name().to_string(), self.caption_second_line(g), String::new()]
    }

    fn act(&mut self, it: Item, ctx: &egui::Context) {
        match self.hub.tile_id(it) {
            // Play Game: the game picker (My Games), whose A launches
            Some("play") if it.page() == 0 => {
                let g = self.my_games(None);
                self.open(Screen::MyGames(Box::new(g)));
            }
            // Home's panel: the shown item in the reader; before the feed came, the shown game in My Games
            None if it == Item::Panel(0) => match self.home_spot().cloned() {
                Some(s) => {
                    let c = screens::Ctx {
                        dev: self.dev,
                        strings: &self.strings,
                        update: self.update_row.clone(),
                    };
                    let f = screens::reader(&c, &s.card, screens::unix_now());
                    self.open(Screen::Form(Box::new(f)));
                }
                None => {
                    let art = self.home_game().id().to_string();
                    let g = self.my_games(Some(&art));
                    self.open(Screen::MyGames(Box::new(g)));
                }
            },
            None if it == Item::Panel(2) => {
                let shown = self.hub.carousels.get(&2).map_or(0, |c| c.shown());
                let art = self.all_titles.get(shown).map(|t| t.1);
                let g = self.my_games(art);
                self.open(Screen::MyGames(Box::new(g)));
            }
            Some("exit") => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Some("news") if it.page() == 0 => {
                let c = screens::Ctx {
                    dev: self.dev,
                    strings: &self.strings,
                    update: self.update_row.clone(),
                };
                let items = self.news_items();
                let f = screens::news_form(&c, &items, screens::unix_now());
                self.news_shown = items;
                self.open(Screen::Form(Box::new(f)));
            }
            // Friends and Messages are the Guide's (dash/guide.rs); where there is no Guide yet, nothing opens
            Some(id @ ("friends" | "messages")) => {
                self.guide_open(if id == "friends" { guide::Open::Friends } else { guide::Open::Messages });
            }
            // Home's and the Social page's Lobbies tiles: the Guide's Lobbies page, a tab per game (dash/guide.rs), on the tab of the
            // game Home shows (Home) or the selected game (Social); only where the Guide did not start, the dash's own screen of that game
            Some("lobbies") => {
                let g = if it.page() == 0 { self.home_game() } else { self.selected };
                if !self.guide_open(guide::Open::Lobbies(g)) {
                    self.open_lobbies(g);
                }
            }
            Some("mygames") => {
                let g = self.my_games(None);
                self.open(Screen::MyGames(Box::new(g)));
            }
            Some(id) if it.page() == 3 => {
                let c = screens::Ctx {
                    dev: self.dev,
                    strings: &self.strings,
                    update: self.update_row.clone(),
                };
                if let Some(f) = screens::for_tile(&c, id) {
                    self.open(Screen::Form(Box::new(f)));
                }
            }
            None if self.hub.news_item(it).is_some() => {
                let it = self.news_items().into_iter().nth(self.hub.news_item(it).unwrap_or_default());
                self.read(it);
            }
            // the avatar on the social page: the editor after a Yes (the user's wording, 2026-11-20)
            None if matches!(it, Item::Me(_)) => {
                let b = self.message(
                    "avatar-open",
                    self.strings.tr("row-avatar"),
                    self.strings.tr("avatar-open-question"),
                    &["button-yes", "button-no"],
                );
                self.flow.raise(b);
            }
            other => tracing::info!(target: "dash", item = ?it, tile = other.unwrap_or("panel"), "dash.no_screen_yet"),
        }
    }

    /// Home > News' items: the server's announcements (the message of the day, a hotfix notice), each under the game it is from, then
    /// the server's posts.
    fn news_items(&self) -> Vec<encore_core::home::Card> {
        let c = screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
            update: None,
        };
        // both notices are FH2MP's (its server's message of the day, its hotfix document)
        let mut v = screens::news_items(&c, &[Some(&self.flow.info.motd), self.flow.info.hotfix.as_deref()], &self.news);
        v.iter_mut().filter(|c| c.kind == "notice").for_each(|c| c.game = Game::Fh2.name().into());
        v
    }

    /// The notices Home's carousel shows: a hotfix notice for as long as it applies, the message of the day for `feed::NOTICE_FOR`
    /// after Encore first saw it.
    fn home_notices(&self) -> Vec<encore_core::home::Card> {
        let now = screens::unix_now();
        let motd = self.flow.info.motd.trim();
        let hotfix = self.flow.info.hotfix.as_deref().map(str::trim).unwrap_or("");
        self.news_items()
            .into_iter()
            .filter(|c| c.kind == "notice")
            .filter(|c| {
                let t = c.text.trim();
                (!hotfix.is_empty() && t == hotfix)
                    || (!motd.is_empty()
                        && t == motd
                        && now - crate::feed::first_seen(&crate::feed::seen_file(self.dev), t, now) <= crate::feed::NOTICE_FOR)
            })
            .collect()
    }

    /// The news items again on the social page (a notice by its text, a post by its title) and the News tile, once there is any.
    fn refresh_news(&mut self) {
        let rows = self
            .news_items()
            .into_iter()
            .enumerate()
            .map(|(i, c)| (if c.kind == "notice" { c.text } else { c.title }, i))
            .collect();
        self.hub.set_news(rows);
        // Home's carousel follows: what is current now
        let mut spots = crate::feed::spots(&self.feed, &self.home_notices(), screens::unix_now());
        // only what has its picture here: a post's cached picture, a game's splash in the art folder
        spots.retain(|s| self.picture_here(&s.picture));
        if spots != self.spots {
            self.spots = spots;
            self.fill_carousels();
        }
    }

    /// A news item in the reader.
    fn read(&mut self, it: Option<encore_core::home::Card>) {
        let Some(it) = it else { return };
        let c = screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
            update: self.update_row.clone(),
        };
        let f = screens::reader(&c, &it, screens::unix_now());
        self.open(Screen::Form(Box::new(f)));
    }

    /// My Games, its focus on the selected game; a title Encore runs is Ready when its Azimuth folder is there.
    fn my_games(&self, at: Option<&str>) -> Games {
        let c = screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
            update: self.update_row.clone(),
        };
        let folder = c.settings().azimuth_dir;
        let installed = !folder.is_empty() && std::path::Path::new(&folder).join("azimuth.exe").is_file();
        let titles = crate::games::titles();
        let states = titles
            .iter()
            .map(|t| {
                self.strings.tr(match t.game {
                    None => "game-not-available",
                    Some(_) if installed => "game-ready",
                    Some(_) => "game-not-installed",
                })
            })
            .collect();
        let total = titles.len() as i64;
        let positions = (1..=total)
            .map(|n| {
                self.strings
                    .tr_args("games-position", &[("n", FluentValue::from(n)), ("total", FluentValue::from(total))])
            })
            .collect();
        let focus = match at {
            Some(a) => titles.iter().position(|t| t.art == a),
            None => titles.iter().position(|t| t.game == Some(self.selected)),
        }
        .unwrap_or(0);
        Games::new(states, focus, self.strings.tr("my-games-title"), positions)
    }

    /// A screen opens over the hub or over another screen (XB360_DASH Navigator::BeginTransition, forward). A HUD scene has no screen
    /// change of its own: its blade opens over what is there (hud.rs).
    fn open(&mut self, f: Screen) {
        let overlay = f.overlay();
        self.stack.push(f);
        self.fade = (!overlay).then_some(Fade {
            t: 0.0,
            leaving: None,
            forward: true,
        });
    }

    /// Back one screen (the same movement played backwards). A HUD scene takes B itself: back a scene, or its blade closes.
    fn back(&mut self) {
        let Some(f) = step_back(&mut self.stack) else { return };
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
        while self.stack.last().is_some_and(|f| {
            let tag = f.tag();
            tag.starts_with("folder:") || tag.starts_with("choice:")
        }) {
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
        self.rebuild_top();
    }

    /// The dash takes up the settings again, and the list on top is rebuilt from them (its focus kept).
    fn rebuild_top(&mut self) {
        self.apply_settings();
        if let Some(top) = self.stack.last().and_then(Screen::form) {
            let (tag, focus) = (top.tag.clone(), top.focus);
            let c = screens::Ctx {
                dev: self.dev,
                strings: &self.strings,
                update: self.update_row.clone(),
            };
            if let Some(mut f) = screens::for_tile(&c, &tag) {
                f.set_focus(focus);
                f.sounds.clear();
                f.snap();
                if let Some(last) = self.stack.last_mut() {
                    *last = Screen::Form(Box::new(f));
                }
            }
        }
    }

    /// A setting changed on the top screen, which stays: every settings screen under it is rebuilt from the settings, its focus kept, so
    /// going back shows the new value.
    fn rebuild_below(&mut self) {
        let c = screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
            update: self.update_row.clone(),
        };
        let n = self.stack.len();
        for sc in self.stack.iter_mut().take(n.saturating_sub(1)) {
            let Some((tag, focus)) = sc.form().map(|f| (f.tag.clone(), f.focus)) else {
                continue;
            };
            if let Some(mut f) = screens::for_tile(&c, &tag) {
                f.set_focus(focus);
                f.sounds.clear();
                f.snap();
                *sc = Screen::Form(Box::new(f));
            }
        }
    }

    /// An account flow a row asked for, over the screen it is on; the recovery code is asked about first in the Guide's message box
    /// (msgbox.rs), and shown when that is answered Yes (dash/flow.rs answered).
    fn account_flow(&mut self, which: screens::AccountFlow) {
        use crate::firstrun::{Field, Flow};
        use screens::AccountFlow as A;
        let flow = match which {
            A::Create => Flow::first_run_at(self.dev, &self.strings, Field::Gamertag),
            A::Restore => Flow::first_run_at(self.dev, &self.strings, Field::Recovery),
            A::Rename => Flow::rename(self.dev, &self.strings),
            A::ProfileText(field) => Flow::profile_text(self.dev, &self.strings, field),
            A::SettingText(key) => Flow::setting_text(self.dev, &self.strings, key),
            A::AskCode => {
                let b = self.message(
                    "recovery-code",
                    self.strings.tr("row-recovery-code"),
                    self.strings.tr("recovery-question"),
                    &["button-yes", "button-no"],
                );
                self.flow.raise(b);
                return;
            }
            A::ShowCode => match crate::account::recovery_code(self.dev) {
                Some(code) => Flow::show_code(self.dev, &self.strings, code),
                None => {
                    self.sounds.play(crate::hud::INACTIVE_SELECT);
                    return;
                }
            },
        };
        self.open(Screen::Flow(Box::new(flow)));
    }

    /// What the HUD flow on top asked of the dash: the clipboard, the settings taken up again, and once its blade has closed, its
    /// screen gone (and the tile it named opened).
    fn flow_requests(&mut self, ctx: &egui::Context) {
        let Some(flow) = self.stack.last_mut().and_then(Screen::flow_mut) else {
            return;
        };
        if let Some(t) = flow.copy.take() {
            ctx.copy_text(t);
        }
        let changed = std::mem::take(&mut flow.changed);
        let (closed, next) = (flow.closed(), flow.next.clone());
        if std::mem::take(&mut self.flow_waits) {
            flow.setup_refresh();
        }
        let (ask, game) = (flow.setup_ask.take(), flow.game);
        if ask == Some(crate::firstrun::SetupAsk::Play) {
            self.play_after_flow = Some(game);
        }
        if changed {
            self.apply_settings();
        }
        if closed {
            self.stack.pop();
            self.rebuild_top();
            if let Some(tile) = next {
                let c = screens::Ctx {
                    dev: self.dev,
                    strings: &self.strings,
                    update: self.update_row.clone(),
                };
                if let Some(f) = screens::for_tile(&c, &tile) {
                    self.open(Screen::Form(Box::new(f)));
                }
            }
            if let Some(g) = self.play_after_flow.take() {
                self.select(g);
                if !self.busy() {
                    self.begin_play(g, false, false, ctx);
                }
            }
        }
        self.setup_ask(ask, game, ctx);
    }

    /// What a first-run setup page asked for (canvas A0): System's own rows, a folder as the game's, the game's parts installed.
    fn setup_ask(&mut self, ask: Option<crate::firstrun::SetupAsk>, game: Game, ctx: &egui::Context) {
        use crate::firstrun::SetupAsk;
        let c = screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
            update: self.update_row.clone(),
        };
        match ask {
            Some(SetupAsk::Key(key, label)) => match screens::act_key(&c, &key, &label) {
                screens::Outcome::Open(f) => {
                    self.sounds.play("cue/snd_buttonselect");
                    self.open(Screen::Form(f));
                    self.flow_waits = true;
                }
                screens::Outcome::InstallAzimuth(zip) => self.install_azimuth(zip, ctx),
                screens::Outcome::Link(url) => crate::notices::open_link(&url),
                _ => {}
            },
            Some(SetupAsk::UseFolder(path)) => {
                let o = screens::use_folder(&c, &format!("game-{}", game.id()), &path);
                if let Some(f) = self.setup_flow() {
                    f.setup_refresh();
                    if let screens::Outcome::Note(why) = o {
                        f.setup_note(why);
                    }
                }
            }
            Some(SetupAsk::Install) => {
                let wake = ctx.clone();
                details::load(game, self.dev, self.details_tx.clone(), move || wake.request_repaint());
                let wake = ctx.clone();
                details::install(game, self.dev, self.details_tx.clone(), move || wake.request_repaint());
            }
            Some(SetupAsk::Play) | None => {}
        }
    }

    /// The first run under way, wherever it is in the stack.
    fn setup_flow(&mut self) -> Option<&mut crate::firstrun::Flow> {
        self.stack.iter_mut().find_map(Screen::flow_mut)
    }

    /// A picture file as the account's gamer picture: squared to 256 (images::square_png, as the FH2MP launcher sized it for the game)
    /// and uploaded; a file that is no picture says so in the list.
    fn picture_from(&mut self, path: &std::path::Path, ctx: &egui::Context) {
        match std::fs::read(path).ok().and_then(|b| encore_core::images::square_png(&b, 256, true)) {
            Some(png) => {
                self.sounds.play("cue/snd_buttonselect");
                self.picture_job(Some(png), ctx);
                // back out of the file list to Gamer Picture
                while self.stack.last().is_some_and(|s| s.tag().starts_with("picfile:")) {
                    self.stack.pop();
                }
            }
            None => {
                self.sounds.play("xam/btn_InactiveSelect");
                let why = self.strings.tr("picture-unreadable");
                if let Some(f) = self.stack.last_mut().and_then(Screen::form_mut) {
                    f.message = Some(why);
                }
            }
        }
    }

    /// Uploads (Some) or removes (None) the account's gamer picture on a thread.
    fn picture_job(&mut self, png: Option<Vec<u8>>, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let wake = ctx.clone();
        crate::account::start(crate::account::Job::Gamerpic(png), self.dev, tx, move || wake.request_repaint());
        self.pic_rx = Some(rx);
    }

    /// Settings > Profile > Avatar, or the social page's avatar: the editor's loading screen at once (avatar.rs), while a thread gets
    /// the splash's pictures and then reads the editor's pack and data (the pack fetched from the mirror the first time); the editor
    /// takes the screen's place when they are there (avatar_results). B on the loading screen goes back, and a load under way then
    /// finishes for nothing; opened again before it has, the screen waits for that load.
    fn avatar_open(&mut self, ctx: &egui::Context) {
        if matches!(self.stack.last(), Some(Screen::Avatar(_))) {
            return;
        }
        // as the editor itself comes in: no screen change of the dash's
        let splash = self.avatar_splash.as_ref().map(|s| s.fresh());
        self.stack.push(Screen::Avatar(Box::new(crate::avatar::Avatar::loading(splash))));
        self.fade = None;
        if self.avatar_rx.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let (dev, wake) = (self.dev, ctx.clone());
        std::thread::spawn(move || {
            match crate::avatar::splash(&wake, dev) {
                Ok(s) => {
                    let _ = tx.send(crate::avatar::Msg::Splash(s));
                    wake.request_repaint();
                }
                Err(e) => tracing::warn!(target: "avatar", error = %e, "avatar.no_splash"),
            }
            let xuid = screens::settings_of(dev).xuid;
            let _ = tx.send(crate::avatar::Msg::Loaded(crate::avatar::load(dev, xuid)));
            wake.request_repaint();
        });
        self.avatar_rx = Some(rx);
    }

    fn avatar_results(&mut self, ctx: &egui::Context) {
        // the social page draws the saved avatar: looked up at start, when the account changes and after each save's pictures
        let seen = (self.xuid, crate::avatar::PICTURE_VERSION.load(std::sync::atomic::Ordering::Relaxed));
        if self.avatar_seen != Some(seen) {
            self.avatar_seen = Some(seen);
            if let Some(old) = self.hub.me_picture.take() {
                self.art.forget(&old);
            }
            self.hub.me_picture = crate::avatar::body_picture(self.dev, self.xuid);
            if let Some(p) = &self.hub.me_picture {
                self.art.forget(p);
            }
        }
        // the save's work ran under the editor's Saving screen, which says it is done by closing: only a failure is said
        match self.avatar_up.as_ref().and_then(|rx| rx.try_recv().ok()) {
            Some(crate::account::Done::AvatarSet) => self.avatar_up = None,
            Some(crate::account::Done::Failed(why)) => {
                self.avatar_up = None;
                let b = self.message("avatar-not-saved", self.strings.tr("row-avatar"), why, &["button-ok"]);
                self.flow.raise(b);
            }
            _ => {}
        }
        for msg in crate::driver::heard() {
            if let crate::driver::Msg::Failed(why) = msg {
                let text = self
                    .strings
                    .tr_args("avatar-driver-failed", &[("why", encore_core::i18n::FluentValue::from(why))]);
                let b = self.message("avatar-driver-failed", self.strings.tr("row-avatar"), text, &["button-ok"]);
                self.flow.raise(b);
            }
        }
        let said: Vec<crate::avatar::Msg> = self.avatar_rx.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        for msg in said {
            let waiting = matches!(self.stack.last(), Some(Screen::Avatar(a)) if a.is_loading());
            match msg {
                crate::avatar::Msg::Splash(s) => {
                    if let Some(Screen::Avatar(a)) = self.stack.last_mut() {
                        a.set_splash(s.clone());
                    }
                    self.avatar_splash = Some(s);
                }
                crate::avatar::Msg::Loaded(r) => {
                    self.avatar_rx = None;
                    self.avatar_splash = None;
                    match r {
                        // the editor has its own way in (its music and the start screen's intro): in the loading screen's place
                        Ok(l) if waiting => {
                            if let Some(Screen::Avatar(a)) = self.stack.last_mut() {
                                a.open(ctx, l, self.sounds.rate(), &self.gamertag);
                            }
                        }
                        Ok(_) => tracing::info!(target: "avatar", "avatar.loaded_after_back"),
                        Err(why) => {
                            tracing::warn!(target: "avatar", error = %why, "avatar.not_loaded");
                            if waiting {
                                self.stack.pop();
                                self.fade = None;
                                let b = self.message("avatar-failed", self.strings.tr("row-avatar"), why, &["button-ok"]);
                                self.flow.raise(b);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Save and Exit wrote the avatar and the editor's Saving screen is up: under it the avatar's pictures are made, it is uploaded and
    /// made the FH2 driver, and the editor closes when that is done (avatar.rs).
    fn avatar_save(&mut self, ctx: &egui::Context) {
        let dev = self.dev;
        if let Some(Screen::Avatar(a)) = self.stack.last_mut() {
            let (tx, rx) = channel();
            let wake = ctx.clone();
            a.save(dev, tx, move || wake.request_repaint());
            self.avatar_up = Some(rx);
        }
    }

    /// The editor closed (after Save and Exit's work): its screen goes.
    fn avatar_closed(&mut self, done: encore_avatar::editor::ui::Done) {
        if matches!(self.stack.last(), Some(Screen::Avatar(_))) {
            self.stack.pop();
            self.fade = None;
            tracing::info!(target: "avatar", saved = done.saved, "avatar.closed");
        }
    }

    fn picture_results(&mut self) {
        let v = crate::art::PICTURE_VERSION.load(std::sync::atomic::Ordering::Relaxed);
        if v != self.pic_seen {
            self.pic_seen = v;
            self.art.forget(crate::art::OWN_PICTURE_NAME);
        }
        let Some(done) = self.pic_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        self.pic_rx = None;
        match done {
            crate::account::Done::GamerpicSet => {
                let title = self.strings.tr("picture-changed");
                self.flow
                    .toasts
                    .push(crate::toast::ToastKind::Info, title, "", crate::guideui::I_SETTINGS);
                self.rebuild_below();
            }
            crate::account::Done::Failed(why) => {
                let b = self.message("picture-failed", self.strings.tr("row-gamer-picture"), why, &["button-ok"]);
                self.flow.raise(b);
            }
            _ => {}
        }
    }

    /// The account key's answer (read_key). A key: the gamer card's texts for Settings > Profile. None: the first run. A keyring that
    /// could not be read: said, and then the first run, as the FH2MP launcher goes on to its wizard (main_window.py `failed`). While it
    /// waits past KEY_WAIT_TOLD_AFTER, the dash says it waits for the keyring.
    fn key_logic(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.key_rx else { return };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                if !self.key_wait_told {
                    if self.key_asked.elapsed() >= KEY_WAIT_TOLD_AFTER {
                        self.key_wait_told = true;
                        let (t, d) = (self.strings.tr("keyring-waiting"), self.strings.tr("keyring-unlock"));
                        self.flow.toasts.push(crate::toast::ToastKind::Info, t, d, crate::guideui::I_SETTINGS);
                    } else {
                        ctx.request_repaint_after(KEY_WAIT_TOLD_AFTER);
                    }
                }
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("the keyring thread stopped".into()),
        };
        self.key_rx = None;
        tracing::info!(target: "auth", key = ?r, "account.key_read");
        let (profile, failed, first_run) = after_key(&r);
        if profile {
            crate::account::load_profile(self.dev);
        }
        if let Some(e) = failed {
            let t = self.strings.tr("keyring-failed");
            self.flow.toasts.push(crate::toast::ToastKind::Warning, t, e, crate::guideui::I_SETTINGS);
        }
        if first_run {
            self.first_run();
        }
    }

    /// Azimuth into its folder on a thread (System > Game Folders > Azimuth): from the player's ZIP (azimuth_install::install, which keeps
    /// their settings and saves in a folder that has Azimuth), or downloaded from the mirror into a folder that has none (ensure, as
    /// Play does). With no folder chosen it is Encore's own, which becomes the setting (fh3 play.rs ensure_azimuth).
    fn install_azimuth(&mut self, zip: Option<std::path::PathBuf>, ctx: &egui::Context) {
        if self.az_rx.is_some() {
            return;
        }
        let config = encore_core::paths::config_dir(self.dev);
        let mut s = screens::settings_of(self.dev);
        if s.azimuth_dir.is_empty() {
            s.azimuth_dir = encore_core::azimuth_install::default_folder(self.dev).display().to_string();
            if let Err(e) = s.save(&config) {
                tracing::warn!(target: "settings", error = %e, "settings.not_saved");
            }
        }
        let folder = std::path::PathBuf::from(&s.azimuth_dir);
        let cache = encore_core::paths::cache_dir(self.dev);
        let (tx, rx) = channel();
        self.az_rx = Some(rx);
        let t = self.strings.tr("azimuth-installing");
        self.flow.toasts.push(
            crate::toast::ToastKind::Saving,
            t,
            folder.display().to_string(),
            crate::guideui::I_SETTINGS,
        );
        // the first run's Azimuth page: the ZIP list closes back to it, which shows the install going
        if self.stack.iter().any(|s| matches!(s, Screen::Flow(_))) {
            while self.stack.last().is_some_and(|s| s.tag().starts_with("zipfile:")) {
                self.stack.pop();
            }
            if let Some(f) = self.setup_flow() {
                f.azimuth_going();
            }
        }
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let r = match zip {
                Some(z) => encore_core::azimuth_install::install(&z, &folder, &|| false).map(|_| ()),
                None => encore_core::azimuth_install::ensure(&folder, &cache, &mut |_, _| {}, &|| false).map(|_| ()),
            };
            match &r {
                Ok(()) => tracing::info!(target: "setup", folder = %folder.display(), "azimuth.set_up"),
                Err(e) => tracing::warn!(target: "setup", folder = %folder.display(), error = %e, "azimuth.not_set_up"),
            }
            let _ = tx.send(r.map(|_| folder.display().to_string()));
            wake.request_repaint();
        });
    }

    /// Azimuth's install ended: said, and the settings under it taken up again.
    fn azimuth_logic(&mut self) {
        let Some(rx) = &self.az_rx else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.az_rx = None;
        if let Some(f) = self.setup_flow() {
            f.azimuth_done(r.clone());
        }
        let toast = match r {
            Ok(folder) => {
                let t = self
                    .strings
                    .tr_args("azimuth-installed", &[("version", FluentValue::from(encore_core::azimuth::VERSION))]);
                (crate::toast::ToastKind::Info, t, folder)
            }
            Err(e) => (crate::toast::ToastKind::Warning, self.strings.tr("azimuth-install-failed"), e),
        };
        self.flow.toasts.push(toast.0, toast.1, toast.2, crate::guideui::I_SETTINGS);
        self.apply_settings();
        self.rebuild_top();
    }

    /// No account on this PC: the first run over Home (Create Profile / Recover Profile), unless a screen was asked for at the start.
    fn first_run(&mut self) {
        if self.first_run_ok && !self.stack.iter().any(|s| matches!(s, Screen::Flow(_))) {
            self.stack
                .push(Screen::Flow(Box::new(crate::firstrun::Flow::first_run(self.dev, &self.strings))));
        }
    }

    fn apply_settings(&mut self) {
        let c = screens::Ctx {
            dev: self.dev,
            strings: &self.strings,
            update: self.update_row.clone(),
        };
        let s = c.settings();
        self.theme = Theme::of(
            self.dash_override.as_deref().unwrap_or(&s.dash),
            self.theme_override.as_deref().unwrap_or(&s.theme),
        );
        crate::avatar::set_encore(self.theme.encore);
        // System > Server may have switched Live and PTR: the profile's texts are the other server's account's
        crate::account::follow_server(self.dev);
        // the Guide over the dash is laid out and coloured as the dash is (dash/guide.rs)
        let dash = self.dash_override.clone().unwrap_or_else(|| s.dash.clone());
        let colour = self.theme_override.clone().unwrap_or_else(|| s.theme.clone());
        self.guide_look(&dash, &colour);
        for sc in self.stack.iter_mut() {
            if let Screen::Lobbies(p) = sc {
                p.encore = self.theme.encore_lobbies();
            }
        }
        self.sounds.on = s.sounds && self.screenshot.is_none();
        self.flow.discord = s.discord_presence;
        // Gaming Mode keeps the dash full screen whatever the setting says (a saved change of any setting took it out, 2026-11-20)
        self.fullscreen = Some(s.fullscreen || crate::window::gaming_mode());
        self.gamerpic = s.gamerpic;
        self.gamertag = s.gamertag.clone();
        self.xuid = s.xuid;
        self.dash_style = s.dash.clone();
        self.language = s.language.clone();
        if encore_core::i18n::pick(&s.language) != self.strings.locale {
            self.strings = encore_core::i18n::Strings::new(&s.language);
        }
        // a new Azimuth folder can change which games are installed
        self.fill_carousels();
    }

    /// Reads a game's setup on a thread; Game Details takes it from `details_messages`.
    fn load(&mut self, g: Game, ctx: &egui::Context) {
        let wake = ctx.clone();
        details::load(g, self.dev, self.details_tx.clone(), move || wake.request_repaint());
        self.loading += 1;
    }

    /// X on Home: the game's details.
    fn open_details(&mut self, g: Game, ctx: &egui::Context) {
        let d = details::Details::new(g, &self.strings, self.dev, &self.gamertag, self.gamerpic, details::Page::Overview);
        self.open(Screen::Details(Box::new(d)));
        self.load(g, ctx);
        // FH3's Lobbies row (canvas A1-2): one read of the FH3MP server's lobbies, as the signed-in player
        if g == Game::Fh3 {
            self.read_lobbies_once();
        }
    }

    /// The lobbies open on the FH3MP server (None: unknown), for FH3's Game Details wherever it is in the stack.
    pub(super) fn details_lobbies(&mut self, n: Option<usize>) {
        let words = n.map(|n| {
            self.strings
                .tr_args("lobbies-open", &[("count", encore_core::i18n::FluentValue::from(n as i64))])
        });
        for sc in &mut self.stack {
            if let Screen::Details(d) = sc
                && d.game == Game::Fh3
            {
                d.set_lobbies(words.clone().unwrap_or_default());
            }
        }
    }

    /// What a Game Details tile asked for.
    fn details_act(&mut self, g: Game, a: details::Act, ctx: &egui::Context) {
        match a {
            details::Act::Play | details::Act::Offline | details::Act::AzimuthWindow => {
                if !self.busy() {
                    self.select(g);
                    let (offline, window) = (a == details::Act::Offline, a == details::Act::AzimuthWindow);
                    self.begin_play(g, offline, window, ctx);
                }
            }
            details::Act::Repair => {
                let text = self
                    .strings
                    .tr_args("install-progress", &[("percent", encore_core::i18n::FluentValue::from(0))]);
                if let Some(Screen::Details(d)) = self.stack.last_mut() {
                    d.set_repairing(true);
                    d.install = Some(text);
                }
                let wake = ctx.clone();
                details::install(g, self.dev, self.details_tx.clone(), move || wake.request_repaint());
            }
            // a link tile is opened by Game Details itself
            details::Act::Link(_) => {}
            details::Act::ImportSave | details::Act::ExportSave | details::Act::Backups => self.save_tile(g, a),
            // the whole setup for a support request (dialogs.py Check my setup > Copy)
            details::Act::CopySetup => {
                if let Some(Screen::Details(d)) = self.stack.last()
                    && let Some(text) = d.setup_copy()
                {
                    ctx.copy_text(text);
                    let copied = self.strings.tr("copied");
                    self.flow
                        .toasts
                        .push(crate::toast::ToastKind::Info, g.name(), copied, crate::guideui::I_SETTINGS);
                }
            }
        }
    }

    /// What the setup threads found, into Game Details if it is open; what Play is doing, into Game Details.
    fn details_messages(&mut self) {
        let msgs: Vec<details::Msg> = self.details_rx.try_iter().collect();
        for m in msgs {
            match m {
                details::Msg::Status(g, report) => {
                    self.loading = self.loading.saturating_sub(1);
                    if let Some(f) = self.setup_flow()
                        && f.game == g
                    {
                        f.setup_status(report.clone());
                    }
                    for sc in self.stack.iter_mut() {
                        if let Screen::Details(d) = sc
                            && d.game == g
                        {
                            d.set_report(report.clone(), &self.strings);
                        }
                    }
                }
                details::Msg::Progress(g, done, total) => {
                    if let Some(f) = self.setup_flow()
                        && f.game == g
                    {
                        f.setup_progress(done, total);
                    }
                    let pct = (done * 100).checked_div(total).unwrap_or(0) as i64;
                    let text = self
                        .strings
                        .tr_args("install-progress", &[("percent", encore_core::i18n::FluentValue::from(pct))]);
                    for sc in self.stack.iter_mut() {
                        if let Screen::Details(d) = sc
                            && d.game == g
                        {
                            d.install = Some(text.clone());
                        }
                    }
                }
                details::Msg::Installed(g, r) => {
                    if let Some(f) = self.setup_flow()
                        && f.game == g
                    {
                        f.setup_installed(r.clone());
                    }
                    // what Repair installed is news: a toast each (FH2MP shim installed, Azimuth installed)
                    if let Ok(notes) = &r {
                        for n in notes {
                            self.flow
                                .toasts
                                .push(crate::toast::ToastKind::Info, g.name(), n.clone(), crate::guideui::I_SETTINGS);
                        }
                    }
                    let text = match r {
                        Ok(notes) if notes.is_empty() => None,
                        Ok(notes) => Some(notes.join(" ")),
                        Err(e) => Some(e),
                    };
                    for sc in self.stack.iter_mut() {
                        if let Screen::Details(d) = sc
                            && d.game == g
                        {
                            d.set_repairing(false);
                            d.install = text.clone();
                        }
                    }
                }
            }
        }
        let selected = self.selected;
        let game = [("game", FluentValue::from(selected.name()))];
        let caption = match *self.play.lock().unwrap_or_else(|e| e.into_inner()) {
            PlayState::Idle => None,
            PlayState::Starting => Some(self.strings.tr_args("play-starting", &game)),
            PlayState::Running => Some(self.strings.tr_args("play-running", &game)),
        };
        for sc in self.stack.iter_mut() {
            if let Screen::Details(d) = sc {
                d.busy = caption.clone().filter(|_| d.game == selected);
            }
        }
    }

    /// The social page's live avatar (liveavatar.rs): started once there is a saved avatar, drawn while the page is on screen with the
    /// window in front; its look is the right stick's (or the pointer's over it, read against its head, 150 units for full tilt) and its
    /// wave is R3's (or a middle click on it), as XuiAvatar's user control reads them on the 360.
    fn live_avatar(&mut self, ctx: &egui::Context, over_me: bool) {
        let want = (self.xuid, crate::avatar::PICTURE_VERSION.load(std::sync::atomic::Ordering::Relaxed));
        if self.live_for != Some(want) {
            self.live_for = Some(want);
            self.live = None;
            self.hub.me_live = None;
            if self.screenshot.is_none() && crate::avatar::folder(self.dev, self.xuid).join("avatar.bin").is_file() {
                let wake = ctx.clone();
                self.live = Some(crate::liveavatar::Live::start(self.dev, self.xuid, move || wake.request_repaint()));
            }
        }
        let Some(live) = self.live.as_mut() else { return };
        let social = self.stack.is_empty() && self.hub.focus.page() == 1;
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        live.set_active(social && focused);
        if let Some(f) = live.take() {
            self.art.put(ctx, crate::liveavatar::NAME, f.size, &f.rgba);
            let [x, y, w, h] = crate::liveavatar::REGION;
            self.hub.me_live = Some([x as f32, y as f32, w as f32, h as f32]);
        }
        let pointer = self.hub.pointer.take();
        if !social {
            return;
        }
        let raw = crate::pad::raw();
        let mut stick = raw.map(|r| [r.rx as f32 / 32768.0, r.ry as f32 / 32768.0]).unwrap_or([0.0, 0.0]);
        if over_me
            && stick == [0.0, 0.0]
            && let (Some((px, py)), Some((hx, hy))) = (pointer, self.hub.me_head.get())
        {
            stick = [((px - hx) / 150.0).clamp(-1.0, 1.0), ((hy - py) / 150.0).clamp(-1.0, 1.0)];
        }
        live.set_stick(stick);
        let r3 = raw.is_some_and(|r| r.buttons & 0x0080 != 0);
        if (r3 && !self.r3_down) || (over_me && ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Middle))) {
            live.wave();
        }
        self.r3_down = r3;
    }

    fn input(&mut self, ctx: &egui::Context, pointer: Option<egui::Pos2>, hit: Hit, clicked: bool) {
        self.live_avatar(ctx, matches!(hit, Hit::Hub(Item::Me(_))));
        // the pad reader asks it on Linux, where no system query says which window is in front (pad::in_front)
        crate::pad::window_focused(ctx.input(|i| i.viewport().focused.unwrap_or(true)));
        let mut events: Vec<PadEvent> = self.pad.try_iter().collect();
        // the Guide over the dash: its button opens and closes it, and while it is open it takes the pad and the keys (dash/guide.rs)
        if self.guide_input(ctx, &mut events) {
            return;
        }
        // a message box over everything takes the pad, the keys and the mouse (dash/flow.rs)
        let boxed = self.flow.box_up();
        // the avatar editor reads the pad (pad::raw), the keys and the mouse itself, and B is its own (Save and Exit at its top menu);
        // its loading screen is the dash's, where B goes back
        if !boxed && matches!(self.stack.last(), Some(Screen::Avatar(a)) if !a.is_loading()) {
            return;
        }
        // the on-screen keyboard takes the physical one: what is typed or pasted goes into its line, Backspace deletes, Enter is Done,
        // Escape is B
        let typing = !boxed && self.stack.last().is_some_and(Screen::typing);
        if typing && let Some(flow) = self.stack.last_mut() {
            ctx.input(|i| {
                for ev in &i.events {
                    match ev {
                        egui::Event::Text(t) | egui::Event::Paste(t) => flow.type_text(t),
                        egui::Event::Key {
                            key: Key::Backspace,
                            pressed: true,
                            ..
                        } => flow.backspace(),
                        egui::Event::Key {
                            key: Key::Enter,
                            pressed: true,
                            ..
                        } => flow.enter(),
                        egui::Event::Key {
                            key: Key::Escape,
                            pressed: true,
                            ..
                        } => events.push(PadEvent::B),
                        _ => {}
                    }
                }
            });
        }
        let mut toggle_fs = false;
        ctx.input(|i| {
            // on the keyboard, as the Guide takes a PC's keys there (overlay.cpp): Left and Right are LB and RB, the caret
            for (k, e) in if typing {
                vec![(Key::ArrowLeft, PadEvent::Lb), (Key::ArrowRight, PadEvent::Rb)]
            } else {
                vec![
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
                ]
            } {
                // Alt+Enter is full screen, not A
                if k == Key::Enter && i.modifiers.alt {
                    continue;
                }
                if i.key_pressed(k) {
                    events.push(e);
                }
            }
            // F11 and Alt+Enter switch full screen
            if self.screenshot.is_none() && (i.key_pressed(Key::F11) || (i.modifiers.alt && i.key_pressed(Key::Enter))) {
                toggle_fs = true;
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
        // in Gaming Mode the dash is the whole screen: the key leaves it so
        if toggle_fs && !crate::window::gaming_mode() {
            let on = !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            match encore_core::settings::Settings::edit(&encore_core::paths::config_dir(self.dev), self.dev, |s| s.fullscreen = on) {
                Ok(_) => tracing::info!(target: "settings", setting = "fullscreen", value = on, by = "key", "settings.changed"),
                Err(e) => tracing::warn!(target: "settings", error = %e, "settings.not_saved"),
            }
            self.fullscreen = Some(on);
        }
        while self.wheel.abs() >= WHEEL_NOTCH {
            let fwd = self.wheel > 0.0;
            self.wheel -= WHEEL_NOTCH.copysign(self.wheel);
            events.push(match (self.stack.is_empty() && !boxed, fwd) {
                (true, true) => PadEvent::Rb,
                (true, false) => PadEvent::Lb,
                (false, true) => PadEvent::Down,
                (false, false) => PadEvent::Up,
            });
        }
        for e in events {
            if self.flow_pad(e) {
                continue;
            }
            // B on Play's progress cancels Play (while it can be)
            if e == PadEvent::B && matches!(self.stack.last(), Some(Screen::Progress(_))) {
                self.cancel_play();
                continue;
            }
            if let Some(sc) = self.stack.last_mut() {
                match e {
                    PadEvent::B => self.back(),
                    // X in the reader: the post in the browser, as its Open in Browser row
                    PadEvent::X if sc.tag().strip_prefix("read:").is_some_and(|u| !u.is_empty()) => {
                        self.sounds.play("cue/snd_buttonselect"); // legend_X
                        crate::notices::open_link(&sc.tag()["read:".len()..]);
                    }
                    PadEvent::X if sc.tag().starts_with("folder:") => {
                        let c = screens::Ctx {
                            dev: self.dev,
                            strings: &self.strings,
                            update: self.update_row.clone(),
                        };
                        let outcome = sc.form_mut().map(|f| screens::choose_folder(&c, f));
                        match outcome {
                            Some(screens::Outcome::Back) => {
                                self.sounds.play("cue/snd_buttonselect"); // legend_X
                                self.chosen();
                            }
                            Some(screens::Outcome::Note(m)) => {
                                self.sounds.play("xam/btn_InactiveFocus");
                                if let Some(f) = self.stack.last_mut().and_then(Screen::form_mut) {
                                    f.message = Some(m);
                                }
                            }
                            _ => {}
                        }
                    }
                    e => sc.pad(e),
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
                // the right stick turns the focused page's carousel
                PadEvent::RsLeft | PadEvent::RsRight if !self.hub.arriving() => {
                    let p = self.hub.focus.page();
                    if let Some(c) = self.hub.carousels.get_mut(&p) {
                        c.turn(e == PadEvent::RsRight);
                    }
                }
                // Start plays Home's game from any page of the hub (gamepad.py: Start = Play)
                // Y opens Friends (gamepad.py: Y = friends panel): the Guide's (where there is no Guide yet, nothing opens)
                PadEvent::Y if !self.hub.arriving() => {
                    self.sounds.play("cue/snd_buttonselect"); // legend_Y
                    self.guide_open(guide::Open::Friends);
                }
                PadEvent::Start if !self.hub.arriving() && !self.busy() => {
                    self.sounds.play("cue/snd_buttonselect");
                    self.play_selected(ctx);
                }
                _ => {}
            }
        }
        // the mouse: what it moves onto takes the focus, a click on the focused item is A
        if let Some(pos) = pointer.filter(|_| self.screenshot.is_none()) {
            let moved = self.last_pointer.is_some_and(|l| l != pos);
            self.last_pointer = Some(pos);
            match (hit, self.stack.last_mut()) {
                (Hit::Box(i), _) => self.flow_mouse(i, moved, clicked),
                _ if boxed => {}
                (Hit::Row(i), Some(sc)) => {
                    if moved {
                        sc.hover(i);
                    }
                    if clicked {
                        sc.click(i);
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
            Some(sc) => sc.legend(),
            None => self.hub.legend(),
        };
        // the legend is the fixed layer's: it fades up with the hub as it arrives
        let alpha = match self.stack.last() {
            Some(_) => 1.0,
            None => self.hub.intro_now().0,
        };
        // canvas A1 (the user's choice for every screen, 2026-11-18): the Encore theme's keys are the Guide's outlined ones (encore.rs
        // badge) on the 360 legend's line
        if self.theme.encore {
            let words: Vec<(&str, String)> = items.iter().map(|(k, id)| (*k, self.strings.tr(id))).collect();
            crate::encore::legend(s, &self.theme.guide, &words, LEGEND_X, LEGEND_Y + LEGEND_GLYPH / 2.0, alpha);
            return;
        }
        let mut x = LEGEND_X;
        for (pic, id) in items {
            s.image(pic, r(x - 6.0, LEGEND_Y, LEGEND_GLYPH, LEGEND_GLYPH), rgb(255, 255, 255), alpha);
            // a picture without a caption shares the next one's (LB RB Switch): the next picture 8 after it, as the board spaces them
            if id.is_empty() {
                x += LEGEND_GLYPH + 8.0;
                continue;
            }
            let label = self.strings.tr(id);
            let w = s.text(
                &label,
                r(x + 30.0, LEGEND_Y, 512.0, LEGEND_GLYPH),
                LEGEND_PT,
                Face::Regular,
                self.theme.legend,
                [15, 15, 15, 127],
                Al::Start,
                Al::Center,
                alpha,
            );
            x += 30.0 + w + 22.0;
        }
    }
}

/// Wheel movement (points) that makes one step: a notch of a Windows mouse wheel.
const WHEEL_NOTCH: f32 = 50.0;

/// What the pointer is over: a hub item, or an item of the top screen (a row, or a board's item).
#[derive(Clone, Copy)]
enum Hit {
    None,
    Hub(Item),
    Row(usize),
    /// A button of the message box over everything.
    Box(usize),
}

/// A screen change in flight, as XB360_DASH's Navigator plays one: `t` 0 -> 1 over 0.28 s, smoothstepped; the shallower of the two
/// screens (the hub is the shallowest) moves toward the viewer to 1.12 and fades, the deeper one only fades; going back is the same
/// movement backwards. `leaving`: the screen going away when going back.
struct Fade {
    t: f32,
    leaving: Option<Screen>,
    forward: bool,
}

const TRANSITION_SECONDS: f32 = 0.28;
const TRANSITION_ZOOM: f32 = 1.12;

/// One screen of a transition: the hub or a form.
#[derive(Clone, Copy)]
enum Layer<'a> {
    Hub,
    Screen(&'a Screen),
}

/// Opens a folder in the system's file manager.
fn reveal(dir: &std::path::Path) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        tracing::warn!(target: "dash", error = %e, folder = %dir.display(), "dash.folder_not_opened");
        return;
    }
    let r = if cfg!(windows) {
        std::process::Command::new("explorer").arg(dir).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(dir).spawn()
    };
    if let Err(e) = r {
        tracing::warn!(target: "dash", error = %e, folder = %dir.display(), "dash.folder_not_opened");
    }
}

impl eframe::App for Dash {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = if self.theme.x360 {
            Color32::BLACK
        } else {
            Color32::from_rgb(0x15, 0x16, 0x1f)
        };
        c.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // a sound stream whose device went away is dropped at once, not left reporting it (sound.rs)
        self.sounds.heal();
        if let Some(st) = &mut self.stats {
            st.frame(frame.info().cpu_usage);
            st.step += ctx.input(|i| i.stable_dt).min(0.1);
            if st.walk && st.step >= 0.4 && self.stack.is_empty() {
                st.step = 0.0;
                let before = self.hub.focus;
                self.hub.go(if st.right { Dir::Right } else { Dir::Left });
                if self.hub.focus == before {
                    st.right = !st.right;
                }
            }
            if st.walk {
                ctx.request_repaint();
            }
        }
        // every way of closing (Exit, the window's X, Alt+F4, a later start's --quit) asks first while a game Encore started runs
        if ctx.input(|i| i.viewport().close_requested()) && self.screenshot.is_none() {
            let running = matches!(*self.play.lock().unwrap_or_else(|e| e.into_inner()), PlayState::Running);
            if !self.closing(running) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        // full screen as the settings want it
        if let Some(want) = self.fullscreen.take()
            && self.screenshot.is_none()
            && ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) != want
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(want));
        }
        if let Some(rx) = &self.pack
            && let Ok(r) = rx.try_recv()
        {
            self.pack = None;
            if let Ok(p) = r {
                self.art = Art::new(Some(p.clone()), self.art.segoe).with_art_dir(self.art.art_dir.clone());
                self.preload = true;
                let on = self.sounds.on;
                self.sounds = Sounds::new(Some(p), on, self.dev);
            }
        }
        self.key_logic(ctx);
        self.azimuth_logic();
        // the game art arrived: pictures read again (the ones looked for before were remembered as missing), the carousels refilled
        if let Some(rx) = &self.art_rx
            && let Ok(ok) = rx.try_recv()
        {
            self.art_rx = None;
            if ok {
                self.art = Art::new(self.art.pack.clone(), self.art.segoe).with_art_dir(self.art.art_dir.clone());
                self.preload = true;
                self.fill_carousels();
            }
        }
        // the hub's pictures, decoded before they are first drawn (Hub::pictures)
        if self.preload {
            self.preload = false;
            for name in self.hub.pictures(self.gamerpic) {
                self.art.tex(ctx, &name);
                if let Some(big) = crate::art::larger(&name) {
                    self.art.tex(ctx, big);
                }
            }
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let mut moving = self.hub.tick(dt);
        // the carousels run on real time: an idle dash draws few frames, and `dt` is a frame's
        let now = ctx.input(|i| i.time);
        let real = self.clock.map_or(0.0, |t| (now - t).clamp(0.0, 60.0)) as f32;
        self.clock = Some(now);
        for c in self.hub.carousels.values_mut() {
            moving |= c.tick(real);
        }
        if let Some(w) = self.hub.carousels.values().filter_map(|c| c.wait()).reduce(f32::min) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f32(w));
        }
        for name in std::mem::take(&mut self.hub.sounds) {
            self.sounds.play(&name);
        }
        if let Some(it) = self.hub.activated.take() {
            self.act(it, ctx);
        }
        // what the top screen finished: a row or a Game Details tile
        let mut row = None;
        let mut tile = None;
        let mut details_form: Option<String> = None;
        let mut link: Option<String> = None;
        let mut said = Vec::new();
        let (mut launch, mut details_of) = (None, None);
        if let Some(sc) = self.stack.last_mut() {
            moving |= sc.tick(dt);
            for name in sc.take_sounds() {
                self.sounds.play(&name);
            }
            match sc {
                Screen::Avatar(_) => {}
                Screen::Form(f) => row = f.activated.take(),
                Screen::Details(d) => {
                    tile = d.activated.take().map(|a| (d.game, a));
                    if let Some((_, details::Act::Link(i))) = tile {
                        link = d.link(i).map(str::to_string);
                    }
                    details_form = d.open_form.take();
                    // the Mods page: a mod's page, and what an install or a removal says
                    link = link.or(d.open_link.take());
                    said = std::mem::take(&mut d.said);
                }
                Screen::MyGames(g) => {
                    launch = g.activated.take().and_then(|i| g.titles[i].game);
                    details_of = g.details.take().and_then(|i| g.titles[i].game);
                }
                Screen::Flow(_) | Screen::Lobbies(_) => {}
                Screen::Progress(_) => {}
            }
        }
        if let Some(url) = link {
            crate::notices::open_link(&url);
        }
        // a mod installed or removed: a notification (Material Icons' extension); it failed: the message box, as a failed save copy
        for s in said {
            match s {
                details::Said::Toast(title, text) => self.flow.toasts.push(crate::toast::ToastKind::Info, title, text, 0xe87b),
                details::Said::Box(title, text) => {
                    let b = self.message("mods", title, text, &["button-ok"]);
                    self.flow.raise(b);
                }
            }
        }
        // an options row of Game Details: its list over the screen (screens.rs builds it)
        if let Some(name) = details_form {
            let c = screens::Ctx {
                dev: self.dev,
                strings: &self.strings,
                update: self.update_row.clone(),
            };
            if let Some(f) = screens::for_tile(&c, &name) {
                self.sounds.play("cue/snd_buttonselect");
                self.open(Screen::Form(Box::new(f)));
            }
        }
        self.flow_requests(ctx);
        if let Some(g) = launch {
            self.select(g);
            if !self.busy() {
                self.begin_play(g, false, false, ctx);
            }
        }
        if let Some(g) = details_of {
            self.select(g);
            self.open_details(g, ctx);
        }
        if let Some(row) = row {
            let c = screens::Ctx {
                dev: self.dev,
                strings: &self.strings,
                update: self.update_row.clone(),
            };
            let outcome = match self.stack.last().and_then(Screen::form) {
                Some(f) => screens::act(&c, f, row),
                None => screens::Outcome::Nothing,
            };
            match outcome {
                screens::Outcome::Open(next) => self.open(Screen::Form(next)),
                screens::Outcome::Avatar => self.avatar_open(ctx),
                screens::Outcome::Account(which) => self.account_flow(which),
                screens::Outcome::Copy(text) => {
                    ctx.copy_text(text);
                    let copied = self.strings.tr("copied");
                    if let Some(f) = self.stack.last_mut().and_then(Screen::form_mut)
                        && let Some(r) = f.rows.get_mut(row)
                    {
                        r.note = Some(copied);
                    }
                }
                screens::Outcome::Note(m) => {
                    if let Some(f) = self.stack.last_mut().and_then(Screen::form_mut)
                        && let Some(r) = f.rows.get_mut(row)
                    {
                        r.note = Some(m);
                    }
                }
                screens::Outcome::Back => {
                    // a row that goes back: B's sound once its press has played (XB360_DASH main.cpp:418-421, Navigator.cpp:1193)
                    self.sounds.play(crate::sfx::tiles(crate::sfx::Cue::Back));
                    self.chosen();
                }
                screens::Outcome::SelfUpdate => self.self_update(row, ctx),
                screens::Outcome::Changed(f) => {
                    if let Some(top) = self.stack.last_mut() {
                        *top = Screen::Form(f);
                    }
                    self.apply_settings();
                    self.rebuild_below();
                }
                screens::Outcome::Reveal(dir) => reveal(&dir),
                screens::Outcome::AzimuthWindow(g) => self.details_act(g, details::Act::AzimuthWindow, ctx),
                screens::Outcome::Picture(path) => self.picture_from(&path, ctx),
                screens::Outcome::RemovePicture => self.picture_job(None, ctx),
                screens::Outcome::StockPicture(n) => {
                    let png = self
                        .art
                        .picture_bytes(&crate::art::stock_picture(n))
                        .and_then(|b| encore_core::images::square_png(&b, 256, true));
                    if png.is_some() {
                        self.picture_job(png, ctx);
                    }
                    self.sounds.play(crate::sfx::tiles(crate::sfx::Cue::Back));
                    self.chosen();
                }
                screens::Outcome::Link(url) => crate::notices::open_link(&url),
                screens::Outcome::InstallAzimuth(zip) => self.install_azimuth(zip, ctx),
                // a Home > News row: the item it listed when the list opened
                screens::Outcome::Read(i) => self.read(self.news_shown.get(i).cloned()),
                screens::Outcome::SaveCopy(a) => self.ask_copy(a),
                screens::Outcome::Nothing => {}
            }
        }
        if let Some((g, a)) = tile {
            self.details_act(g, a, ctx);
        }
        self.details_messages();
        self.update_status();
        moving |= self.flow_logic(ctx);
        self.avatar_results(ctx);
        moving |= self.community_logic(ctx);
        self.guide_logic(ctx);
        if let Ok(feed) = self.feed_rx.try_recv() {
            self.news = crate::feed::news(&feed, screens::unix_now());
            self.feed = feed;
            self.refresh_news();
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
            // the hub's arrival (1.16 s) has played out, and the setup reads have come back (10 s at most)
            let waiting = self.loading > 0 && self.started.elapsed() < std::time::Duration::from_secs(10);
            // ENCORE_SHOT_FRAMES: more frames before the shot, for a screen a server fills over seconds (the chat against a test server)
            let more: u32 = std::env::var("ENCORE_SHOT_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            if self.frames >= 90 + more && !waiting && !self.hub.arriving() && !self.shot {
                self.shot = true;
                let c = ctx.clone();
                ctx.request_screenshot(move |image| {
                    save_png(&path, &image);
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                    c.request_repaint();
                });
            } else if !self.shot {
                ctx.request_repaint();
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // the 1280 x 720 design keeps its proportions in the middle of the window, as XB360_DASH letterboxes its canvas
        // (QuadRenderer::SetLetterboxViewport); what lies beyond it is not bars: the backdrop runs to the window's edges and the hub's
        // neighbouring pages show into the extra width
        let full = ui.max_rect();
        let sc = (full.width() / W).min(full.height() / H);
        let origin = full.center() - egui::Vec2::new(W, H) * sc / 2.0;
        let ctx = ui.ctx().clone();
        let (pointer, clicked) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_clicked()));
        // the avatar editor on top: the whole window is its own (no backdrop, screens or legend of the dash's), with the HUD's boxes, the
        // Guide and the window's buttons over it; it takes no input while the Guide or a box is up (avatar.rs), nor in a screenshot run,
        // so the pointer or a pad on the desk cannot move it and runs repeat (as avedit's tours ignore real controllers)
        let input = !self.guide_is_open() && !self.flow.box_up() && self.screenshot.is_none();
        let (avatar_done, avatar_saved) = match self.stack.last_mut() {
            Some(Screen::Avatar(a)) => (a.frame(ui, full, input), a.take_saved()),
            _ => (None, false),
        };
        if avatar_saved {
            self.avatar_save(&ctx);
        }
        let avatar = matches!(self.stack.last(), Some(Screen::Avatar(_)));
        let (hit, on_window) = {
            let s = Surface {
                p: ui.painter().with_clip_rect(full),
                origin,
                s: sc,
                art: &self.art,
                ctx: ctx.clone(),
            };
            let view = s.visible();
            // the backdrop is the fixed layer's: black while the hub's arrival holds, then up with it (XB360_DASH BuildLayers); its ramp
            // runs from the window's top to its bottom (it is flat across, xur_cook.py BACKDROP_STOPS)
            let arrive = if self.stack.is_empty() { self.hub.intro_now().0 } else { 1.0 };
            if !avatar {
                s.gradient(view, &self.theme.backdrop, -90.0, arrive);
            }
            // the Guide's screens bring no backdrop of their own: they are an overlay over what is here (Screen::overlay)
            if !self.theme.x360 && !avatar {
                // the canvas's vignette over the backdrop: clear to half way, black at 38 % at the far corners, about (640, 396) of the
                // canvas; the window's own corners here. Not on Xbox: the console's backdrop is flat across (xur_cook.py).
                s.radial(
                    R {
                        x: view.x + view.w * (0.5 - 905.0 / W),
                        y: view.y + view.h * (396.0 - 560.0) / H,
                        w: view.w * 1810.0 / W,
                        h: view.h * 1120.0 / H,
                    },
                    &[(0.0, [0, 0, 0, 0]), (0.5, [0, 0, 0, 0]), (1.0, [0, 0, 0, 97])],
                    arrive,
                );
            }
            let tr = |id: &str| self.strings.tr(id);
            let caption = |p: usize| self.panel_caption(p);
            let current = self.stack.last().map(Layer::Screen).unwrap_or(Layer::Hub);
            let draw = |l: Layer, scale: f32, alpha: f32| match l {
                Layer::Hub => self
                    .hub
                    .draw(&s, &self.theme, &tr, &self.gamertag, self.gamerpic, &caption, (scale, alpha)),
                Layer::Screen(f) => f.draw(&s.zoomed(scale), &self.theme, alpha),
            };
            // a HUD scene on top: what is under it as it is, the HUD over it
            let overlay = self.stack.last().filter(|sc| sc.overlay());
            let under = match self.stack.len() {
                n if n >= 2 => Layer::Screen(&self.stack[n - 2]),
                _ => Layer::Hub,
            };
            match &self.fade {
                _ if avatar => {}
                _ if overlay.is_some() => {
                    draw(under, 1.0, 1.0);
                    draw(current, 1.0, 1.0);
                }
                Some(fd) => {
                    let t = fd.t.clamp(0.0, 1.0);
                    let e = t * t * (3.0 - 2.0 * t);
                    let outgoing = match &fd.leaving {
                        Some(f) => Layer::Screen(f),
                        None if self.stack.len() >= 2 => Layer::Screen(&self.stack[self.stack.len() - 2]),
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
            // the Guide has its own legend under its page: the dash's is not drawn under it
            if !self.guide_is_open() {
                self.legend(&s);
            }
            // the HUD's boxes and notifications over everything (dash/flow.rs)
            self.flow_draw(&s);
            // the Guide over all of it, its notifications too, as the game's Guide is over the game (dash/guide.rs)
            guide::paint(&mut self.guide, &ctx, &s.p, full);
            let on_window = window::draw(&s, &self.theme, &ctx, full, pointer.filter(|_| self.screenshot.is_none()), self.hover);
            let hit = match pointer.filter(|_| on_window == window::Spot::Dash).map(|p| s.design(p)) {
                Some((x, y)) if self.flow.box_up() => self.flow.box_hit(x, y).map(Hit::Box).unwrap_or(Hit::None),
                Some((x, y)) => match self.stack.last() {
                    Some(sc) => sc.hit(x, y).map(Hit::Row).unwrap_or(Hit::None),
                    None => self.hub.hit(&s, &tr, x, y).map(Hit::Hub).unwrap_or(Hit::None),
                },
                None => Hit::None,
            };
            (hit, on_window)
        };
        if self.screenshot.is_none() {
            window::act(&ctx, on_window, &mut self.window);
        }
        if let Some(done) = avatar_done {
            self.avatar_closed(done);
        }
        self.input(&ctx, pointer, hit, clicked && on_window == window::Spot::Dash);
    }
}

pub(crate) fn save_png(path: &std::path::Path, image: &Arc<egui::ColorImage>) {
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
    /// Copy a Save's two lists are screens over the Saves page, so B walks back one at a time: the second list closes onto the first as
    /// it was, the first onto the Saves page with Copy a Save still focused (A there opens the first list again). Yes to the box closes
    /// both at once, back onto the Saves page, where the copy is told; nothing else closes with them.
    #[test]
    fn b_walks_back_through_copy_a_saves_lists_and_yes_closes_them() {
        use super::{Screen, close_copy_lists, screens, step_back};
        use crate::details::{Details, Game, Page};
        use crate::pad::PadEvent;
        let strings = encore_core::i18n::Strings::new("en-US");
        let c = screens::Ctx {
            dev: false,
            strings: &strings,
            update: None,
        };
        let az = crate::details::save_fixture("dash");
        let s = encore_core::settings::Settings {
            azimuth_dir: az.display().to_string(),
            xuid: 0x123,
            gamertag: "Tester".into(),
            ..Default::default()
        };
        let lists = |d: Details| {
            let mut d = d;
            d.pad(PadEvent::A);
            let mut from = screens::build(&c, &s, &d.open_form.take().unwrap()).unwrap();
            from.set_focus(1);
            let Some(screens::Outcome::Open(to)) = screens::copy_pick(&c, &s, &from, 1) else {
                panic!("User_ABC opens the profiles")
            };
            vec![Screen::Details(Box::new(d)), Screen::Form(Box::new(from)), Screen::Form(to)]
        };
        let details = || {
            let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::Saves);
            d.with_saves_of(&az, 0x123, "Tester", &strings);
            d.screen("saves:copy");
            d
        };
        let mut stack = lists(details());
        assert!(step_back(&mut stack).is_some_and(|f| f.tag().starts_with("saveto:fh2:")));
        assert_eq!(
            (stack.len(), stack[1].tag().as_str(), stack[1].form().map(|f| f.focus)),
            (2, "savefrom:fh2", Some(1))
        );
        assert!(step_back(&mut stack).is_some_and(|f| f.tag() == "savefrom:fh2"));
        let Some(Screen::Details(d)) = stack.last_mut() else { panic!() };
        d.pad(PadEvent::A);
        assert_eq!(d.open_form.as_deref(), Some("savefrom:fh2"), "Copy a Save still has the focus");

        let mut stack = lists(details());
        assert!(close_copy_lists(&mut stack).is_some_and(|f| f.tag().starts_with("saveto:")));
        assert_eq!((stack.len(), stack[0].tag()), (1, "details:fh2".to_string()));
        assert!(close_copy_lists(&mut stack).is_none());
        std::fs::remove_dir_all(&az).ok();
    }

    /// main_window.py start: a key reads the profile; none opens the first run; a keyring that failed is said, then the first run.
    #[test]
    fn the_keys_answer_opens_the_profile_or_the_first_run() {
        use super::after_key;
        assert_eq!(after_key(&Ok(true)), (true, None, false));
        assert_eq!(after_key(&Ok(false)), (false, None, true));
        assert_eq!(after_key(&Err("locked".into())), (false, Some("locked".to_string()), true));
    }

    #[test]
    fn every_word_on_the_dash_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        let mut used: Vec<&str> = vec![
            "button-select",
            "button-game-details",
            "button-switch-game",
            "play-starting",
            "play-running",
            "row-update-encore",
            "update-game-running",
            "keyring-waiting",
            "keyring-unlock",
            "keyring-failed",
        ];
        for p in crate::hub::pages(true) {
            used.push(p.name);
            used.extend(p.tiles.iter().map(|t| t.label));
        }
        for id in used {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }

    #[test]
    fn the_window_icon_is_the_512_logo() {
        let icon = eframe::icon_data::from_png_bytes(super::ICON_PNG).unwrap();
        assert_eq!((icon.width, icon.height), (512, 512));
        // the rounded square's corner is transparent, its middle is not
        assert_eq!(icon.rgba[3], 0);
        assert_eq!(icon.rgba[(256 * 512 + 40) * 4 + 3], 255);
    }
}

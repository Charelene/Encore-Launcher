//! The dash: the 360-style hub from the design canvas "360 Style Launcher" (artboard 1, Home). Everything is drawn on a fixed 1280x720
//! design surface at the canvas's own coordinates and scaled to the window; the numbers below are the canvas's.
//!
//! Pages slide sideways (home, social, games, settings); the neighbours of the current page show at 52 %. Left and Right (LB and RB) change
//! the page, Up and Down move the focus, hovering a tile focuses it.
//!
//! Stand-ins until the real assets are chosen: Segoe UI comes from Windows when present (the canvas's own stand-in), the icons are Material
//! Icons (filled; the canvas uses the outlined set), the key art is the canvas's hatched placeholder.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Key, Mesh, Pos2, Rect, Shape, Stroke, Vec2, epaint::text::FontInsert, epaint::text::InsertFontFamily,
};

const W: f32 = 1280.0;
const H: f32 = 720.0;
const TILE_W: f32 = 174.5;
const GAP: f32 = 4.0;
const TEXT: Color32 = Color32::from_rgb(0xeb, 0xeb, 0xeb);
/// Around the design surface when the window's shape is not 16:9 (the canvas page's own background).
const LETTERBOX: Color32 = Color32::from_rgb(0x15, 0x16, 0x1f);
const ICONS: &[u8] = include_bytes!("../../../guide/third_party/material-icons/MaterialIcons-Regular.ttf");

/// The backdrop's vertical ramp: (offset 0..1, grey).
const RAMP: [(f32, [u8; 3]); 8] = [
    (0.0, [73, 73, 75]),
    (0.0833, [81, 81, 83]),
    (0.2778, [104, 104, 107]),
    (0.5556, [166, 166, 168]),
    (0.6111, [177, 177, 178]),
    (0.7222, [185, 185, 186]),
    (0.7778, [179, 179, 179]),
    (1.0, [142, 141, 143]),
];

struct Tile {
    label: &'static str,
    icon: char,
    count: &'static str,
    dim: bool,
}

const fn tile(label: &'static str, icon: char) -> Tile {
    Tile {
        label,
        icon,
        count: "",
        dim: false,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    /// A column of tiles beside the big panel (home, games).
    Panel,
    /// A column of tiles with counts in their corners beside the player's card (social).
    Me,
    /// Two rows of four (settings).
    Grid,
}

struct Page {
    name: &'static str,
    /// Where the page sits on the strip of pages (canvas `ox`).
    ox: f32,
    /// The tile column's left edge.
    col: f32,
    layout: Layout,
    panel: Option<(&'static str, &'static str)>,
    tiles: Vec<Tile>,
}

fn pages(game: &'static str) -> Vec<Page> {
    vec![
        Page {
            name: "page-home",
            ox: 0.0,
            col: 230.6,
            layout: Layout::Panel,
            panel: Some(("[Key art: Forza Horizon 2, 640 x 398]", game)),
            tiles: vec![
                tile("tile-play-game", '\u{e039}'),
                tile("tile-lobbies", '\u{e153}'),
                tile("tile-news", '\u{eb81}'),
            ],
        },
        Page {
            name: "page-social",
            ox: 975.6,
            col: 207.0,
            layout: Layout::Me,
            panel: None,
            tiles: vec![
                Tile {
                    count: "",
                    ..tile("tile-friends", '\u{e7ef}')
                },
                Tile {
                    count: "",
                    ..tile("tile-party", '\u{e311}')
                },
                Tile {
                    count: "",
                    ..tile("tile-messages", '\u{e158}')
                },
                Tile {
                    count: "",
                    ..tile("tile-lobbies", '\u{e153}')
                },
            ],
        },
        Page {
            name: "page-games",
            ox: 1928.0,
            col: 229.7,
            layout: Layout::Panel,
            panel: Some(("[Promo art, 640 x 398]", "[Promo text]")),
            tiles: vec![
                tile("tile-my-games", '\u{ea28}'),
                Tile {
                    dim: true,
                    ..tile("tile-browse-games", '\u{ea12}')
                },
                Tile {
                    dim: true,
                    ..tile("tile-search-games", '\u{e8b6}')
                },
            ],
        },
        Page {
            name: "page-settings",
            ox: 2880.5,
            col: 230.6,
            layout: Layout::Grid,
            panel: None,
            tiles: vec![
                tile("tile-profile", '\u{e7fd}'),
                tile("tile-preferences", '\u{e429}'),
                tile("tile-account", '\u{f02e}'),
                tile("tile-servers", '\u{e875}'),
                tile("tile-game-folders", '\u{e2c8}'),
                tile("tile-controller", '\u{e30f}'),
                tile("tile-sounds", '\u{e050}'),
                tile("tile-exit", '\u{e8ac}'),
            ],
        },
    ]
}

impl Page {
    /// Tile `i`'s rectangle on the page (page-local design coordinates).
    fn tile_rect(&self, i: usize) -> Rect {
        let n = self.tiles.len() as f32;
        match self.layout {
            Layout::Grid => {
                let (c, r) = ((i % 4) as f32, (i / 4) as f32);
                let h = 197.9;
                Rect::from_min_size(Pos2::new(self.col + c * (TILE_W + GAP), 178.0 + r * (h + GAP)), Vec2::new(TILE_W, h))
            }
            _ => {
                let h = (400.0 - (n - 1.0) * GAP) / n;
                Rect::from_min_size(Pos2::new(self.col, 178.0 + i as f32 * (h + GAP)), Vec2::new(TILE_W, h))
            }
        }
    }

    fn step(&self, from: usize, key: Key) -> usize {
        let n = self.tiles.len();
        match (self.layout, key) {
            (Layout::Grid, Key::ArrowDown) if from + 4 < n => from + 4,
            (Layout::Grid, Key::ArrowUp) if from >= 4 => from - 4,
            (Layout::Grid, _) => from,
            (_, Key::ArrowDown) => (from + 1).min(n - 1),
            (_, Key::ArrowUp) => from.saturating_sub(1),
            _ => from,
        }
    }
}

struct Dash {
    pages: Vec<Page>,
    cur: usize,
    focus: Vec<usize>,
    gamertag: String,
    fonts: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    /// The words (labels in `pages` are message ids, locales/en-US/encore.ftl).
    strings: encore_core::i18n::Strings,
    dev: bool,
    /// The game on Home (Settings::selected_game): what Play Game starts and Y switches.
    selected: Game,
    play: Arc<Mutex<PlayState>>,
}

/// The games Home can show. Forza Horizon 2 still plays from the FH2MP launcher; Play Game starts Forza Horizon 3.
#[derive(Clone, Copy, PartialEq)]
enum Game {
    Fh2,
    Fh3,
}

impl Game {
    fn from_setting(s: &str) -> Game {
        if s == "fh3" { Game::Fh3 } else { Game::Fh2 }
    }
    fn id(self) -> &'static str {
        match self {
            Game::Fh2 => "fh2",
            Game::Fh3 => "fh3",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Game::Fh2 => encore_fh2::NAME,
            Game::Fh3 => encore_fh3::NAME,
        }
    }
}

/// What Play Game is doing, shared with its thread.
#[derive(Clone, PartialEq)]
enum PlayState {
    Idle,
    Starting,
    Running,
    /// Play stopped before the game ran: the reason, for the caption.
    Failed(String),
}

/// Play Game for FH3 on a thread of its own: every Play step, then the game; the thread stays while the game runs (the UDP relay lives in
/// it) and cleans up after it.
fn start_fh3(dev: bool, state: Arc<Mutex<PlayState>>, ctx: egui::Context) {
    let set = move |s: PlayState| {
        *state.lock().unwrap_or_else(|e| e.into_inner()) = s;
        ctx.request_repaint();
    };
    set(PlayState::Starting);
    std::thread::spawn(move || {
        let r = (|| -> Result<(), String> {
            let mut f = crate::cli::fh3(dev, &[])?;
            if f.identity.is_none() {
                return Err("No account key on this PC.".into());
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
        })();
        set(match r {
            Ok(()) => PlayState::Idle,
            Err(e) => {
                tracing::warn!(target: "play", error = %e, "play.blocked");
                PlayState::Failed(e)
            }
        });
    });
}

/// Opens the dash. `screenshot`: draw it once, save the picture there and close.
pub fn run(dev: bool, screenshot: Option<PathBuf>) -> eframe::Result {
    let title = if dev { "Encore (dev)" } else { "Encore" };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([W, H])
            .with_min_inner_size([640.0, 360.0]),
        ..Default::default()
    };
    let config = encore_core::paths::config_dir(dev);
    let settings = encore_core::settings::Settings::load(&config, Some(&encore_core::keystore::config_dir(dev)), dev);
    let gamertag = settings.gamertag.clone();
    let selected = Game::from_setting(&settings.selected_game);
    let strings = encore_core::i18n::Strings::new(&settings.language);
    tracing::info!(target: "i18n", locale = strings.locale, setting = %settings.language, "i18n.locale");
    eframe::run_native(
        title,
        options,
        Box::new(move |cc| {
            let fonts = add_fonts(&cc.egui_ctx);
            let pages = pages(encore_fh2::NAME);
            let focus = vec![0; pages.len()];
            Ok(Box::new(Dash {
                pages,
                cur: 0,
                focus,
                gamertag,
                fonts,
                screenshot,
                frames: 0,
                strings,
                dev,
                selected,
                play: Arc::new(Mutex::new(PlayState::Idle)),
            }))
        }),
    )
}

/// Segoe UI (light, regular, semibold) from Windows and the icon font. -> whether Segoe UI was found.
fn add_fonts(ctx: &egui::Context) -> bool {
    let insert = |name: &str, bytes: Vec<u8>, family: &str| {
        ctx.add_font(FontInsert::new(
            name,
            egui::FontData::from_owned(bytes),
            vec![InsertFontFamily {
                family: FontFamily::Name(family.into()),
                priority: egui::epaint::text::FontPriority::Highest,
            }],
        ));
    };
    insert("icons", ICONS.to_vec(), "icons");
    let dir = std::env::var("WINDIR").map(|w| PathBuf::from(w).join("Fonts")).unwrap_or_default();
    let mut found = true;
    for (file, family) in [("segoeuil.ttf", "light"), ("segoeui.ttf", "regular"), ("seguisb.ttf", "semibold")] {
        match std::fs::read(dir.join(file)) {
            Ok(bytes) => insert(file, bytes, family),
            Err(_) => found = false,
        }
    }
    found
}

impl Dash {
    fn font(&self, family: &str, px: f32, s: f32) -> FontId {
        let fam = if self.fonts || family == "icons" {
            FontFamily::Name(family.into())
        } else {
            FontFamily::Proportional
        };
        FontId::new(px * s, fam)
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        if (pressed(Key::ArrowRight) || pressed(Key::PageDown)) && self.cur + 1 < self.pages.len() {
            self.cur += 1;
        }
        if (pressed(Key::ArrowLeft) || pressed(Key::PageUp)) && self.cur > 0 {
            self.cur -= 1;
        }
        for k in [Key::ArrowUp, Key::ArrowDown] {
            if pressed(k) {
                self.focus[self.cur] = self.pages[self.cur].step(self.focus[self.cur], k);
            }
        }
        if self.cur == 0 && pressed(Key::Y) {
            self.switch_game();
        }
        if pressed(Key::Enter) || pressed(Key::Space) {
            self.select(self.cur, self.focus[self.cur], ctx);
        }
    }

    /// A on a tile (or a click): Play Game on Home starts the game shown there.
    fn select(&self, page: usize, tile: usize, ctx: &egui::Context) {
        if page != 0 || tile != 0 || self.selected != Game::Fh3 {
            return;
        }
        let busy = matches!(
            *self.play.lock().unwrap_or_else(|e| e.into_inner()),
            PlayState::Starting | PlayState::Running
        );
        if !busy {
            start_fh3(self.dev, self.play.clone(), ctx.clone());
        }
    }

    /// Y on Home: the other game, remembered in the settings. Not while a game is starting or running.
    fn switch_game(&mut self) {
        if matches!(
            *self.play.lock().unwrap_or_else(|e| e.into_inner()),
            PlayState::Starting | PlayState::Running
        ) {
            return;
        }
        self.selected = if self.selected == Game::Fh2 { Game::Fh3 } else { Game::Fh2 };
        *self.play.lock().unwrap_or_else(|e| e.into_inner()) = PlayState::Idle;
        let config = encore_core::paths::config_dir(self.dev);
        let mut s = encore_core::settings::Settings::load(&config, Some(&encore_core::keystore::config_dir(self.dev)), self.dev);
        s.selected_game = self.selected.id().into();
        if let Err(e) = s.save(&config) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
    }

    /// Home's panel: the selected game's art placeholder, and its name or what Play Game is doing.
    fn home_panel(&self) -> (String, String) {
        let name = self.selected.name();
        let game = [("game", encore_core::i18n::FluentValue::from(name))];
        let caption = match &*self.play.lock().unwrap_or_else(|e| e.into_inner()) {
            PlayState::Idle => name.to_string(),
            PlayState::Starting => self.strings.tr_args("play-starting", &game),
            PlayState::Running => self.strings.tr_args("play-running", &game),
            PlayState::Failed(why) => why.clone(),
        };
        (format!("[Key art: {name}, 640 x 398]"), caption)
    }
}

impl eframe::App for Dash {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        LETTERBOX.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.keys(ctx);
        if let Some(path) = self.screenshot.clone() {
            self.frames += 1;
            if self.frames == 3 {
                let c = ctx.clone();
                ctx.request_screenshot(move |image| {
                    save_png(&path, &image);
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                    c.request_repaint();
                });
            } else if self.frames < 3 {
                ctx.request_repaint();
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let full = ui.max_rect();
        let s = (full.width() / W).min(full.height() / H);
        let origin = full.center() - Vec2::new(W, H) * s / 2.0;
        let surface = Rect::from_min_size(origin, Vec2::new(W, H) * s);
        let p = ui.painter().with_clip_rect(surface);
        let at = |x: f32, y: f32| origin + Vec2::new(x, y) * s;
        let ctx = ui.ctx().clone();

        backdrop(&p, surface);

        // the strip of pages, sliding to the current one (0.5 s); the neighbours at 52 %
        let shift = ctx.animate_value_with_time(egui::Id::unique("dash-strip"), self.pages[self.cur].ox, 0.5);
        let hover = ui.input(|i| i.pointer.hover_pos());
        for pi in 0..self.pages.len() {
            if pi.abs_diff(self.cur) > 1 {
                continue;
            }
            let current = pi == self.cur;
            let op = ctx.animate_value_with_time(egui::Id::unique(("dash-page", pi)), if current { 1.0 } else { 0.52 }, 0.4);
            let left = self.pages[pi].ox - shift;
            let page = &self.pages[pi];
            if let Some((art, caption)) = page.panel {
                let r = Rect::from_min_size(at(left + 411.0, 180.0), Vec2::new(639.0, 397.0) * s);
                if pi == 0 {
                    let (art, caption) = self.home_panel();
                    panel(&p, r, s, &art, &caption, op, self);
                } else {
                    panel(&p, r, s, art, caption, op, self);
                }
            }
            let mut picked = None;
            for (ti, t) in page.tiles.iter().enumerate() {
                let local = page.tile_rect(ti);
                let r = Rect::from_min_max(at(left + local.min.x, local.min.y), at(left + local.max.x, local.max.y));
                if current && hover.is_some_and(|h| r.contains(h)) {
                    picked = Some(ti);
                }
                let focused = current && self.focus[pi] == ti;
                let grow = ctx.animate_value_with_time(egui::Id::unique(("dash-tile", pi, ti)), if focused { 1.077 } else { 1.0 }, 0.15);
                self.draw_tile(&p, r, s, t, page.layout, grow, focused, op);
            }
            if let Some(ti) = picked {
                self.focus[pi] = ti;
                if ui.input(|i| i.pointer.primary_clicked()) {
                    self.select(pi, ti, &ctx);
                }
            }
            if page.layout == Layout::Me {
                self.me_card(&p, &at, left, s, op);
            }
        }

        // the twist menu
        let mut x = 155.0;
        for (pi, page) in self.pages.iter().enumerate() {
            let op = if pi == self.cur { 1.0 } else { 0.5 };
            let g = p.layout_no_wrap(self.strings.tr(page.name), self.font("light", 32.0, s), TEXT.gamma_multiply(op));
            let w = g.size().x / s;
            let pos = at(x, 97.0 + (56.0 - 32.0 * 1.33) / 2.0);
            let r = Rect::from_min_size(pos, g.size());
            p.galley(pos, g, TEXT);
            if ui.input(|i| i.pointer.primary_clicked()) && hover.is_some_and(|h| r.contains(h)) {
                self.cur = pi;
            }
            x += w + 44.0;
        }

        // the player, top right
        if !self.gamertag.is_empty() {
            shadowed(
                &p,
                at(1147.0, 36.0),
                Align2::RIGHT_TOP,
                &self.gamertag,
                self.font("regular", 24.0, s),
                TEXT,
            );
            let a = Rect::from_min_size(at(1158.0, 37.0), Vec2::splat(33.0 * s));
            p.rect_filled(a, 0.0, Color32::from_rgb(0xff, 0x9f, 0x6e));
            let initial = self.gamertag.chars().next().unwrap_or(' ').to_uppercase().to_string();
            p.text(
                a.center(),
                Align2::CENTER_CENTER,
                initial,
                self.font("semibold", 20.0, s),
                Color32::from_rgb(0x14, 0x16, 0x1f),
            );
        }

        // the button legend
        let legend: &[(&str, &str, Color32)] = if self.cur == 0 {
            &[
                ("A", "button-select", Color32::from_rgb(0x4e, 0x9a, 0x1e)),
                ("X", "button-game-details", Color32::from_rgb(0x2f, 0x6f, 0xdc)),
                ("Y", "button-switch-game", Color32::from_rgb(0xd4, 0x9a, 0x0c)),
            ]
        } else {
            &[("A", "button-select", Color32::from_rgb(0x4e, 0x9a, 0x1e))]
        };
        let mut x = 90.0;
        let mut switch = false;
        for (k, id, c) in legend {
            let t = &self.strings.tr(id);
            let centre = at(x + 16.0, 655.0);
            let hit = Rect::from_center_size(centre, Vec2::splat(34.0 * s));
            if *k == "Y" && ui.input(|i| i.pointer.primary_clicked()) && hover.is_some_and(|h| hit.contains(h)) {
                switch = true;
            }
            p.circle_filled(centre + Vec2::new(0.0, 1.0) * s, 16.0 * s, Color32::from_black_alpha(128));
            p.circle_filled(centre, 16.0 * s, *c);
            p.text(centre, Align2::CENTER_CENTER, *k, self.font("semibold", 19.0, s), Color32::WHITE);
            let g = p.layout_no_wrap(t.to_string(), self.font("regular", 18.67, s), Color32::WHITE);
            let w = g.size().x / s;
            shadowed(
                &p,
                at(x + 40.0, 655.0),
                Align2::LEFT_CENTER,
                t,
                self.font("regular", 18.67, s),
                Color32::WHITE,
            );
            x += 40.0 + w + 20.0;
        }
        if switch && self.cur == 0 {
            self.switch_game();
        }
    }
}

impl Dash {
    #[allow(clippy::too_many_arguments)]
    fn draw_tile(&self, p: &egui::Painter, r: Rect, s: f32, t: &Tile, layout: Layout, grow: f32, focused: bool, op: f32) {
        let r = Rect::from_center_size(r.center(), r.size() * grow);
        if grow > 1.001 {
            shadow(p, r, 22.0 * s, 0.5 * op);
        }
        // focused: 135deg rgb(80,160,80) -> rgb(16,134,16) at 85 %; else 180deg rgb(25,120,25) -> rgb(29,128,29)
        let (a, b, diagonal) = if focused {
            ([80, 160, 80], [16, 134, 16], true)
        } else {
            ([25, 120, 25], [29, 128, 29], false)
        };
        gradient_rect(p, r, a, b, diagonal, op);
        let lop = if t.dim { 0.3 } else { 1.0 } * op;
        let w = r.width() / s;
        let h = r.height() / s;
        let at = |x: f32, y: f32| r.min + Vec2::new(x, y) * s;
        if layout == Layout::Me {
            p.text(
                at(w - 40.0, 8.0),
                Align2::LEFT_TOP,
                t.icon,
                self.font("icons", 32.0, s),
                Color32::from_gray(0xd9).gamma_multiply(op),
            );
            p.text(
                at(10.0, 12.0),
                Align2::LEFT_TOP,
                t.count,
                self.font("light", 24.0, s),
                TEXT.gamma_multiply(op),
            );
        } else {
            p.text(
                at(w / 2.0, 0.42 * h),
                Align2::CENTER_CENTER,
                t.icon,
                self.font("icons", 48.0, s),
                Color32::from_gray(0xd9).gamma_multiply(lop),
            );
        }
        p.text(
            at(10.0, h - 4.0 - 14.0),
            Align2::LEFT_CENTER,
            self.strings.tr(t.label),
            self.font("regular", 18.67, s),
            TEXT.gamma_multiply(lop),
        );
    }

    fn me_card(&self, p: &egui::Painter, at: &dyn Fn(f32, f32) -> Pos2, left: f32, s: f32, op: f32) {
        let name = if self.gamertag.is_empty() { "[Gamertag]" } else { &self.gamertag };
        p.text(
            at(left + 423.0, 211.0 + 6.0),
            Align2::LEFT_TOP,
            name,
            self.font("light", 28.0, s),
            TEXT.gamma_multiply(op),
        );
        p.text(
            at(left + 731.0, 226.0),
            Align2::LEFT_TOP,
            "News",
            self.font("light", 28.0, s),
            TEXT.gamma_multiply(op),
        );
        for i in 0..3 {
            let r = Rect::from_min_size(at(left + 731.0, 270.0 + 54.0 * i as f32), Vec2::new(312.0, 48.0) * s);
            p.rect_filled(r, 0.0, Color32::from_white_alpha(31).gamma_multiply(op));
            p.text(
                r.left_center() + Vec2::new(20.0 * s, 0.0),
                Align2::CENTER_CENTER,
                '\u{eb81}',
                self.font("icons", 28.0, s),
                TEXT.gamma_multiply(op),
            );
            p.text(
                r.left_center() + Vec2::new(44.0 * s, 0.0),
                Align2::LEFT_CENTER,
                "[Headline]",
                self.font("regular", 18.67, s),
                TEXT.gamma_multiply(op),
            );
        }
        // the avatar's floor shadow and silhouette (the canvas's stand-in figure)
        let floor = Rect::from_min_size(at(left + 504.0, 466.0), Vec2::new(144.0, 32.0) * s);
        p.add(Shape::ellipse_filled(
            floor.center(),
            floor.size() / 2.0,
            Color32::from_black_alpha(55).gamma_multiply(op),
        ));
        let fig = Color32::from_rgb(0x44, 0x44, 0x46).gamma_multiply(op);
        p.circle_filled(at(left + 575.0, 271.0), 24.0 * s, fig);
        let body = [
            (10.0, 78.0),
            (46.0, 70.0),
            (82.0, 78.0),
            (90.0, 150.0),
            (70.0, 150.0),
            (68.0, 264.0),
            (50.0, 264.0),
            (46.0, 170.0),
            (42.0, 264.0),
            (24.0, 264.0),
            (22.0, 150.0),
            (2.0, 150.0),
        ];
        let pts: Vec<Pos2> = body.iter().map(|(x, y)| at(left + 529.0 + x, 241.0 + y)).collect();
        p.add(Shape::Path(egui::epaint::PathShape {
            points: pts,
            closed: true,
            fill: fig,
            stroke: Stroke::NONE.into(),
        }));
    }
}

fn panel(p: &egui::Painter, r: Rect, s: f32, art: &str, caption: &str, op: f32, d: &Dash) {
    p.rect_filled(r, 0.0, Color32::from_rgb(0x1d, 0x1d, 0x1d).gamma_multiply(op));
    // the hatched placeholder for missing art: 135deg stripes, 14 px each
    let hatch = p.with_clip_rect(r.intersect(p.clip_rect()));
    let step = 28.0 * s * std::f32::consts::SQRT_2;
    let mut x = r.left() - r.height();
    while x < r.right() {
        let a = Pos2::new(x, r.bottom());
        let b = Pos2::new(x + r.height(), r.top());
        hatch.line_segment([a, b], Stroke::new(14.0 * s, Color32::from_rgb(0x26, 0x26, 0x26).gamma_multiply(op)));
        x += step;
    }
    let label = p.layout_no_wrap(art.to_string(), d.font("regular", 13.0, s), TEXT.gamma_multiply(op));
    let lr = Rect::from_min_size(r.min + Vec2::new(9.0, 9.0) * s, label.size() + Vec2::new(16.0, 8.0) * s);
    p.rect_filled(lr, 0.0, Color32::from_black_alpha(128).gamma_multiply(op));
    p.galley(lr.min + Vec2::new(8.0, 4.0) * s, label, TEXT);
    // the caption's shade: transparent to 62 %, black .62 at the bottom
    let shade_top = r.top() + r.height() * 0.62;
    let mut m = Mesh::default();
    let c0 = Color32::TRANSPARENT;
    let c1 = Color32::from_black_alpha((0.62 * 255.0 * op) as u8);
    quad(&mut m, Rect::from_x_y_ranges(r.x_range(), shade_top..=r.bottom()), [c0, c0, c1, c1]);
    p.add(m);
    shadowed(
        p,
        Pos2::new(r.left() + 9.0 * s, r.bottom() - 7.0 * s),
        Align2::LEFT_BOTTOM,
        caption,
        d.font("regular", 18.67, s),
        TEXT.gamma_multiply(op),
    );
}

fn backdrop(p: &egui::Painter, r: Rect) {
    let mut m = Mesh::default();
    for w in RAMP.windows(2) {
        let (o0, c0) = w[0];
        let (o1, c1) = w[1];
        let band = Rect::from_x_y_ranges(r.x_range(), (r.top() + r.height() * o0)..=(r.top() + r.height() * o1));
        let (a, b) = (Color32::from_rgb(c0[0], c0[1], c0[2]), Color32::from_rgb(c1[0], c1[1], c1[2]));
        quad(&mut m, band, [a, a, b, b]);
    }
    p.add(m);
    vignette(p, r);
}

/// `radial-gradient(ellipse at 50% 55%, transparent 50%, rgba(0,0,0,.38) 100%)`: the ellipse through the farthest corner, with the aspect of
/// the farthest sides (640 x 396), so radii 905 x 560.
fn vignette(p: &egui::Painter, r: Rect) {
    let s = r.width() / W;
    let c = r.min + Vec2::new(0.5 * W, 0.55 * H) * s;
    let (rx, ry) = (640.0 * std::f32::consts::SQRT_2 * s, 396.0 * std::f32::consts::SQRT_2 * s);
    let (rings, spokes) = (12, 96);
    let mut m = Mesh::default();
    for k in 0..=rings {
        let t = 0.5 + 0.5 * k as f32 / rings as f32;
        let alpha = (0.38 * 255.0 * (t - 0.5) / 0.5) as u8;
        for j in 0..spokes {
            let a = j as f32 / spokes as f32 * std::f32::consts::TAU;
            m.colored_vertex(c + Vec2::new(a.cos() * rx * t, a.sin() * ry * t), Color32::from_black_alpha(alpha));
        }
    }
    for k in 0..rings {
        for j in 0..spokes {
            let (a, b) = (k * spokes + j, k * spokes + (j + 1) % spokes);
            let (c2, d) = (a + spokes, b + spokes);
            m.add_triangle(a as u32, b as u32, c2 as u32);
            m.add_triangle(b as u32, d as u32, c2 as u32);
        }
    }
    p.add(m);
}

/// A rectangle with corner colours [top-left, top-right, bottom-left, bottom-right].
fn quad(m: &mut Mesh, r: Rect, c: [Color32; 4]) {
    let i = m.vertices.len() as u32;
    m.colored_vertex(r.left_top(), c[0]);
    m.colored_vertex(r.right_top(), c[1]);
    m.colored_vertex(r.left_bottom(), c[2]);
    m.colored_vertex(r.right_bottom(), c[3]);
    m.add_triangle(i, i + 1, i + 2);
    m.add_triangle(i + 1, i + 3, i + 2);
}

fn gradient_rect(p: &egui::Painter, r: Rect, a: [u8; 3], b: [u8; 3], diagonal: bool, op: f32) {
    let mix = |t: f32| {
        let f = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t.clamp(0.0, 1.0)) as u8;
        Color32::from_rgb(f(0), f(1), f(2)).gamma_multiply(op)
    };
    let mut m = Mesh::default();
    if diagonal {
        // 135deg with the end colour at 85 %: the corners' positions along the diagonal are 0, .5, .5, 1
        quad(&mut m, r, [mix(0.0), mix(0.5 / 0.85), mix(0.5 / 0.85), mix(1.0 / 0.85)]);
    } else {
        quad(&mut m, r, [mix(0.0), mix(0.0), mix(1.0), mix(1.0)]);
    }
    p.add(m);
}

fn shadow(p: &egui::Painter, r: Rect, blur: f32, alpha: f32) {
    p.add(
        egui::epaint::Shadow {
            offset: [0, 0],
            blur: blur as u8,
            spread: 0,
            color: Color32::from_black_alpha((alpha * 255.0) as u8),
        }
        .as_shape(r, 0.0),
    );
}

/// Text with the canvas's `text-shadow: 1px 1px 1px rgba(15,15,15,.5)`.
fn shadowed(p: &egui::Painter, pos: Pos2, align: Align2, text: &str, font: FontId, colour: Color32) {
    let shade = Color32::from_rgba_unmultiplied(15, 15, 15, (127.0 * colour.a() as f32 / 255.0) as u8);
    p.text(pos + Vec2::splat(1.0), align, text, font.clone(), shade);
    p.text(pos, align, text, font, colour);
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
    use super::*;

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
        for p in pages("x") {
            used.push(p.name);
            used.extend(p.tiles.iter().map(|t| t.label));
        }
        for id in used {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }
}

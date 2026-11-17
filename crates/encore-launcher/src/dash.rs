//! The dash: the 360-style hub from the design canvas "360 Style Launcher" (artboard 1, Home). Everything is drawn on a fixed 1280x720
//! design surface at the canvas's own coordinates and scaled to the window; the numbers below are the canvas's.
//!
//! Pages slide sideways (home, social, games, settings); the neighbours of the current page show at 52 %. Left and Right (LB and RB) change
//! the page, Up and Down move the focus, hovering a tile focuses it. Enter / Space / a click is A: on the settings page a tile opens its
//! settings (dash_settings.rs), Exit closes the launcher.
//!
//! Stand-ins until the real assets are chosen: Segoe UI comes from Windows when present (the canvas's own stand-in), the icons are Material
//! Icons (filled; the canvas uses the outlined set), the key art is the canvas's hatched placeholder.

use std::path::PathBuf;
use std::sync::Arc;

use encore_core::settings::Settings;

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Key, Mesh, Pos2, Rect, Shape, Stroke, Vec2, epaint::text::FontInsert, epaint::text::InsertFontFamily,
};

use crate::dash_settings;
use crate::xb1_settings::Category;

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
    settings: Settings,
    /// Where settings.json is saved.
    config: PathBuf,
    cats: Vec<Category>,
    /// The settings screen a settings tile opened (dash_settings.rs), over the hub.
    open: Option<dash_settings::Screen>,
    fonts: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    /// The words (labels in `pages` are message ids, locales/en-US/encore.ftl).
    strings: encore_core::i18n::Strings,
}

/// Opens the dash: the 360 one, or the Xbox One one (xb1.rs) when `xb1` or the `dash` setting asks for it. `screenshot`: draw it once, save
/// the picture there and close.
pub fn run(dev: bool, xb1: bool, screenshot: Option<PathBuf>) -> eframe::Result {
    let title = if dev { "Encore (dev)" } else { "Encore" };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([W, H])
            .with_min_inner_size([640.0, 360.0]),
        // the system's fonts are looked up for the launcher's language instead (system_fonts)
        system_font_fallback: false,
        ..Default::default()
    };
    let config = encore_core::paths::config_dir(dev);
    let settings = encore_core::settings::Settings::load(&config, Some(&encore_core::keystore::config_dir(dev)), dev);
    let xb1 = xb1 || settings.dash == "xb1";
    let strings = encore_core::i18n::Strings::new(&settings.language);
    tracing::info!(target: "i18n", locale = strings.locale, setting = %settings.language, "i18n.locale");
    eframe::run_native(
        title,
        options,
        Box::new(move |cc| {
            let fonts = add_fonts(&cc.egui_ctx);
            let language = settings.language.clone();
            system_fonts(&cc.egui_ctx, &language);
            let last = settings.dash.clone();
            let shell = if xb1 {
                // ENCORE_XB1_SCREEN=settings[/<category>[/<page>[/<row>]]] opens on Settings (for screenshots)
                let open = std::env::var("ENCORE_XB1_SCREEN").unwrap_or_default();
                Shell::Xb1(Box::new(crate::xb1::Dash::new(
                    settings,
                    config.clone(),
                    fonts,
                    screenshot,
                    strings,
                    &open,
                )))
            } else {
                // ENCORE_360_SCREEN=<a settings tile's id> opens on that tile's settings (for screenshots)
                let tile = std::env::var("ENCORE_360_SCREEN").unwrap_or_default();
                Shell::X360(Box::new(hub(settings, config.clone(), fonts, screenshot, strings, &tile, "")))
            };
            Ok(Box::new(Both {
                shell,
                config,
                fonts,
                last,
                language,
            }))
        }),
    )
}

/// The 360 hub. `tile`: a settings tile whose settings open at once ("" for none), on the row named `row` when it has one.
fn hub(
    settings: Settings,
    config: PathBuf,
    fonts: bool,
    screenshot: Option<PathBuf>,
    strings: encore_core::i18n::Strings,
    tile: &str,
    row: &str,
) -> Dash {
    let pages = pages(encore_fh2::NAME);
    let mut focus = vec![0; pages.len()];
    let cats = crate::xb1_settings::categories();
    let (mut cur, mut open) = (0, None);
    if let Some(cat) = dash_settings::opens(tile, &cats)
        && let Some(pi) = pages.iter().position(|p| p.tiles.iter().any(|t| t.label == tile))
    {
        cur = pi;
        focus[pi] = pages[pi].tiles.iter().position(|t| t.label == tile).unwrap_or(0);
        open = Some(dash_settings::Screen::new(pages[pi].tiles[focus[pi]].label, cat).on_row(&cats, row));
    }
    Dash {
        pages,
        cur,
        focus,
        settings,
        config,
        cats,
        open,
        fonts,
        screenshot,
        frames: 0,
        strings,
    }
}

/// The dash on screen, 360 or Xbox One.
enum Shell {
    X360(Box<Dash>),
    Xb1(Box<crate::xb1::Dash>),
}

/// Holds whichever dash is showing. When the Dashboard setting is changed to the other one (in either dash's settings), that dash takes
/// over at once, opened on its own Dashboard row, with the settings as they are.
struct Both {
    shell: Shell,
    config: PathBuf,
    fonts: bool,
    /// The Dashboard setting as last seen: a change to it is what switches (`--xb1` with "360" saved stays until it is changed).
    last: String,
    /// The Language setting the system's fonts were last looked up for (system_fonts).
    language: String,
}

impl Both {
    fn settings(&self) -> &Settings {
        match &self.shell {
            Shell::X360(d) => &d.settings,
            Shell::Xb1(d) => d.settings(),
        }
    }

    /// The system's fonts again when the Language setting has changed.
    fn fonts_follow_language(&mut self, ctx: &egui::Context) {
        if self.settings().language != self.language {
            self.language = self.settings().language.clone();
            system_fonts(ctx, &self.language);
        }
    }

    fn switch_if_asked(&mut self) {
        let settings = self.settings().clone();
        if settings.dash == self.last {
            return;
        }
        self.last = settings.dash.clone();
        let want_xb1 = settings.dash == "xb1";
        if want_xb1 == matches!(self.shell, Shell::Xb1(_)) {
            return;
        }
        let strings = encore_core::i18n::Strings::new(&settings.language);
        let (config, fonts) = (self.config.clone(), self.fonts);
        self.shell = if want_xb1 {
            let cats = crate::xb1_settings::categories();
            let open = crate::xb1_settings::find(&cats, "setting-dash").map_or("settings".into(), |(c, p, r)| format!("settings/{c}/{p}/{r}"));
            Shell::Xb1(Box::new(crate::xb1::Dash::new(settings, config, fonts, None, strings, &open)))
        } else {
            Shell::X360(Box::new(hub(settings, config, fonts, None, strings, "tile-preferences", "setting-dash")))
        };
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
        self.switch_if_asked();
        self.fonts_follow_language(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        match &mut self.shell {
            Shell::X360(d) => d.ui(ui, frame),
            Shell::Xb1(d) => d.ui(ui, frame),
        }
        // a click or typed text can change it too
        if self.settings().dash != self.last {
            self.switch_if_asked();
            ui.ctx().request_repaint();
        }
        self.fonts_follow_language(ui.ctx());
    }
}

/// Characters Segoe UI does not have (Japanese, Chinese, Korean, ...) come from the system's own fonts, found as eframe's system font
/// fallback finds them (egui_system_font_provider, the egui project's, MIT / Apache-2.0) but for the launcher's language rather than
/// Windows': Japanese and Chinese share the Han characters and draw them differently, so ja-JP gets a Japanese font and zh-CN a Chinese one.
fn system_fonts(ctx: &egui::Context, language_setting: &str) {
    let locale = encore_core::i18n::locale_for(language_setting);
    ctx.set_font_providers(vec![Arc::new(
        egui_system_font_provider::SystemFontProvider::new().with_locale(Some(locale)),
    )]);
}

/// Segoe UI (light, regular, semibold) from Windows and the icon font. -> whether Segoe UI was found.
pub(crate) fn add_fonts(ctx: &egui::Context) -> bool {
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
        font(self.fonts, family, px, s)
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        if let Some(screen) = &mut self.open {
            // while a row is being typed into, the keys are the text box's
            if screen.typing() {
                return;
            }
            for k in [Key::ArrowUp, Key::ArrowDown, Key::Enter, Key::Space, Key::Escape, Key::Backspace] {
                if pressed(k) {
                    self.settings_key(k);
                }
            }
            return;
        }
        if pressed(Key::Enter) || pressed(Key::Space) {
            self.activate(ctx);
        }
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
    }

    /// A on the hub's focused tile: a settings tile opens its settings, Exit closes the launcher; the rest do nothing yet.
    fn activate(&mut self, ctx: &egui::Context) {
        let tile = self.pages[self.cur].tiles[self.focus[self.cur]].label;
        if tile == "tile-exit" {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if let Some(cat) = dash_settings::opens(tile, &self.cats) {
            self.open = Some(dash_settings::Screen::new(tile, cat));
        }
    }

    /// A key on the open settings screen.
    fn settings_key(&mut self, k: Key) {
        let Some(screen) = &mut self.open else { return };
        let (leave, changed) = screen.key(&self.cats, k, &mut self.settings);
        if leave {
            self.open = None;
        }
        if changed {
            self.save();
        }
    }

    /// settings.json, and the words again in case the language changed.
    fn save(&mut self) {
        if let Err(e) = self.settings.save(&self.config) {
            tracing::warn!(error = %e, "settings: settings.json could not be saved");
        }
        self.strings = encore_core::i18n::Strings::new(&self.settings.language);
    }

    /// The button legend at the bottom left.
    fn legend(&self, p: &egui::Painter, at: &dyn Fn(f32, f32) -> Pos2, s: f32, legend: &[(&str, &str, Color32)]) {
        let mut x = 90.0;
        for (k, id, c) in legend {
            let t = &self.strings.tr(id);
            let centre = at(x + 16.0, 655.0);
            p.circle_filled(centre + Vec2::new(0.0, 1.0) * s, 16.0 * s, Color32::from_black_alpha(128));
            p.circle_filled(centre, 16.0 * s, *c);
            p.text(centre, Align2::CENTER_CENTER, *k, self.font("semibold", 19.0, s), Color32::WHITE);
            let g = p.layout_no_wrap(t.to_string(), self.font("regular", 18.67, s), Color32::WHITE);
            let w = g.size().x / s;
            shadowed(
                p,
                at(x + 40.0, 655.0),
                Align2::LEFT_CENTER,
                t,
                self.font("regular", 18.67, s),
                Color32::WHITE,
            );
            x += 40.0 + w + 20.0;
        }
    }
}

const BUTTON_A: (&str, &str, Color32) = ("A", "button-select", Color32::from_rgb(0x4e, 0x9a, 0x1e));
const BUTTON_B: (&str, &str, Color32) = ("B", "button-back", Color32::from_rgb(0xb8, 0x26, 0x26));

/// `family` at `px` design pixels on a surface scaled by `s`; egui's own font when Segoe UI was not `found`.
pub(crate) fn font(found: bool, family: &str, px: f32, s: f32) -> FontId {
    let fam = if found || family == "icons" {
        FontFamily::Name(family.into())
    } else {
        FontFamily::Proportional
    };
    FontId::new(px * s, fam)
}

/// `--screenshot`: on the third frame, save the picture to `path` and close.
pub(crate) fn screenshot_tick(ctx: &egui::Context, frames: &mut u32, path: Option<&PathBuf>) {
    let Some(path) = path.cloned() else { return };
    *frames += 1;
    if *frames == 3 {
        let c = ctx.clone();
        ctx.request_screenshot(move |image| {
            save_png(&path, &image);
            c.send_viewport_cmd(egui::ViewportCommand::Close);
            c.request_repaint();
        });
    } else if *frames < 3 {
        ctx.request_repaint();
    }
}

impl eframe::App for Dash {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        LETTERBOX.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.keys(ctx);
        screenshot_tick(ctx, &mut self.frames, self.screenshot.as_ref());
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
        let clicked = ui.input(|i| i.pointer.primary_clicked());

        if let Some(screen) = &mut self.open {
            // the pointer focuses what it moves over (only as it moves, so a still mouse does not hold the focus against the keys)
            let moving = ui.input(|i| i.pointer.hover_pos().filter(|_| i.pointer.is_moving()));
            let click = ui.input(|i| i.pointer.interact_pos()).filter(|_| clicked);
            let (on_row, committed) = screen.draw(
                ui,
                &p,
                origin,
                s,
                self.fonts,
                &self.cats,
                &mut self.settings,
                &self.strings,
                moving,
                click,
            );
            if committed {
                self.save();
            }
            if on_row {
                self.settings_key(Key::Enter);
            }
            self.legend(&p, &at, s, &[BUTTON_A, BUTTON_B]);
            return;
        }

        // the strip of pages, sliding to the current one (0.5 s); the neighbours at 52 %
        let shift = ctx.animate_value_with_time(egui::Id::unique("dash-strip"), self.pages[self.cur].ox, 0.5);
        let hover = ui.input(|i| i.pointer.hover_pos());
        let mut activate = false;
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
                panel(&p, r, s, art, caption, op, self);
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
                activate = clicked;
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

        if activate {
            self.activate(&ctx);
        }

        // the player, top right
        let gamertag = &self.settings.gamertag;
        if !gamertag.is_empty() {
            shadowed(&p, at(1147.0, 36.0), Align2::RIGHT_TOP, gamertag, self.font("regular", 24.0, s), TEXT);
            let a = Rect::from_min_size(at(1158.0, 37.0), Vec2::splat(33.0 * s));
            p.rect_filled(a, 0.0, Color32::from_rgb(0xff, 0x9f, 0x6e));
            let initial = gamertag.chars().next().unwrap_or(' ').to_uppercase().to_string();
            p.text(
                a.center(),
                Align2::CENTER_CENTER,
                initial,
                self.font("semibold", 20.0, s),
                Color32::from_rgb(0x14, 0x16, 0x1f),
            );
        }

        // the button legend
        if self.cur == 0 {
            let x = ("X", "button-game-details", Color32::from_rgb(0x2f, 0x6f, 0xdc));
            let y = ("Y", "button-switch-game", Color32::from_rgb(0xd4, 0x9a, 0x0c));
            self.legend(&p, &at, s, &[BUTTON_A, x, y]);
        } else {
            self.legend(&p, &at, s, &[BUTTON_A]);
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
        let gamertag = &self.settings.gamertag;
        let name = if gamertag.is_empty() { "[Gamertag]" } else { gamertag };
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
    hatch(p, r, s, art, d.font("regular", 13.0, s), op);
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

/// The hatched placeholder for missing art (135deg stripes, 14 px each), tagged with what belongs there.
pub(crate) fn hatch(p: &egui::Painter, r: Rect, s: f32, art: &str, tag: FontId, op: f32) {
    p.rect_filled(r, 0.0, Color32::from_rgb(0x1d, 0x1d, 0x1d).gamma_multiply(op));
    let hatch = p.with_clip_rect(r.intersect(p.clip_rect()));
    let step = 28.0 * s * std::f32::consts::SQRT_2;
    let mut x = r.left() - r.height();
    while x < r.right() {
        let a = Pos2::new(x, r.bottom());
        let b = Pos2::new(x + r.height(), r.top());
        hatch.line_segment([a, b], Stroke::new(14.0 * s, Color32::from_rgb(0x26, 0x26, 0x26).gamma_multiply(op)));
        x += step;
    }
    let label = p.layout_no_wrap(art.to_string(), tag, TEXT.gamma_multiply(op));
    let lr = Rect::from_min_size(r.min + Vec2::new(9.0, 9.0) * s, label.size() + Vec2::new(16.0, 8.0) * s);
    p.rect_filled(lr, 0.0, Color32::from_black_alpha(128).gamma_multiply(op));
    p.galley(lr.min + Vec2::new(8.0, 4.0) * s, label, TEXT);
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
pub(crate) fn quad(m: &mut Mesh, r: Rect, c: [Color32; 4]) {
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

pub(crate) fn shadow(p: &egui::Painter, r: Rect, blur: f32, alpha: f32) {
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
pub(crate) fn shadowed(p: &egui::Painter, pos: Pos2, align: Align2, text: &str, font: FontId, colour: Color32) {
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

    fn both(xb1: bool, saved: &str) -> Both {
        let config = std::env::temp_dir().join(format!("encore-both-{}", std::process::id()));
        let settings = Settings {
            dash: saved.into(),
            ..Settings::default()
        };
        let strings = encore_core::i18n::Strings::new("");
        let shell = if xb1 {
            Shell::Xb1(Box::new(crate::xb1::Dash::new(settings, config.clone(), false, None, strings, "")))
        } else {
            Shell::X360(Box::new(hub(settings, config.clone(), false, None, strings, "", "")))
        };
        Both {
            shell,
            config,
            fonts: false,
            last: saved.into(),
            language: String::new(),
        }
    }

    #[test]
    fn picking_the_other_dashboard_switches_at_once_onto_its_dashboard_row() {
        let mut b = both(false, "360");
        b.switch_if_asked();
        assert!(matches!(b.shell, Shell::X360(_)), "nothing changed");
        if let Shell::X360(d) = &mut b.shell {
            d.settings.dash = "xb1".into();
        }
        b.switch_if_asked();
        assert!(matches!(b.shell, Shell::Xb1(_)));
        assert_eq!(b.settings().dash, "xb1", "the settings come along");

        // the 360 dash opens on Preferences, on the Dashboard row
        let d = hub(
            Settings::default(),
            b.config.clone(),
            false,
            None,
            encore_core::i18n::Strings::new(""),
            "tile-preferences",
            "setting-dash",
        );
        assert!(d.open.is_some());
        assert_eq!(d.pages[d.cur].tiles[d.focus[d.cur]].label, "tile-preferences");
    }

    #[test]
    fn xb1_from_the_flag_stays_until_the_setting_changes() {
        let mut b = both(true, "360");
        b.switch_if_asked();
        assert!(matches!(b.shell, Shell::Xb1(_)), "--xb1 with 360 saved");
    }

    #[test]
    fn the_dashboard_row_is_found_for_the_xbox_one_settings() {
        let cats = crate::xb1_settings::categories();
        let (c, p, r) = crate::xb1_settings::find(&cats, "setting-dash").unwrap();
        assert_eq!(cats[c].pages[p].rows[r].label(), "setting-dash");
    }

    #[test]
    fn every_word_on_the_dash_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        let mut used: Vec<&str> = vec!["button-select", "button-game-details", "button-switch-game"];
        for p in pages("x") {
            used.push(p.name);
            used.extend(p.tiles.iter().map(|t| t.label));
        }
        for id in used {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }
}

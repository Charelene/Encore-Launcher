//! The Xbox One-style dash: Home after the console's 2111 dashboard, and Settings (xb1_settings.rs), drawn by hand like dash.rs on a fixed
//! 1920x1080 design surface scaled to the window. The tiles' boxes, the focus ring and the wave's greens are the console Home's own numbers
//! (as the DashXB1Native port cooked them); nothing from the console is shipped.
//!
//! Arrows move the focus to the nearest tile that way, hovering a tile focuses it, Enter / Space / a click is A, Escape / Backspace is B.
//! A on Home's Settings tile opens Settings. Stand-ins: Segoe UI from Windows, Material Icons, the hatched placeholder for key art, and a
//! still swoosh for the console's animated wave background. The console's UI sounds play when the player has them (sounds.rs).

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Key, Mesh, Pos2, Rect, Stroke, StrokeKind, Vec2};
use encore_core::settings::Settings;

use crate::sounds::Sounds;
use crate::xb1_draw::{font, hatch, quad, screenshot_tick, shadow, shadowed};
use crate::xb1_settings::{self as set, Category};

const W: f32 = 1920.0;
const H: f32 = 1080.0;
pub(crate) const WHITE: Color32 = Color32::WHITE;
/// The focus ring (the console's 64,150,64) and its glow (the accent, 107C10).
const RING: Color32 = Color32::from_rgb(64, 150, 64);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0x10, 0x7c, 0x10);
/// The console's ScarlettWaveShader colours for 107C10, darkest first.
const WAVE: [[f32; 3]; 6] = [
    [0.0, 0.102, 0.0],
    [0.047, 0.408, 0.047],
    [0.063, 0.486, 0.063],
    [0.329, 0.659, 0.106],
    [0.380, 0.769, 0.122],
    [0.608, 0.941, 0.043],
];

/// What the controller (or its keys) asks of a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Nav {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
}

/// The design surface as it lies in the window: where its corner is and how much it is scaled.
pub(crate) struct View {
    pub origin: Pos2,
    pub s: f32,
    fonts: bool,
}

impl View {
    pub fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + Vec2::new(x, y) * self.s
    }

    /// A design rectangle on the window.
    pub fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.at(r.min.x, r.min.y), self.at(r.max.x, r.max.y))
    }

    pub fn font(&self, family: &str, px: f32) -> FontId {
        font(self.fonts, family, px, self.s)
    }
}

/// Under a focused element (window rectangle `r`): its green glow. Draw the element over it, then `focus_ring`.
pub(crate) fn focus_glow(p: &egui::Painter, r: Rect, s: f32) {
    shadow(p, r.expand(8.0 * s), 28.0 * s, 0.9);
    p.rect_filled(r.expand(8.0 * s), 10.0 * s, ACCENT.gamma_multiply(0.35));
}

/// Over a focused element: the console's ring, 4 wide, 8 outside it.
pub(crate) fn focus_ring(p: &egui::Painter, r: Rect, s: f32) {
    p.rect_stroke(r.expand(8.0 * s), 10.0 * s, Stroke::new(4.0 * s, RING), StrokeKind::Inside);
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// The big tile: the game, over its key art, its name on a dark strip.
    Hero,
    /// A 200 x 200 tile in the accent colour, an icon in the middle.
    Small,
    /// My games & apps: dark grey, darker at the bottom.
    Dark,
    /// The wide tile beside it: a white veil, darker at the bottom.
    Wide,
}

struct Tile {
    /// A message id (locales/en-US/encore.ftl); the hero shows the game's name instead.
    label: &'static str,
    icon: char,
    r: Rect,
    look: Look,
}

const fn tile(label: &'static str, icon: char, x: f32, y: f32, w: f32, h: f32, look: Look) -> Tile {
    Tile {
        label,
        icon,
        r: Rect {
            min: Pos2::new(x, y),
            max: Pos2::new(x + w, y + h),
        },
        look,
    }
}

/// Home's tiles at the console's coordinates: the resume tile, three recents, My games & apps and the wide tile beside it.
const TILES: [Tile; 6] = [
    tile("tile-play-game", '\u{e039}', 104.0, 260.0, 380.0, 380.0, Look::Hero),
    tile("tile-lobbies", '\u{e153}', 534.0, 440.0, 200.0, 200.0, Look::Small),
    tile("tile-news", '\u{eb81}', 750.0, 440.0, 200.0, 200.0, Look::Small),
    tile("tile-settings", '\u{e8b8}', 966.0, 440.0, 200.0, 200.0, Look::Small),
    tile("tile-my-games", '\u{ea28}', 104.0, 690.0, 380.0, 216.0, Look::Dark),
    tile("tile-friends", '\u{e7ef}', 536.0, 690.0, 416.0, 216.0, Look::Wide),
];

/// The tile focus moves to from `from` on `nav`: the nearest one whose centre lies that way, a sideways offset counting double.
fn step(tiles: &[Tile], from: usize, nav: Nav) -> usize {
    let dir = match nav {
        Nav::Up => Vec2::new(0.0, -1.0),
        Nav::Down => Vec2::new(0.0, 1.0),
        Nav::Left => Vec2::new(-1.0, 0.0),
        Nav::Right => Vec2::new(1.0, 0.0),
        Nav::A | Nav::B => return from,
    };
    let c = tiles[from].r.center();
    tiles
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let d = t.r.center() - c;
            let along = d.dot(dir);
            (along > 0.0).then(|| (i, along + 2.0 * (d - dir * along).length()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(from, |(i, _)| i)
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Settings,
}

pub struct Dash {
    screen: Screen,
    /// Home's focused tile.
    focus: usize,
    settings: Settings,
    /// Where settings.json is saved.
    config: PathBuf,
    cats: Vec<Category>,
    set: set::State,
    fonts: bool,
    screenshot: Option<PathBuf>,
    /// The pad's events (pad.rs, as the 360 dash reads them), from the first frame on; None before it and in a screenshot run.
    pad: Option<std::sync::mpsc::Receiver<crate::pad::PadEvent>>,
    frames: u32,
    strings: encore_core::i18n::Strings,
    /// None for `--screenshot`, which stays quiet.
    sounds: Option<Sounds>,
    /// The window has no frame of its own (dash.rs opens it undecorated): its title, buttons, drag band and edges are window.rs's, as
    /// on the 360 dash, drawn with `art` (no pack: only the Segoe flag is read) in `theme`'s colours.
    art: crate::art::Art,
    theme: crate::theme::Theme,
    window: crate::window::State,
}

impl Dash {
    /// `config`: the settings folder; its `xb1-sounds/` has the sounds. `open`: "" for Home, or a place in Settings (`State::at`).
    pub fn new(
        settings: Settings,
        config: PathBuf,
        fonts: bool,
        screenshot: Option<PathBuf>,
        strings: encore_core::i18n::Strings,
        open: &str,
    ) -> Dash {
        let sounds = screenshot.is_none().then(|| Sounds::load(&config.join("xb1-sounds")));
        let cats = set::categories();
        let (screen, set) = if open.starts_with("settings") {
            (Screen::Settings, set::State::at(open, &cats))
        } else {
            (Screen::Home, set::State::default())
        };
        let dash = Dash {
            screen,
            focus: 0,
            settings,
            config,
            cats,
            set,
            fonts,
            screenshot,
            pad: None,
            frames: 0,
            strings,
            sounds,
            art: crate::art::Art::new(None, fonts),
            // the Encore theme in Xbox green: light ink for the black and dark grey screens, the hovered button in the console's green
            theme: crate::theme::Theme::encore("xbox"),
            window: crate::window::State::default(),
        };
        dash.play("DashLoad"); // HomePage's DashLoad, as Home first appears
        dash
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn play(&self, name: &str) {
        if let Some(s) = &self.sounds {
            s.play(name);
        }
    }

    fn nav(&mut self, nav: Nav) {
        match self.screen {
            Screen::Home => match nav {
                Nav::A => {
                    self.play("Invoke");
                    if TILES[self.focus].label == "tile-settings" {
                        self.set = set::State::default();
                        self.screen = Screen::Settings;
                    }
                }
                Nav::B => {}
                _ => {
                    let to = step(&TILES, self.focus, nav);
                    if to != self.focus {
                        self.play("Focus"); // only a move that lands ticks
                    }
                    self.focus = to;
                }
            },
            Screen::Settings => {
                let out = self.set.nav(&self.cats, nav, &mut self.settings);
                if let Some(sound) = out.sound {
                    self.play(sound);
                }
                if out.leave {
                    self.screen = Screen::Home;
                }
                if out.changed {
                    self.save();
                }
            }
        }
    }

    /// settings.json, and the words again in case the language changed.
    fn save(&mut self) {
        if let Err(e) = self.settings.save(&self.config) {
            tracing::warn!(error = %e, "xb1 settings: settings.json could not be saved");
        }
        self.strings = encore_core::i18n::Strings::new(&self.settings.language);
    }
}

impl eframe::App for Dash {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Color32::BLACK.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // the pad (FH2MP #537: it did nothing on this dash): its reader starts on the first frame, which knows the window's title, the
        // one pad::in_front looks for; on Linux the reader asks pad::window_focused instead
        if self.pad.is_none() && self.screenshot.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            let wake = ctx.clone();
            let title = ctx.input(|i| i.viewport().title.clone()).unwrap_or_else(|| "Encore".into());
            crate::pad::start(tx, move || wake.request_repaint(), move || crate::pad::in_front(&title));
            self.pad = Some(rx);
        }
        crate::pad::window_focused(ctx.input(|i| i.viewport().focused.unwrap_or(true)));
        let pads: Vec<crate::pad::PadEvent> = self.pad.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        // while a row is being typed into, the keys are the text box's (and the pad's moves are dropped)
        if !self.set.typing() {
            use crate::pad::PadEvent as P;
            for e in pads {
                let nav = match e {
                    P::Up => Nav::Up,
                    P::Down => Nav::Down,
                    P::Left => Nav::Left,
                    P::Right => Nav::Right,
                    P::A => Nav::A,
                    P::B => Nav::B,
                    // this dash has no Guide, shoulders or X / Y yet
                    _ => continue,
                };
                self.nav(nav);
            }
            let keys = [
                (Key::ArrowUp, Nav::Up),
                (Key::ArrowDown, Nav::Down),
                (Key::ArrowLeft, Nav::Left),
                (Key::ArrowRight, Nav::Right),
                (Key::Enter, Nav::A),
                (Key::Space, Nav::A),
                (Key::Escape, Nav::B),
                (Key::Backspace, Nav::B),
            ];
            for (k, nav) in keys {
                if ctx.input(|i| i.key_pressed(k)) {
                    self.nav(nav);
                }
            }
        }
        screenshot_tick(ctx, &mut self.frames, self.screenshot.as_ref());
        ctx.request_repaint_after(Duration::from_secs(1)); // the clock
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let full = ui.max_rect();
        let s = (full.width() / W).min(full.height() / H);
        let origin = full.center() - Vec2::new(W, H) * s / 2.0;
        let v = View {
            origin,
            s,
            fonts: self.fonts,
        };
        let surface = Rect::from_min_size(origin, Vec2::new(W, H) * s);
        let p = ui.painter().with_clip_rect(surface);
        // the window's title, buttons and edges, over everything the dash draws; the dash only gets the pointer where they are not
        let ctx = ui.ctx().clone();
        let top = egui::Painter::new(
            ctx.clone(),
            egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("xb1-window")),
            full,
        );
        let frame = crate::art::Surface {
            p: top,
            origin,
            s,
            art: &self.art,
            ctx: ctx.clone(),
        };
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|_| self.screenshot.is_none());
        let on_window = crate::window::draw(&frame, &self.theme, &ctx, full, pointer, None);
        if self.screenshot.is_none() {
            crate::window::act(&ctx, on_window, &mut self.window);
        }
        let on_dash = on_window == crate::window::Spot::Dash;
        // the pointer focuses what it moves over (only as it moves, so a still mouse does not hold the focus against the keys)
        let hover = ui.input(|i| i.pointer.hover_pos().filter(|_| i.pointer.is_moving())).filter(|_| on_dash);
        let click = ui
            .input(|i| i.pointer.primary_clicked().then_some(i.pointer.interact_pos()).flatten())
            .filter(|_| on_dash);
        match self.screen {
            Screen::Home => {
                if let Some(i) = TILES.iter().position(|t| hover.is_some_and(|h| v.rect(t.r).contains(h))) {
                    self.focus = i;
                }
                self.home(&p, &v, surface);
                if click.is_some_and(|c| v.rect(TILES[self.focus].r).contains(c)) {
                    self.nav(Nav::A);
                }
            }
            Screen::Settings => {
                let drawn = self.set.draw(ui, &p, &v, &self.cats, &mut self.settings, &self.strings, hover, click);
                if drawn.committed {
                    self.play("Invoke");
                    self.save();
                }
                if drawn.clicked {
                    self.nav(Nav::A);
                }
            }
        }
    }
}

impl Dash {
    fn home(&self, p: &egui::Painter, v: &View, surface: Rect) {
        let s = v.s;
        p.rect_filled(surface, 0.0, Color32::BLACK);
        wave(p, &|x, y| v.at(x, y), s);

        // the focused tile last, so its glow lies over its neighbours
        let order = (0..TILES.len()).filter(|&i| i != self.focus).chain([self.focus]);
        for i in order {
            let t = &TILES[i];
            let r = v.rect(t.r);
            if i == self.focus {
                focus_glow(p, r, s);
            }
            self.draw_tile(p, r, v, t);
            if i == self.focus {
                focus_ring(p, r, s);
            }
        }

        // the player, top left: the picture's ring and the gamertag
        p.circle_filled(v.at(133.0, 97.0), 28.0 * s, Color32::from_gray(0x1f));
        p.circle_stroke(v.at(133.0, 97.0), 28.0 * s, Stroke::new(2.0 * s, Color32::from_gray(0x4e)));
        p.text(
            v.at(133.0, 97.0),
            Align2::CENTER_CENTER,
            '\u{e7fd}',
            v.font("icons", 32.0),
            Color32::from_gray(0x99),
        );
        if !self.settings.gamertag.is_empty() {
            p.text(
                v.at(180.0, 97.0),
                Align2::LEFT_CENTER,
                &self.settings.gamertag,
                v.font("regular", 24.0),
                WHITE,
            );
        }

        // the clock, top right
        let now = chrono::Local::now().format("%-I:%M %p").to_string();
        p.text(v.at(1810.0, 102.0), Align2::RIGHT_CENTER, now, v.font("semibold", 24.0), WHITE);

        legend(p, v, "A", "button-select", Color32::from_rgb(0x4e, 0xb8, 0x1e), &self.strings, false);
    }

    fn draw_tile(&self, p: &egui::Painter, r: Rect, v: &View, t: &Tile) {
        let s = v.s;
        let tile = p.with_clip_rect(r.intersect(p.clip_rect()));
        let label = match t.look {
            Look::Hero => encore_fh2::NAME.to_string(),
            _ => self.strings.tr(t.label).to_string(),
        };
        let bottom_shade = |alpha: f32, from: f32| {
            let mut m = Mesh::default();
            let top = r.top() + r.height() * from;
            let c1 = Color32::from_black_alpha((alpha * 255.0) as u8);
            quad(
                &mut m,
                Rect::from_x_y_ranges(r.x_range(), top..=r.bottom()),
                [Color32::TRANSPARENT, Color32::TRANSPARENT, c1, c1],
            );
            tile.add(m);
        };
        match t.look {
            Look::Hero => {
                hatch(&tile, r, s, &format!("[Key art: {label}]"), v.font("regular", 18.0), 1.0);
                let strip = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 50.0 * s), r.max);
                tile.rect_filled(strip, 0.0, Color32::from_black_alpha(200));
                shadowed(
                    &tile,
                    strip.left_center() + Vec2::new(16.0 * s, 0.0),
                    Align2::LEFT_CENTER,
                    &label,
                    v.font("regular", 26.0),
                    WHITE,
                );
            }
            Look::Small => {
                tile.rect_filled(r, 4.0 * s, Color32::from_rgb(12, 93, 12));
                tile.text(r.center(), Align2::CENTER_CENTER, t.icon, v.font("icons", 80.0), WHITE);
                tile.text(
                    r.left_bottom() + Vec2::new(14.0, -12.0) * s,
                    Align2::LEFT_BOTTOM,
                    &label,
                    v.font("regular", 20.0),
                    WHITE,
                );
            }
            Look::Dark | Look::Wide => {
                let veil = if t.look == Look::Dark {
                    Color32::from_gray(31)
                } else {
                    Color32::from_white_alpha(26)
                };
                tile.rect_filled(r, 4.0 * s, veil);
                bottom_shade(165.0 / 255.0, if t.look == Look::Dark { 0.2 } else { 0.0 });
                tile.text(
                    r.center_top() + Vec2::new(0.0, 85.0 * s),
                    Align2::CENTER_CENTER,
                    t.icon,
                    v.font("icons", 52.0),
                    WHITE,
                );
                tile.text(
                    r.left_bottom() + Vec2::new(16.0, -30.0) * s,
                    Align2::LEFT_CENTER,
                    &label,
                    v.font("regular", 26.0),
                    WHITE,
                );
            }
        }
    }
}

/// The button legend, bottom right: a ring with the button's letter, then what it does; `boxed` on Settings' black plate.
pub(crate) fn legend(p: &egui::Painter, v: &View, key: &str, id: &str, colour: Color32, strings: &encore_core::i18n::Strings, boxed: bool) {
    let s = v.s;
    let x = if boxed { 1790.0 } else { 1841.0 };
    let y = if boxed { 987.0 } else { 997.0 };
    let g = p.layout_no_wrap(strings.tr(id), v.font("regular", 26.0), WHITE);
    let w = g.size().x / s;
    if boxed {
        let plate = Rect::from_min_max(v.at(x - w - 70.0, 959.0), v.at(x + 32.0, 1016.0));
        p.rect_filled(plate, 0.0, Color32::BLACK);
    }
    p.galley(v.at(x - w, y) - Vec2::new(0.0, g.size().y / 2.0), g, WHITE);
    let centre = v.at(x - w - 12.0 - 18.0, y);
    p.circle_stroke(centre, 17.0 * s, Stroke::new(2.0 * s, colour));
    p.text(centre, Align2::CENTER_CENTER, key, v.font("semibold", 20.0), colour);
}

/// The backdrop's swoosh: two bands of the wave's greens rising from the bottom left, the front one with a bright edge.
fn wave(p: &egui::Painter, at: &dyn Fn(f32, f32) -> Pos2, s: f32) {
    let rgb = |c: [f32; 3]| Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
    let bezier = |q: [[f32; 2]; 4], t: f32| {
        let u = 1.0 - t;
        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        (0..4).fold(Pos2::ZERO, |a, i| a + Vec2::new(q[i][0], q[i][1]) * w[i])
    };
    let bands = [
        (
            [[-40.0, 420.0], [140.0, 960.0], [900.0, 700.0], [1500.0, 1120.0]],
            WAVE[1],
            WAVE[0],
            false,
        ),
        (
            [[-40.0, 700.0], [260.0, 1020.0], [960.0, 720.0], [1380.0, 1120.0]],
            WAVE[3],
            WAVE[1],
            true,
        ),
    ];
    for (q, edge, deep, bright) in bands {
        let n = 64;
        let mut m = Mesh::default();
        let mut line = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let top = bezier(q, i as f32 / n as f32);
            line.push(at(top.x, top.y));
            m.colored_vertex(at(top.x, top.y), rgb(edge));
            m.colored_vertex(at(top.x, H + 40.0), rgb(deep));
            if i > 0 {
                let k = (2 * i) as u32;
                m.add_triangle(k - 2, k - 1, k);
                m.add_triangle(k - 1, k + 1, k);
            }
        }
        p.add(m);
        if bright {
            p.add(egui::Shape::line(line, Stroke::new(3.0 * s, Color32::from_white_alpha(170))));
        } else {
            p.add(egui::Shape::line(line, Stroke::new(2.0 * s, rgb(WAVE[5]).gamma_multiply(0.5))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_reach_the_neighbouring_tile() {
        let go = |from, k| step(&TILES, from, k);
        assert_eq!(go(0, Nav::Right), 1, "the game to the first recent");
        assert_eq!(go(0, Nav::Down), 4, "the game to My games");
        assert_eq!(go(1, Nav::Right), 2);
        assert_eq!(go(3, Nav::Right), 3, "nothing right of the last recent");
        assert_eq!(go(1, Nav::Down), 5);
        assert_eq!(go(4, Nav::Up), 0);
        assert_eq!(go(4, Nav::Right), 5);
        assert_eq!(go(5, Nav::Left), 4);
        assert_eq!(go(0, Nav::Up), 0);
    }

    #[test]
    fn every_word_on_home_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        for id in TILES.iter().map(|t| t.label).chain(["button-select"]) {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }
}

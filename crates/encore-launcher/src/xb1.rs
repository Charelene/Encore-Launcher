//! The Xbox One-style dash: Home after the console's 2111 dashboard, drawn by hand like dash.rs on a fixed 1920x1080 design surface
//! scaled to the window. The tiles' boxes, the focus ring and the wave's greens are the console Home's own numbers (as the DashXB1Native
//! port cooked them); nothing from the console is shipped.
//!
//! Arrows move the focus to the nearest tile that way, hovering a tile focuses it. Stand-ins: Segoe UI from Windows, Material Icons, the
//! hatched placeholder for key art, and a still swoosh for the console's animated wave background. The console's UI sounds play when the
//! player has them (sounds.rs).

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, Key, Mesh, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::dash::{font, hatch, quad, screenshot_tick, shadow, shadowed};
use crate::sounds::Sounds;

const W: f32 = 1920.0;
const H: f32 = 1080.0;
const WHITE: Color32 = Color32::WHITE;
/// The focus ring (the console's 64,150,64) and its glow (the accent, 107C10).
const RING: Color32 = Color32::from_rgb(64, 150, 64);
const ACCENT: Color32 = Color32::from_rgb(0x10, 0x7c, 0x10);
/// The console's ScarlettWaveShader colours for 107C10, darkest first.
const WAVE: [[f32; 3]; 6] = [
    [0.0, 0.102, 0.0],
    [0.047, 0.408, 0.047],
    [0.063, 0.486, 0.063],
    [0.329, 0.659, 0.106],
    [0.380, 0.769, 0.122],
    [0.608, 0.941, 0.043],
];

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

/// The tile focus moves to from `from` on `key`: the nearest one whose centre lies that way, a sideways offset counting double.
fn step(tiles: &[Tile], from: usize, key: Key) -> usize {
    let dir = match key {
        Key::ArrowUp => Vec2::new(0.0, -1.0),
        Key::ArrowDown => Vec2::new(0.0, 1.0),
        Key::ArrowLeft => Vec2::new(-1.0, 0.0),
        Key::ArrowRight => Vec2::new(1.0, 0.0),
        _ => return from,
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

pub struct Home {
    focus: usize,
    gamertag: String,
    fonts: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    strings: encore_core::i18n::Strings,
    /// None for `--screenshot`, which stays quiet.
    sounds: Option<Sounds>,
}

impl Home {
    pub fn new(
        gamertag: String,
        fonts: bool,
        screenshot: Option<PathBuf>,
        strings: encore_core::i18n::Strings,
        sounds_dir: &std::path::Path,
    ) -> Home {
        let sounds = screenshot.is_none().then(|| Sounds::load(sounds_dir));
        let home = Home {
            focus: 0,
            gamertag,
            fonts,
            screenshot,
            frames: 0,
            strings,
            sounds,
        };
        home.play("DashLoad"); // HomePage's DashLoad, as Home first appears
        home
    }

    fn play(&self, name: &str) {
        if let Some(s) = &self.sounds {
            s.play(name);
        }
    }
}

impl eframe::App for Home {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Color32::BLACK.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        for k in [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight] {
            if ctx.input(|i| i.key_pressed(k)) {
                let to = step(&TILES, self.focus, k);
                if to != self.focus {
                    self.play("Focus"); // only a move that lands ticks
                }
                self.focus = to;
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)) {
            self.play("Invoke");
        }
        screenshot_tick(ctx, &mut self.frames, self.screenshot.as_ref());
        ctx.request_repaint_after(Duration::from_secs(1)); // the clock
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let full = ui.max_rect();
        let s = (full.width() / W).min(full.height() / H);
        let origin = full.center() - Vec2::new(W, H) * s / 2.0;
        let surface = Rect::from_min_size(origin, Vec2::new(W, H) * s);
        let p = ui.painter().with_clip_rect(surface);
        let at = |x: f32, y: f32| origin + Vec2::new(x, y) * s;
        let box_ = |r: Rect| Rect::from_min_max(at(r.min.x, r.min.y), at(r.max.x, r.max.y));
        let f = |family: &str, px: f32| font(self.fonts, family, px, s);

        p.rect_filled(surface, 0.0, Color32::BLACK);
        wave(&p, &at, s);

        let hover = ui.input(|i| i.pointer.hover_pos());
        if let Some(i) = TILES.iter().position(|t| hover.is_some_and(|h| box_(t.r).contains(h))) {
            self.focus = i;
            if ui.input(|i| i.pointer.primary_clicked()) {
                self.play("Invoke");
            }
        }
        // the focused tile last, so its glow lies over its neighbours
        let order = (0..TILES.len()).filter(|&i| i != self.focus).chain([self.focus]);
        for i in order {
            let t = &TILES[i];
            let r = box_(t.r);
            if i == self.focus {
                shadow(&p, r.expand(8.0 * s), 28.0 * s, 0.9);
                p.rect_filled(r.expand(8.0 * s), 10.0 * s, ACCENT.gamma_multiply(0.35));
            }
            self.draw_tile(&p, r, s, t);
            if i == self.focus {
                p.rect_stroke(r.expand(8.0 * s), 10.0 * s, Stroke::new(4.0 * s, RING), StrokeKind::Inside);
            }
        }

        // the player, top left: the picture's ring and the gamertag
        p.circle_filled(at(133.0, 97.0), 28.0 * s, Color32::from_gray(0x1f));
        p.circle_stroke(at(133.0, 97.0), 28.0 * s, Stroke::new(2.0 * s, Color32::from_gray(0x4e)));
        p.text(
            at(133.0, 97.0),
            Align2::CENTER_CENTER,
            '\u{e7fd}',
            f("icons", 32.0),
            Color32::from_gray(0x99),
        );
        if !self.gamertag.is_empty() {
            p.text(at(180.0, 97.0), Align2::LEFT_CENTER, &self.gamertag, f("regular", 24.0), WHITE);
        }

        // the clock, top right
        let now = chrono::Local::now().format("%-I:%M %p").to_string();
        p.text(at(1810.0, 102.0), Align2::RIGHT_CENTER, now, f("semibold", 24.0), WHITE);

        // the button legend, bottom right: a ring with the button's letter, then what it does
        let (k, id, c) = ("A", "button-select", Color32::from_rgb(0x4e, 0xb8, 0x1e));
        let x = 1841.0;
        let g = p.layout_no_wrap(self.strings.tr(id).to_string(), f("regular", 26.0), WHITE);
        let w = g.size().x / s;
        p.galley(at(x - w, 997.0) - Vec2::new(0.0, g.size().y / 2.0), g, WHITE);
        let centre = at(x - w - 12.0 - 18.0, 997.0);
        p.circle_stroke(centre, 17.0 * s, Stroke::new(2.0 * s, c));
        p.text(centre, Align2::CENTER_CENTER, k, f("semibold", 20.0), c);
    }
}

impl Home {
    fn draw_tile(&self, p: &egui::Painter, r: Rect, s: f32, t: &Tile) {
        let f = |family: &str, px: f32| font(self.fonts, family, px, s);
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
                hatch(&tile, r, s, &format!("[Key art: {label}]"), f("regular", 18.0), 1.0);
                let strip = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 50.0 * s), r.max);
                tile.rect_filled(strip, 0.0, Color32::from_black_alpha(200));
                shadowed(
                    &tile,
                    strip.left_center() + Vec2::new(16.0 * s, 0.0),
                    Align2::LEFT_CENTER,
                    &label,
                    f("regular", 26.0),
                    WHITE,
                );
            }
            Look::Small => {
                tile.rect_filled(r, 4.0 * s, Color32::from_rgb(12, 93, 12));
                tile.text(r.center(), Align2::CENTER_CENTER, t.icon, f("icons", 80.0), WHITE);
                tile.text(
                    r.left_bottom() + Vec2::new(14.0, -12.0) * s,
                    Align2::LEFT_BOTTOM,
                    &label,
                    f("regular", 20.0),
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
                    f("icons", 52.0),
                    WHITE,
                );
                tile.text(
                    r.left_bottom() + Vec2::new(16.0, -30.0) * s,
                    Align2::LEFT_CENTER,
                    &label,
                    f("regular", 26.0),
                    WHITE,
                );
            }
        }
    }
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
        assert_eq!(go(0, Key::ArrowRight), 1, "the game to the first recent");
        assert_eq!(go(0, Key::ArrowDown), 4, "the game to My games");
        assert_eq!(go(1, Key::ArrowRight), 2);
        assert_eq!(go(3, Key::ArrowRight), 3, "nothing right of the last recent");
        assert_eq!(go(1, Key::ArrowDown), 5);
        assert_eq!(go(4, Key::ArrowUp), 0);
        assert_eq!(go(4, Key::ArrowRight), 5);
        assert_eq!(go(5, Key::ArrowLeft), 4);
        assert_eq!(go(0, Key::ArrowUp), 0);
    }

    #[test]
    fn every_word_on_home_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        for id in TILES.iter().map(|t| t.label).chain(["button-select"]) {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }
}

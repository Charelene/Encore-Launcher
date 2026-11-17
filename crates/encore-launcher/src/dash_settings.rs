//! The 360-style dash's settings: A on a tile of the hub's settings page opens a screen after the 360's System Settings (as DashX360Native
//! cooks SystemSettings.xur and Console Settings: the title, the light list of 47-high rows with the green focus bar and hairlines, the grey
//! panel beside it). The rows are xb1_settings.rs's, Encore's own settings, so both dashes change the same ones: the panel shows what the
//! focused row is set to (and the page's note), and A changes it, as on the Xbox One dash.

use eframe::egui::{self, Align2, Color32, Key, Mesh, Pos2, Rect, Stroke, Vec2, text::LayoutJob};
use encore_core::i18n::Strings;
use encore_core::settings::Settings;

use crate::dash::{font, quad, shadowed};
use crate::xb1_settings::{Category, Row, line, press, shown, text_box};

const TEXT: Color32 = Color32::from_rgb(0xeb, 0xeb, 0xeb);
/// A row's words (the 360's unfocused text, 51,58,64) and the focus bar's green.
const DARK: Color32 = Color32::from_rgb(51, 58, 64);
const BAR: Color32 = Color32::from_rgb(0, 138, 0);
const HAIRLINE: Color32 = Color32::from_rgb(154, 166, 172);
const ROW_H: f32 = 47.0;
/// The list panel's rows; a longer list would run past it. shortcut: no scrolling, the longest category has 7; a scrolling list past 10.
const ROWS_MAX: usize = 10;

/// The hub's settings tiles that open settings, by the category they open; the others (Controller, Sounds, Exit) open none.
pub fn opens(tile: &str, cats: &[Category]) -> Option<usize> {
    let name = match tile {
        "tile-profile" | "tile-account" => "settings-account",
        "tile-preferences" => "settings-general",
        "tile-servers" => "settings-network",
        "tile-game-folders" => "settings-games",
        _ => return None,
    };
    cats.iter().position(|c| c.name == name)
}

/// A category's rows in one list (the pages one after another), each with its page's note.
fn rows(cats: &[Category], cat: usize) -> Vec<(&Row, Option<&'static str>)> {
    cats[cat].pages.iter().flat_map(|p| p.rows.iter().map(|r| (r, p.note))).collect()
}

pub struct Screen {
    /// The tile that opened it (its title).
    title: &'static str,
    cat: usize,
    row: usize,
    /// The text being typed into the focused row.
    editing: Option<String>,
}

impl Screen {
    pub fn new(title: &'static str, cat: usize) -> Screen {
        Screen {
            title,
            cat,
            row: 0,
            editing: None,
        }
    }

    /// Focuses the row named `label`, when this screen has it.
    pub fn on_row(mut self, cats: &[Category], label: &str) -> Screen {
        if let Some(i) = rows(cats, self.cat).iter().position(|(r, _)| r.label() == label) {
            self.row = i;
        }
        self
    }

    pub fn typing(&self) -> bool {
        self.editing.is_some()
    }

    /// Up and Down move, Enter and Space are A, Escape and Backspace are B. -> (leave, a setting changed).
    pub fn key(&mut self, cats: &[Category], k: Key, s: &mut Settings) -> (bool, bool) {
        let rows = rows(cats, self.cat);
        match k {
            Key::ArrowUp => self.row = self.row.saturating_sub(1),
            Key::ArrowDown => self.row = (self.row + 1).min(rows.len() - 1),
            Key::Enter | Key::Space => return (false, press(rows[self.row].0, s, &mut self.editing)),
            Key::Escape | Key::Backspace => return (true, false),
            _ => {}
        }
        (false, false)
    }

    /// Draws the screen on the 1280x720 surface at `origin` scaled by `sc`; `hover` (only while the pointer moves) focuses a row.
    /// -> (`click` was on the focused row, typed text was kept).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        origin: Pos2,
        sc: f32,
        fonts: bool,
        cats: &[Category],
        s: &mut Settings,
        strings: &Strings,
        hover: Option<Pos2>,
        click: Option<Pos2>,
    ) -> (bool, bool) {
        let at = |x: f32, y: f32| origin + Vec2::new(x, y) * sc;
        let f = |family: &str, px: f32| font(fonts, family, px, sc);
        let rows = rows(cats, self.cat);
        let row_rect = |i: usize| Rect::from_min_size(at(200.0, 114.0 + ROW_H * i as f32), Vec2::new(440.0, ROW_H) * sc);
        debug_assert!(rows.len() <= ROWS_MAX, "{} rows do not fit the list", rows.len());

        if !self.typing()
            && let Some(i) = (0..rows.len()).find(|&i| hover.is_some_and(|h| row_rect(i).contains(h)))
        {
            self.row = i;
        }
        let clicked = !self.typing() && click.is_some_and(|c| row_rect(self.row).contains(c));

        shadowed(p, at(96.0, 82.0), Align2::LEFT_CENTER, &strings.tr(self.title), f("regular", 29.0), TEXT);
        // the list's panel, light at the top, and the grey panel beside it
        let list = Rect::from_min_max(at(200.0, 114.0), at(640.0, 594.0));
        let side = Rect::from_min_max(at(640.0, 114.0), at(1080.0, 594.0));
        let mut m = Mesh::default();
        let (l0, l1) = (Color32::from_rgb(233, 236, 237), Color32::from_rgb(200, 205, 208));
        let (r0, r1) = (Color32::from_rgb(162, 166, 170), Color32::from_rgb(108, 111, 115));
        quad(&mut m, list, [l0, l0, l1, l1]);
        quad(&mut m, side, [r0, r0, r1, r1]);
        p.add(m);

        for (i, (row, _)) in rows.iter().enumerate() {
            let r = row_rect(i);
            let focused = i == self.row;
            if focused {
                p.rect_filled(r, 0.0, BAR);
            } else {
                p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(sc, HAIRLINE));
            }
            let words = strings.tr(row.label());
            line(
                p,
                Pos2::new(at(230.0, 0.0).x, r.center().y),
                &words,
                f("regular", 22.0),
                if focused { Color32::WHITE } else { DARK },
                400.0 * sc,
            );
        }

        // the panel: what the focused row is set to, and its page's note
        let (row, note) = rows[self.row];
        p.text(
            at(670.0, 156.0),
            Align2::LEFT_CENTER,
            strings.tr("setting-current"),
            f("light", 28.0),
            Color32::WHITE,
        );
        let mut kept = false;
        match (&mut self.editing, row) {
            (Some(buf), Row::Text { set: Some(set), .. }) => {
                let box_ = Rect::from_min_size(at(670.0, 186.0), Vec2::new(380.0, 30.0) * sc);
                if let Some(keep) = text_box(ui, p, box_, buf, f("regular", 22.0), Color32::WHITE, sc) {
                    if keep {
                        set(s, buf.trim().to_string());
                        kept = true;
                    }
                    self.editing = None;
                }
            }
            _ => line(
                p,
                at(670.0, 201.0),
                &shown(row, s, strings),
                f("regular", 22.0),
                Color32::WHITE,
                380.0 * sc,
            ),
        }
        if let Some(note) = note {
            let mut job = LayoutJob::simple(strings.tr(note), f("regular", 20.0), Color32::WHITE, 380.0 * sc);
            job.wrap.max_rows = 8;
            p.galley(at(670.0, 240.0), p.layout_job(job), Color32::WHITE);
        }
        (clicked, kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xb1_settings::categories;

    #[test]
    fn every_settings_tile_but_controller_sounds_and_exit_opens_a_category_that_fits() {
        let cats = categories();
        for tile in ["tile-profile", "tile-preferences", "tile-account", "tile-servers", "tile-game-folders"] {
            let cat = opens(tile, &cats).unwrap_or_else(|| panic!("{tile} opens nothing"));
            assert!(rows(&cats, cat).len() <= ROWS_MAX, "{tile}");
        }
        for tile in ["tile-controller", "tile-sounds", "tile-exit"] {
            assert_eq!(opens(tile, &cats), None);
        }
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        for id in ["setting-current", "setting-on", "setting-off", "button-back"] {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }

    #[test]
    fn keys_move_change_and_leave() {
        let cats = categories();
        let mut s = Settings::default();
        let mut scr = Screen::new("tile-preferences", opens("tile-preferences", &cats).unwrap());
        assert_eq!(scr.key(&cats, Key::ArrowUp, &mut s), (false, false));
        scr.key(&cats, Key::ArrowDown, &mut s); // Dashboard
        assert_eq!(scr.key(&cats, Key::Enter, &mut s), (false, true));
        assert_eq!(s.dash, "xb1");
        for _ in 0..10 {
            scr.key(&cats, Key::ArrowDown, &mut s);
        }
        assert_eq!(scr.row, 3, "stops at the last row (General's two pages, one list)");
        let before = s.crash_report_ask;
        scr.key(&cats, Key::Space, &mut s);
        assert_eq!(s.crash_report_ask, !before);
        assert_eq!(scr.key(&cats, Key::Escape, &mut s), (true, false));
    }
}

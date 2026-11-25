//! The Xbox One-style dash's Settings, after the console's Settings app (DashXB1Native's cooked Settings: its category list and General
//! page, and the Language & location and Power mode & startup pages for a page of rows). The categories run down the left, the focused
//! one's pages are tiles on the right, and a tile opens its page: rows of dropdowns, checkboxes and text. The rows are Encore's own
//! settings, saved to settings.json as each one changes (as DashXB1Native's Settings gained a Games category for the player's games).
//! The 360 dash's settings (dash_settings.rs) show the same rows in its own look.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, Vec2, text::LayoutJob, text::TextWrapping};
use encore_core::i18n::Strings;
use encore_core::settings::Settings;
use encore_fh2::play::Fh2Settings;

use crate::xb1::{ACCENT, Nav, View, WHITE, focus_glow, focus_ring, legend};

const BG: Color32 = Color32::from_gray(31);
const PLATE: Color32 = Color32::from_gray(51);
const PLATE_FOCUS: Color32 = Color32::from_gray(68);
const GREY: Color32 = Color32::from_gray(0xb4);
const B_RED: Color32 = Color32::from_rgb(0xe0, 0x3b, 0x3b);
/// Rows in a page's column; more go on in the next column.
const PER_COLUMN: usize = 6;

pub enum Row {
    /// A dropdown: its name, what it is set to under it. `options`: (value, message id; a value that is no id shows as it is).
    /// shortcut: A goes round the options instead of opening the console's list; a flyout when a row has many.
    Choice {
        label: &'static str,
        get: fn(&Settings) -> String,
        set: fn(&mut Settings, String),
        options: fn() -> Vec<(String, String)>,
    },
    Check {
        label: &'static str,
        get: fn(&Settings) -> bool,
        set: fn(&mut Settings, bool),
    },
    /// Text, typed with the keyboard after A; without `set` it is only shown. `empty`: the message id shown when it is "".
    Text {
        label: &'static str,
        get: fn(&Settings) -> String,
        set: Option<fn(&mut Settings, String)>,
        empty: &'static str,
    },
}

impl Row {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Row::Choice { label, .. } | Row::Check { label, .. } | Row::Text { label, .. } => label,
        }
    }
}

pub struct Page {
    /// A message id, or a game's name.
    pub title: &'static str,
    pub rows: Vec<Row>,
    /// A paragraph beside the rows.
    pub note: Option<&'static str>,
}

pub struct Category {
    pub name: &'static str,
    pub pages: Vec<Page>,
}

fn fh2(s: &Settings) -> Fh2Settings {
    serde_json::from_value(s.game("fh2")).unwrap_or_default()
}

fn set_fh2(s: &mut Settings, change: impl FnOnce(&mut Fh2Settings)) {
    let mut f = fh2(s);
    change(&mut f);
    s.set_game("fh2", serde_json::to_value(f).expect("fh2 settings serialise"));
}

/// Settings' categories, their pages and the pages' rows.
pub fn categories() -> Vec<Category> {
    vec![
        Category {
            name: "settings-general",
            pages: vec![
                Page {
                    title: "settings-language-dash",
                    rows: vec![
                        Row::Choice {
                            label: "setting-language",
                            get: |s| s.language.clone(),
                            set: |s, v| s.language = v,
                            options: || {
                                let mut o = vec![(String::new(), "setting-language-system".to_string())];
                                o.extend(
                                    encore_core::i18n::available()
                                        .into_iter()
                                        .map(|l| (l.to_string(), encore_core::i18n::name(l).to_string())),
                                );
                                o
                            },
                        },
                        Row::Choice {
                            label: "setting-dash",
                            get: |s| s.dash.clone(),
                            set: |s, v| s.dash = v,
                            options: || {
                                vec![
                                    ("360".into(), "setting-dash-360".into()),
                                    ("xb1".into(), "setting-dash-xb1".into()),
                                    ("encore".into(), "setting-dash-encore".into()),
                                ]
                            },
                        },
                    ],
                    note: Some("setting-restart-note"),
                },
                Page {
                    title: "settings-updates-reports",
                    rows: vec![
                        Row::Check {
                            label: "setting-check-updates",
                            get: |s| s.check_updates,
                            set: |s, v| s.check_updates = v,
                        },
                        Row::Check {
                            label: "setting-crash-report-ask",
                            get: |s| s.crash_report_ask,
                            set: |s, v| s.crash_report_ask = v,
                        },
                        Row::Check {
                            label: "setting-discord-presence",
                            get: |s| s.discord_presence,
                            set: |s, v| s.discord_presence = v,
                        },
                    ],
                    note: None,
                },
            ],
        },
        Category {
            name: "settings-account",
            pages: vec![Page {
                title: "tile-profile",
                rows: vec![
                    Row::Text {
                        label: "setting-gamertag",
                        get: |s| s.gamertag.clone(),
                        set: None,
                        empty: "setting-not-signed-in",
                    },
                    Row::Check {
                        label: "setting-offline",
                        get: |s| s.offline_mode,
                        set: |s, v| s.offline_mode = v,
                    },
                ],
                note: None,
            }],
        },
        Category {
            name: "settings-network",
            pages: vec![Page {
                title: "settings-connection",
                rows: vec![
                    Row::Check {
                        label: "setting-tcp-always",
                        get: |s| s.tcp_fallback,
                        set: |s, v| s.tcp_fallback = v,
                    },
                    Row::Check {
                        label: "setting-tcp-auto",
                        get: |s| s.tcp_auto,
                        set: |s, v| s.tcp_auto = v,
                    },
                ],
                note: None,
            }],
        },
        Category {
            name: "settings-games",
            pages: vec![Page {
                title: encore_fh2::NAME,
                rows: vec![
                    Row::Text {
                        label: "setting-game-folder",
                        get: |s| s.azimuth_dir.clone(),
                        set: Some(|s, v| s.azimuth_dir = v),
                        empty: "setting-not-set",
                    },
                    Row::Text {
                        label: "setting-extra-args",
                        get: |s| s.extra_args.clone(),
                        set: Some(|s, v| s.extra_args = v),
                        empty: "setting-not-set",
                    },
                    Row::Check {
                        label: "setting-extra-options",
                        get: |s| fh2(s).extra_options,
                        set: |s, v| set_fh2(s, |f| f.extra_options = v),
                    },
                    Row::Check {
                        label: "setting-achievements",
                        get: |s| fh2(s).achievements,
                        set: |s, v| set_fh2(s, |f| f.achievements = v),
                    },
                    Row::Check {
                        label: "setting-nitro",
                        get: |s| fh2(s).nitro_system,
                        set: |s, v| set_fh2(s, |f| f.nitro_system = v),
                    },
                    Row::Check {
                        label: "setting-underglow",
                        get: |s| fh2(s).underglow,
                        set: |s, v| set_fh2(s, |f| f.underglow = v),
                    },
                    Row::Check {
                        label: "setting-lightbars",
                        get: |s| fh2(s).lightbars,
                        set: |s, v| set_fh2(s, |f| f.lightbars = v),
                    },
                    Row::Check {
                        label: "setting-quick-chat",
                        get: |s| fh2(s).quick_chat,
                        set: |s, v| set_fh2(s, |f| f.quick_chat = v),
                    },
                    Row::Check {
                        label: "setting-licence-plates",
                        get: |s| fh2(s).licence_plates,
                        set: |s, v| set_fh2(s, |f| f.licence_plates = v),
                    },
                    // (Keep my car packs is not a setting in this Encore: car packs are kept and stood in for by Play itself)
                ],
                note: None,
            }],
        },
    ]
}

/// Where the row named `label` is: (category, page, row).
pub fn find(cats: &[Category], label: &str) -> Option<(usize, usize, usize)> {
    cats.iter().enumerate().find_map(|(c, cat)| {
        cat.pages
            .iter()
            .enumerate()
            .find_map(|(p, page)| page.rows.iter().position(|r| r.label() == label).map(|r| (c, p, r)))
    })
}

/// What a move did: the sound for it, whether Settings is left, whether a setting changed.
#[derive(Default)]
pub struct Outcome {
    pub sound: Option<&'static str>,
    pub leave: bool,
    pub changed: bool,
}

/// What drawing found: a click to treat as A, text typed and kept.
pub struct Drawn {
    pub clicked: bool,
    pub committed: bool,
}

#[derive(Default)]
pub struct State {
    /// The selected category.
    cat: usize,
    /// None: the focus is on the categories; Some(t): on the category's tile t.
    tile: Option<usize>,
    /// The open page (the focused tile's) and its focused row.
    row: Option<usize>,
    /// The text being typed into the focused row.
    editing: Option<String>,
}

fn moved(sound: bool) -> Outcome {
    Outcome {
        sound: sound.then_some("Focus"),
        ..Outcome::default()
    }
}

impl State {
    /// `settings`, `settings/<category>`, `settings/<category>/<page>` or `settings/<category>/<page>/<row>`, for
    /// `ENCORE_XB1_SCREEN` and for opening on a row.
    pub fn at(path: &str, cats: &[Category]) -> State {
        let mut n = path.split('/').skip(1).map(|x| x.parse::<usize>().ok());
        let cat = n.next().flatten().filter(|&c| c < cats.len()).unwrap_or(0);
        let page = n.next().flatten().filter(|&p| p < cats[cat].pages.len());
        let row = n.next().flatten();
        State {
            cat,
            tile: page,
            row: page.map(|p| row.filter(|&r| r < cats[cat].pages[p].rows.len()).unwrap_or(0)),
            editing: None,
        }
    }

    pub fn typing(&self) -> bool {
        self.editing.is_some()
    }

    pub fn nav(&mut self, cats: &[Category], nav: Nav, s: &mut Settings) -> Outcome {
        let pages = &cats[self.cat].pages;
        match (self.tile, self.row) {
            (Some(t), Some(row)) => {
                let rows = &pages[t].rows;
                if nav == Nav::B {
                    self.row = None;
                    return Outcome {
                        sound: Some("GoBack"),
                        ..Outcome::default()
                    };
                }
                if nav == Nav::A {
                    return self.press(&rows[row], s);
                }
                let to = page_step(rows.len(), row, nav);
                self.row = Some(to);
                moved(to != row)
            }
            (Some(t), None) => {
                let to = match nav {
                    Nav::A => {
                        self.row = Some(0);
                        return Outcome {
                            sound: Some("Invoke"),
                            ..Outcome::default()
                        };
                    }
                    Nav::B => {
                        self.tile = None;
                        return Outcome {
                            sound: Some("GoBack"),
                            ..Outcome::default()
                        };
                    }
                    Nav::Left if t % 2 == 0 => {
                        self.tile = None;
                        return moved(true);
                    }
                    Nav::Left => t - 1,
                    Nav::Right if t % 2 == 0 && t + 1 < pages.len() => t + 1,
                    Nav::Up if t >= 2 => t - 2,
                    Nav::Down if t + 2 < pages.len() => t + 2,
                    _ => t,
                };
                self.tile = Some(to);
                moved(to != t)
            }
            (None, _) => {
                let to = match nav {
                    Nav::A | Nav::Right => {
                        self.tile = Some(0);
                        return moved(true);
                    }
                    Nav::B => {
                        return Outcome {
                            sound: Some("GoBack"),
                            leave: true,
                            changed: false,
                        };
                    }
                    Nav::Up => self.cat.saturating_sub(1),
                    Nav::Down => (self.cat + 1).min(cats.len() - 1),
                    Nav::Left => self.cat,
                };
                let sound = to != self.cat;
                self.cat = to;
                moved(sound)
            }
        }
    }

    fn press(&mut self, row: &Row, s: &mut Settings) -> Outcome {
        Outcome {
            sound: Some("Invoke"),
            leave: false,
            changed: press(row, s, &mut self.editing),
        }
    }

    /// Draws Settings, takes the pointer (`hover` only while it moves, `click`) and the text box's typing.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        v: &View,
        cats: &[Category],
        s: &mut Settings,
        strings: &Strings,
        hover: Option<Pos2>,
        click: Option<Pos2>,
    ) -> Drawn {
        p.rect_filled(v.rect(Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1080.0))), 0.0, BG);
        let mut drawn = Drawn {
            clicked: false,
            committed: false,
        };
        let cat = &cats[self.cat];
        let hit = |r: Rect, at: Option<Pos2>| at.is_some_and(|h| v.rect(r).contains(h));
        match (self.tile, self.row) {
            (Some(t), Some(_)) => {
                let page = &cat.pages[t];
                if !self.typing()
                    && let Some(i) = (0..page.rows.len()).find(|&i| hit(row_rect(i), hover))
                {
                    self.row = Some(i);
                }
                drawn.clicked = !self.typing() && hit(row_rect(self.row.unwrap_or(0)), click);
                drawn.committed = self.page(ui, p, v, cat, page, s, strings);
            }
            _ => {
                if let Some(c) = (0..cats.len()).find(|&c| hit(cat_rect(c), hover)) {
                    self.cat = c;
                    self.tile = None;
                } else if let Some(t) = (0..cats[self.cat].pages.len()).find(|&t| hit(tile_rect(t), hover)) {
                    self.tile = Some(t);
                }
                drawn.clicked = match self.tile {
                    None => hit(cat_rect(self.cat), click),
                    Some(t) => hit(tile_rect(t), click),
                };
                self.main(p, v, cats, s, strings);
            }
        }
        legend(p, v, "B", "button-back", B_RED, strings, true);
        drawn
    }

    /// The categories and the selected one's tiles.
    fn main(&self, p: &egui::Painter, v: &View, cats: &[Category], s: &Settings, strings: &Strings) {
        let sc = v.s;
        // the header: Settings' gear, the player's picture ring and gamertag
        p.text(
            v.at(126.0, 98.0),
            Align2::CENTER_CENTER,
            '\u{e8b8}',
            v.font("icons", 40.0),
            Color32::from_gray(0xd0),
        );
        p.circle_stroke(v.at(179.0, 98.0), 19.0 * sc, Stroke::new(1.5 * sc, Color32::from_gray(0x80)));
        p.text(
            v.at(179.0, 98.0),
            Align2::CENTER_CENTER,
            '\u{e7fd}',
            v.font("icons", 24.0),
            Color32::from_gray(0xb0),
        );
        let name = if s.gamertag.is_empty() {
            strings.tr("setting-not-signed-in")
        } else {
            s.gamertag.clone()
        };
        p.text(v.at(214.0, 99.0), Align2::LEFT_CENTER, name, v.font("regular", 24.0), WHITE);
        p.line_segment([v.at(481.0, 0.0), v.at(481.0, 1080.0)], Stroke::new(2.0 * sc, Color32::from_gray(60)));

        for (i, c) in cats.iter().enumerate() {
            let r = v.rect(cat_rect(i));
            if i == self.cat && self.tile.is_none() {
                p.rect_filled(r.expand(6.0 * sc), 4.0 * sc, ACCENT.gamma_multiply(0.3));
                p.rect_filled(r, 0.0, ACCENT);
            } else if i == self.cat {
                p.rect_filled(r, 0.0, PLATE);
                p.rect_filled(Rect::from_min_max(Pos2::new(v.at(474.0, 0.0).x, r.top()), r.max), 0.0, ACCENT);
            }
            p.text(
                Pos2::new(v.at(108.0, 0.0).x, r.center().y),
                Align2::LEFT_CENTER,
                strings.tr(c.name),
                v.font("regular", 26.0),
                WHITE,
            );
        }

        let cat = &cats[self.cat];
        p.text(
            v.at(552.0, 88.0),
            Align2::LEFT_CENTER,
            strings.tr(cat.name),
            v.font("semibold", 48.0),
            WHITE,
        );
        for (t, page) in cat.pages.iter().enumerate() {
            let r = v.rect(tile_rect(t));
            let focused = self.tile == Some(t);
            if focused {
                focus_glow(p, r, sc);
            }
            p.rect_filled(r, 0.0, if focused { PLATE_FOCUS } else { PLATE });
            p.text(
                Pos2::new(r.left() + 64.0 * sc, r.center().y),
                Align2::LEFT_CENTER,
                strings.tr(page.title),
                v.font("regular", 26.0),
                WHITE,
            );
            if focused {
                focus_ring(p, r, sc);
            }
        }
    }

    /// A page of rows. -> whether typed text was kept.
    #[allow(clippy::too_many_arguments)]
    fn page(&mut self, ui: &mut egui::Ui, p: &egui::Painter, v: &View, cat: &Category, page: &Page, s: &mut Settings, strings: &Strings) -> bool {
        let sc = v.s;
        // the title: the category in bold, then the page
        let g = p.layout_no_wrap(strings.tr(cat.name), v.font("semibold", 48.0), WHITE);
        let w = g.size().x;
        p.galley(v.at(110.0, 88.0) - Vec2::new(0.0, g.size().y / 2.0), g, WHITE);
        p.text(
            v.at(110.0, 88.0) + Vec2::new(w + 18.0 * sc, 0.0),
            Align2::LEFT_CENTER,
            strings.tr(page.title),
            v.font("regular", 48.0),
            WHITE,
        );

        let focus = self.row.unwrap_or(0);
        let mut committed = false;
        for (i, row) in page.rows.iter().enumerate() {
            let r = v.rect(row_rect(i));
            let focused = i == focus;
            if focused {
                focus_glow(p, r, sc);
            }
            p.rect_filled(r, 0.0, if focused { PLATE_FOCUS } else { PLATE });
            let width = 330.0 * sc;
            let top = |y: f32| Pos2::new(r.left() + 22.0 * sc, r.top() + y * sc);
            match row {
                Row::Check { get, .. } => {
                    line(p, top(49.0), &strings.tr(row.label()), v.font("regular", 26.0), WHITE, width);
                    let b = Rect::from_center_size(Pos2::new(r.left() + 400.0 * sc, r.center().y), Vec2::splat(32.0 * sc));
                    if get(s) {
                        p.rect_filled(b, 0.0, ACCENT);
                        p.text(b.center(), Align2::CENTER_CENTER, '\u{e5ca}', v.font("icons", 28.0), WHITE);
                    }
                    p.rect_stroke(b, 0.0, Stroke::new(2.0 * sc, WHITE), egui::StrokeKind::Inside);
                }
                _ => {
                    line(p, top(30.0), &strings.tr(row.label()), v.font("regular", 26.0), WHITE, width);
                    let value = shown(row, s, strings);
                    let icon = match row {
                        Row::Choice { .. } => Some('\u{e5cf}'),
                        Row::Text { set, .. } => set.map(|_| '\u{e3c9}'),
                        Row::Check { .. } => None,
                    };
                    if let Some(icon) = icon {
                        p.text(
                            Pos2::new(r.left() + 400.0 * sc, r.center().y),
                            Align2::CENTER_CENTER,
                            icon,
                            v.font("icons", 36.0),
                            WHITE,
                        );
                    }
                    match (&mut self.editing, row) {
                        (Some(buf), Row::Text { set: Some(set), .. }) if focused => {
                            let at = Rect::from_min_size(top(52.0), Vec2::new(width, 36.0 * sc));
                            if let Some(keep) = text_box(ui, p, at, buf, v.font("regular", 26.0), WHITE, sc) {
                                if keep {
                                    set(s, buf.trim().to_string());
                                    committed = true;
                                }
                                self.editing = None;
                            }
                        }
                        _ => line(p, top(65.0), &value, v.font("regular", 26.0), GREY, width),
                    }
                }
            }
            if focused {
                focus_ring(p, r, sc);
            }
        }

        if let Some(note) = page.note {
            let col = page.rows.len().div_ceil(PER_COLUMN).max(1) as f32;
            let mut job = LayoutJob::simple(strings.tr(note), v.font("regular", 26.0), WHITE, 438.0 * sc);
            job.wrap.max_rows = 6;
            p.galley(v.at(112.0 + 510.0 * col, 280.0), p.layout_job(job), WHITE);
        }
        committed
    }
}

/// A on a row, for both dashes: the next option, the other tick, or the keyboard (`editing` gets the text). -> whether a setting changed.
pub(crate) fn press(row: &Row, s: &mut Settings, editing: &mut Option<String>) -> bool {
    match row {
        Row::Choice { get, set, options, .. } => {
            let o = options();
            let now = get(s);
            let i = o.iter().position(|(v, _)| *v == now).map_or(0, |i| (i + 1) % o.len());
            set(s, o[i].0.clone());
            true
        }
        Row::Check { get, set, .. } => {
            set(s, !get(s));
            true
        }
        Row::Text { get, set: Some(_), .. } => {
            *editing = Some(get(s));
            false
        }
        Row::Text { set: None, .. } => false,
    }
}

/// What a row is set to, in words: the option's name, the text (or its `empty` words), On or Off.
pub(crate) fn shown(row: &Row, s: &Settings, strings: &Strings) -> String {
    match row {
        Row::Choice { get, options, .. } => {
            let now = get(s);
            options().into_iter().find(|(v, _)| *v == now).map_or(now, |(_, id)| strings.tr(&id))
        }
        Row::Text { get, empty, .. } => {
            let now = get(s);
            if now.is_empty() { strings.tr(empty) } else { now }
        }
        Row::Check { get, .. } => strings.tr(if get(s) { "setting-on" } else { "setting-off" }),
    }
}

/// The text box a text row is typed in, at `at`, underlined in the accent. -> Some(keep) once typing ends: Enter or leaving it keeps
/// the text, Escape drops it.
pub(crate) fn text_box(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    at: Rect,
    buf: &mut String,
    font: egui::FontId,
    colour: Color32,
    sc: f32,
) -> Option<bool> {
    let edit = egui::TextEdit::singleline(buf)
        .id(egui::Id::unique("settings-text"))
        .font(font)
        .text_color(colour)
        .frame(egui::Frame::NONE)
        .desired_width(at.width());
    let resp = ui.put(at, edit);
    p.line_segment([at.left_bottom(), at.right_bottom()], Stroke::new(2.0 * sc, ACCENT));
    if resp.lost_focus() {
        return Some(!ui.input(|i| i.key_pressed(egui::Key::Escape)));
    }
    if !resp.has_focus() {
        resp.request_focus();
    }
    None
}

/// One line of text whose left middle is `at`, cut short with an ellipsis past `width`.
pub(crate) fn line(p: &egui::Painter, at: Pos2, text: &str, font: egui::FontId, colour: Color32, width: f32) {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, colour);
    job.wrap = TextWrapping::truncate_at_width(width);
    let g = p.layout_job(job);
    p.galley(at - Vec2::new(0.0, g.size().y / 2.0), g, colour);
}

/// Category `i` in the list on the left.
fn cat_rect(i: usize) -> Rect {
    Rect::from_min_size(Pos2::new(0.0, 202.0 + 68.0 * i as f32), Vec2::new(481.0, 64.0))
}

/// A category's tile `t`: two columns of 438 x 132.
fn tile_rect(t: usize) -> Rect {
    Rect::from_min_size(
        Pos2::new(554.0 + 454.0 * (t % 2) as f32, 202.0 + 148.0 * (t / 2) as f32),
        Vec2::new(438.0, 132.0),
    )
}

/// A page's row `i`: columns of six 438 x 98 rows, 16 apart.
fn row_rect(i: usize) -> Rect {
    Rect::from_min_size(
        Pos2::new(112.0 + 510.0 * (i / PER_COLUMN) as f32, 266.0 + 114.0 * (i % PER_COLUMN) as f32),
        Vec2::new(438.0, 98.0),
    )
}

/// The row focus moves to on a page of `n` rows: up and down a column, left and right to the next column's row (or its last).
fn page_step(n: usize, from: usize, nav: Nav) -> usize {
    match nav {
        Nav::Up if !from.is_multiple_of(PER_COLUMN) => from - 1,
        Nav::Down if !(from + 1).is_multiple_of(PER_COLUMN) && from + 1 < n => from + 1,
        Nav::Left if from >= PER_COLUMN => from - PER_COLUMN,
        Nav::Right if from / PER_COLUMN < (n - 1) / PER_COLUMN => (from + PER_COLUMN).min(n - 1),
        _ => from,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_in_settings_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        let mut used: Vec<String> = vec!["button-back".into(), "setting-not-signed-in".into()];
        for c in categories() {
            used.push(c.name.into());
            for p in c.pages {
                used.extend([p.title].into_iter().filter(|t| *t != encore_fh2::NAME).map(String::from));
                used.extend(p.note.map(String::from));
                for r in &p.rows {
                    used.push(r.label().into());
                    match r {
                        // a locale shows as itself; every other option is a message
                        Row::Choice { options, .. } => used.extend(
                            options()
                                .into_iter()
                                .filter(|(v, _)| !encore_core::i18n::available().contains(&v.as_str()))
                                .map(|(_, id)| id),
                        ),
                        Row::Text { empty, .. } => used.push(empty.to_string()),
                        Row::Check { .. } => {}
                    }
                }
            }
        }
        for id in used {
            assert!(english.contains_key(&id), "{id} is not in locales/en-US");
        }
    }

    #[test]
    fn rows_move_down_columns_and_across_them() {
        assert_eq!(page_step(7, 0, Nav::Down), 1);
        assert_eq!(page_step(7, 5, Nav::Down), 5, "the bottom of the first column");
        assert_eq!(page_step(7, 5, Nav::Right), 6, "the second column's last row");
        assert_eq!(page_step(7, 6, Nav::Left), 0);
        assert_eq!(page_step(7, 6, Nav::Down), 6);
        assert_eq!(page_step(2, 0, Nav::Right), 0, "one column");
        assert_eq!(page_step(2, 1, Nav::Up), 0);
    }

    #[test]
    fn a_goes_round_a_dropdown_ticks_a_box_and_b_walks_back_out() {
        let cats = categories();
        let mut s = Settings::default();
        let mut st = State::default();
        assert_eq!(st.nav(&cats, Nav::A, &mut s).sound, Some("Focus"), "into General's tiles");
        st.nav(&cats, Nav::A, &mut s); // Language & dash
        st.nav(&cats, Nav::Down, &mut s); // Dashboard
        assert_eq!(s.dash, "encore", "Encore by default");
        assert!(st.nav(&cats, Nav::A, &mut s).changed);
        assert_eq!(s.dash, "360");
        st.nav(&cats, Nav::A, &mut s);
        assert_eq!(s.dash, "xb1");
        st.nav(&cats, Nav::A, &mut s);
        assert_eq!(s.dash, "encore", "round again");

        let mut st = State::at("settings/3/0", &cats); // Games, Forza Horizon 2
        let before = fh2(&s).achievements;
        st.nav(&cats, Nav::Down, &mut s);
        st.nav(&cats, Nav::Down, &mut s);
        st.nav(&cats, Nav::Down, &mut s); // Achievements
        st.nav(&cats, Nav::A, &mut s);
        assert_eq!(fh2(&s).achievements, !before);
        assert!(!st.nav(&cats, Nav::B, &mut s).leave, "the page closes");
        assert!(!st.nav(&cats, Nav::B, &mut s).leave, "the tiles give the focus back");
        assert!(st.nav(&cats, Nav::B, &mut s).leave, "the categories leave Settings");
    }

    #[test]
    fn a_text_row_opens_the_keyboard_and_a_shown_one_does_not() {
        let cats = categories();
        let mut s = Settings::default();
        let mut st = State::at("settings/3/0", &cats);
        st.nav(&cats, Nav::A, &mut s);
        assert!(st.typing(), "the game folder");
        let mut st = State::at("settings/1/0", &cats);
        st.nav(&cats, Nav::A, &mut s);
        assert!(!st.typing(), "the gamertag is only shown");
    }
}

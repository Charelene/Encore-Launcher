//! A settings screen as the dashboard draws System Settings (SystemScene.xur): an 880 x 480 DashScene at (200, 114) with the light list
//! panel (BackgroundPanel), the darker description panel on its right half (RightPanelShader), the list at (0, 1) 440 wide in rows of 47
//! (List_1line_icon_1text, which wraps), the header at (96, 56) in 22 pt (Label_Head), and the right panel's "Current Setting" with the
//! focused row's value (settings_pages.py: head at (470, 20) 22 pt, value at (480, 60) 18 pt). Every row is skin.xur's
//! `btn_1line_icon_1text` in its resting and focused frames (timeline::list_row) with the files it plays, moving as XB360_DASH moves a
//! list: the focused row is drawn focused from the next frame, A acts at once, the list scrolls only as far as keeps the focus in view.
//!
//! Two more kinds of screen share it:
//! - a choice between On and Off as the dash makes it (`dashSysCslSetConsoleDiscoverable.xur`): `XuiRadioButton` rows 440 x 47 from the
//!   dash skin (xzp17 skin.xur), the chosen one with its dark dot, the current value in the right panel;
//! - the gamer picture chooser (`809_ChangeGamerTile.xur`, HUD skin): `List_tileGrid`, `btn_tileGrid` pictures four to a row, and the gamer
//!   card with the focused picture on the right.
//!
//! In the Encore theme lists and radio pairs are the FH2MP Guide's flat list instead (form/encore.rs, board 17).

mod encore;
pub use encore::LEGEND as ENCORE_LEGEND;

use crate::art::{Al, Face, R, Rgba, Surface, at, r, rgb};
use crate::theme::Theme;
use crate::timeline::{CAMERA_K, Focus, LIST_FOCUS_K, chase, list_row as lr};

pub(crate) const ORIGIN: (f32, f32) = (200.0, 114.0);
pub(crate) const PANEL: (f32, f32) = (880.0, 480.0);
pub(crate) const LIST: R = r(0.0, 1.0, 440.0, 444.0);
pub(crate) const ROW_H: f32 = 47.0;
pub(crate) const ROW_PT: f32 = 18.0;
pub(crate) const HEADER: R = r(96.0, 56.0, 855.0, 47.0);
pub(crate) const HEADER_PT: f32 = 22.0;
pub(crate) const META_HEAD: (f32, f32) = (470.0, 20.0);
pub(crate) const META_VALUE: (f32, f32) = (480.0, 60.0);
pub(crate) const META_W: f32 = 380.0;
/// `labMetaBody` (dashSysCslSetClockFormat.xur and its siblings): 380 x 350 at (470, 100).
pub(crate) const META_BODY: R = r(470.0, 100.0, 380.0, 350.0);
pub const VISIBLE: usize = 9;

// --- the dash skin's XuiRadioButton (xzp17 skin.xur) ----------------------------------------------------------------------------------

/// `BtnBkgRule`: the grey well, 30 wide at (7.5, 6.5), radial (185, 189, 194) at 225 to 80 % of its radius, clear at its rim. Its height is
/// not in the file (the figure's points are not dumped); 30, a circle round the disc, is my reading.
const RADIO_WELL: R = r(7.5, 6.5, 30.0, 30.0);
const RADIO_WELL_STOPS: &[(f32, Rgba)] = &[(0.8, [185, 189, 194, 225]), (1.0, [185, 189, 194, 0])];
/// `white`: 25 x 25 at (10, 9), radial 235 to 90 % of its radius, clear at its rim.
const RADIO_DISC: R = r(10.0, 9.0, 25.0, 25.0);
const RADIO_DISC_STOPS: &[(f32, Rgba)] = &[(0.9, [235, 235, 235, 255]), (1.0, [235, 235, 235, 0])];
/// `check`: 33 x 33 at (6, 5), shown from NormalCheck on: radial 15 at 225 to half its radius, clear from 55 %.
const RADIO_CHECK: R = r(6.0, 5.0, 33.0, 33.0);
const RADIO_CHECK_STOPS: &[(f32, Rgba)] = &[(0.5, [15, 15, 15, 225]), (0.55, [235, 235, 235, 0])];
/// `ButtonText` at (44, -1), 390 x 47, 18 pt (the list row's text starts at 50, after its icon).
const RADIO_TEXT_X: f32 = 44.0;

// --- the HUD skin's List_tileGrid and btn_tileGrid, 809_ChangeGamerTile.xur ----------------------------------------------------------

/// `btn_tileGrid` is 66 x 66, `List_tileGrid` lays them four to a row (Layout=4, 264 / 66).
pub(crate) const TILE: f32 = 66.0;
pub(crate) const TILE_COLS: usize = 4;
/// `XuiImagePresenter2`: the picture, 42 x 42 at (12, 12); 0.25 opaque when disabled.
const TILE_PIC: R = r(12.0, 12.0, 42.0, 42.0);
/// `gamerTileList` 264 x 314. The HUD scene puts it at (150, 73), centred in its 287-wide left column (138..425) and 11 below the column's
/// top; in the dash's 440-wide list panel the same placing is (88, 12). That move from the HUD's frame into the dash's is mine.
pub(crate) const TILE_GRID: R = r(88.0, 12.0, 264.0, 314.0);
/// `GamerCardBackground`: 287 x 103 at the right panel's top-left (425, 61), (205, 208, 211) to (185, 189, 194) from the top; the card
/// (`XuiGamerCard`, 269 wide) 9 in. Centred in the dash's 440-wide right panel and level with the grid: my placing.
const CARD_BAND: R = r(440.0 + (440.0 - 287.0) / 2.0, 12.0, 287.0, 103.0);
const CARD_BAND_STOPS: &[(f32, Rgba)] = &[(0.0, rgb(205, 208, 211)), (1.0, rgb(185, 189, 194))];
/// gamercard.xur `offlineBaseScene` in its Normal frame: `background` 270 x 85 of 227, `graphic_memsilver` 270 x 24 from 148 to 215 (left to
/// right), `gamerTagText` at (9, 1) 252 x 28 (Label_HUDMetaHead_Ellipsis: 12 pt, 235-alpha white), `gamerTileImage` 61 x 61 at (0, 24).
/// Its Games / Gamerscore / Achievements lines are left out: Encore has no numbers for them.
const CARD: (f32, f32, f32, f32) = (9.0, 9.0, 270.0, 85.0);
const CARD_SILVER: &[(f32, Rgba)] = &[(0.0, rgb(148, 148, 148)), (1.0, rgb(215, 215, 215))];
const CARD_TAG: R = r(9.0, 1.0, 252.0, 28.0);
const CARD_TAG_PT: f32 = 12.0;
const CARD_PIC: R = r(0.0, 24.0, 61.0, 61.0);

/// What the screen's items are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// List_1line_icon_1text rows.
    #[default]
    List,
    /// The dash's XuiRadioButton rows, the chosen one dotted.
    Radio,
    /// btn_tileGrid pictures four to a row, the gamer card on the right.
    Tiles,
    /// A post to read, laid out as the Guide's message view (messages.cpp `draw_message`): on the left its facts (what it is, the date, the
    /// time, how long ago) over a rule at 231 and its options under it; on the right its picture and text, which Up and Down scroll.
    Reader,
}

/// The reader's left column, from the Guide's `draw_message`: fact lines centred 39.2 down and 32.4 apart, 27 in; the rule at 231 with the
/// options under it.
const FACT_X: f32 = 27.0;
const FACT_Y: f32 = 39.2;
const FACT_STEP: f32 = 32.4;
const READER_RULE: f32 = 231.0;
/// The reader's page: its picture 16:9 across the panel's text width, the text under it; a step of Up or Down moves it three body lines.
const PAGE_TOP: f32 = 20.0;
const PAGE_PIC_H: f32 = 380.0 * 9.0 / 16.0;
const PAGE_STEP: f32 = 3.0 * (16.0 * 4.0 / 3.0 + 2.0);

#[derive(Clone, Debug, Default)]
pub struct Row {
    /// What the row is, for whoever acts on it.
    pub key: String,
    pub label: String,
    /// A picture in the icon column: tinted with the row's ink, or as it is (`tint` false: gamer pictures).
    pub icon: Option<String>,
    pub tint: bool,
    /// Shown in the right panel under "Current Setting".
    pub value: Option<String>,
    /// In the right panel's body (`labMetaBody` at (470, 100), 16 pt, 60 %).
    pub note: Option<String>,
    pub enabled: bool,
    /// A radio button that is the chosen one.
    pub checked: bool,
    /// It opens a list of its own (the Encore theme's chevron).
    pub more: bool,
}

impl Row {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Row {
        Row {
            key: key.into(),
            label: label.into(),
            icon: None,
            tint: true,
            value: None,
            note: None,
            enabled: true,
            checked: false,
            more: false,
        }
    }
    pub fn icon(mut self, name: &str) -> Row {
        self.icon = Some(name.to_string());
        self
    }
    pub fn picture(mut self, name: &str) -> Row {
        self.icon = Some(name.to_string());
        self.tint = false;
        self
    }
    pub fn value(mut self, v: impl Into<String>) -> Row {
        self.value = Some(v.into());
        self
    }
    pub fn note(mut self, n: impl Into<String>) -> Row {
        let n = n.into();
        self.note = (!n.is_empty()).then_some(n);
        self
    }
    pub fn enabled(mut self, on: bool) -> Row {
        self.enabled = on;
        self
    }
    pub fn checked(mut self, on: bool) -> Row {
        self.checked = on;
        self
    }
    pub fn more(mut self, on: bool) -> Row {
        self.more = on;
        self
    }
}

pub struct Form {
    /// What this screen is, for whoever acts on its rows.
    pub tag: String,
    pub title: String,
    pub rows: Vec<Row>,
    pub focus: usize,
    pub kind: Kind,
    /// How far the list is scrolled, in units, and where it is going (XB360_DASH Navigator ListTarget: only as far as keeps the focused
    /// row in the window, eased at the camera's rate).
    scroll: f32,
    target: f32,
    /// The rows' focus weights (timeline::Focus): a row is drawn focused when it has the highest (the rows are on the fixed layer).
    weights: Focus<usize>,
    pub sounds: Vec<String>,
    pub activated: Option<usize>,
    /// Legend: (picture, message id).
    pub legend: Vec<(&'static str, &'static str)>,
    /// "Current Setting", translated.
    pub current: String,
    /// The setting's value as it is now, whatever row has the focus: a list of choices and a radio pair show it in the right panel and mark
    /// nothing in the list (dashSysCslSetClockFormat.xur `labCurrentSettings`).
    pub setting: Option<String>,
    /// The right panel's body under the value when the focused row has no note of its own.
    pub body: Option<String>,
    /// The gamer card's gamertag (Kind::Tiles).
    pub gamertag: String,
    /// In the right panel when the focused row has no value: what the screen just refused or did.
    pub message: Option<String>,
    /// Kind::Reader: the fact lines on the left, the picture over the text (a texture name), and how far the page is scrolled, where it is
    /// going and how tall it was last drawn.
    pub facts: Vec<String>,
    pub picture: Option<String>,
    page: f32,
    page_to: f32,
    page_h: std::cell::Cell<f32>,
    /// It was last drawn in the Encore theme's layout, which the pointer then finds its rows in.
    drawn_encore: std::cell::Cell<bool>,
}

impl Form {
    pub fn new(tag: impl Into<String>, title: impl Into<String>, rows: Vec<Row>, current: impl Into<String>, focus: usize) -> Form {
        let focus = focus.min(rows.len().saturating_sub(1));
        let mut f = Form {
            tag: tag.into(),
            title: title.into(),
            rows,
            focus,
            kind: Kind::List,
            scroll: 0.0,
            target: 0.0,
            weights: Focus::new(focus),
            sounds: Vec::new(),
            activated: None,
            legend: vec![("Legend_A.png", "button-select"), ("Legend_B.png", "button-back")],
            current: current.into(),
            setting: None,
            body: None,
            gamertag: String::new(),
            message: None,
            facts: Vec::new(),
            picture: None,
            page: 0.0,
            page_to: 0.0,
            page_h: std::cell::Cell::new(0.0),
            drawn_encore: std::cell::Cell::new(false),
        };
        f.snap();
        f
    }

    /// The same screen as another kind (arrives settled on its focus).
    pub fn kind(mut self, k: Kind) -> Form {
        self.kind = k;
        self.target = 0.0;
        self.snap();
        self
    }

    /// Settled where the focus is: a screen arrives already scrolled to its focus, its focus at full weight (XB360_DASH SetScene).
    pub fn snap(&mut self) {
        self.follow();
        self.scroll = self.target;
        self.weights.snap(self.focus);
    }

    /// (the focused item's top, its height, the window's height), in units along the scroll.
    fn span(&self) -> (f32, f32, f32) {
        match self.kind {
            Kind::Tiles => ((self.focus / TILE_COLS) as f32 * TILE, TILE, TILE_GRID.h),
            _ => (self.focus as f32 * ROW_H, ROW_H, self.rows_h()),
        }
    }

    /// Where the rows start in the panel: the reader's options sit under its facts and rule.
    fn top(&self) -> f32 {
        if self.kind == Kind::Reader { READER_RULE + 1.0 } else { LIST.y }
    }

    /// The rows' window height.
    fn rows_h(&self) -> f32 {
        if self.kind == Kind::Reader {
            ((LIST.y + VISIBLE as f32 * ROW_H - self.top()) / ROW_H).floor() * ROW_H
        } else {
            VISIBLE as f32 * ROW_H
        }
    }

    /// How far the reader's page can scroll: all of it that is below the panel's rows window.
    fn page_max(&self) -> f32 {
        (self.page_h.get() - (LIST.y + VISIBLE as f32 * ROW_H)).max(0.0)
    }

    /// The reader's page as tall as `h` (what drawing it measures).
    #[cfg(test)]
    pub fn set_page_height(&mut self, h: f32) {
        self.page_h.set(h);
    }

    /// The scroll target keeps the focused row inside the window, moving no further than it must.
    fn follow(&mut self) {
        let (y, h, window) = self.span();
        if y < self.target {
            self.target = y;
        } else if y + h > self.target + window {
            self.target = y + h - window;
        }
    }

    fn focus_sound(&self, to: usize) -> Option<&'static str> {
        if self.kind == Kind::Tiles {
            // btn_tileGrid Focus / FocusDisable: sharedres://btn_Focus.xma both
            return Some("xam/btn_Focus");
        }
        lr::sound(if self.rows[to].enabled { lr::FOCUS } else { lr::FOCUS_DISABLE })
    }

    pub fn set_focus(&mut self, to: usize) {
        if to == self.focus || to >= self.rows.len() {
            return;
        }
        if let Some(s) = self.focus_sound(to) {
            self.sounds.push(s.into());
        }
        self.focus = to;
        self.follow();
    }

    /// Up and down; the list wraps (List_1line_icon_1text Wrap; gamerTileList Wrap). In the grid a row up or down, onto the same column
    /// at the other end (how a grid wraps is my reading of Wrap=true).
    pub fn step(&mut self, down: bool) {
        // the reader's page moves (its options are one or none); it stops at its ends, without a sound
        if self.kind == Kind::Reader {
            self.page_to = (self.page_to + if down { PAGE_STEP } else { -PAGE_STEP }).clamp(0.0, self.page_max());
            return;
        }
        let n = self.rows.len();
        if n <= 1 {
            return;
        }
        if self.kind != Kind::Tiles {
            self.set_focus(if down { (self.focus + 1) % n } else { (self.focus + n - 1) % n });
            return;
        }
        let (c, row) = (self.focus % TILE_COLS, self.focus / TILE_COLS);
        let rows = n.div_ceil(TILE_COLS);
        let in_col = |rr: usize| rr * TILE_COLS + c < n;
        let to = if down {
            if in_col(row + 1) { row + 1 } else { 0 }
        } else if row > 0 {
            row - 1
        } else {
            (0..rows).rev().find(|&rr| in_col(rr)).unwrap_or(0)
        };
        self.set_focus(to * TILE_COLS + c);
    }

    /// Left and right in the grid: the item before or after, across the rows and round the ends (Wrap=true).
    pub fn side(&mut self, right: bool) {
        let n = self.rows.len();
        if self.kind == Kind::Tiles && n > 1 {
            self.set_focus(if right { (self.focus + 1) % n } else { (self.focus + n - 1) % n });
        }
    }

    /// A on the focused row: its sound, and an enabled row acts at once (XB360_DASH's lists declare no PRESS, so nothing plays first).
    /// A picture of the grid plays btn_tileGrid's Press (`btn_selectG.xma`); a radio button has no press sound of its own, so the list's
    /// plays (my reading: the scene's).
    pub fn press(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        let i = self.focus;
        let enabled = self.rows[i].enabled;
        let sound = match (self.kind, enabled) {
            (Kind::Tiles, true) => Some("xam/btn_selectG"),
            (Kind::Tiles, false) => Some("xam/btn_InactiveSelect"),
            (_, true) => lr::sound(lr::PRESS),
            (_, false) => lr::sound(lr::PRESS_DISABLE),
        };
        if let Some(s) = sound {
            self.sounds.push(s.into());
        }
        if enabled {
            self.activated = Some(i);
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let moving = self.weights.tick(self.focus, dt, |_| LIST_FOCUS_K).0;
        let paging = chase(&mut self.page, self.page_to, CAMERA_K, dt);
        chase(&mut self.scroll, self.target, CAMERA_K, dt) || moving || paging
    }

    fn drawn_focused(&self, i: usize) -> bool {
        self.weights.top() == Some(i)
    }

    /// Row `i` as it is drawn now (timeline::list_row::look).
    fn look(&self, i: usize) -> [f32; 7] {
        lr::look(self.drawn_focused(i), self.rows[i].enabled)
    }

    /// The rows the list's window shows now, part-shown ones included.
    fn shown(&self) -> std::ops::Range<usize> {
        let (_, h, window) = self.span();
        let per = if self.kind == Kind::Tiles { TILE_COLS } else { 1 };
        let first = (self.scroll / h).floor().max(0.0) as usize * per;
        let last = ((self.scroll + window) / h).ceil() as usize * per;
        first.min(self.rows.len())..last.min(self.rows.len())
    }

    /// Whether rows lie above and below the list's window (where it is going, so the marks change with the press, not after the glide).
    pub fn scroll_marks(&self) -> (bool, bool) {
        match self.kind {
            Kind::Tiles => (false, false),
            Kind::Reader => (self.page_to > 0.5, self.page_to < self.page_max() - 0.5),
            _ => {
                let content = self.rows.len() as f32 * ROW_H;
                (self.target > 0.5, self.target + VISIBLE as f32 * ROW_H < content - 0.5)
            }
        }
    }

    /// The list's window: rows are cut off at its edges while it scrolls (the rules sit a unit above a row).
    fn window(&self) -> R {
        match self.kind {
            Kind::Tiles => TILE_GRID.moved(ORIGIN.0, ORIGIN.1),
            _ => r(ORIGIN.0 + LIST.x, ORIGIN.1 + self.top() - 1.0, LIST.w, self.rows_h() + 1.0),
        }
    }

    fn row_rect(&self, i: usize) -> R {
        match self.kind {
            Kind::Tiles => r(
                ORIGIN.0 + TILE_GRID.x + (i % TILE_COLS) as f32 * TILE,
                ORIGIN.1 + TILE_GRID.y + (i / TILE_COLS) as f32 * TILE - self.scroll,
                TILE,
                TILE,
            ),
            _ => r(ORIGIN.0 + LIST.x, ORIGIN.1 + self.top() + i as f32 * ROW_H - self.scroll, LIST.w, ROW_H),
        }
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if self.drawn_encore.get() {
            return self.encore_hit(x, y);
        }
        if !self.window().contains(x, y) {
            return None;
        }
        self.shown().find(|&i| self.row_rect(i).contains(x, y))
    }

    /// Where the legend goes when this screen is drawn in the Encore theme's layout (dash.rs draws it there in the Guide's keys).
    pub fn encore_legend(&self) -> Option<(f32, f32)> {
        self.drawn_encore.get().then_some(ENCORE_LEGEND)
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        let encore = th.encore && matches!(self.kind, Kind::List | Kind::Radio);
        self.drawn_encore.set(encore);
        if encore {
            return self.draw_encore(s, th, alpha);
        }
        if alpha <= 0.0 {
            return;
        }
        let (ox, oy) = ORIGIN;
        s.text(
            &crate::chrome::fit(s, &self.title, HEADER.w, HEADER_PT, Face::Regular),
            HEADER,
            HEADER_PT,
            Face::Regular,
            th.text,
            [0; 4],
            Al::Start,
            Al::Center,
            alpha,
        );
        s.gradient(r(ox, oy, PANEL.0, PANEL.1), th.form_panel, -90.0, alpha);
        s.gradient(r(ox + PANEL.0 / 2.0, oy, PANEL.0 / 2.0, PANEL.1), th.form_shader, -90.0, alpha);
        let list = Surface {
            p: s.p.with_clip_rect(s.rect(self.window()).intersect(s.p.clip_rect())),
            origin: s.origin,
            s: s.s,
            art: s.art,
            ctx: s.ctx.clone(),
        };
        if self.kind == Kind::Tiles {
            self.draw_tiles(&list, th, alpha);
            self.draw_card(s, alpha);
            return;
        }
        self.draw_rows(&list, th, alpha);
        if self.kind == Kind::Reader {
            self.draw_page(s, th, alpha);
            return;
        }
        // the Guide's scroll marks (ui.h scroll_marks: Material Icons expand_less / expand_more, 28 high, at the list's bottom right): up
        // while rows are above the window, down while rows are below it; centred in the panel's strip under the rows
        let (up, down) = self.scroll_marks();
        let (right, cy) = (ox + LIST.x + LIST.w - 14.0, oy + (LIST.y + VISIBLE as f32 * ROW_H + PANEL.1) / 2.0);
        let col = crate::art::colour(th.form_ink, alpha);
        if down {
            crate::guideui::icon_mid(s, 28.0 * s.s, right - 14.0, cy, col, 0xe5cf);
        }
        if up {
            crate::guideui::icon_mid(s, 28.0 * s.s, right - 42.0, cy, col, 0xe5ce);
        }
        let value = self
            .setting
            .as_ref()
            .or_else(|| self.rows.get(self.focus).and_then(|row| row.value.as_ref()));
        // the right panel's text wraps inside the panel (a folder path, a server notice): lines a point size and a third apart
        let lines = |text: &str, x: f32, y: f32, w: f32, pt: f32, a: f32| -> f32 {
            let step = pt * 4.0 / 3.0 + 2.0;
            let ls = crate::hud::wrap(text, w, &|t| s.measure(t, pt, Face::Regular));
            for (i, l) in ls.iter().enumerate() {
                s.text(
                    l,
                    r(x, y + i as f32 * step, w, step),
                    pt,
                    Face::Regular,
                    th.form_meta,
                    [0; 4],
                    Al::Start,
                    Al::Start,
                    a,
                );
            }
            ls.len().saturating_sub(1) as f32 * step
        };
        let mut below = 0.0;
        if let Some(value) = value {
            if self.current.is_empty() {
                // a list of things that are not settings (news, notices): the value is the item itself, read from the panel's top
                below = lines(value, ox + META_HEAD.0, oy + META_HEAD.1, META_W, 18.0, alpha);
            } else {
                s.text(
                    &self.current,
                    r(ox + META_HEAD.0, oy + META_HEAD.1, META_W, 34.0),
                    22.0,
                    Face::Regular,
                    th.form_meta,
                    [0; 4],
                    Al::Start,
                    Al::Start,
                    alpha,
                );
                below = lines(value, ox + META_VALUE.0, oy + META_VALUE.1, META_W - 10.0, 18.0, alpha);
            }
        }
        if let Some(m) = self.message.as_ref().filter(|_| value.is_none()) {
            below = lines(m, ox + META_HEAD.0, oy + META_HEAD.1, META_W, 18.0, alpha);
        }
        let note = self.rows.get(self.focus).and_then(|row| row.note.as_ref()).or(self.body.as_ref());
        if let Some(note) = note {
            let b = META_BODY.moved(ox, oy);
            // under an item read from the panel's top (a post's kind and date) the note follows it a line on, not at labMetaBody's place
            let y = if self.current.is_empty() && value.is_some() {
                oy + META_HEAD.1 + below + 18.0 * 4.0 / 3.0 + 2.0 + 12.0
            } else {
                b.y + below
            };
            lines(note, b.x, y, b.w, 16.0, alpha * 0.6);
        }
    }

    /// The reader (Kind::Reader): the facts over the rule on the left; the picture and the text on the right, scrolled, cut at the rows'
    /// window, with the scroll marks under it. Headings 18 pt bold, the text 16 pt, list items with their mark hanging.
    fn draw_page(&self, s: &Surface, th: &Theme, alpha: f32) {
        use encore_core::markdown::Block;
        let (ox, oy) = ORIGIN;
        let fw = LIST.w - 2.0 * FACT_X;
        for (i, f) in self.facts.iter().enumerate() {
            s.text(
                &crate::chrome::fit(s, f, fw, ROW_PT, Face::Regular),
                r(ox + LIST.x + FACT_X, oy + FACT_Y + (i as f32 - 0.5) * FACT_STEP, fw, FACT_STEP),
                ROW_PT,
                Face::Regular,
                th.form_ink,
                [0; 4],
                Al::Start,
                Al::Center,
                alpha * if i == 0 { 0.6 } else { 1.0 },
            );
        }
        // the rule parts the facts from the options; with no options there is nothing to part
        if !self.rows.is_empty() {
            s.fill(r(ox + LIST.x, oy + READER_RULE, LIST.w, 1.0), th.form_rule, alpha);
        }
        let window = LIST.y + VISIBLE as f32 * ROW_H;
        let page = Surface {
            p: s.p
                .with_clip_rect(s.rect(r(ox + PANEL.0 / 2.0, oy, PANEL.0 / 2.0, window)).intersect(s.p.clip_rect())),
            origin: s.origin,
            s: s.s,
            art: s.art,
            ctx: s.ctx.clone(),
        };
        let (x, w) = (ox + META_HEAD.0, META_W);
        let mut y = oy + PAGE_TOP - self.page;
        if let Some(p) = &self.picture
            && page.photo(p, r(x, y, w, PAGE_PIC_H), alpha)
        {
            y += PAGE_PIC_H + 16.0;
        }
        let blocks = encore_core::markdown::blocks(self.body.as_deref().unwrap_or(""));
        for (n, b) in blocks.iter().enumerate() {
            let (pt, face, mark, words, a) = match b {
                Block::Heading(t) => (18.0, Face::Bold, None, t, 1.0),
                Block::Para(t) => (16.0, Face::Regular, None, t, 0.85),
                Block::Item(m, t) => (16.0, Face::Regular, Some(m), t, 0.85),
            };
            if n > 0 {
                y += if matches!(b, Block::Heading(_)) { 14.0 } else { 8.0 };
            }
            let indent = if mark.is_some() { 22.0 } else { 0.0 };
            let step = pt * 4.0 / 3.0 + 2.0;
            if let Some(m) = mark {
                page.text(m, r(x, y, indent, step), pt, face, th.form_meta, [0; 4], Al::Start, Al::Start, alpha * a);
            }
            for l in crate::hud::wrap(words, w - indent, &|t| page.measure(t, pt, face)) {
                page.text(
                    &l,
                    r(x + indent, y, w - indent, step),
                    pt,
                    face,
                    th.form_meta,
                    [0; 4],
                    Al::Start,
                    Al::Start,
                    alpha * a,
                );
                y += step;
            }
        }
        self.page_h.set(y + self.page - oy + 16.0);
        let (up, down) = self.scroll_marks();
        let (right, cy) = (ox + PANEL.0 - 14.0, oy + (window + PANEL.1) / 2.0);
        let col = crate::art::colour(th.form_meta, alpha);
        if down {
            crate::guideui::icon_mid(s, 28.0 * s.s, right - 14.0, cy, col, 0xe5cf);
        }
        if up {
            crate::guideui::icon_mid(s, 28.0 * s.s, right - 42.0, cy, col, 0xe5ce);
        }
    }

    /// The list's rows, or the radio buttons.
    fn draw_rows(&self, s: &Surface, th: &Theme, alpha: f32) {
        let ink = |g: f32| -> Rgba {
            if g <= 58.0 {
                th.form_ink
            } else if g <= 109.0 {
                at(&[(0.0, th.form_ink), (1.0, th.form_ink_dim)], (g - 58.0) / 51.0)
            } else {
                at(&[(0.0, th.form_ink_dim), (1.0, th.form_ink_focus)], (g - 109.0) / 126.0)
            }
        };
        let glass = th.x360;
        let radio = self.kind == Kind::Radio;
        for i in self.shown() {
            let row = &self.rows[i];
            let a = self.row_rect(i);
            let v = self.look(i);
            if v[6] > 0.5 {
                s.fill(r(a.x, a.y - 1.0, a.w, 1.0), th.form_rule, alpha);
                s.fill(r(a.x, a.y + ROW_H - 1.0, a.w, 1.0), th.form_rule, alpha);
            }
            s.fill(r(a.x, a.y - 1.0, a.w, ROW_H + 1.0), bar(th, v[3]), v[2] * alpha);
            if radio {
                // the well, the disc and, on the chosen one, the dot: the same at rest and focused (white and check keep Opacity 1)
                let on_row = |b: R| b.moved(a.x, a.y);
                s.radial(on_row(RADIO_WELL), RADIO_WELL_STOPS, alpha);
                s.radial(on_row(RADIO_DISC), RADIO_DISC_STOPS, alpha);
                if row.checked {
                    s.radial(on_row(RADIO_CHECK), RADIO_CHECK_STOPS, alpha);
                }
            } else if let Some(icon) = &row.icon {
                let tint = if row.tint { ink(v[4]) } else { [255, 255, 255, 255] };
                s.image(icon, r(a.x + 10.0, a.y + 7.0, 32.0, 32.0), tint, v[5] * alpha);
            }
            // txt_line3's drop shadow (the radio's ButtonText has the same): 235 grey at 150 resting, 22 focused (the 360 only)
            let focused_ink = v[0] > 109.0;
            let shadow = if glass {
                [235, 235, 235, if focused_ink { 22 } else { 150 }]
            } else {
                [0; 4]
            };
            let (tx, tw) = if radio { (RADIO_TEXT_X, 390.0) } else { (50.0, 375.0) };
            s.text(
                &row.label,
                r(a.x + tx, a.y, tw, ROW_H),
                ROW_PT,
                Face::Regular,
                ink(v[0]),
                shadow,
                Al::Start,
                Al::Center,
                v[1] * alpha,
            );
        }
    }

    /// The pictures: btn_tileGrid's green square behind the focused one (GreenHighlight Opacity 0 -> 1 in Focus), each picture 42 x 42.
    fn draw_tiles(&self, s: &Surface, th: &Theme, alpha: f32) {
        for i in self.shown() {
            let row = &self.rows[i];
            let a = self.row_rect(i);
            if self.drawn_focused(i) {
                let v = self.look(i);
                s.fill(a, bar(th, v[3]), alpha);
            }
            if let Some(pic) = &row.icon {
                let o = if row.enabled { 1.0 } else { 0.25 };
                s.image(pic, TILE_PIC.moved(a.x, a.y), [255, 255, 255, 255], o * alpha);
            }
        }
    }

    /// The gamer card on its band, with the focused picture.
    fn draw_card(&self, s: &Surface, alpha: f32) {
        let band = CARD_BAND.moved(ORIGIN.0, ORIGIN.1);
        s.gradient(band, CARD_BAND_STOPS, -90.0, alpha);
        let card = r(band.x + CARD.0, band.y + CARD.1, CARD.2, CARD.3);
        s.fill(card, rgb(227, 227, 227), alpha);
        s.gradient(r(card.x, card.y, card.w, 24.0), CARD_SILVER, 0.0, alpha);
        s.text(
            &self.gamertag,
            CARD_TAG.moved(card.x, card.y),
            CARD_TAG_PT,
            Face::Regular,
            [255, 255, 255, 235],
            [0; 4],
            Al::Start,
            Al::Start,
            alpha,
        );
        if let Some(pic) = self.rows.get(self.focus).and_then(|row| row.icon.as_ref()) {
            s.image(pic, CARD_PIC.moved(card.x, card.y), [255, 255, 255, 255], alpha);
        }
    }
}

/// GreenHighlight's FillColor track as the theme draws it.
fn bar(th: &Theme, g: f32) -> Rgba {
    if g <= 138.0 {
        at(&[(0.0, [50, 50, 50, 255]), (1.0, th.form_bar)], (g - 50.0) / 88.0)
    } else {
        at(&[(0.0, th.form_bar), (1.0, th.form_bar_press)], (g - 138.0) / 44.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(n: usize) -> Form {
        Form::new(
            "t",
            "T",
            (0..n).map(|i| Row::new(format!("{i}"), format!("{i}"))).collect(),
            "Current Setting",
            0,
        )
    }

    #[test]
    fn the_list_wraps_and_scrolls() {
        let mut f = form(12);
        f.step(false);
        assert_eq!(f.focus, 11);
        assert_eq!(f.target, 3.0 * ROW_H, "only as far as keeps the last row in the window");
        f.tick(1.0 / 60.0);
        assert!(f.scroll > 0.0 && f.scroll < f.target, "the list eases there");
        for _ in 0..60 {
            f.tick(1.0 / 60.0);
        }
        assert_eq!(f.scroll, 3.0 * ROW_H);
        f.step(true);
        assert_eq!((f.focus, f.target), (0, 0.0));
        assert_eq!(f.sounds.last().map(String::as_str), Some("xam/btn_Focus"));
        // going back down from the top, the focus runs to the window's last row before the list moves
        for _ in 0..8 {
            f.step(true);
        }
        assert_eq!((f.focus, f.target), (8, 0.0));
        f.step(true);
        assert_eq!(f.target, ROW_H);
    }

    #[test]
    fn a_row_takes_the_focus_look_on_the_next_frame_and_acts_at_once() {
        let mut f = form(3);
        f.set_focus(2);
        assert_eq!(f.look(0)[lr::I_BAR], 1.0, "until the frame is drawn");
        f.tick(1.0 / 60.0);
        assert_eq!((f.look(0)[lr::I_BAR], f.look(2)[lr::I_BAR]), (0.0, 1.0));
        f.press();
        assert_eq!(f.activated, Some(2));
        assert_eq!(f.sounds.last().map(String::as_str), Some("xam/btn_Select"));
    }

    /// The user, 2026-11-16: "there is still no indication there's something else" (14 themes, 9 rows shown).
    #[test]
    fn a_list_longer_than_its_window_shows_which_way_more_rows_are() {
        let mut f = form(14);
        assert_eq!(f.scroll_marks(), (false, true), "at the top: more below");
        for _ in 0..13 {
            f.step(true);
        }
        assert_eq!(f.scroll_marks(), (true, false), "at the bottom: more above");
        f.set_focus(2);
        assert_eq!(f.scroll_marks(), (true, true), "the window moved up to row 2: rows above and below it");
        assert_eq!(form(9).scroll_marks(), (false, false), "a list that fits has none");
    }

    #[test]
    fn a_screen_arrives_scrolled_to_its_focus() {
        let f = Form::new("t", "T", (0..20).map(|i| Row::new(format!("{i}"), "x")).collect(), "", 15);
        assert_eq!(f.scroll, 7.0 * ROW_H);
        assert_eq!(f.weights.weight(15), 1.0);
    }

    #[test]
    fn the_picture_grid_moves_four_to_a_row_and_wraps() {
        // 13 pictures: rows of four (List_tileGrid Layout=4), the last row holding one
        let mut f = form(13).kind(Kind::Tiles);
        f.side(false);
        assert_eq!(f.focus, 12, "left from the first picture is the last (Wrap=true)");
        f.step(true);
        assert_eq!(f.focus, 0, "down from the last row is the top of the same column");
        f.step(false);
        assert_eq!(f.focus, 12, "up from the top row is the column's last picture");
        f.set_focus(1);
        f.step(false);
        assert_eq!(f.focus, 9, "column 1 ends on the third row");
        f.step(true);
        f.side(true);
        assert_eq!(f.focus, 2);
        f.side(true);
        f.side(true);
        assert_eq!(f.focus, 4, "right from a row's end is the next row's start");
    }

    #[test]
    fn a_picture_plays_btn_tilegrid_s_files_and_a_radio_button_the_list_s() {
        let mut f = form(5).kind(Kind::Tiles);
        f.side(true);
        assert_eq!(f.sounds.last().map(String::as_str), Some("xam/btn_Focus"));
        f.press();
        assert_eq!((f.activated, f.sounds.last().map(String::as_str)), (Some(1), Some("xam/btn_selectG")));
        let mut f = form(2).kind(Kind::Radio);
        f.step(true);
        f.press();
        assert_eq!(f.sounds, ["xam/btn_Focus", "xam/btn_Select"]);
    }

    #[test]
    fn the_grid_shows_four_and_three_quarter_rows_and_scrolls_by_rows() {
        let mut f = form(30).kind(Kind::Tiles);
        assert_eq!(f.shown(), 0..20, "rows 0-4, the fifth part-shown in 314");
        f.set_focus(20);
        assert_eq!(f.target, 6.0 * TILE - TILE_GRID.h, "only as far as shows row 5 whole");
    }
}

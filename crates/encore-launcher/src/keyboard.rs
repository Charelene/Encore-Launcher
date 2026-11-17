//! The on-screen keyboard: the FH2MP Guide's (Trinculo54's, PRs #471/#473/#484), ported from branch `guide-xbox-one` in its Xbox 360 theme.
//! Every line Encore asks a player to type (a gamertag, a recovery code, an invite code) is typed here, with the pad, the mouse, or a
//! physical keyboard.
//!
//! Where each part comes from (all `guide-xbox-one:guide/src/...`):
//! - messages.cpp: the key tables `KEY_ROWS` (letters, symbols, accents), `KeyGrid` (a 116-unit column, ten letter columns, a 116-unit
//!   column; rows 54 high and 5 apart), `Guide::keyboard` (the keys, their spans, badges and sizes), `Guide::press_key` (what each does;
//!   a gamertag takes letters, digits and spaces only), `Guide::handle_keyboard` (the pad: LB / RB the caret, LT symbols, RT accents, L
//!   Caps, X backspace, Y space, Start done, and the d-pad to the nearest key that way by its scoring), `Guide::draw_keyboard` (artboard
//!   6: the pane 96 -> 264 with the prompt and the count, the 52-unit field with its 3 x 30 caret, the keys, the A / B legend),
//!   `Guide::open_keyboard` (15 characters for a gamertag, 120 otherwise; the focus starts on key 1).
//! - guide.h `Guide::Keys`, `Guide::Key`; guide.cpp `Guide::draw` (the page's blade from the 360's 137 to 712 and 60 to 411),
//!   `Guide::page_motion` (a page slides 110 units in over 0.26 s and its title fades in over 0.16 s, eased by
//!   `css_bezier(.1, .9, .2, 1)`), `Guide::draw_header` (the title 16 high at (156, 36), the player's picture 32 square at (410, 24),
//!   the clock 14.7 high in 217 ending at x 693), `Guide::sounds_for` (from the sounds commit b3e32d1: the focus moving plays vk_Focus,
//!   A / X / Y / Start that change the text vk_Select, an A that changes nothing btn_InactiveSelect, a shoulder that does something
//!   btn_selectG, Done btn_selectG).
//! - ui.h: `ux` / `uy` / `uu` and `View` (the 360's units at 1.5, drawn 4.5 higher around (640, 355.5)), `badge` (a pad key's box or,
//!   in the Xbox 360 theme, the 360 legend's disc), `hint_bar`, `panel_fill`, `blade_shadow`, `text_mid` / `text_fit`.
//! - theme.cpp: the Xbox 360 theme's colours (`XBOX360` neutrals, accent 008A00, dark 0A4F0A, ink EBEBEB; the keys stay dark: KEY
//!   2F3034, KEY_LINE 48494E; the legend's discs 91,169,41 / 183,51,51 / 35,105,160 / 227,148,2).
//! - overlay.cpp: a physical keyboard on the keyboard screen: Escape is B, Enter Done, Backspace, Left / Right the caret, and the rest
//!   is typed.
//!
//! Encore's own: the recovery code's letters go in as capitals; refusals and the gamertag check are said where the Guide puts its
//! prompt (cut with an ellipsis so it never overflows, as the Guide's `text_fit`); the mouse focuses and presses keys. On the other
//! Encore themes the surfaces take the theme's list colours.

use crate::art::{Al, Face, R, Rgba, Surface, r, rgb};
use crate::hud::{self, VK_FOCUS, VK_SELECT};
use crate::pad::PadEvent;
use crate::theme::Theme;

/// messages.cpp KEY_ROWS: letters, symbols, accents, four rows of ten each.
const KEY_ROWS: [[&str; 4]; 3] = [
    ["1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm_@."],
    ["!?#$%&*()/", "+-=_[]{}<>", "'\":;,.~^|\\", "€£¥©®°•…@`"],
    ["àáâäãåæçèé", "êëìíîïñòóô", "öõøœùúûüýÿ", "ßðþ¡¿«»çñ."],
];

/// What a key does (messages.cpp KeyAct).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Char(char),
    Left,
    Right,
    Symbols,
    Accents,
    Caps,
    Backspace,
    Space,
    Done,
}

/// guide.h Guide::Key: a cell of the 12 x 5 grid and its span.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub label: String,
    pub badge: &'static str,
    pub icon: Option<char>,
    pub col: i32,
    pub row: i32,
    pub cols: i32,
    pub rows: i32,
    pub act: Act,
    pub lit: bool,
    pub side: bool,
    pub wide: bool,
    pub badge_w: f32,
    pub badge_r: f32,
    pub size: f32,
}

impl Key {
    fn ch(label: String, act: Act, col: i32, row: i32) -> Key {
        Key {
            label,
            badge: "",
            icon: None,
            col,
            row,
            cols: 1,
            rows: 1,
            act,
            lit: false,
            side: false,
            wide: false,
            badge_w: 20.0,
            badge_r: 999.0,
            size: 22.0,
        }
    }
}

/// The Xbox 360 theme's colours the keyboard uses (theme.cpp), or the Encore theme's own list colours.
pub struct Colours {
    accent: Rgba,
    dark: Rgba,
    pane: Rgba,
    line: Rgba,
    muted: Rgba,
    muted3: Rgba,
    key: Rgba,
    key_line: Rgba,
    text: Rgba,
    panel_hi: Rgba,
    panel_lo: Rgba,
    ring: [Rgba; 4],
    discs: bool,
}

pub fn colours(th: &Theme) -> Colours {
    if th.x360 {
        return Colours {
            accent: rgb(0x00, 0x8a, 0x00),
            dark: rgb(0x0a, 0x4f, 0x0a),
            pane: rgb(0xc9, 0xcf, 0xd1),
            line: rgb(0xc2, 0xc4, 0xc8),
            muted: rgb(0x65, 0x6d, 0x72),
            muted3: rgb(0xc9, 0xcc, 0xd2),
            key: rgb(0x2f, 0x30, 0x34),
            key_line: rgb(0x48, 0x49, 0x4e),
            text: rgb(0x33, 0x3a, 0x40),
            panel_hi: rgb(0xe8, 0xeb, 0xec),
            panel_lo: rgb(0xc9, 0xcf, 0xd1),
            ring: [rgb(91, 169, 41), rgb(183, 51, 51), rgb(35, 105, 160), rgb(227, 148, 2)],
            discs: true,
        };
    }
    // the dark Guide themes keep the keys and their rings (ui.h's defaults), the rest from the Encore theme
    let panel = th.form_panel.first().map_or(rgb(0x2a, 0x2b, 0x2e), |p| p.1);
    Colours {
        accent: th.form_bar,
        dark: th.form_bar_press,
        pane: th.form_shader.first().map_or(rgb(0x1e, 0x1f, 0x22), |p| p.1),
        line: th.form_rule,
        muted: th.form_ink_dim,
        muted3: rgb(0xc9, 0xcc, 0xd2),
        key: rgb(0x2f, 0x30, 0x34),
        key_line: rgb(0x48, 0x49, 0x4e),
        text: th.form_ink,
        panel_hi: panel,
        panel_lo: panel,
        ring: [rgb(0x5f, 0xd1, 0x1c), rgb(0xff, 0x4a, 0x4f), rgb(0x3c, 0x8c, 0xff), rgb(0xff, 0xb4, 0x1f)],
        discs: false,
    }
}

/// guide.h Guide::Keys::Purpose, as far as Encore needs it: a gamertag takes letters, digits and spaces, 15 at most; the rest 120.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Gamertag,
    Text,
}

/// The page's motion (guide.cpp page_motion): 0.26 s to slide in, 0.16 s for the title.
const SLIDE_SECONDS: f32 = 0.26;
const TITLE_SECONDS: f32 = 0.16;
const SLIDE: f32 = 110.0;

/// ui.h: the page's left edge and width, its foot, where the legend starts and its centre line.
const PAGE_L: f32 = 206.0;
const PAGE_W: f32 = 862.0;
const PAGE_B: f32 = 621.0;
const HINT_X: f32 = 231.9;
const HINT_Y: f32 = 642.0;

/// guide.cpp css_bezier: CSS cubic-bezier(x1, y1, x2, y2) at t.
pub fn css_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let bx = |u: f32| 3.0 * (1.0 - u) * (1.0 - u) * u * x1 + 3.0 * (1.0 - u) * u * u * x2 + u * u * u;
    let by = |u: f32| 3.0 * (1.0 - u) * (1.0 - u) * u * y1 + 3.0 * (1.0 - u) * u * u * y2 + u * u * u;
    let (mut lo, mut hi, mut u) = (0.0f32, 1.0f32, t);
    for _ in 0..30 {
        u = (lo + hi) * 0.5;
        if bx(u) < t {
            lo = u;
        } else {
            hi = u;
        }
    }
    by(u)
}

/// ui.h ease_guide: the Guide's motion curve.
pub fn ease_guide(t: f32) -> f32 {
    css_bezier(0.1, 0.9, 0.2, 1.0, t)
}

/// ui.h View: canvas units to the dash's (both 1280 x 720; the Guide draws 4.5 higher, zooming around (640, 355.5)).
#[derive(Clone, Copy)]
pub struct View {
    pub zoom: f32,
}

impl View {
    pub fn x(&self, x: f32) -> f32 {
        640.0 + (x - 640.0) * self.zoom
    }
    pub fn y(&self, y: f32) -> f32 {
        355.5 + (y - 360.0) * self.zoom
    }
    pub fn sz(&self, v: f32) -> f32 {
        v * self.zoom
    }
    pub fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> R {
        r(self.x(x0), self.y(y0), self.sz(x1 - x0), self.sz(y1 - y0))
    }
}

/// ui.h ux / uy / uu: the 360's units on the canvas.
pub fn ux(x: f32) -> f32 {
    x * 1.5
}
pub fn uy(y: f32) -> f32 {
    360.0 + (y * 1.5 - 355.5)
}
pub fn uu(n: f32) -> f32 {
    n * 1.5
}

/// A Guide font size (its em in canvas units; assets.cpp sizes fonts so) as a Surface point size (a point is 4/3 of a unit).
pub fn em(n: f32) -> f32 {
    n * 0.75
}

pub struct Keyboard {
    /// The page's title (the header).
    pub title: String,
    /// Where the Guide puts its prompt: what Encore has to say about the line (a refusal, the gamertag check's answer).
    pub prompt: Option<String>,
    text: Vec<char>,
    caret: usize,
    max: usize,
    purpose: Purpose,
    /// Letters go in as capitals (recovery codes).
    upper: bool,
    caps: bool,
    /// 0 letters, 1 symbols, 2 accents
    mode: usize,
    /// An index into `keys()`; 1 when the keyboard opens (guide.h Keys::focus).
    pub focus: usize,
    pub sounds: Vec<String>,
    /// Done was pressed with text in the line; it waits for its owner.
    pub submitted: bool,
    /// The text is out being acted on: no typing until it comes back.
    pub busy: bool,
    edited: bool,
    /// Seconds since the page came in, and from which side (1: pushed, -1: come back to).
    page_t: f32,
    page_dir: f32,
    /// The player's picture in the header.
    pub gamerpic: u32,
    names: Names,
}

/// The keys' and the legend's words (translated by the caller).
#[derive(Clone, Debug)]
pub struct Names {
    pub left: String,
    pub right: String,
    pub symbols: String,
    pub accents: String,
    pub caps: String,
    pub backspace: String,
    pub space: String,
    pub done: String,
    pub select: String,
    pub back: String,
}

impl Names {
    /// The Guide's own words (messages.cpp).
    #[cfg(test)]
    pub fn english() -> Names {
        Names {
            left: "Left".into(),
            right: "Right".into(),
            symbols: "Symbols".into(),
            accents: "Accents".into(),
            caps: "Caps".into(),
            backspace: "Backspace".into(),
            space: "Space".into(),
            done: "Done".into(),
            select: "Select".into(),
            back: "Back".into(),
        }
    }

    pub fn translated(t: &dyn Fn(&str) -> String) -> Names {
        Names {
            left: t("kb-left"),
            right: t("kb-right"),
            symbols: t("kb-symbols"),
            accents: t("kb-accents"),
            caps: t("kb-caps"),
            backspace: t("kb-backspace"),
            space: t("kb-space"),
            done: t("kb-done"),
            select: t("button-select"),
            back: t("button-back"),
        }
    }
}

/// messages.cpp upper(): ß and ÿ have no single capital and stay.
fn upper(c: char) -> char {
    if c == 'ß' || c == 'ÿ' {
        return c;
    }
    let mut u = c.to_uppercase();
    match (u.next(), u.next()) {
        (Some(x), None) => x,
        _ => c,
    }
}

impl Keyboard {
    pub fn new(title: impl Into<String>, purpose: Purpose, upper: bool, names: Names) -> Keyboard {
        Keyboard {
            title: title.into(),
            prompt: None,
            text: Vec::new(),
            caret: 0,
            max: if purpose == Purpose::Gamertag { 15 } else { 120 },
            purpose,
            upper,
            caps: false,
            mode: 0,
            focus: 1,
            sounds: Vec::new(),
            submitted: false,
            busy: false,
            edited: false,
            page_t: 0.0,
            page_dir: 1.0,
            gamerpic: 0,
            names,
        }
    }

    /// The line starts with `t` (Guide::open_keyboard: the caret after it; a longer text raises the limit to its length).
    pub fn with_text(mut self, t: &str) -> Keyboard {
        self.text = t.chars().collect();
        self.caret = self.text.len();
        self.max = self.max.max(self.text.len());
        self
    }

    /// The page slides in again from the left, as a page come back to does (the text came back refused).
    pub fn returned(&mut self) {
        self.page_t = 0.0;
        self.page_dir = -1.0;
    }

    /// The page drawn settled (screenshots).
    pub fn settle(&mut self) {
        self.page_t = SLIDE_SECONDS;
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// The text changed since the last call.
    pub fn take_edited(&mut self) -> bool {
        std::mem::take(&mut self.edited)
    }

    /// messages.cpp Guide::keyboard(): the keys of the current page, in the canvas' order.
    pub fn keys(&self) -> Vec<Key> {
        let n = &self.names;
        let mut keys = Vec::new();
        #[allow(clippy::too_many_arguments)]
        fn side(keys: &mut Vec<Key>, label: &str, badge: &'static str, bw: f32, br: f32, col: i32, row: i32, act: Act, lit: bool) {
            let mut k = Key::ch(label.to_string(), act, col, row);
            k.badge = badge;
            k.badge_w = bw;
            k.badge_r = br;
            k.rows = 2;
            k.lit = lit;
            k.side = true;
            k.size = 20.0;
            keys.push(k);
        }
        side(&mut keys, &n.left, "LB", 34.0, 6.0, 0, 0, Act::Left, false);
        for (rr, row) in KEY_ROWS[self.mode].iter().enumerate() {
            let rr = rr as i32;
            if rr == 2 {
                side(&mut keys, &n.symbols, "LT", 30.0, 6.0, 0, 2, Act::Symbols, self.mode == 1);
            }
            for (c, ch) in row.chars().take(10).enumerate() {
                let ch = if self.caps && self.mode != 1 { upper(ch) } else { ch };
                keys.push(Key::ch(ch.to_string(), Act::Char(ch), c as i32 + 1, rr));
            }
            if rr == 0 {
                side(&mut keys, &n.right, "RB", 34.0, 6.0, 11, 0, Act::Right, false);
            }
            if rr == 2 {
                side(&mut keys, &n.accents, "RT", 30.0, 6.0, 11, 2, Act::Accents, self.mode == 2);
            }
        }
        let mut caps = Key::ch(n.caps.clone(), Act::Caps, 0, 4);
        caps.badge = "L";
        caps.badge_w = 22.0;
        caps.lit = self.caps;
        caps.side = true;
        caps.size = 18.0;
        keys.push(caps);
        let mut back = Key::ch(n.backspace.clone(), Act::Backspace, 1, 4);
        back.badge = "X";
        back.cols = 5;
        back.wide = true;
        keys.push(back);
        let mut space = Key::ch(n.space.clone(), Act::Space, 6, 4);
        space.badge = "Y";
        space.cols = 5;
        space.wide = true;
        keys.push(space);
        let mut done = Key::ch(n.done.clone(), Act::Done, 11, 4);
        done.icon = Some('\u{e1c4}'); // ui.h I_PLAY_CIRCLE
        done.side = true;
        done.size = 18.0;
        keys.push(done);
        keys
    }

    /// Typed or pasted text, as press_key's insert (a gamertag takes letters, digits and spaces only), up to the limit.
    pub fn type_text(&mut self, s: &str) {
        if self.busy {
            return;
        }
        for c in s.chars().filter(|c| !c.is_control()) {
            self.insert(c);
        }
    }

    fn insert(&mut self, c: char) {
        if self.text.len() >= self.max {
            return;
        }
        if self.purpose == Purpose::Gamertag && !(c == ' ' || c.is_ascii_alphanumeric()) {
            return;
        }
        let c = if self.upper { upper(c) } else { c };
        self.text.insert(self.caret, c);
        self.caret += 1;
        self.edited = true;
    }

    pub fn backspace(&mut self) {
        if !self.busy {
            self.act(Act::Backspace);
        }
    }

    /// Done: the text goes to its owner when there is any; a new attempt clears what was said about the last.
    pub fn submit(&mut self) {
        if self.busy || self.text.iter().all(|c| c.is_whitespace()) {
            return;
        }
        self.prompt = None;
        self.busy = true;
        self.submitted = true;
    }

    /// The text came back refused: say why where the prompt is, and let the player type again.
    pub fn refused(&mut self, why: impl Into<String>) {
        self.busy = false;
        self.prompt = Some(why.into());
    }

    /// messages.cpp press_key.
    fn act(&mut self, a: Act) {
        match a {
            Act::Char(c) => self.insert(c),
            Act::Left => self.caret = self.caret.saturating_sub(1),
            Act::Right => self.caret = (self.caret + 1).min(self.text.len()),
            Act::Symbols => self.mode = if self.mode == 1 { 0 } else { 1 },
            Act::Accents => self.mode = if self.mode == 2 { 0 } else { 2 },
            Act::Caps => self.caps = !self.caps,
            Act::Backspace => {
                if self.caret > 0 {
                    self.caret -= 1;
                    self.text.remove(self.caret);
                    self.edited = true;
                }
            }
            Act::Space => self.insert(' '),
            Act::Done => self.submit(),
        }
    }

    /// What an event can change (guide.cpp snap(): the text, the caret, Caps, the set; Done leaving the page is `submitted`).
    fn state(&self) -> (Vec<char>, usize, bool, usize, bool) {
        (self.text.clone(), self.caret, self.caps, self.mode, self.submitted)
    }

    /// A button, and the sound guide.cpp sounds_for gives what it did. B is the caller's.
    pub fn pad(&mut self, e: PadEvent) {
        let was = self.state();
        let focus = self.focus;
        let keys = self.keys();
        let shortcut = |kb: &mut Keyboard, a: Act| {
            if !kb.busy {
                kb.act(a);
            }
        };
        match e {
            PadEvent::A => {
                if let Some(k) = keys.get(self.focus) {
                    shortcut(self, k.act);
                }
            }
            PadEvent::X => shortcut(self, Act::Backspace),
            PadEvent::Y => shortcut(self, Act::Space),
            PadEvent::Lb => shortcut(self, Act::Left),
            PadEvent::Rb => shortcut(self, Act::Right),
            PadEvent::Lt => shortcut(self, Act::Symbols),
            PadEvent::Rt => shortcut(self, Act::Accents),
            PadEvent::Ls => shortcut(self, Act::Caps),
            PadEvent::Start => shortcut(self, Act::Done),
            PadEvent::Up | PadEvent::Down | PadEvent::Left | PadEvent::Right => self.step(&keys, e),
            _ => {}
        }
        let now = self.state();
        let changed = now != was;
        match e {
            // Done leaves the page: btn_selectG; a key that changed the line: vk_Select; an A that did nothing: btn_InactiveSelect
            PadEvent::A | PadEvent::X | PadEvent::Y | PadEvent::Start => {
                if self.submitted && !was.4 {
                    self.sounds.push(hud::SELECT.into());
                } else if changed {
                    self.sounds.push(VK_SELECT.into());
                } else if e == PadEvent::A {
                    self.sounds.push(hud::INACTIVE_SELECT.into());
                }
            }
            _ if changed => self.sounds.push(hud::SELECT.into()),
            _ if self.focus != focus => self.sounds.push(VK_FOCUS.into()),
            _ => {}
        }
    }

    /// messages.cpp handle_keyboard, the d-pad: to the nearest key that way. Of the keys past this one that way, the smallest of
    /// gap * 10 + across * 40 + how far apart across (`across`: the distance across when the two do not overlap, else 0).
    fn step(&mut self, keys: &[Key], e: PadEvent) {
        let Some(c) = keys.get(self.focus) else {
            self.focus = 1;
            return;
        };
        let horiz = matches!(e, PadEvent::Left | PadEvent::Right);
        let sign = if matches!(e, PadEvent::Right | PadEvent::Down) { 1.0 } else { -1.0 };
        let mid = |k: &Key| (k.col as f32 + k.cols as f32 * 0.5, k.row as f32 + k.rows as f32 * 0.5);
        let (cx, cy) = mid(c);
        let mut best = None;
        let mut best_score = f32::MAX;
        for (i, k) in keys.iter().enumerate() {
            if i == self.focus {
                continue;
            }
            let (kx, ky) = mid(k);
            let along = if horiz { (kx - cx) * sign } else { (ky - cy) * sign };
            if along <= 0.01 {
                continue;
            }
            let (c0, c1, k0, k1) = if horiz {
                (c.col, c.col + c.cols, k.col, k.col + k.cols)
            } else {
                (c.row, c.row + c.rows, k.row, k.row + k.rows)
            };
            let gap = (if sign > 0.0 { k0 - c1 } else { c0 - k1 }) as f32;
            if gap < -0.01 {
                continue;
            }
            let (lo, hi) = if horiz {
                (c.row.max(k.row), (c.row + c.rows).min(k.row + k.rows))
            } else {
                (c.col.max(k.col), (c.col + c.cols).min(k.col + k.cols))
            };
            let off = if horiz { (ky - cy).abs() } else { (kx - cx).abs() };
            let across = if hi > lo { 0.0 } else { off };
            let score = gap * 10.0 + across * 40.0 + off;
            if score < best_score {
                best_score = score;
                best = Some(i);
            }
        }
        if let Some(b) = best {
            self.focus = b;
        }
    }

    /// Enter on a physical keyboard (overlay.cpp: '\r', Done), silent as the Guide's typed keys are.
    pub fn enter(&mut self) {
        self.submit();
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let moving = self.page_t < SLIDE_SECONDS;
        self.page_t = (self.page_t + dt).min(SLIDE_SECONDS);
        moving
    }

    /// A key's cell (messages.cpp KeyGrid and draw_keyboard), in canvas units, the page slid by `slide`: (x, y, w, h).
    fn key_box(k: &Key, slide: f32) -> (f32, f32, f32, f32) {
        let x0 = PAGE_L + slide + 26.0;
        let letter = (PAGE_W - 52.0 - 2.0 * 116.0 - 11.0 * 5.0) / 10.0;
        let at = |col: i32| -> (f32, f32) {
            match col {
                0 => (x0, 116.0),
                11 => (x0 + 116.0 + 5.0 + 10.0 * (letter + 5.0), 116.0),
                c => (x0 + 116.0 + 5.0 + (c - 1) as f32 * (letter + 5.0), letter),
            }
        };
        let (a, b) = (at(k.col), at(k.col + k.cols - 1));
        let ky = 264.0 + 20.0 + k.row as f32 * 59.0;
        let kh = k.rows as f32 * 54.0 + (k.rows - 1) as f32 * 5.0;
        (a.0, ky, b.0 + b.1 - a.0, kh)
    }

    /// The key under (x, y) in dash units.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let v = View { zoom: 1.0 };
        let slide = self.motion().0;
        self.keys().iter().position(|k| {
            let (kx, ky, kw, kh) = Keyboard::key_box(k, slide);
            v.rect(kx, ky, kx + kw, ky + kh).contains(x, y)
        })
    }

    /// The pointer moved onto key `i`: it takes the focus, with the focus sound.
    pub fn hover(&mut self, i: usize) {
        if i != self.focus && i < self.keys().len() {
            self.focus = i;
            self.sounds.push(VK_FOCUS.into());
        }
    }

    pub fn click(&mut self, i: usize) {
        if i == self.focus {
            self.pad(PadEvent::A);
        }
    }

    /// guide.cpp page_motion: (the page's slide, its opacity factor, the title's).
    fn motion(&self) -> (f32, f32, f32) {
        let pe = ease_guide(self.page_t / SLIDE_SECONDS);
        ((1.0 - pe) * SLIDE * self.page_dir, pe, ease_guide(self.page_t / TITLE_SECONDS))
    }

    /// The page: its blade and header, the pane, the field, the keys and the legend, at opacity `op` and the Guide's open `zoom`.
    pub fn draw(&self, s: &Surface, th: &Theme, op: f32, zoom: f32) {
        if op <= 0.0 {
            return;
        }
        let c = colours(th);
        let v = View { zoom };
        let (slide, pe, title_op) = self.motion();
        let pop = op * pe;
        // guide.cpp draw: the page's blade, the 360's full frame (137 to 712, 60 to 411), its shadow and the panel's gradient
        let blade = v.rect(ux(137.0) + slide, uy(60.0), ux(712.0) + slide, uy(411.0));
        blade_shadow(s, blade, v.sz(uu(1.0)), pop);
        let span = (blade.y, blade.y + blade.h);
        panel_fill(s, &c, blade, span, pop);
        draw_header(s, &v, &self.title, self.gamerpic, op, title_op);
        let (x, w) = (PAGE_L + slide, PAGE_W);
        // the pane: the prompt and the count, 22 high, 26 in, on the line 132
        s.fill(v.rect(x, 96.0, x + w, 264.0), c.pane, pop);
        let count = format!("{} / {}", self.text.len(), self.max);
        let cw = s.measure(&count, em(v.sz(22.0)), Face::Regular) / v.zoom;
        line(s, &v, &count, x + w - 26.0, 132.0, 22.0, c.muted, Al::End, f32::MAX, pop);
        if let Some(p) = &self.prompt {
            line(s, &v, p, x + 26.0, 132.0, 22.0, c.muted, Al::Start, w - 52.0 - cw - 26.0, pop);
        }
        // the field: 52 high at the pane's foot in LINE, the text 16 in, the caret a 3 x 30 accent bar; a long text keeps the caret in view
        let (fy, fx, fw) = (264.0 - 22.0 - 52.0, x + 26.0, w - 52.0);
        s.fill(v.rect(fx, fy, fx + fw, fy + 52.0), c.line, pop);
        let before: String = self.text[..self.caret].iter().collect();
        let after: String = self.text[self.caret..].iter().collect();
        let bw = s.measure(&before, em(v.sz(22.0)), Face::Regular) / v.zoom;
        let room = fw - 32.0 - 3.0;
        let shift = if bw > room { bw - room } else { 0.0 };
        let clip = s.clipped(v.rect(fx + 16.0, fy, fx + fw - 16.0, fy + 52.0));
        let tx = fx + 16.0 - shift;
        line(&clip, &v, &before, tx, fy + 26.0, 22.0, c.text, Al::Start, f32::MAX, pop);
        clip.fill(v.rect(tx + bw, fy + 11.0, tx + bw + 3.0, fy + 41.0), c.accent, pop);
        line(&clip, &v, &after, tx + bw + 3.0, fy + 26.0, 22.0, c.text, Al::Start, f32::MAX, pop);
        // the keys, on the panel from the pane's foot to the page's
        panel_fill(s, &c, v.rect(x, 264.0, x + w, PAGE_B), span, pop);
        for (i, k) in self.keys().iter().enumerate() {
            draw_key(s, &v, &c, k, i == self.focus, slide, pop);
        }
        hint_bar(s, &v, &c, &[('A', self.names.select.as_str()), ('B', self.names.back.as_str())], op);
    }
}

/// messages.cpp draw_keyboard, one key: ACCENT focused, DARK lit (Caps on, the set showing), KEY otherwise, a 1-unit edge (ACCENT or
/// KEY_LINE); a side key's badge or icon over its word, a wide key's badge then its word, a character centred, all in white.
#[allow(clippy::too_many_arguments)]
fn draw_key(s: &Surface, v: &View, c: &Colours, k: &Key, on: bool, slide: f32, pop: f32) {
    let (kx, ky, kw, kh) = Keyboard::key_box(k, slide);
    let fill = if on {
        c.accent
    } else if k.lit {
        c.dark
    } else {
        c.key
    };
    let a = v.rect(kx, ky, kx + kw, ky + kh);
    s.fill(a, fill, pop);
    let edge = if on || k.lit { c.accent } else { c.key_line };
    stroke(
        s,
        r(a.x + v.sz(0.5), a.y + v.sz(0.5), a.w - v.sz(1.0), a.h - v.sz(1.0)),
        v.sz(1.0),
        0.0,
        edge,
        pop,
    );
    let white = rgb(255, 255, 255);
    let (cx, cy) = (kx + kw / 2.0, ky + kh / 2.0);
    if k.side {
        // a column: the badge or the icon over the word, 6 apart, centred
        let top_h = if k.icon.is_some() { 28.0 } else { 22.0 };
        let total = top_h + 6.0 + k.size * 1.2;
        let ty = cy - total / 2.0;
        if let Some(ic) = k.icon {
            let box_ = v.rect(cx - 30.0, ty, cx + 30.0, ty + 28.0);
            s.text(
                &ic.to_string(),
                box_,
                em(v.sz(28.0)),
                Face::Icons,
                white,
                [0; 4],
                Al::Center,
                Al::Center,
                pop,
            );
        } else {
            badge(
                s,
                v,
                c,
                k.badge,
                c.muted3,
                cx - k.badge_w / 2.0,
                ty + 11.0,
                1.0,
                pop,
                k.badge_w,
                k.badge_r,
            );
        }
        line(
            s,
            v,
            &k.label,
            cx,
            ty + top_h + 6.0 + k.size * 0.6,
            k.size,
            white,
            Al::Center,
            f32::MAX,
            pop,
        );
    } else if k.wide {
        // Backspace, Space: the badge then the word, from the left, 10 in and 10 apart
        let ring = if k.badge == "X" { c.ring[2] } else { c.ring[3] };
        let used = badge(s, v, c, k.badge, ring, kx + 10.0, cy, 1.0, pop, 0.0, -1.0);
        line(s, v, &k.label, kx + 10.0 + used + 10.0, cy, 22.0, white, Al::Start, f32::MAX, pop);
    } else {
        line(s, v, &k.label, cx, cy, 22.0, white, Al::Center, f32::MAX, pop);
    }
}

/// One line of text `size` high (the Guide's em, canvas units) centred on the line `cy`, from `x` (Start), around it (Center) or ending
/// at it (End), cut with "..." to `max_w` (ui.h text_mid / text_fit).
#[allow(clippy::too_many_arguments)]
fn line(s: &Surface, v: &View, text: &str, x: f32, cy: f32, size: f32, c: Rgba, h: Al, max_w: f32, op: f32) {
    if text.is_empty() || op <= 0.0 {
        return;
    }
    let pt = em(v.sz(size));
    let mut t = text.to_string();
    let room = v.sz(max_w);
    if s.measure(&t, pt, Face::Regular) > room {
        while !t.is_empty() && s.measure(&format!("{t}..."), pt, Face::Regular) > room {
            t.pop();
        }
        t.push_str("...");
    }
    let (px, py) = (v.x(x), v.y(cy));
    let a = match h {
        Al::Start => r(px, py - 50.0, 4000.0, 100.0),
        Al::Center => r(px - 2000.0, py - 50.0, 4000.0, 100.0),
        Al::End => r(px - 4000.0, py - 50.0, 4000.0, 100.0),
    };
    s.text(&t, a, pt, Face::Regular, c, [0; 4], h, Al::Center, op);
}

/// A rectangle's outline `w` thick with corners rounded by `round` (dash units).
fn stroke(s: &Surface, a: R, w: f32, round: f32, c: Rgba, op: f32) {
    s.p.rect_stroke(
        s.rect(a),
        round * s.s,
        eframe::egui::Stroke::new(w * s.s, crate::art::colour(c, op)),
        eframe::egui::StrokeKind::Middle,
    );
}

/// ui.h badge: a pad key's mark centred on the line `cy` from `x`: a circle 20 across (A, B, X, Y) or a rounded box `w` x 22 (LB, RB,
/// LT, RT, L) in black with a 2-unit ring inside its edge and its letters in the ring's colour, bold; in the Xbox 360 theme a circle is
/// the 360 legend's disc (18 units, the disc 16.4 across in the button's colour, the letter 10.7 high in 245 over a faint black copy two
/// thirds of a unit down and right). `k`: the badge's scale. -> its width.
#[allow(clippy::too_many_arguments)]
fn badge(s: &Surface, v: &View, c: &Colours, key: &str, ring: Rgba, x: f32, cy: f32, k: f32, op: f32, w: f32, rr: f32) -> f32 {
    let wide = key.chars().count() > 1;
    let kw = (if w > 0.0 {
        w
    } else if wide {
        34.0
    } else {
        20.0
    }) * k;
    let kh = (if wide || w > 0.0 { 22.0 } else { 20.0 }) * k;
    let round = (if rr >= 0.0 {
        rr.min(11.0)
    } else if wide {
        6.0
    } else {
        10.0
    }) * k;
    if !wide && w <= 0.0 && c.discs {
        let u = kw / 18.0;
        let size = 10.667 * u;
        let (dx, dy) = (v.x(x + kw / 2.0), v.y(cy));
        s.p.circle_filled(s.pos(dx, dy), v.sz(8.2 * u) * s.s, crate::art::colour(ring, op));
        let box_ = r(dx - 20.0, dy - 20.0, 40.0, 40.0);
        let off = v.sz(0.667 * u);
        s.text(
            key,
            box_.moved(off, off),
            em(v.sz(size)),
            Face::Regular,
            [0, 0, 0, 30],
            [0; 4],
            Al::Center,
            Al::Center,
            op,
        );
        s.text(
            key,
            box_,
            em(v.sz(size)),
            Face::Regular,
            rgb(245, 245, 245),
            [0; 4],
            Al::Center,
            Al::Center,
            op,
        );
        return kw;
    }
    let a = v.rect(x, cy - kh / 2.0, x + kw, cy + kh / 2.0);
    s.p.rect_filled(s.rect(a), v.sz(round) * s.s, crate::art::colour(rgb(0, 0, 0), op));
    let inner = r(a.x + v.sz(k), a.y + v.sz(k), a.w - v.sz(2.0 * k), a.h - v.sz(2.0 * k));
    stroke(s, inner, v.sz(2.0 * k), v.sz((round - k).max(0.0)), ring, op);
    let size = (if wide || w > 0.0 { 11.0 } else { 12.0 }) * k;
    s.text(key, a, em(v.sz(size)), Face::Bold, ring, [0; 4], Al::Center, Al::Center, op);
    kw
}

/// ui.h hint_bar: the legend from (HINT_X, HINT_Y): each disc 18 (360 units) with its word 6.4 after it, 13.3 high in 235, the next 87.6
/// after (a long word pushes the rest along).
fn hint_bar(s: &Surface, v: &View, c: &Colours, hints: &[(char, &str)], op: f32) {
    let size = uu(13.333);
    let mut x = HINT_X;
    for (key, label) in hints {
        let ring = match key {
            'A' => c.ring[0],
            'B' => c.ring[1],
            'X' => c.ring[2],
            _ => c.ring[3],
        };
        let k = key.to_string();
        let kw = if c.discs {
            badge(s, v, c, &k, ring, x, HINT_Y, uu(18.0) / 20.0, op, 0.0, -1.0)
        } else {
            badge(s, v, c, &k, ring, x + uu(0.8), HINT_Y, uu(16.4) / 20.0, op, 0.0, -1.0);
            uu(18.0)
        };
        let lw = s.measure(label, em(v.sz(size)), Face::Regular) / v.zoom;
        line(s, v, label, x + kw + uu(6.4), HINT_Y, size, rgb(235, 235, 235), Al::Start, f32::MAX, op);
        x += uu(87.6).max(kw + uu(6.4) + lw + uu(12.0));
    }
}

/// guide.cpp draw_header: the title 16 high (360 units) from (156, 36), white at 235, up to the picture; the player's picture 32 square
/// at (410, 24); the clock 14.7 high in 217, ending at x 693 on the line 48.
fn draw_header(s: &Surface, v: &View, title: &str, gamerpic: u32, op: f32, title_op: f32) {
    line(
        s,
        v,
        title,
        ux(156.0),
        uy(36.0 + 10.5),
        uu(16.0),
        [255, 255, 255, 235],
        Al::Start,
        uu(410.0 - 8.0 - 156.0),
        op * title_op,
    );
    let pic = v.rect(ux(410.0), uy(24.0), ux(442.0), uy(56.0));
    s.image(&crate::screens::gamerpic(gamerpic), pic, rgb(255, 255, 255), op);
    let clock = chrono::Local::now().format("%-I:%M  %p").to_string();
    line(s, v, &clock, ux(693.0), uy(48.0), uu(14.667), rgb(217, 217, 217), Al::End, f32::MAX, op);
}

/// ui.h panel_fill: the panel's gradient from PANEL_HI at the blade's top to PANEL_LO at its foot; `a` a part of it.
fn panel_fill(s: &Surface, c: &Colours, a: R, span: (f32, f32), op: f32) {
    let at = |y: f32| crate::art::at(&[(0.0, c.panel_hi), (1.0, c.panel_lo)], (y - span.0) / (span.1 - span.0).max(1.0));
    s.gradient(a, &[(0.0, at(a.y)), (1.0, at(a.y + a.h))], -90.0, op);
}

/// ui.h blade_shadow: the blade's rectangle in black, 4 units (360 units, `u` each) lower, soft over about 6 units each way: 56 of 255
/// at its strongest, along a side by SA over the offsets SX and under the foot by FA over FY; only what shows around the blade.
fn blade_shadow(s: &Surface, b: R, u: f32, op: f32) {
    const SX: [f32; 7] = [-5.5, -3.5, -1.5, 0.0, 2.5, 4.5, 6.5];
    const SA: [f32; 7] = [0.0, 0.14, 0.36, 0.525, 0.79, 0.93, 1.0];
    const FY: [f32; 8] = [0.5, 1.5, 2.5, 3.5, 4.5, 6.5, 8.5, 9.5];
    const FA: [f32; 8] = [1.0, 0.91, 0.79, 0.64, 0.48, 0.23, 0.07, 0.0];
    let (x0, y0, x1, y1) = (b.x, b.y, b.x + b.w, b.y + b.h);
    let (mut xs, mut ax, mut ys, mut ay) = ([0.0f32; 14], [0.0f32; 14], [0.0f32; 16], [0.0f32; 16]);
    for i in 0..7 {
        xs[i] = x0 + SX[i] * u;
        ax[i] = SA[i];
        xs[13 - i] = x1 - SX[i] * u;
        ax[13 - i] = SA[i];
        ys[i] = y0 + (SX[i] + 4.0) * u;
        ay[i] = SA[i];
    }
    ys[7] = y1;
    ay[7] = 1.0;
    for i in 0..8 {
        ys[8 + i] = y1 + FY[i] * u;
        ay[8 + i] = FA[i];
    }
    if ys[6] >= ys[7] || xs[6] >= xs[7] {
        return;
    }
    let col = |i: usize, j: usize| crate::art::colour([0, 0, 0, (56.0 * ax[i] * ay[j] * op + 0.5) as u8], 1.0);
    let mut m = eframe::egui::Mesh::default();
    for j in 0..15 {
        for i in 0..13 {
            if (3..=9).contains(&i) && j <= 6 {
                continue; // under the blade
            }
            let base = m.vertices.len() as u32;
            m.colored_vertex(s.pos(xs[i], ys[j]), col(i, j));
            m.colored_vertex(s.pos(xs[i + 1], ys[j]), col(i + 1, j));
            m.colored_vertex(s.pos(xs[i + 1], ys[j + 1]), col(i + 1, j + 1));
            m.colored_vertex(s.pos(xs[i], ys[j + 1]), col(i, j + 1));
            m.add_triangle(base, base + 1, base + 2);
            m.add_triangle(base, base + 2, base + 3);
        }
    }
    s.p.add(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kb() -> Keyboard {
        Keyboard::new("Gamertag", Purpose::Gamertag, false, Names::english())
    }

    fn find(k: &Keyboard, label: &str) -> usize {
        k.keys().iter().position(|q| q.label == label).unwrap()
    }

    /// messages.cpp Guide::keyboard: Left, the ten digits, Right, q-p, Symbols, a-l and '-', Accents, z-m '_' '@' '.', Caps, Backspace,
    /// Space, Done: 48 keys on a 12 x 5 grid; the focus starts on key 1 (the '1').
    #[test]
    fn the_keys_are_the_guides_in_its_order() {
        let k = kb();
        let keys = k.keys();
        assert_eq!(keys.len(), 48);
        let labels: Vec<&str> = keys.iter().map(|q| q.label.as_str()).collect();
        assert_eq!(&labels[..12], ["Left", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "Right"]);
        assert_eq!(labels[22], "Symbols");
        assert_eq!(labels[33], "Accents");
        assert_eq!(&labels[44..], ["Caps", "Backspace", "Space", "Done"]);
        assert_eq!(keys[k.focus].label, "1");
        let bs = &keys[45];
        assert_eq!((bs.col, bs.row, bs.cols, bs.wide), (1, 4, 5, true));
        assert_eq!((keys[0].rows, keys[0].badge), (2, "LB"));
    }

    /// The grid: x0 = 206 + 26, the side columns 116 wide, letters (862 - 52 - 232 - 55) / 10 wide, 5 apart; rows 54 high, 59 apart
    /// from 284.
    #[test]
    fn the_grid_is_the_guides_artboard_6() {
        let k = kb();
        let keys = k.keys();
        let letter = (862.0 - 52.0 - 232.0 - 55.0) / 10.0;
        assert_eq!(
            Keyboard::key_box(&keys[0], 0.0),
            (232.0, 284.0, 116.0, 113.0),
            "Left spans two rows: 54 + 5 + 54"
        );
        let one = Keyboard::key_box(&keys[1], 0.0);
        assert_eq!((one.0, one.1, one.3), (232.0 + 121.0, 284.0, 54.0));
        assert!((one.2 - letter).abs() < 1e-4);
        let done = Keyboard::key_box(&keys[47], 0.0);
        assert!((done.0 - (232.0 + 121.0 + 10.0 * (letter + 5.0))).abs() < 1e-3 && done.1 == 284.0 + 4.0 * 59.0);
    }

    /// handle_keyboard's d-pad: from '0' right to Right (it spans rows 0-1), from Right down to Accents, from 'q' left to Left, from
    /// the bottom row of letters down to Backspace or Space by column, from Space right to Done.
    #[test]
    fn the_d_pad_goes_to_the_nearest_key_that_way() {
        let mut k = kb();
        let go = |k: &mut Keyboard, e| {
            k.pad(e);
            k.keys()[k.focus].label.clone()
        };
        k.focus = find(&k, "0");
        assert_eq!(go(&mut k, PadEvent::Right), "Right");
        assert_eq!(go(&mut k, PadEvent::Down), "Accents");
        k.focus = find(&k, "q");
        assert_eq!(go(&mut k, PadEvent::Left), "Left");
        k.focus = find(&k, "x");
        assert_eq!(go(&mut k, PadEvent::Down), "Backspace");
        k.focus = find(&k, "n");
        assert_eq!(go(&mut k, PadEvent::Down), "Space");
        assert_eq!(go(&mut k, PadEvent::Right), "Done");
        assert_eq!(go(&mut k, PadEvent::Up), "Accents");
        k.focus = find(&k, "Caps");
        assert_eq!(go(&mut k, PadEvent::Up), "Symbols");
    }

    #[test]
    fn the_pad_shortcuts_are_the_guides() {
        let mut k = Keyboard::new("Code", Purpose::Text, false, Names::english());
        k.focus = find(&k, "q");
        k.pad(PadEvent::A);
        k.pad(PadEvent::Y);
        k.focus = find(&k, "w");
        k.pad(PadEvent::A);
        assert_eq!(k.text(), "q w");
        k.pad(PadEvent::Lb);
        k.pad(PadEvent::X);
        assert_eq!(k.text(), "qw", "the space before the caret goes");
        k.pad(PadEvent::Ls);
        assert_eq!(k.keys()[find(&k, "Q")].label, "Q", "Caps: capitals on the letters");
        k.pad(PadEvent::Lt);
        assert_eq!(k.keys()[1].label, "!", "LT: the symbols, which Caps leaves alone");
        k.pad(PadEvent::Lt);
        k.pad(PadEvent::Rt);
        assert_eq!(k.keys()[1].label, "À", "RT: the accents, in capitals with Caps on");
        k.pad(PadEvent::Start);
        assert!(k.submitted);
    }

    /// guide.cpp sounds_for on the keyboard: a key that types vk_Select, the focus moving vk_Focus, an A that changes nothing
    /// btn_InactiveSelect, a shoulder that does something btn_selectG and one that does nothing nothing, Done btn_selectG.
    #[test]
    fn the_keyboard_sounds_as_the_guides_does() {
        let mut k = kb();
        k.pad(PadEvent::A);
        assert_eq!(k.sounds, [VK_SELECT]);
        k.sounds.clear();
        k.pad(PadEvent::Right);
        assert_eq!(k.sounds, [VK_FOCUS]);
        k.sounds.clear();
        k.pad(PadEvent::Lb);
        assert_eq!(k.sounds, [hud::SELECT]);
        k.sounds.clear();
        k.pad(PadEvent::Lb);
        assert!(k.sounds.is_empty(), "the caret is at the start already");
        k.focus = find(&k, "@");
        k.pad(PadEvent::A);
        assert_eq!(k.sounds, [hud::INACTIVE_SELECT], "a gamertag takes no @");
        k.sounds.clear();
        k.pad(PadEvent::Start);
        assert_eq!(k.sounds, [hud::SELECT]);
    }

    #[test]
    fn a_gamertag_takes_letters_digits_and_spaces_up_to_fifteen() {
        let mut k = kb();
        k.type_text("Major_Nelson!! the second");
        assert_eq!(k.text(), "MajorNelson the");
        let mut c = Keyboard::new("Recovery Code", Purpose::Text, true, Names::english());
        c.type_text("fh2r1-abcde");
        assert_eq!(c.text(), "FH2R1-ABCDE");
        assert_eq!(
            Keyboard::new("x", Purpose::Text, false, Names::english()).with_text(&"a".repeat(130)).max,
            130
        );
    }

    #[test]
    fn done_sends_only_a_line_with_text_and_a_new_attempt_clears_the_old_error() {
        let mut k = kb();
        k.pad(PadEvent::Start);
        assert!(!k.submitted, "nothing typed");
        k.type_text("Major Nelson");
        k.refused("That gamertag is taken.");
        k.enter();
        assert!(k.submitted && k.busy);
        assert_eq!(k.prompt, None);
        k.type_text("x");
        k.backspace();
        assert_eq!(k.text(), "Major Nelson", "no typing while the text is out");
    }

    #[test]
    fn a_key_hit_is_the_key_drawn_there() {
        let mut k = kb();
        k.settle();
        // the '1' key: x 353, y 284, 54 high; the Guide draws 4.5 higher
        assert_eq!(k.hit(360.0, 284.0 - 4.5 + 10.0), Some(1));
        assert_eq!(k.hit(240.0, 300.0), Some(0), "Left");
        assert_eq!(k.hit(10.0, 10.0), None);
    }

    #[test]
    fn the_guides_curve_eases_out() {
        assert_eq!(ease_guide(0.0), 0.0);
        assert_eq!(ease_guide(1.0), 1.0);
        assert!(ease_guide(0.5) > 0.9, "cubic-bezier(.1,.9,.2,1) is nearly there half way");
    }
}

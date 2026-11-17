//! The 360's on-screen keyboard (vk.xex): every line Encore asks a player to type (a gamertag, a recovery code, an invite code) is typed
//! here, with the pad, the mouse, or straight from a physical keyboard into the same field.
//!
//! From the files (`xurdump xur` of `vk\vk.xex.vk\KeyboardMain.xur` and `KeyboardBase.xur`, visuals from the HUD skin):
//! - KeyboardMain: an 852 x 480 HUDScene (OpenType 2: the Full blade), the title (`Text_Header`, Label_Head) at (156,36), the keyboard
//!   (`KeyboardPlaceholder`) at (138,61) 574 x 350; legend A Select, B Back, X Backspace, Y Space.
//! - KeyboardBase: the grey band `ShaderFigure` 574 x 148 ((151,157,161) down to (105,110,115)), the prompt `XuiText1` 533 x 90 at (21,14)
//!   (Label_Body_small_white: 11 pt (235,235,235), wrapping), the line `XuiEdit1` 473 x 28 at (21,110) (scr_Edit), and `KeysGroup` at
//!   (18,68): a 10 x 5 grid of 32 x 25 keys at (100 + 34 c, 92 + 27 r), the side keys 92 x 52 (Left (3,92) LB, Prev (3,146) LT, Caps
//!   (3,200), Right (443,92) RB, Next (443,146) RT, OK (443,200) Done.png) and Backspace / Space 134 x 25 at (100,227) / (236,227).
//!   Default focus Key.0_0; every key's NavLeft / NavRight / NavUp / NavDown is in `nav` below, as the file links them. Where a link
//!   names the Japanese-only keys JComma / JPeriod (hidden in English), the focus goes on through them in the same direction to the key
//!   they link to: my reading of how XUI passes over a hidden control.
//! - Keys (HUD skin): `btn_KbrdChar` (edge.png nine-grid tinted (150,155,160); GreenHighlight 30 x 23 at (1,1); text 10 pt (51,58,64)
//!   with a (235,235,235) shadow, (235,235,235) focused; disabled at 0.4), `btn_topImageJ` (its picture 38 wide at (26,3) tinted
//!   (51,58,64), white focused; its label 10 pt at y 23), `btn_LeftImageJ` / `btn_RightImageJ` (sharedres://X-Button.png /
//!   Y-Button.png 18 x 18 at (4.4,3.9) with its letter, the label at (27,1)). Their Focus keys are all `none`: the focused look is there at
//!   once. Press 16 -> 21: the bar blends (0,138,0) -> (28,182,28) and the text loses its shadow; that the key then shows its focused look
//!   again is my reading. Sounds: Focus vk_Focus.xma, Press vk_Select.xma, FocusDisable btn_InactiveFocus.xma, PressDisable
//!   btn_InactiveSelect.xma.
//! - `scr_Edit`: a solid (235,235,235) box (no FillType: XUI's solid default), text 11.5 pt (15,15,15) at 235 at (6,4), 425 wide;
//!   `XuiCaret`: a 3 x 24 bar of (0,138,0) at 0.65, shown 30 frames and hidden 30. Where the caret sits (after the character before it)
//!   and that the line scrolls to keep it in view are my reconstruction of XuiEdit's code.
//!
//! Reconstruction (not in any scene): the characters. vk.xex.image holds 50-character tables in the grid's order; the alphabet is the
//! one at 0x2018 (digits, a-z, three blank keys, `-=;',./[]\) and the symbols the one at 0x1b10 (its 0x80 drawn as the euro sign).
//! That these two are the English ones, that blank cells are disabled keys, that Caps changes letters only, and that LT / RT step
//! through these two sets (the English accents set is not identified) are my reconstruction. The side keys' English labels: "Cursor",
//! "Done", "Space", "Backspace" are the scene's own; "Caps", "Symbols" and "Alphabet" are the names of vk.xex's IDS_CAPS, IDS_SYMBOLS and
//! IDS_ALPHABET, whose English text is not readable in the dump. The shoulder buttons, triggers, stick click and Start acting directly
//! is read from the keys' button pictures (x360-scenes.md section 1).

use std::cell::Cell;

use crate::art::{Al, Face, Surface, at, r, rgb};
use crate::hud::{self, VK_FOCUS, VK_SELECT};
use crate::pad::PadEvent;
use crate::theme::Theme;

/// The keyboard's place on the HUD canvas (KeyboardPlaceholder) and the keys' group inside it.
const BASE: (f32, f32) = (138.0, 61.0);
const GROUP: (f32, f32) = (18.0, 68.0);
/// XuiCaret: shown for 30 frames, hidden for 30.
const BLINK: f32 = 30.0 / 60.0;
/// btn_KbrdChar Press 16 -> EndPress 21.
const PRESS_FRAMES: f32 = 5.0;

/// The character sets, in the grid's order (row by row); '\0' is a blank key. See the module notes: reconstruction from vk.xex.image.
const ALPHABET: [&str; 5] = ["1234567890", "abcdefghij", "klmnopqrst", "uvwxyz\0\0\0`", "-=;',./[]\\"];
const SYMBOLS: [&str; 5] = ["1234567890", ",;:'\"!?¡¿%", "[]{}`$£«»#", "<>()€¥¤~^\\", "|=*/+-@_&."];
const SETS: [[&str; 5]; 2] = [ALPHABET, SYMBOLS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(usize, usize),
    Left,
    Right,
    Prev,
    Next,
    Caps,
    Ok,
    Bs,
    Spc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// KeyboardBase's Nav links (English layout), JComma / JPeriod passed through.
pub fn nav(k: Key, d: Dir) -> Key {
    use Key::*;
    match (k, d) {
        (Char(r, 0), Dir::Left) => match r {
            0 | 1 => Left,
            2 | 3 => Prev,
            _ => Caps,
        },
        (Char(r, c), Dir::Left) => Char(r, c - 1),
        (Char(r, 9), Dir::Right) => match r {
            0 | 1 => Right,
            2 | 3 => Next,
            _ => Ok,
        },
        (Char(r, c), Dir::Right) => Char(r, c + 1),
        (Char(0, c), Dir::Up) | (Char(4, c), Dir::Down) => {
            if c <= 4 {
                Bs
            } else {
                Spc
            }
        }
        (Char(r, c), Dir::Up) => Char(r - 1, c),
        (Char(r, c), Dir::Down) => Char(r + 1, c),
        (Left, Dir::Left) => Right,
        (Left, Dir::Right) => Char(1, 0),
        (Left, Dir::Up) => Caps,
        (Left, Dir::Down) => Prev,
        (Prev, Dir::Left) => Next,
        (Prev, Dir::Right) => Char(2, 0),
        (Prev, Dir::Up) => Left,
        (Prev, Dir::Down) => Caps,
        (Caps, Dir::Left) => Ok,
        (Caps, Dir::Right) => Bs,
        (Caps, Dir::Up) => Prev,
        (Caps, Dir::Down) => Left,
        (Right, Dir::Left) => Char(1, 9),
        (Right, Dir::Right) => Left,
        (Right, Dir::Up) => Ok,
        (Right, Dir::Down) => Next,
        (Next, Dir::Left) => Char(2, 9),
        (Next, Dir::Right) => Prev,
        (Next, Dir::Up) => Right,
        (Next, Dir::Down) => Ok,
        // NavLeft = Key.JPeriod -> Key.JComma -> Key.Spc
        (Ok, Dir::Left) => Spc,
        (Ok, Dir::Right) => Caps,
        (Ok, Dir::Up) => Next,
        (Ok, Dir::Down) => Right,
        (Bs, Dir::Left) => Caps,
        (Bs, Dir::Right) => Spc,
        (Bs, Dir::Up) => Char(4, 0),
        (Bs, Dir::Down) => Char(0, 0),
        (Spc, Dir::Left) => Bs,
        // NavRight = Key.JComma -> Key.JPeriod -> Key.OK
        (Spc, Dir::Right) => Ok,
        (Spc, Dir::Up) => Char(4, 5),
        (Spc, Dir::Down) => Char(0, 5),
    }
}

/// Every key, in the order `hit` numbers them.
fn keys() -> Vec<Key> {
    let mut v: Vec<Key> = (0..5).flat_map(|r| (0..10).map(move |c| Key::Char(r, c))).collect();
    v.extend([Key::Left, Key::Right, Key::Prev, Key::Next, Key::Caps, Key::Ok, Key::Bs, Key::Spc]);
    v
}

/// A key's box on the HUD canvas.
fn rect(k: Key) -> crate::art::R {
    let (bx, by) = (BASE.0 + GROUP.0, BASE.1 + GROUP.1);
    let (x, y, w, h) = match k {
        Key::Char(rr, c) => (100.0 + 34.0 * c as f32, 92.0 + 27.0 * rr as f32, 32.0, 25.0),
        Key::Left => (3.0, 92.0, 92.0, 52.0),
        Key::Prev => (3.0, 146.0, 92.0, 52.0),
        Key::Caps => (3.0, 200.0, 92.0, 52.0),
        Key::Right => (443.0, 92.0, 92.0, 52.0),
        Key::Next => (443.0, 146.0, 92.0, 52.0),
        Key::Ok => (443.0, 200.0, 92.0, 52.0),
        Key::Bs => (100.0, 227.0, 134.0, 25.0),
        Key::Spc => (236.0, 227.0, 134.0, 25.0),
    };
    r(bx + x, by + y, w, h)
}

pub struct Keyboard {
    /// Text_Header: what is being typed.
    pub title: String,
    /// XuiText1: what the line's owner has to say about it (a refusal, the name check's answer).
    pub prompt: Option<String>,
    text: Vec<char>,
    caret: usize,
    max: usize,
    /// Letters go in as capitals (recovery codes).
    upper: bool,
    set: usize,
    caps: bool,
    pub focus: Key,
    press: Option<(Key, f32)>,
    blink: f32,
    pub sounds: Vec<String>,
    /// Done was pressed with text in the line; it waits for its owner.
    pub submitted: bool,
    /// The text is out being acted on: no typing until it comes back.
    pub busy: bool,
    edited: bool,
    /// How far the line is scrolled to keep the caret in view (units), worked out as it is drawn.
    scroll: Cell<f32>,
    names: Names,
}

/// The side keys' words (translated by the caller).
#[derive(Clone, Debug)]
pub struct Names {
    pub cursor: String,
    pub alphabet: String,
    pub symbols: String,
    pub caps: String,
    pub done: String,
    pub space: String,
    pub backspace: String,
    pub select: String,
    pub back: String,
}

impl Names {
    #[cfg(test)]
    pub fn english() -> Names {
        Names {
            cursor: "Cursor".into(),
            alphabet: "Alphabet".into(),
            symbols: "Symbols".into(),
            caps: "Caps".into(),
            done: "Done".into(),
            space: "Space".into(),
            backspace: "Backspace".into(),
            select: "Select".into(),
            back: "Back".into(),
        }
    }

    pub fn translated(t: &dyn Fn(&str) -> String) -> Names {
        Names {
            cursor: t("vk-cursor"),
            alphabet: t("vk-alphabet"),
            symbols: t("vk-symbols"),
            caps: t("vk-caps"),
            done: t("vk-done"),
            space: t("vk-space"),
            backspace: t("vk-backspace"),
            select: t("button-select"),
            back: t("button-back"),
        }
    }
}

impl Keyboard {
    pub fn new(title: impl Into<String>, max: usize, upper: bool, names: Names) -> Keyboard {
        Keyboard {
            title: title.into(),
            prompt: None,
            text: Vec::new(),
            caret: 0,
            max,
            upper,
            set: 0,
            caps: false,
            focus: Key::Char(0, 0),
            press: None,
            blink: 0.0,
            sounds: Vec::new(),
            submitted: false,
            busy: false,
            edited: false,
            scroll: Cell::new(0.0),
            names,
        }
    }

    /// The line starts with `t` (XShowKeyboardUI's default text), the caret after it.
    pub fn with_text(mut self, t: &str) -> Keyboard {
        self.text = t.chars().take(self.max).collect();
        self.caret = self.text.len();
        self
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// The text changed since the last call.
    pub fn take_edited(&mut self) -> bool {
        std::mem::take(&mut self.edited)
    }

    /// The character key (r, c) types now, or None for a blank key.
    pub fn char_at(&self, rr: usize, c: usize) -> Option<char> {
        let ch = SETS[self.set][rr].chars().nth(c)?;
        if ch == '\0' {
            return None;
        }
        Some(if self.caps { ch.to_uppercase().next().unwrap_or(ch) } else { ch })
    }

    fn enabled(&self, k: Key) -> bool {
        match k {
            Key::Char(rr, c) => self.char_at(rr, c).is_some(),
            _ => true,
        }
    }

    /// Typed or pasted text (a key, or a physical keyboard): control characters go, the rest goes in at the caret up to the line's length.
    pub fn type_text(&mut self, s: &str) {
        if self.busy {
            return;
        }
        for c in s.chars().filter(|c| !c.is_control()) {
            if self.text.len() >= self.max {
                break;
            }
            for u in if self.upper { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] } {
                if self.text.len() < self.max {
                    self.text.insert(self.caret, u);
                    self.caret += 1;
                    self.edited = true;
                }
            }
        }
        self.blink = 0.0;
    }

    pub fn backspace(&mut self) {
        if !self.busy && self.caret > 0 {
            self.caret -= 1;
            self.text.remove(self.caret);
            self.edited = true;
            self.blink = 0.0;
        }
    }

    fn move_caret(&mut self, right: bool) {
        self.caret = if right {
            (self.caret + 1).min(self.text.len())
        } else {
            self.caret.saturating_sub(1)
        };
        self.blink = 0.0;
    }

    fn step_set(&mut self, forward: bool) {
        let n = SETS.len();
        self.set = if forward { (self.set + 1) % n } else { (self.set + n - 1) % n };
    }

    /// Done (the OK key, Start, Enter): the text goes to its owner when there is any; a new attempt clears what was said about the last.
    pub fn submit(&mut self) {
        if self.busy {
            return;
        }
        if self.text.iter().all(|c| c.is_whitespace()) {
            self.sounds.push(hud::INACTIVE_SELECT.into());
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

    fn set_focus(&mut self, k: Key) {
        if k != self.focus {
            self.sounds.push(if self.enabled(k) { VK_FOCUS } else { hud::INACTIVE_FOCUS }.into());
            self.focus = k;
            self.press = None;
        }
    }

    /// A on the focused key.
    pub fn press(&mut self) {
        let k = self.focus;
        if !self.enabled(k) {
            self.sounds.push(hud::INACTIVE_SELECT.into());
            return;
        }
        if self.busy {
            self.sounds.push(hud::INACTIVE_SELECT.into());
            return;
        }
        self.sounds.push(VK_SELECT.into());
        self.press = Some((k, 0.0));
        self.act(k);
    }

    fn act(&mut self, k: Key) {
        match k {
            Key::Char(rr, c) => {
                if let Some(ch) = self.char_at(rr, c) {
                    self.type_text(&ch.to_string());
                }
            }
            Key::Left => self.move_caret(false),
            Key::Right => self.move_caret(true),
            Key::Prev => self.step_set(false),
            Key::Next => self.step_set(true),
            Key::Caps => self.caps = !self.caps,
            Key::Ok => self.submit(),
            Key::Bs => self.backspace(),
            Key::Spc => self.type_text(" "),
        }
    }

    /// A button: the d-pad moves between keys, A presses, and the shortcuts act at once (X backspace, Y space, LB / RB the caret, LT / RT
    /// the character set, the left stick's click Caps, Start Done). B is the caller's.
    pub fn pad(&mut self, e: PadEvent) {
        let shortcut = |kb: &mut Keyboard, k: Key| {
            if kb.busy {
                kb.sounds.push(hud::INACTIVE_SELECT.into());
                return;
            }
            kb.sounds.push(VK_SELECT.into());
            kb.act(k);
        };
        match e {
            PadEvent::Up => self.set_focus(nav(self.focus, Dir::Up)),
            PadEvent::Down => self.set_focus(nav(self.focus, Dir::Down)),
            PadEvent::Left => self.set_focus(nav(self.focus, Dir::Left)),
            PadEvent::Right => self.set_focus(nav(self.focus, Dir::Right)),
            PadEvent::A => self.press(),
            PadEvent::X => shortcut(self, Key::Bs),
            PadEvent::Y => shortcut(self, Key::Spc),
            PadEvent::Lb => shortcut(self, Key::Left),
            PadEvent::Rb => shortcut(self, Key::Right),
            PadEvent::Lt => shortcut(self, Key::Prev),
            PadEvent::Rt => shortcut(self, Key::Next),
            PadEvent::Ls => shortcut(self, Key::Caps),
            PadEvent::Start => shortcut(self, Key::Ok),
            _ => {}
        }
    }

    /// Enter on a physical keyboard: Done, with the OK key's sound.
    pub fn enter(&mut self) {
        if self.busy {
            return;
        }
        self.sounds.push(VK_SELECT.into());
        self.submit();
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.blink = (self.blink + dt) % (2.0 * BLINK);
        if let Some((k, f)) = self.press {
            let f = f + dt * crate::art::FPS;
            self.press = (f < PRESS_FRAMES).then_some((k, f));
        }
        true
    }

    /// The key under (x, y) in dash units, as an index.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let (hx, hy) = hud::to_hud(x, y);
        keys().iter().position(|k| rect(*k).contains(hx, hy))
    }

    pub fn hover(&mut self, i: usize) {
        if let Some(k) = keys().get(i) {
            self.set_focus(*k);
        }
    }

    pub fn click(&mut self, i: usize) {
        if keys().get(i) == Some(&self.focus) {
            self.press();
        }
    }

    pub fn legend(&self) -> Vec<(char, String)> {
        vec![
            ('A', self.names.select.clone()),
            ('B', self.names.back.clone()),
            ('X', self.names.backspace.clone()),
            ('Y', self.names.space.clone()),
        ]
    }

    /// The keyboard on the HUD surface `s` (hud::surface), at `alpha`.
    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        hud::head(s, &self.title, 156.0, 36.0, 270.0, alpha);
        let (bx, by) = BASE;
        hud::shader(s, th, r(bx, by, 574.0, 148.0), alpha);
        if let Some(p) = &self.prompt {
            hud::paragraph(
                s,
                p,
                r(bx + 21.0, by + 14.0, 533.0, 90.0),
                11.0,
                rgb(235, 235, 235),
                [0; 4],
                Al::Start,
                alpha,
            );
        }
        self.draw_line(s, alpha);
        for k in keys() {
            self.draw_key(s, th, k, alpha);
        }
    }

    fn draw_line(&self, s: &Surface, alpha: f32) {
        let (bx, by) = BASE;
        let edit = r(bx + 21.0, by + 110.0, 473.0, 28.0);
        s.fill(edit, rgb(235, 235, 235), alpha);
        let area = r(edit.x + 6.0, edit.y + 2.0, 425.0, 24.0);
        let before: String = self.text[..self.caret].iter().collect();
        let all = self.text();
        let w_before = s.measure(&before, 11.5, Face::Regular);
        let mut scroll = self.scroll.get();
        if w_before - scroll > area.w - 4.0 {
            scroll = w_before - (area.w - 4.0);
        } else if w_before < scroll {
            scroll = w_before;
        }
        self.scroll.set(scroll.max(0.0));
        let line = s.clipped(area);
        line.text(
            &all,
            r(area.x - scroll, edit.y + 4.0, 2000.0, 24.6),
            11.5,
            Face::Regular,
            [15, 15, 15, 235],
            [0; 4],
            Al::Start,
            Al::Center,
            alpha,
        );
        if !self.busy && self.blink < BLINK {
            s.fill(r(area.x + w_before - scroll, edit.y + 2.0, 3.0, 24.0), rgb(0, 138, 0), 0.65 * alpha);
        }
    }

    fn draw_key(&self, s: &Surface, th: &Theme, k: Key, alpha: f32) {
        let a = rect(k);
        let focused = self.focus == k;
        let enabled = self.enabled(k);
        let press = self.press.filter(|p| p.0 == k).map(|p| (p.1 / PRESS_FRAMES).clamp(0.0, 1.0));
        s.nine("xam/edge.png", a, 1.0, 1.0, 1.0, 1.0, false, rgb(150, 155, 160), alpha);
        let bar = r(a.x + 1.0, a.y + 1.0, a.w - 2.0, a.h - 2.0);
        let rest_ink = hud::ink(th, rgb(51, 58, 64));
        let (ink, shadow, op, pic) = match (focused, enabled) {
            (true, true) => {
                let c = match press {
                    Some(p) => at(&[(0.0, th.form_bar), (1.0, th.form_bar_press)], p),
                    None => th.form_bar,
                };
                s.fill(bar, c, alpha);
                let sh = if press.is_some() { 0 } else { 22 };
                (th.form_ink_focus, [235, 235, 235, sh], 1.0, rgb(255, 255, 255))
            }
            (true, false) => {
                s.fill(bar, rgb(50, 50, 50), 0.3 * alpha);
                (rest_ink, [235, 235, 235, 150], 0.4, rest_ink)
            }
            (false, e) => (rest_ink, [235, 235, 235, 255], if e { 1.0 } else { 0.4 }, rest_ink),
        };
        let shadow = if th.x360 { shadow } else { [0; 4] };
        let label = |t: &str, box_: crate::art::R, h: Al| {
            s.text(t, box_, 10.0, Face::Regular, ink, shadow, h, Al::Center, op * alpha);
        };
        let n = &self.names;
        match k {
            Key::Char(rr, c) => {
                if let Some(ch) = self.char_at(rr, c) {
                    // ButtonText1 100 x 21.5 at (-34,2): centred on the key
                    label(&ch.to_string(), r(a.x - 34.0, a.y + 2.0, 100.0, 21.54), Al::Center);
                }
            }
            Key::Bs | Key::Spc => {
                let (pic_name, letter, text) = if k == Key::Bs {
                    ("xam/X-Button.png", 'X', &n.backspace)
                } else {
                    ("xam/Y-Button.png", 'Y', &n.space)
                };
                s.image(pic_name, r(a.x + 4.4, a.y + 3.9, 18.0, 18.0), rgb(255, 255, 255), alpha);
                hud::glyph_letter(s, letter, a.x + 5.4, a.y + 4.9, alpha);
                label(text, r(a.x + 27.0, a.y + 1.0, 106.0, 23.0), Al::Start);
            }
            _ => {
                let (picture, text) = match k {
                    Key::Left => ("vk/LB.png", n.cursor.clone()),
                    Key::Right => ("vk/RB.png", n.cursor.clone()),
                    // the key names the set it goes to
                    Key::Prev => ("vk/LT.png", self.set_name(false)),
                    Key::Next => ("vk/RT.png", self.set_name(true)),
                    Key::Caps => ("vk/Caps.png", n.caps.clone()),
                    _ => ("vk/Done.png", n.done.clone()),
                };
                // image_presenter 38 wide at (26,3), the picture's shape kept
                let h = s
                    .art
                    .tex(&s.ctx, picture)
                    .map(|t| {
                        let [w, h] = t.size();
                        38.0 * h as f32 / w.max(1) as f32
                    })
                    .unwrap_or(20.0);
                s.image(picture, r(a.x + 26.0, a.y + 3.0, 38.0, h), pic, op * alpha);
                label(&text, r(a.x - 4.0, a.y + 23.0, 100.0, 28.0), Al::Center);
            }
        }
    }

    /// The set LT (`forward` false) or RT would switch to, by name.
    fn set_name(&self, forward: bool) -> String {
        let n = SETS.len();
        let to = if forward { (self.set + 1) % n } else { (self.set + n - 1) % n };
        if to == 0 {
            self.names.alphabet.clone()
        } else {
            self.names.symbols.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kb() -> Keyboard {
        Keyboard::new("Gamertag", 15, false, Names::english())
    }

    /// Every link KeyboardBase.xur gives, for the English keys.
    #[test]
    fn the_keys_link_as_keyboardbase_links_them() {
        use Key::*;
        // the grid's edges: rows 0-1 to Left / Right, 2-3 to Prev / Next, 4 to Caps / OK
        assert_eq!(nav(Char(0, 0), Dir::Left), Left);
        assert_eq!(nav(Char(1, 0), Dir::Left), Left);
        assert_eq!(nav(Char(2, 0), Dir::Left), Prev);
        assert_eq!(nav(Char(3, 0), Dir::Left), Prev);
        assert_eq!(nav(Char(4, 0), Dir::Left), Caps);
        assert_eq!(nav(Char(1, 9), Dir::Right), Right);
        assert_eq!(nav(Char(3, 9), Dir::Right), Next);
        assert_eq!(nav(Char(4, 9), Dir::Right), Ok);
        // up from the top row and down from the bottom: columns 0-4 Backspace, 5-9 Space
        assert_eq!(nav(Char(0, 4), Dir::Up), Bs);
        assert_eq!(nav(Char(0, 5), Dir::Up), Spc);
        assert_eq!(nav(Char(4, 4), Dir::Down), Bs);
        assert_eq!(nav(Char(4, 9), Dir::Down), Spc);
        assert_eq!(nav(Bs, Dir::Down), Char(0, 0));
        assert_eq!(nav(Spc, Dir::Down), Char(0, 5));
        assert_eq!(nav(Bs, Dir::Up), Char(4, 0));
        assert_eq!(nav(Spc, Dir::Up), Char(4, 5));
        // the side columns wrap across to each other and round among themselves
        assert_eq!(nav(Left, Dir::Left), Right);
        assert_eq!(nav(Right, Dir::Right), Left);
        assert_eq!(nav(Ok, Dir::Right), Caps);
        assert_eq!(nav(Caps, Dir::Left), Ok);
        assert_eq!((nav(Left, Dir::Down), nav(Prev, Dir::Down), nav(Caps, Dir::Down)), (Prev, Caps, Left));
        assert_eq!((nav(Right, Dir::Up), nav(Next, Dir::Up), nav(Ok, Dir::Up)), (Ok, Right, Next));
        // Key.Left goes right to Key.1_0 (not 0_0), as the file says
        assert_eq!(nav(Left, Dir::Right), Char(1, 0));
        assert_eq!(nav(Caps, Dir::Right), Bs);
        // through the hidden Japanese keys
        assert_eq!(nav(Spc, Dir::Right), Ok);
        assert_eq!(nav(Ok, Dir::Left), Spc);
    }

    #[test]
    fn the_grid_is_ten_by_five_at_the_files_places() {
        // Key.0_0 at (100,92) in KeysGroup (18,68) in the placeholder (138,61); Key.4_9 at (406,200)
        assert_eq!(rect(Key::Char(0, 0)), r(256.0, 221.0, 32.0, 25.0));
        assert_eq!(rect(Key::Char(4, 9)), r(138.0 + 18.0 + 406.0, 61.0 + 68.0 + 200.0, 32.0, 25.0));
        assert_eq!(rect(Key::Spc), r(138.0 + 18.0 + 236.0, 61.0 + 68.0 + 227.0, 134.0, 25.0));
        assert_eq!(keys().len(), 58);
    }

    #[test]
    fn keys_type_where_the_caret_is_and_the_shoulders_move_it() {
        let mut k = kb();
        k.focus = Key::Char(1, 0); // a
        k.press();
        k.pad(PadEvent::Right); // b
        k.press();
        assert_eq!(k.text(), "ab");
        k.pad(PadEvent::Lb);
        k.pad(PadEvent::Y); // a space between them
        assert_eq!(k.text(), "a b");
        k.pad(PadEvent::X);
        assert_eq!(k.text(), "ab");
        k.pad(PadEvent::Rb);
        k.type_text("c");
        assert_eq!(k.text(), "abc");
    }

    #[test]
    fn caps_and_the_triggers_change_what_the_keys_type() {
        let mut k = kb();
        assert_eq!(k.char_at(1, 0), Some('a'));
        k.pad(PadEvent::Ls);
        assert_eq!(k.char_at(1, 0), Some('A'));
        assert_eq!(k.char_at(0, 0), Some('1'), "caps changes letters only");
        k.pad(PadEvent::Rt);
        assert_eq!(k.char_at(1, 0), Some(','), "the symbols table's row 1 starts with a comma");
        assert_eq!(k.char_at(3, 4), Some('€'));
        k.pad(PadEvent::Lt);
        assert_eq!(k.char_at(3, 9), Some('`'));
        assert_eq!(k.char_at(3, 6), None, "a blank key");
    }

    #[test]
    fn a_blank_key_is_disabled_and_says_so() {
        let mut k = kb();
        k.focus = Key::Char(3, 5);
        k.sounds.clear();
        k.pad(PadEvent::Right);
        assert_eq!(k.sounds, [hud::INACTIVE_FOCUS]);
        k.press();
        assert_eq!(k.sounds.last().map(String::as_str), Some(hud::INACTIVE_SELECT));
        assert_eq!(k.text(), "");
    }

    #[test]
    fn keys_play_the_keyboards_own_sounds() {
        let mut k = kb();
        k.pad(PadEvent::Right);
        k.pad(PadEvent::A);
        assert_eq!(k.sounds, [VK_FOCUS, VK_SELECT]);
    }

    #[test]
    fn done_sends_only_a_line_with_text_and_a_new_attempt_clears_the_old_error() {
        let mut k = kb();
        k.pad(PadEvent::Start);
        assert!(!k.submitted, "nothing typed");
        k.type_text("Major Nelson");
        k.refused("That gamertag is taken.");
        k.pad(PadEvent::Start);
        assert!(k.submitted && k.busy);
        assert_eq!(k.prompt, None);
        k.type_text("x");
        k.backspace();
        assert_eq!(k.text(), "Major Nelson", "no typing while the text is out");
        k.refused("Can't reach the server.");
        assert!(!k.busy);
    }

    #[test]
    fn typing_keeps_to_the_length_drops_control_characters_and_capitalises_codes() {
        let mut k = kb();
        k.type_text("Major Nelson\n\tthe second");
        assert_eq!(k.text(), "Major Nelsonthe");
        assert!(k.take_edited() && !k.take_edited());
        let mut c = Keyboard::new("Recovery Code", 80, true, Names::english());
        c.type_text("fh2r1-abcde");
        assert_eq!(c.text(), "FH2R1-ABCDE");
    }

    #[test]
    fn a_key_hit_on_the_dash_canvas_is_the_key_drawn_there() {
        let k = kb();
        // Key.0_0 is (256,221) .. (288,246) on the HUD canvas: its middle on the dash canvas
        let (x, y) = (hud::X0 + 272.0 * hud::K, 233.0 * hud::K);
        assert_eq!(k.hit(x, y), Some(0));
        let ok = keys().iter().position(|q| *q == Key::Ok).unwrap();
        let a = rect(Key::Ok);
        assert_eq!(k.hit(hud::X0 + (a.x + 5.0) * hud::K, (a.y + 5.0) * hud::K), Some(ok));
        assert_eq!(k.hit(0.0, 0.0), None);
    }
}

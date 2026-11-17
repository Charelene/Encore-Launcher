//! A settings screen as the dashboard draws System Settings (SystemScene.xur): an 880 x 480 DashScene at (200, 114) with the light list
//! panel (BackgroundPanel), the darker description panel on its right half (RightPanelShader), the list at (0, 1) 440 wide in rows of 47
//! (List_1line_icon_1text, which wraps), the header at (96, 56) in 22 pt (Label_Head), and the right panel's "Current Setting" with the
//! focused row's value (settings_pages.py: head at (470, 20) 22 pt, value at (480, 60) 18 pt). Every row is skin.xur's
//! `btn_1line_icon_1text` in its resting and focused frames (timeline::list_row) with the files it plays, moving as XB360_DASH moves a
//! list: the focused row is drawn focused from the next frame, A acts at once, the list scrolls only as far as keeps the focus in view.

use crate::art::{Al, Face, R, Rgba, Surface, at, r};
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
pub const VISIBLE: usize = 9;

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
    /// Under the value, smaller and dimmer (settings_pages.py: the right panel's body at (470, 100), 16 pt, 60 %).
    pub note: Option<String>,
    pub enabled: bool,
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
    pub fn enabled(mut self, on: bool) -> Row {
        self.enabled = on;
        self
    }
}

pub struct Form {
    /// What this screen is, for whoever acts on its rows.
    pub tag: String,
    pub title: String,
    pub rows: Vec<Row>,
    pub focus: usize,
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
    /// In the right panel when the focused row has no value: what the screen just refused or did.
    pub message: Option<String>,
    /// A dash dialog (1031_SaveChangesAlert.xur): its text in the list's place (Label_Body 380 x 322 at (30,15)), and how far down the
    /// rows start (its two XuiNavButtons 440 x 47 at (0,386) and (0,433): the bottom of the left half).
    pub body: Option<String>,
    top: f32,
}

impl Form {
    pub fn new(tag: impl Into<String>, title: impl Into<String>, rows: Vec<Row>, current: impl Into<String>, focus: usize) -> Form {
        let focus = focus.min(rows.len().saturating_sub(1));
        let mut f = Form {
            tag: tag.into(),
            title: title.into(),
            rows,
            focus,
            scroll: 0.0,
            target: 0.0,
            weights: Focus::new(focus),
            sounds: Vec::new(),
            activated: None,
            legend: vec![("Legend_A.png", "button-select"), ("Legend_B.png", "button-back")],
            current: current.into(),
            message: None,
            body: None,
            top: 0.0,
        };
        f.snap();
        f
    }

    /// A dash dialog (dash xzp21 1031_SaveChangesAlert.xur): `body` at the top of the left half, `rows` (Yes / No) at its bottom, the
    /// first focused (DefaultFocus XuiNavButton1).
    pub fn dialog(tag: impl Into<String>, title: impl Into<String>, body: impl Into<String>, rows: Vec<Row>) -> Form {
        let n = rows.len() as f32;
        let mut f = Form::new(tag, title, rows, "", 0);
        f.body = Some(body.into());
        // the last row ends at the panel's bottom (433 + 47 = 480); the list itself starts 1 down (LIST)
        f.top = PANEL.1 - n * ROW_H - LIST.y;
        f
    }

    /// Settled where the focus is: a screen arrives already scrolled to its focus, its focus at full weight (XB360_DASH SetScene).
    pub fn snap(&mut self) {
        self.follow();
        self.scroll = self.target;
        self.weights.snap(self.focus);
    }

    /// The scroll target keeps the focused row inside the window, moving no further than it must.
    fn follow(&mut self) {
        let window = VISIBLE as f32 * ROW_H;
        let y = self.focus as f32 * ROW_H;
        if y < self.target {
            self.target = y;
        } else if y + ROW_H > self.target + window {
            self.target = y + ROW_H - window;
        }
    }

    pub fn set_focus(&mut self, to: usize) {
        if to == self.focus || to >= self.rows.len() {
            return;
        }
        let seg = if self.rows[to].enabled { lr::FOCUS } else { lr::FOCUS_DISABLE };
        if let Some(s) = lr::sound(seg) {
            self.sounds.push(s.into());
        }
        self.focus = to;
        self.follow();
    }

    /// Up and down; the list wraps (List_1line_icon_1text Wrap).
    pub fn step(&mut self, down: bool) {
        let n = self.rows.len();
        if n > 1 {
            self.set_focus(if down { (self.focus + 1) % n } else { (self.focus + n - 1) % n });
        }
    }

    /// A on the focused row: its sound, and an enabled row acts at once (XB360_DASH's lists declare no PRESS, so nothing plays first).
    pub fn press(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        let i = self.focus;
        let seg = if self.rows[i].enabled { lr::PRESS } else { lr::PRESS_DISABLE };
        if let Some(s) = lr::sound(seg) {
            self.sounds.push(s.into());
        }
        if self.rows[i].enabled {
            self.activated = Some(i);
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let moving = self.weights.tick(self.focus, dt, |_| LIST_FOCUS_K).0;
        chase(&mut self.scroll, self.target, CAMERA_K, dt) || moving
    }

    /// Row `i` as it is drawn now (timeline::list_row::look).
    fn look(&self, i: usize) -> [f32; 7] {
        lr::look(self.weights.top() == Some(i), self.rows[i].enabled)
    }

    /// The rows the list's window shows now, part-shown ones included.
    fn shown(&self) -> std::ops::Range<usize> {
        let first = (self.scroll / ROW_H).floor().max(0.0) as usize;
        let last = ((self.scroll + VISIBLE as f32 * ROW_H) / ROW_H).ceil() as usize;
        first..last.min(self.rows.len())
    }

    /// The list's window: rows are cut off at its edges while it scrolls (the rules sit a unit above a row).
    fn window(&self) -> R {
        r(
            ORIGIN.0 + LIST.x,
            ORIGIN.1 + LIST.y + self.top - 1.0,
            LIST.w,
            VISIBLE as f32 * ROW_H + 1.0,
        )
    }

    fn row_rect(&self, i: usize) -> R {
        r(
            ORIGIN.0 + LIST.x,
            ORIGIN.1 + LIST.y + self.top + i as f32 * ROW_H - self.scroll,
            LIST.w,
            ROW_H,
        )
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if !self.window().contains(x, y) {
            return None;
        }
        self.shown().find(|&i| self.row_rect(i).contains(x, y))
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let (ox, oy) = ORIGIN;
        s.text(
            &self.title,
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
        if let Some(b) = &self.body {
            // Label_Body (dash skin): 16 pt (15,18,20) at 0.6, wrapping
            crate::hud::paragraph(
                s,
                b,
                r(ox + 30.0, oy + 15.0, 380.0, 322.0),
                16.0,
                crate::hud::ink(th, [15, 18, 20, 153]),
                [0; 4],
                Al::Start,
                alpha,
            );
        }
        let ink = |g: f32| -> Rgba {
            if g <= 58.0 {
                th.form_ink
            } else if g <= 109.0 {
                at(&[(0.0, th.form_ink), (1.0, th.form_ink_dim)], (g - 58.0) / 51.0)
            } else {
                at(&[(0.0, th.form_ink_dim), (1.0, th.form_ink_focus)], (g - 109.0) / 126.0)
            }
        };
        let bar = |g: f32| -> Rgba {
            if g <= 138.0 {
                at(&[(0.0, [50, 50, 50, 255]), (1.0, th.form_bar)], (g - 50.0) / 88.0)
            } else {
                at(&[(0.0, th.form_bar), (1.0, th.form_bar_press)], (g - 138.0) / 44.0)
            }
        };
        let glass = th.x360;
        let list = Surface {
            p: s.p.with_clip_rect(s.rect(self.window()).intersect(s.p.clip_rect())),
            origin: s.origin,
            s: s.s,
            art: s.art,
            ctx: s.ctx.clone(),
        };
        for i in self.shown() {
            let s = &list;
            let row = &self.rows[i];
            let a = self.row_rect(i);
            let v = self.look(i);
            if v[6] > 0.5 {
                s.fill(r(a.x, a.y - 1.0, a.w, 1.0), th.form_rule, alpha);
                s.fill(r(a.x, a.y + ROW_H - 1.0, a.w, 1.0), th.form_rule, alpha);
            }
            s.fill(r(a.x, a.y - 1.0, a.w, ROW_H + 1.0), bar(v[3]), v[2] * alpha);
            if let Some(icon) = &row.icon {
                let tint = if row.tint { ink(v[4]) } else { [255, 255, 255, 255] };
                s.image(icon, r(a.x + 10.0, a.y + 7.0, 32.0, 32.0), tint, v[5] * alpha);
            }
            // txt_line3's drop shadow: 235 grey at 150 resting, 22 focused (the 360 only)
            let focused_ink = v[0] > 109.0;
            let shadow = if glass {
                [235, 235, 235, if focused_ink { 22 } else { 150 }]
            } else {
                [0; 4]
            };
            s.text(
                &row.label,
                r(a.x + 50.0, a.y, 375.0, ROW_H),
                ROW_PT,
                Face::Regular,
                ink(v[0]),
                shadow,
                Al::Start,
                Al::Center,
                v[1] * alpha,
            );
        }
        if let Some(value) = self.rows.get(self.focus).and_then(|row| row.value.as_ref()) {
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
            s.text(
                value,
                r(ox + META_VALUE.0, oy + META_VALUE.1, META_W - 10.0, 30.0),
                18.0,
                Face::Regular,
                th.form_meta,
                [0; 4],
                Al::Start,
                Al::Start,
                alpha,
            );
        }
        if let Some(m) = self
            .message
            .as_ref()
            .filter(|_| self.rows.get(self.focus).is_none_or(|row| row.value.is_none()))
        {
            s.text(
                m,
                r(ox + META_HEAD.0, oy + META_HEAD.1, META_W, 120.0),
                18.0,
                Face::Regular,
                th.form_meta,
                [0; 4],
                Al::Start,
                Al::Start,
                alpha,
            );
        }
        if let Some(note) = self.rows.get(self.focus).and_then(|row| row.note.as_ref()) {
            s.text(
                note,
                r(ox + 470.0, oy + 100.0, META_W, 26.0),
                16.0,
                Face::Regular,
                th.form_meta,
                [0; 4],
                Al::Start,
                Al::Start,
                alpha * 0.6,
            );
        }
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

    /// 1031_SaveChangesAlert.xur: Yes at (0,386) and No at (0,433), 440 x 47, in the 880 x 480 scene; Yes has the focus.
    #[test]
    fn a_dialogs_rows_sit_at_the_bottom_of_the_left_half() {
        let f = Form::dialog("confirm:t", "T", "Body", vec![Row::new("yes", "Yes"), Row::new("no", "No")]);
        assert_eq!(f.row_rect(0), r(ORIGIN.0, ORIGIN.1 + 386.0, 440.0, 47.0));
        assert_eq!(f.row_rect(1), r(ORIGIN.0, ORIGIN.1 + 433.0, 440.0, 47.0));
        assert_eq!(f.focus, 0);
        assert_eq!(f.hit(ORIGIN.0 + 10.0, ORIGIN.1 + 440.0), Some(1));
        assert_eq!(f.hit(ORIGIN.0 + 10.0, ORIGIN.1 + 100.0), None, "the text is not a row");
    }

    #[test]
    fn a_screen_arrives_scrolled_to_its_focus() {
        let f = Form::new("t", "T", (0..20).map(|i| Row::new(format!("{i}"), "x")).collect(), "", 15);
        assert_eq!(f.scroll, 7.0 * ROW_H);
        assert_eq!(f.weights.weight(15), 1.0);
    }
}

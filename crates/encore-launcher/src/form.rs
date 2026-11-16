//! A settings screen as the dashboard draws System Settings (SystemScene.xur): an 880 x 480 DashScene at (200, 114) with the light list
//! panel (BackgroundPanel), the darker description panel on its right half (RightPanelShader), the list at (0, 1) 440 wide in rows of 47
//! (List_1line_icon_1text, which wraps), the header at (96, 56) in 22 pt (Label_Head), and the right panel's "Current Setting" with the
//! focused row's value (settings_pages.py: head at (470, 20) 22 pt, value at (480, 60) 18 pt). Every row is skin.xur's
//! `btn_1line_icon_1text`, played from its own frames (timeline::list_row) with the files it plays.

use crate::art::{Al, Face, R, Rgba, Surface, at, r};
use crate::theme::Theme;
use crate::timeline::{Player, list_row as lr};

const ORIGIN: (f32, f32) = (200.0, 114.0);
const PANEL: (f32, f32) = (880.0, 480.0);
const LIST: R = r(0.0, 1.0, 440.0, 444.0);
const ROW_H: f32 = 47.0;
const ROW_PT: f32 = 18.0;
const HEADER: R = r(96.0, 56.0, 855.0, 47.0);
const HEADER_PT: f32 = 22.0;
const META_HEAD: (f32, f32) = (470.0, 20.0);
const META_VALUE: (f32, f32) = (480.0, 60.0);
const META_W: f32 = 380.0;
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
    top: usize,
    players: Vec<Player<7>>,
    pressing: Option<usize>,
    pub sounds: Vec<String>,
    pub activated: Option<usize>,
    /// Legend: (picture, message id).
    pub legend: Vec<(&'static str, &'static str)>,
    /// "Current Setting", translated.
    pub current: String,
}

impl Form {
    pub fn new(tag: impl Into<String>, title: impl Into<String>, rows: Vec<Row>, current: impl Into<String>, focus: usize) -> Form {
        let focus = focus.min(rows.len().saturating_sub(1));
        let players = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let mut p = Player::at_rest(if row.enabled { lr::NORMAL } else { lr::NORMAL_DISABLE });
                if i == focus {
                    p.play(if row.enabled { lr::INIT_FOCUS } else { lr::FOCUS_DISABLE }, &lr::TRACKS);
                }
                p
            })
            .collect();
        let mut f = Form {
            tag: tag.into(),
            title: title.into(),
            rows,
            focus,
            top: 0,
            players,
            pressing: None,
            sounds: Vec::new(),
            activated: None,
            legend: vec![("Legend_A.png", "button-select"), ("Legend_B.png", "button-back")],
            current: current.into(),
        };
        f.scroll();
        f
    }

    /// After rows were added or removed: new rows rest, the focus stays where it was when it still can.
    pub fn resync(&mut self) {
        self.players.truncate(self.rows.len());
        while self.players.len() < self.rows.len() {
            let enabled = self.rows[self.players.len()].enabled;
            self.players.push(Player::at_rest(if enabled { lr::NORMAL } else { lr::NORMAL_DISABLE }));
        }
        self.focus = self.focus.min(self.rows.len().saturating_sub(1));
        self.scroll();
    }

    fn scroll(&mut self) {
        if self.focus < self.top {
            self.top = self.focus;
        } else if self.focus >= self.top + VISIBLE {
            self.top = self.focus + 1 - VISIBLE;
        }
    }

    pub fn set_focus(&mut self, to: usize) {
        if to == self.focus || to >= self.rows.len() || self.pressing.is_some() {
            return;
        }
        let from = self.focus;
        let seg = if self.rows[from].enabled { lr::KILL_FOCUS } else { lr::NORMAL_DISABLE };
        self.players[from].play(seg, &lr::TRACKS);
        let seg = if self.rows[to].enabled { lr::FOCUS } else { lr::FOCUS_DISABLE };
        self.players[to].play(seg, &lr::TRACKS);
        if let Some(s) = lr::sound(seg) {
            self.sounds.push(s.into());
        }
        self.focus = to;
        self.scroll();
    }

    /// Up and down; the list wraps (List_1line_icon_1text Wrap).
    pub fn step(&mut self, down: bool) {
        let n = self.rows.len();
        if n > 1 {
            self.set_focus(if down { (self.focus + 1) % n } else { (self.focus + n - 1) % n });
        }
    }

    pub fn press(&mut self) {
        if self.pressing.is_some() || self.rows.is_empty() {
            return;
        }
        let i = self.focus;
        let seg = if self.rows[i].enabled { lr::PRESS } else { lr::PRESS_DISABLE };
        self.players[i].play(seg, &lr::TRACKS);
        if let Some(s) = lr::sound(seg) {
            self.sounds.push(s.into());
        }
        if self.rows[i].enabled {
            self.pressing = Some(i);
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let mut moving = false;
        for p in &mut self.players {
            moving |= p.tick(dt);
        }
        if let Some(i) = self.pressing
            && self.players[i].done()
        {
            self.pressing = None;
            // the press ends focused again
            self.players[i].play(lr::FOCUS, &lr::TRACKS);
            self.activated = Some(i);
        }
        moving
    }

    fn row_rect(&self, i: usize) -> R {
        r(ORIGIN.0 + LIST.x, ORIGIN.1 + LIST.y + (i - self.top) as f32 * ROW_H, LIST.w, ROW_H)
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        (self.top..(self.top + VISIBLE).min(self.rows.len())).find(|&i| self.row_rect(i).contains(x, y))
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
        let glass = th.form_ink == [51, 58, 64, 255];
        for i in self.top..(self.top + VISIBLE).min(self.rows.len()) {
            let row = &self.rows[i];
            let a = self.row_rect(i);
            let p = &self.players[i];
            let v = p.values(&lr::TRACKS);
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
        assert_eq!(f.top, 3);
        f.step(true);
        assert_eq!((f.focus, f.top), (0, 0));
        assert_eq!(f.sounds.last().map(String::as_str), Some("xam/btn_Focus"));
    }

    #[test]
    fn a_press_activates_its_row_after_it_plays() {
        let mut f = form(3);
        f.set_focus(2);
        f.press();
        for _ in 0..12 {
            f.tick(1.0 / 60.0);
        }
        assert_eq!(f.activated, Some(2));
    }
}

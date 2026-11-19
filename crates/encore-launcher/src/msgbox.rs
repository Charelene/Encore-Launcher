//! The message box: Trinculo54's, from the in-game Guide (guide/src/guide.cpp show_box, handle, draw_box; guide.h Box; branch `guide-xbox-one`, FH2MP
//! develop) ported to the dash in its Xbox 360 look (the Guide's 360 layout in its Xbox 360 theme, theme.cpp XBOX360):
//!
//! - draw_box: the frame grows in over 0.2 s (ease_guide; the View's zoom 0.96 -> 1, everything fading in); a title band (the description
//!   pane's gradient, SIDE_HI -> SIDE_LO) from the 360's (243, 30) to (608, 60) with the title at (261, 45.5), 16 units high, in SIDE_TEXT;
//!   the blade (242, 60) to (608, 411) with its shadow and the panel's gradient (PANEL_HI -> PANEL_LO); the text from (261, 74), 16 high,
//!   19.75 apart, 330 wide, in MUTED; the buttons 28-unit rows that end at the blade's foot (365 wide from 243, text 16 high 18 in, a line
//!   over the first), the focus bar in ACCENT gliding between them (0.14 s), INK on it, TEXT with its EMBOSS copy off it, a line under every
//!   other row; and the box's own legend (A Select, B Back) at (261, 424).
//! - handle: up and down move the focus (clamped, no wrap), A answers with the focused button, B with the last one (OK, or the "No" of a
//!   question).
//! - sounds (b3e32d1, the Xbox 360 theme): btn_focusG when the focus moves, btn_selectG for A, btn_backG for B.
//!
//! In the dash the box stands over whatever screen is up, and that screen dims as it does under the Guide (guide.cpp draw: black at 178).
//! In the Encore theme the box is the same draw_box in the Guide's dark colours, as canvas B4 draws it: one flat square panel in PANE
//! (no title band, no shadow), the text in MUTED, rules in LINE, the bar in ACCENT with INK on it, the other rows in white without the 360's emboss,
//! the keys the Guide's ringed circles.
//! **[reconstruction]** The Guide's box text is not cut; here text longer than the room above the buttons ends in "...".

use eframe::egui::Pos2;

use crate::guideui::{self as ui, View, alpha, ease_guide, uu, ux, uy, x360};
use crate::pad::PadEvent;

/// How the box was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The button at this place (0 is the top one); B gives the last.
    Button(usize),
}

pub struct MessageBox {
    /// What the box is about, for whoever acts on its answer (guide.h Box::tag).
    pub tag: String,
    pub title: String,
    pub text: String,
    pub buttons: Vec<String>,
    /// The legend's words (A, B).
    pub legend: [String; 2],
    focus: usize,
    bar: ui::Tween,
    /// When it was shown (seconds on the dash's clock); None until it is first drawn.
    at: Option<f64>,
    answer: Option<Answer>,
    pub sounds: Vec<String>,
}

impl MessageBox {
    pub fn new(tag: impl Into<String>, title: impl Into<String>, text: impl Into<String>, buttons: Vec<String>, legend: [String; 2]) -> Self {
        let mut buttons = buttons;
        if buttons.is_empty() {
            buttons.push("OK".into());
        }
        let mut bar = ui::Tween::default();
        bar.set(0.0);
        MessageBox {
            tag: tag.into(),
            title: title.into(),
            text: text.into(),
            buttons,
            legend,
            focus: 0,
            bar,
            at: None,
            answer: None,
            sounds: vec![],
        }
    }

    #[cfg(test)]
    pub fn focus(&self) -> usize {
        self.focus
    }

    /// The answer, once.
    pub fn take_answer(&mut self) -> Option<Answer> {
        self.answer.take()
    }

    /// The clock moves on: the box starts its fade-in when it is first seen. -> whether it is still moving.
    pub fn tick(&mut self, now: f64) -> bool {
        let at = *self.at.get_or_insert(now);
        now - at < 0.2 || (self.bar.value(now) - self.focus as f32).abs() > 1e-3
    }

    /// guide.cpp handle (box_.on): up and down, A, B.
    pub fn pad(&mut self, e: PadEvent, now: f64) {
        if self.answer.is_some() {
            return;
        }
        let n = self.buttons.len();
        match e {
            PadEvent::Up | PadEvent::Down => {
                let to = if e == PadEvent::Up {
                    self.focus.saturating_sub(1)
                } else {
                    (self.focus + 1).min(n - 1)
                };
                self.set_focus(to, now);
            }
            PadEvent::A => {
                self.sounds.push("xam/btn_selectG".into());
                self.answer = Some(Answer::Button(self.focus));
            }
            PadEvent::B => {
                self.sounds.push("xam/btn_backG".into());
                self.answer = Some(Answer::Button(n - 1));
            }
            _ => {}
        }
    }

    pub fn set_focus(&mut self, i: usize, now: f64) {
        if i < self.buttons.len() && i != self.focus && self.answer.is_none() {
            self.focus = i;
            self.bar.go(i as f32, now, 0.14);
            self.sounds.push("xam/btn_focusG".into());
        }
    }

    /// A click on button `i`: A when it has the focus.
    pub fn click(&mut self, i: usize, now: f64) {
        if i == self.focus {
            self.pad(PadEvent::A, now);
        } else {
            self.set_focus(i, now);
        }
    }

    /// The buttons' top (the 360's units): rows of 28 that end at the blade's foot (410).
    fn top(&self) -> f32 {
        410.0 - 28.0 * self.buttons.len() as f32
    }

    /// The button under (x, y) in design units.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let v = View { zoom: 1.0 };
        (0..self.buttons.len()).find(|i| {
            let p0 = v.pt(ux(243.0), uy(self.top() + 28.0 * *i as f32));
            let p1 = v.pt(ux(243.0) + uu(365.0), uy(self.top() + 28.0 * (*i as f32 + 1.0)));
            x >= p0.x && x < p1.x && y >= p0.y && y < p1.y
        })
    }

    /// guide.cpp draw_box (the 360 layout) in the Xbox 360 theme, or with `flat` in the Guide's dark colours, `now` on the dash's clock.
    pub fn draw(&self, s: &crate::art::Surface, now: f64, flat: Option<&crate::theme::Guide>) {
        // theme.cpp: the dark themes' PANEL_HI/LO are PANEL, SIDE_HI/LO PANE, TEXT and SIDE_TEXT white, no EMBOSS
        const WHITE: crate::art::Rgba = crate::art::rgb(255, 255, 255);
        let (side, side_text, panel, muted, rule, accent, ink, text) = match flat {
            Some(g) => (
                (g.n.pane, g.n.pane),
                WHITE,
                (g.n.pane, g.n.pane),
                g.n.muted,
                g.n.line,
                g.accent,
                g.ink,
                WHITE,
            ),
            None => (
                (x360::SIDE_HI, x360::SIDE_LO),
                x360::SIDE_TEXT,
                (x360::PANEL_HI, x360::PANEL_LO),
                x360::MUTED,
                x360::LINE,
                x360::ACCENT,
                x360::INK,
                x360::TEXT,
            ),
        };
        let since = self.at.map_or(0.0, |a| (now - a) as f32);
        let k = ease_guide((since / 0.2).clamp(0.0, 1.0));
        // what is under it dims, as it does under the Guide
        s.fill(s.visible(), [0, 0, 0, (ui::DIM as f32 * k) as u8], 1.0);
        let v = View { zoom: 0.96 + 0.04 * k };
        if flat.is_some() {
            // canvas B4: one flat square panel in PANE from the title's top to the blade's foot, its edges flush; no band, no blade
            // edge a unit further out, no shadow
            let (p0, p1) = (v.pt(ux(243.0), uy(30.0)), v.pt(ux(608.0), uy(411.0)));
            ui::vertical(s, p0, p1, alpha(side.0, k), alpha(side.0, k));
        } else {
            ui::vertical(
                s,
                v.pt(ux(243.0), uy(30.0)),
                v.pt(ux(608.0), uy(60.0)),
                alpha(side.0, k),
                alpha(side.1, k),
            );
        }
        // title, text, buttons and legend share one left edge, 261 (the Guide had the title at 270 and the legend at 240; aligned on the
        // user's word, 2026-11-16, here and in guide.cpp draw_box)
        let t = v.pt(ux(261.0), uy(45.5));
        ui::text_fit(s, v.sz(uu(16.0)), t.x, t.y, v.sz(uu(330.0)), alpha(side_text, k), &self.title);
        if flat.is_none() {
            let (b0, b1) = (v.pt(ux(242.0), uy(60.0)), v.pt(ux(608.0), uy(411.0)));
            ui::blade_shadow(s, b0, b1, v.sz(uu(1.0)), k);
            ui::vertical(s, b0, b1, alpha(panel.0, k), alpha(panel.1, k));
        }
        let top = uy(self.top());
        // the text, in the room above the buttons
        ui::wrapped(
            s,
            &v,
            uu(16.0),
            19.75 / 16.0,
            ux(261.0),
            uy(74.0),
            uu(330.0),
            top - uy(74.0) - uu(4.0),
            alpha(muted, k),
            &self.text,
        );
        let line = |y: f32| {
            let (p0, p1) = (v.pt(ux(243.0), y - 0.5), v.pt(ux(608.0), y - 0.5));
            ui::vertical(
                s,
                Pos2::new(p0.x, p0.y - v.sz(0.5)),
                Pos2::new(p1.x, p1.y + v.sz(0.5)),
                alpha(rule, k),
                alpha(rule, k),
            );
        };
        line(top);
        // option_list: rows 28 high from (243, top), 365 wide, the bar on the focused row, a line under every other row
        let (x, w, row_h, text_px, pad) = (ux(243.0), uu(365.0), uu(28.0), uu(16.0), uu(18.0));
        let by = top + self.bar.value(now) * row_h;
        ui::vertical(s, v.pt(x, by), v.pt(x + w, by + row_h), alpha(accent, k), alpha(accent, k));
        for (i, label) in self.buttons.iter().enumerate() {
            let y = top + i as f32 * row_h;
            let cy = y + row_h * 0.5;
            if i != self.focus {
                line(y + row_h);
            }
            let p = v.pt(x + pad, cy);
            let max_w = v.sz(w - 2.0 * pad);
            if i == self.focus {
                ui::text_fit(s, v.sz(text_px), p.x, p.y, max_w, alpha(ink, k), label);
            } else if flat.is_some() {
                ui::text_fit(s, v.sz(text_px), p.x, p.y, max_w, alpha(text, k), label);
            } else {
                ui::row_text(s, v.sz(text_px), p.x, p.y, max_w, alpha(text, k), label, v.sz(uu(1.0)), k);
            }
        }
        if flat.is_some() {
            let rings = [
                ("A", self.legend[0].as_str(), crate::encore::key_ring("A")),
                ("B", self.legend[1].as_str(), crate::encore::key_ring("B")),
            ];
            ui::hint_bar_rings(s, &v, ux(261.0), uy(424.0), &rings, k);
        } else {
            ui::hint_bar(
                s,
                &v,
                ux(261.0),
                uy(424.0),
                &[("A", &self.legend[0], x360::RING_A), ("B", &self.legend[1], x360::RING_B)],
                k,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(n: usize) -> MessageBox {
        MessageBox::new(
            "t",
            "Title",
            "Text",
            (0..n).map(|i| format!("B{i}")).collect(),
            ["Select".into(), "Back".into()],
        )
    }

    #[test]
    fn the_buttons_are_28_unit_rows_ending_at_the_blades_foot() {
        assert_eq!(boxed(1).top(), 382.0);
        assert_eq!(boxed(3).top(), 326.0);
        assert_eq!(boxed(0).buttons, ["OK"]);
    }

    /// guide.cpp handle: the focus is clamped, A answers with it, B with the last button; b3e32d1's sounds.
    #[test]
    fn up_down_clamp_a_answers_the_focus_and_b_the_last_button() {
        let mut b = boxed(3);
        b.pad(PadEvent::Up, 0.0);
        assert_eq!(b.focus(), 0);
        for _ in 0..4 {
            b.pad(PadEvent::Down, 0.0);
        }
        assert_eq!(b.focus(), 2);
        assert_eq!(b.sounds, ["xam/btn_focusG", "xam/btn_focusG"]);
        b.pad(PadEvent::Up, 0.0);
        b.pad(PadEvent::A, 0.0);
        assert_eq!(b.take_answer(), Some(Answer::Button(1)));
        assert!(b.sounds.ends_with(&["xam/btn_selectG".to_string()]));
        let mut b = boxed(2);
        b.pad(PadEvent::B, 0.0);
        assert_eq!(b.take_answer(), Some(Answer::Button(1)), "B is the last button");
        assert_eq!(b.sounds, ["xam/btn_backG"]);
    }

    #[test]
    fn it_grows_in_over_a_fifth_of_a_second() {
        let mut b = boxed(1);
        assert!(b.tick(5.0));
        assert!(b.tick(5.1));
        assert!(!b.tick(5.25));
    }
}

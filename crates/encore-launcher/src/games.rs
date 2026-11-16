//! My Games, as the canvas's MyGames board draws it: the title "my games" right-aligned at (684, 87) 500 wide in 24 pt Segoe Light, the
//! position under it in 14 pt, and a row of cases 219 x 300 from x 96, 231 apart, at y 178 (dark #181c22 with a #464e5a edge; a title the
//! launcher cannot run yet at 40 %), the name in bold and the state under each case. The focused case grows and casts its shadow as a hub
//! tile does (skin.xur btn_LiveTile's frames and cues), and the row slides when the focused case would leave the screen (the board shows
//! six cases running off its right edge; the slide is mine). Cover art is not in this repository: the case stays empty until art is
//! there.

use crate::art::{Al, Face, R, Rgba, Surface, r, rgb};
use crate::details::Game;
use crate::theme::Theme;
use crate::timeline::{Player, live_tile as lt};

const TITLE: R = r(684.0, 87.0, 500.0, 40.0);
const TITLE_PT: f32 = 24.0;
const COUNT: R = r(684.0, 127.0, 500.0, 22.0);
const COUNT_PT: f32 = 14.0;
const CASE_X: f32 = 96.0;
const CASE_PITCH: f32 = 231.0;
const CASE_Y: f32 = 178.0;
const CASE_W: f32 = 219.0;
const CASE_H: f32 = 300.0;
const CASE_FILL: Rgba = rgb(0x18, 0x1c, 0x22);
const CASE_EDGE: Rgba = rgb(0x46, 0x4e, 0x5a);
const CAPTION_PT: f32 = 12.0;
const UNAVAILABLE: f32 = 0.4;
/// The right edge the row keeps the focused case inside (the legend's left margin mirrored).
const RIGHT_EDGE: f32 = 1184.0;

/// One title: its name, the game Encore can run for it (None: not available yet).
pub struct Title {
    pub name: &'static str,
    pub game: Option<Game>,
}

/// The six titles, in the board's order.
pub fn titles() -> Vec<Title> {
    vec![
        Title {
            name: encore_fh2::NAME,
            game: Some(Game::Fh2),
        },
        Title {
            name: encore_fh3::NAME,
            game: Some(Game::Fh3),
        },
        Title {
            name: "Forza Horizon",
            game: None,
        },
        Title {
            name: "Forza Motorsport 4",
            game: None,
        },
        Title {
            name: "Forza Motorsport 5",
            game: None,
        },
        Title {
            name: "Forza Motorsport 6",
            game: None,
        },
    ]
}

pub struct Games {
    pub titles: Vec<Title>,
    /// Each title's state, as shown under its case.
    pub states: Vec<String>,
    pub focus: usize,
    players: Vec<Player<7>>,
    shift: f32,
    pressing: Option<usize>,
    pub sounds: Vec<String>,
    /// A title whose press finished (A: launch it).
    pub activated: Option<usize>,
    /// X on a title: its Game Details.
    pub details: Option<usize>,
    title: String,
    /// The position line for each focus ("1 of 6").
    positions: Vec<String>,
}

impl Games {
    pub fn new(states: Vec<String>, focus: usize, title: String, positions: Vec<String>) -> Games {
        let titles = titles();
        let focus = focus.min(titles.len() - 1);
        let players = titles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut p = Player::at_rest(if t.game.is_some() { lt::NORMAL } else { lt::NORMAL_DISABLE });
                if i == focus {
                    p.play(if t.game.is_some() { lt::INIT_FOCUS } else { lt::FOCUS_DISABLE }, &lt::TRACKS);
                }
                p
            })
            .collect();
        let mut g = Games {
            titles,
            states,
            focus,
            players,
            shift: 0.0,
            pressing: None,
            sounds: Vec::new(),
            activated: None,
            details: None,
            title,
            positions,
        };
        g.shift = g.target_shift();
        g
    }

    fn target_shift(&self) -> f32 {
        let right = CASE_X + self.focus as f32 * CASE_PITCH + CASE_W;
        (right - RIGHT_EDGE).max(0.0)
    }

    pub fn set_focus(&mut self, to: usize) {
        if to == self.focus || to >= self.titles.len() || self.pressing.is_some() {
            return;
        }
        let from = self.focus;
        let off = if self.titles[from].game.is_some() {
            lt::KILL_FOCUS
        } else {
            lt::KILL_FOCUS_DISABLE
        };
        self.players[from].play(off, &lt::TRACKS);
        let on = if self.titles[to].game.is_some() { lt::FOCUS } else { lt::FOCUS_DISABLE };
        self.players[to].play(on, &lt::TRACKS);
        if let Some(c) = lt::cue(on) {
            self.sounds.push(format!("cue/{c}"));
        }
        self.focus = to;
    }

    /// Left and right along the row (it does not wrap).
    pub fn step(&mut self, right: bool) {
        if right {
            self.set_focus(self.focus + 1);
        } else if self.focus > 0 {
            self.set_focus(self.focus - 1);
        }
    }

    pub fn press(&mut self) {
        if self.pressing.is_some() {
            return;
        }
        let i = self.focus;
        let available = self.titles[i].game.is_some();
        let seg = if available { lt::PRESS } else { lt::PRESS_DISABLE };
        self.players[i].play(seg, &lt::TRACKS);
        if let Some(c) = lt::cue(seg) {
            self.sounds.push(format!("cue/{c}"));
        }
        if available {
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
            self.activated = Some(i);
        }
        // the same slide the hub's pages use (k = 14/s)
        let target = self.target_shift();
        if (target - self.shift).abs() < 0.05 {
            self.shift = target;
        } else {
            self.shift += (target - self.shift) * (1.0 - (-14.0 * dt).exp());
            moving = true;
        }
        moving
    }

    fn case(&self, i: usize) -> R {
        r(CASE_X + i as f32 * CASE_PITCH - self.shift, CASE_Y, CASE_W, CASE_H)
    }

    /// The board's legend: A Launch, B Back, X Game Details.
    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("Legend_A.png", "button-launch"),
            ("Legend_B.png", "button-back"),
            ("Legend_X.png", "button-game-details"),
        ]
    }

    pub fn pad(&mut self, e: crate::pad::PadEvent) {
        use crate::pad::PadEvent as P;
        match e {
            P::Left => self.step(false),
            P::Right => self.step(true),
            P::Lb | P::Rb => {
                // one title, with the channel sound instead of the focus sound; nothing past the row's end
                let (before, queued) = (self.focus, self.sounds.len());
                self.step(e == P::Rb);
                if self.focus != before {
                    self.sounds.truncate(queued);
                    self.sounds.push(crate::sfx::channel(e == P::Rb).into());
                }
            }
            P::A => self.press(),
            P::X if self.titles[self.focus].game.is_some() => {
                self.sounds.push("cue/snd_buttonselect".into()); // legend_X
                self.details = Some(self.focus);
            }
            _ => {}
        }
    }

    pub fn click(&mut self, i: usize) {
        if self.focus == i {
            self.press();
        }
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.titles.len()).find(|&i| self.case(i).contains(x, y))
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let (title, count) = (self.title.as_str(), self.positions.get(self.focus).map(String::as_str).unwrap_or(""));
        s.text(title, TITLE, TITLE_PT, Face::Light, th.text, [0; 4], Al::End, Al::Center, alpha);
        s.text(count, COUNT, COUNT_PT, Face::Regular, th.text, [0; 4], Al::End, Al::Center, alpha);
        let mut order: Vec<usize> = (0..self.titles.len()).collect();
        order.sort_by_key(|i| *i == self.focus);
        for i in order {
            let v = self.players[i].values(&lt::TRACKS);
            let k = v[lt::I_SCALE];
            let rest = self.case(i);
            let b = rest.scaled(k, k);
            let a = alpha * if self.titles[i].game.is_some() { 1.0 } else { UNAVAILABLE };
            s.nine_scaled(
                "hubslotshadow.png",
                rest.grown(31.0).scaled(k, k),
                [31.0; 4],
                k,
                false,
                rgb(0, 0, 0),
                v[lt::I_SHADOW] * alpha,
            );
            s.fill(b, CASE_EDGE, a);
            s.fill(r(b.x + 1.0, b.y + 1.0, b.w - 2.0, b.h - 2.0), CASE_FILL, a);
            // the caption under the case drops a little further when the case is focused (board: 8 below, 20 focused)
            let pad = 8.0 + 12.0 * ((k - 1.0) / 0.08).clamp(0.0, 1.0);
            let y = rest.y + rest.h + pad;
            s.text(
                self.titles[i].name,
                r(rest.x, y, CASE_W + 40.0, 22.0),
                CAPTION_PT,
                Face::Regular,
                th.text,
                [15, 15, 15, 127],
                Al::Start,
                Al::Center,
                alpha,
            );
            s.text(
                &self.states[i],
                r(rest.x, y + 22.0, CASE_W, 22.0),
                CAPTION_PT,
                Face::Regular,
                th.text,
                [15, 15, 15, 127],
                Al::Start,
                Al::Center,
                alpha,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_slides_to_keep_the_last_case_on_screen() {
        let mut g = Games::new(vec![String::new(); 6], 0, String::new(), vec![String::new(); 6]);
        assert_eq!(g.target_shift(), 0.0);
        for _ in 0..5 {
            g.step(true);
        }
        assert_eq!(g.focus, 5);
        assert!((g.target_shift() - (96.0 + 5.0 * 231.0 + 219.0 - 1184.0)).abs() < 1e-3);
        g.step(true);
        assert_eq!(g.focus, 5, "the row does not wrap");
    }

    #[test]
    fn a_title_that_cannot_run_is_never_activated() {
        let mut g = Games::new(vec![String::new(); 6], 3, String::new(), vec![String::new(); 6]);
        g.press();
        for _ in 0..40 {
            g.tick(1.0 / 60.0);
        }
        assert_eq!(g.activated, None);
        assert_eq!(g.sounds.last().map(String::as_str), Some("cue/btn_InactiveSelect"));
    }
}

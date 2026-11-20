//! Play's progress, as the dash shows a game being installed: `dash\xzp34\InstallTitleScene.xur` (17559, `xurdump xur`), an 880 x 480 scene
//! on the settings lists' panel (form.rs ORIGIN, BackgroundPanel): `txt_MetaHead` 500 x 230 at (190, 50) in Label_BodyCentered (18 pt
//! (15, 18, 20) at 0.6, centred), `xuiProgressBar` 420 x 47 at (230, 289) in `prgbr_Common` (dash skin: its body at (-1, -1), the track
//! 390 x 22 at (14, 1), a gradient (199, 201, 203) -> (165, 168, 170) top to bottom; the fill `Bar_mid` from 1 to 390 wide as the value
//! goes 0 -> 100, (43, 51, 56) at the bottom -> (77, 88, 94) at the top), `txt_Percent` 450 x 32 at (215, 321) in Label_BodyCentered; the
//! legend's B is "Cancel" (`cancel_button`, legend_B).
//!
//! **[reconstruction]** The head is the game's name over the step under way; the bar and the percentage are the steps done (a download's
//! share counted into its step), as Encore's Play has no single total. B shows only while Play can still be cancelled (before the sign-in).

use encore_core::steps;

use crate::art::{Al, Face, Rgba, Surface, r, rgb};
use crate::details::Game;
use crate::form::{ORIGIN, PANEL};
use crate::theme::Theme;

const META: (f32, f32, f32, f32) = (190.0, 50.0, 500.0, 230.0);
const BAR: (f32, f32) = (230.0, 289.0);
/// The track inside the bar: (14, 1) inside its body, which sits at (-1, -1).
const TRACK: (f32, f32, f32, f32) = (13.0, 0.0, 390.0, 22.0);
const PERCENT: (f32, f32, f32, f32) = (215.0, 321.0, 450.0, 32.0);
const BODY_PT: f32 = 18.0;
const BODY_INK: Rgba = [15, 18, 20, 153];
const TRACK_STOPS: [(f32, Rgba); 2] = [(0.0, rgb(199, 201, 203)), (1.0, rgb(165, 168, 170))];
const FILL_STOPS: [(f32, Rgba); 2] = [(0.0, rgb(43, 51, 56)), (1.0, rgb(77, 88, 94))];

/// The steps of each game's Play, in its pack's order (Linux has Proton's before the sign-in).
pub fn steps_of(g: Game) -> &'static [&'static str] {
    let linux = !cfg!(windows);
    match g {
        Game::Fh2 if linux => &[
            steps::AZIMUTH,
            steps::SERVER,
            steps::SHIM,
            steps::ADDONS,
            steps::PROTON,
            steps::SIGN_IN,
            steps::CARS,
            steps::STARTING,
        ],
        Game::Fh2 => &[
            steps::AZIMUTH,
            steps::SERVER,
            steps::SHIM,
            steps::ADDONS,
            steps::SIGN_IN,
            steps::CARS,
            steps::STARTING,
        ],
        Game::Fh3 if linux => &[steps::AZIMUTH, steps::SERVER, steps::SHIM, steps::PROTON, steps::SIGN_IN, steps::STARTING],
        Game::Fh3 => &[steps::AZIMUTH, steps::SERVER, steps::SHIM, steps::SIGN_IN, steps::STARTING],
    }
}

pub struct Progress {
    pub game: Game,
    /// The game's name, and what the current step is called.
    pub name: String,
    pub step_text: String,
    step: usize,
    /// The current step's download share, 0..1.
    within: f32,
    /// B can still stop Play, and whether it already did.
    pub cancellable: bool,
    pub cancelled: bool,
    pub sounds: Vec<String>,
}

impl Progress {
    pub fn new(game: Game, name: String, first: String) -> Progress {
        Progress {
            game,
            name,
            step_text: first,
            step: 0,
            within: 0.0,
            cancellable: true,
            cancelled: false,
            sounds: vec![],
        }
    }

    /// Step `id` begins (its words already looked up).
    pub fn begin(&mut self, id: &str, text: String) {
        if let Some(i) = steps_of(self.game).iter().position(|s| *s == id) {
            self.step = i;
        }
        self.within = 0.0;
        self.step_text = text;
        let sign_in = steps_of(self.game).iter().position(|s| *s == steps::SIGN_IN).unwrap_or(usize::MAX);
        self.cancellable = self.step < sign_in && !self.cancelled;
    }

    pub fn bytes(&mut self, done: u64, total: u64) {
        if total > 0 {
            self.within = (done as f32 / total as f32).clamp(0.0, 1.0);
        }
    }

    /// B: Play is to stop. -> whether it can.
    pub fn cancel(&mut self) -> bool {
        if !self.cancellable {
            return false;
        }
        self.cancelled = true;
        self.cancellable = false;
        true
    }

    /// The bar's value, 0..100.
    pub fn value(&self) -> f32 {
        let n = steps_of(self.game).len() as f32;
        ((self.step as f32 + self.within) / n * 100.0).clamp(0.0, 100.0)
    }

    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        if self.cancellable {
            vec![("Legend_B.png", "button-cancel")]
        } else {
            vec![]
        }
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        let (ox, oy) = ORIGIN;
        s.gradient(r(ox, oy, PANEL.0, PANEL.1), th.form_panel, -90.0, alpha);
        let ink = if th.x360 { BODY_INK } else { th.form_meta };
        let (mx, my, mw, mh) = META;
        let head = format!("{}\n{}", self.name, self.step_text);
        let font = s.font(BODY_PT, Face::Regular);
        let mut job = eframe::egui::text::LayoutJob::simple(head, font, crate::art::colour(ink, alpha), mw * s.s);
        job.halign = eframe::egui::Align::Center;
        let g = s.p.layout_job(job);
        let gh = g.size().y / s.s;
        s.p.galley(
            s.pos(ox + mx + mw / 2.0, oy + my + (mh - gh) / 2.0),
            g,
            eframe::egui::Color32::TRANSPARENT,
        );
        let (bx, by) = (ox + BAR.0 + TRACK.0, oy + BAR.1 + TRACK.1);
        s.gradient(r(bx, by, TRACK.2, TRACK.3), &TRACK_STOPS, -90.0, alpha);
        let v = self.value();
        if v > 0.0 {
            // Bar_mid: hidden at 0, 3.9 wide at 1, 390 at 100
            let w = 3.9 + (TRACK.2 - 3.9) * (v - 1.0).max(0.0) / 99.0;
            s.gradient(r(bx, by, w, TRACK.3), &FILL_STOPS, 90.0, alpha);
        }
        let (px, py, pw, ph) = PERCENT;
        s.text(
            &format!("{:.0} %", v),
            r(ox + px, oy + py, pw, ph),
            BODY_PT,
            Face::Regular,
            ink,
            [0, 0, 0, 0],
            Al::Center,
            Al::Center,
            alpha,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_counts_the_steps_and_a_download_inside_its_step() {
        // 7 steps on Windows, 8 elsewhere (Proton's or CrossOver's)
        let n = steps_of(Game::Fh2).len() as f32;
        let mut p = Progress::new(Game::Fh2, "Forza Horizon 2".into(), String::new());
        assert_eq!(p.value(), 0.0);
        p.begin(steps::SHIM, "x".into());
        assert!((p.value() - 2.0 / n * 100.0).abs() < 1e-3);
        p.bytes(50, 100);
        assert!((p.value() - 2.5 / n * 100.0).abs() < 1e-3);
        p.begin(steps::STARTING, "x".into());
        assert!((p.value() - (n - 1.0) / n * 100.0).abs() < 1e-3);
    }

    #[test]
    fn b_cancels_only_before_the_sign_in_and_only_once() {
        let mut p = Progress::new(Game::Fh3, "Forza Horizon 3".into(), String::new());
        p.begin(steps::SERVER, "x".into());
        assert_eq!(p.legend(), [("Legend_B.png", "button-cancel")]);
        assert!(p.cancel());
        assert!(!p.cancel() && p.legend().is_empty());
        let mut p = Progress::new(Game::Fh2, String::new(), String::new());
        p.begin(steps::SIGN_IN, "x".into());
        assert!(!p.cancel(), "the server holds a session from the sign-in on");
        assert!(p.legend().is_empty());
    }
}

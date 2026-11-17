//! A screen open over the hub: a settings list (form.rs) Game Details (details.rs), My Games (games.rs) or an account flow on the HUD
//! (firstrun.rs). The dash keeps a stack of them and talks to the top one through this.

use crate::art::Surface;
use crate::details::Details;
use crate::firstrun::Flow;
use crate::form::Form;
use crate::games::Games;
use crate::pad::PadEvent;
use crate::progress::Progress;
use crate::theme::Theme;

pub enum Screen {
    Form(Box<Form>),
    Details(Box<Details>),
    MyGames(Box<Games>),
    Flow(Box<Flow>),
    /// Play preparing (progress.rs).
    Progress(Box<Progress>),
}

impl Screen {
    pub fn tag(&self) -> String {
        match self {
            Screen::Form(f) => f.tag.clone(),
            Screen::Details(d) => d.tag(),
            Screen::MyGames(_) => "mygames".into(),
            Screen::Flow(_) => "flow".into(),
            Screen::Progress(_) => "progress".into(),
        }
    }

    /// A HUD scene: drawn over the screen under it (or the hub), with its own blade opening and closing instead of the dash's screen
    /// change.
    pub fn overlay(&self) -> bool {
        matches!(self, Screen::Flow(_))
    }

    pub fn flow_mut(&mut self) -> Option<&mut Flow> {
        match self {
            Screen::Flow(f) => Some(f.as_mut()),
            _ => None,
        }
    }

    pub fn form(&self) -> Option<&Form> {
        match self {
            Screen::Form(f) => Some(f.as_ref()),
            _ => None,
        }
    }

    pub fn form_mut(&mut self) -> Option<&mut Form> {
        match self {
            Screen::Form(f) => Some(f.as_mut()),
            _ => None,
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        match self {
            Screen::Form(f) => f.tick(dt),
            Screen::Details(d) => d.tick(dt),
            Screen::MyGames(g) => g.tick(dt),
            Screen::Flow(f) => f.tick(dt),
            Screen::Progress(_) => false,
        }
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        match self {
            Screen::Form(f) => f.draw(s, th, alpha),
            Screen::Details(d) => d.draw(s, th, alpha),
            Screen::MyGames(g) => g.draw(s, th, alpha),
            Screen::Flow(f) => f.draw(s, th, alpha),
            Screen::Progress(p) => p.draw(s, th, alpha),
        }
    }

    /// The legend's buttons: (picture, message id); an empty id puts the next picture right after this one (LB RB Switch). A HUD
    /// scene draws its own (hud.rs).
    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        match self {
            Screen::Form(f) => f.legend.clone(),
            Screen::Details(d) => d.legend(),
            Screen::MyGames(g) => g.legend(),
            Screen::Flow(_) => Vec::new(),
            Screen::Progress(p) => p.legend(),
        }
    }

    /// The sounds to play, by pack name.
    pub fn take_sounds(&mut self) -> Vec<String> {
        std::mem::take(match self {
            Screen::Form(f) => &mut f.sounds,
            Screen::Details(d) => &mut d.sounds,
            Screen::MyGames(g) => &mut g.sounds,
            Screen::Flow(f) => &mut f.sounds,
            Screen::Progress(p) => &mut p.sounds,
        })
    }

    /// What is under (x, y) in design units: a row, a key, or an item of a board.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        match self {
            Screen::Form(f) => f.hit(x, y),
            Screen::Details(d) => d.hit(x, y),
            Screen::MyGames(g) => g.hit(x, y),
            Screen::Flow(f) => f.hit(x, y),
            Screen::Progress(_) => None,
        }
    }

    /// The pointer moved onto item `i`.
    pub fn hover(&mut self, i: usize) {
        match self {
            Screen::Form(f) => f.set_focus(i),
            Screen::Details(d) => d.hover(i),
            Screen::MyGames(g) => g.set_focus(i),
            Screen::Flow(f) => f.hover(i),
            Screen::Progress(_) => {}
        }
    }

    /// A click on item `i`: A when it has the focus.
    pub fn click(&mut self, i: usize) {
        match self {
            Screen::Form(f) => {
                if f.focus == i {
                    f.press();
                }
            }
            Screen::Details(d) => d.click(i),
            Screen::MyGames(g) => g.click(i),
            Screen::Flow(f) => f.click(i),
            Screen::Progress(_) => {}
        }
    }

    /// A button or key other than B (the dash takes B, and X on a folder list).
    pub fn pad(&mut self, e: PadEvent) {
        match self {
            Screen::Form(f) => match e {
                PadEvent::Up => f.step(false),
                PadEvent::Down => f.step(true),
                PadEvent::Left => f.side(false),
                PadEvent::Right => f.side(true),
                PadEvent::A => f.press(),
                _ => {}
            },
            Screen::Details(d) => d.pad(e),
            Screen::MyGames(g) => g.pad(e),
            Screen::Flow(f) => f.pad(e),
            Screen::Progress(_) => {}
        }
    }
}

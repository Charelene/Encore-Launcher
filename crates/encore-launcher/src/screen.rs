//! A screen open over the hub: a settings list (form.rs) Game Details (details.rs), My Games (games.rs), an account flow on the HUD
//! (firstrun.rs), Play's progress (progress.rs), a game's lobbies (lobbies.rs) or the avatar editor (avatar.rs). The dash keeps a stack of
//! them and talks to the top one through this.

use crate::art::Surface;
use crate::details::Details;
use crate::firstrun::Flow;
use crate::form::Form;
use crate::games::Games;
use crate::lobbies::Lobbies;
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
    /// A game's lobbies (lobbies.rs): the HUD's blade over the hub, or in the Encore look a page.
    Lobbies(Box<Lobbies>),
    /// The avatar editor (avatar.rs): the whole window, drawn and driven by the dash outside the methods here, which have nothing to do
    /// for it (it reads the pad, the keys and the mouse itself, draws its own legend and plays its own sounds).
    Avatar(Box<crate::avatar::Avatar>),
}

impl Screen {
    pub fn tag(&self) -> String {
        match self {
            Screen::Form(f) => f.tag.clone(),
            Screen::Details(d) => d.tag(),
            Screen::MyGames(_) => "mygames".into(),
            Screen::Flow(_) => "flow".into(),
            Screen::Progress(_) => "progress".into(),
            Screen::Lobbies(_) => "lobbies".into(),
            Screen::Avatar(_) => "avatar".into(),
        }
    }

    /// A HUD scene: drawn over the screen under it (or the hub), with its own blade opening and closing instead of the dash's screen
    /// change.
    pub fn overlay(&self) -> bool {
        match self {
            Screen::Flow(_) => true,
            // the launcher's own Lobbies: the HUD's blade over the hub in the Xbox 360 look, a page of its own in the Encore look (board 28)
            Screen::Lobbies(p) => !p.encore,
            _ => false,
        }
    }

    pub fn flow_mut(&mut self) -> Option<&mut Flow> {
        match self {
            Screen::Flow(f) => Some(f.as_mut()),
            _ => None,
        }
    }

    /// A HUD scene's keyboard has the keys: the dash sends what is typed on the physical one there.
    pub fn typing(&self) -> bool {
        match self {
            Screen::Flow(f) => f.typing(),
            _ => false,
        }
    }

    pub fn type_text(&mut self, t: &str) {
        if let Screen::Flow(f) = self {
            f.type_text(t);
        }
    }

    pub fn backspace(&mut self) {
        if let Screen::Flow(f) = self {
            f.backspace();
        }
    }

    pub fn enter(&mut self) {
        if let Screen::Flow(f) = self {
            f.enter();
        }
    }

    /// B on a HUD scene or the Lobbies: it goes back itself (a scene or a lobby, or it closes). -> whether this screen took it.
    pub fn hud_back(&mut self) -> bool {
        match self {
            Screen::Flow(f) => f.back(),
            Screen::Lobbies(p) => p.back(),
            _ => return false,
        }
        true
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
            Screen::Lobbies(p) => p.tick(dt),
            Screen::Avatar(_) => true,
        }
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        match self {
            Screen::Form(f) => f.draw(s, th, alpha),
            Screen::Details(d) => d.draw(s, th, alpha),
            Screen::MyGames(g) => g.draw(s, th, alpha),
            Screen::Flow(f) => f.draw(s, th, alpha),
            Screen::Progress(p) => p.draw(s, th, alpha),
            Screen::Lobbies(p) => p.draw(s, th, alpha),
            Screen::Avatar(_) => {}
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
            Screen::Lobbies(_) | Screen::Avatar(_) => Vec::new(),
        }
    }

    /// The sounds to play, by pack name.
    pub fn take_sounds(&mut self) -> Vec<String> {
        std::mem::take(match self {
            Screen::Avatar(_) => return Vec::new(),
            Screen::Form(f) => &mut f.sounds,
            Screen::Details(d) => &mut d.sounds,
            Screen::MyGames(g) => &mut g.sounds,
            Screen::Flow(f) => &mut f.sounds,
            Screen::Progress(p) => &mut p.sounds,
            Screen::Lobbies(p) => &mut p.sounds,
        })
    }

    /// What is under (x, y) in design units: a row, a key, or an item of a board.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        match self {
            Screen::Form(f) => f.hit(x, y),
            Screen::Details(d) => d.hit(x, y),
            Screen::MyGames(g) => g.hit(x, y),
            Screen::Flow(f) => f.hit(x, y),
            Screen::Progress(_) | Screen::Avatar(_) => None,
            Screen::Lobbies(p) => p.hit(x, y),
        }
    }

    /// The pointer moved onto item `i`.
    pub fn hover(&mut self, i: usize) {
        match self {
            Screen::Form(f) => f.set_focus(i),
            Screen::Details(d) => d.hover(i),
            Screen::MyGames(g) => g.set_focus(i),
            Screen::Flow(f) => f.hover(i),
            Screen::Lobbies(p) => p.hover(i),
            Screen::Progress(_) | Screen::Avatar(_) => {}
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
            Screen::Lobbies(p) => p.click(i),
            Screen::Progress(_) | Screen::Avatar(_) => {}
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
            Screen::Lobbies(p) => p.pad(e),
            Screen::Progress(_) | Screen::Avatar(_) => {}
        }
    }
}

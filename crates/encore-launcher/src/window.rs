//! The window's own frame: the window has none (dash.rs opens it undecorated), so the dash draws minimize, maximize or restore and close
//! at its top right, is moved by dragging the band above the page selector (a double-click there maximizes or restores), and is resized
//! from its edges. Only the mouse uses them; the pad and the keys never reach them.
//!
//! The buttons are Windows' own caption buttons: 46 x 32 at 96 dpi with a 10-pixel glyph (in points here, so they follow the display's
//! scale, not the dash's), the glyphs Windows draws them with (Segoe Fluent Icons, or Segoe MDL2 Assets before Windows 11: ChromeMinimize
//! U+E921, ChromeMaximize U+E922, ChromeRestore U+E923, ChromeClose U+E8BB), in the theme's ink. Without that font the same shapes are
//! drawn as one-pixel lines.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Align2, CursorIcon, FontFamily, FontId, Pos2, Rect, ResizeDirection, Stroke, Vec2, ViewportCommand};

use crate::art::{Surface, colour};
use crate::theme::Theme;

/// A button and its glyph, in points.
const BUTTON: (f32, f32) = (46.0, BUTTON_HEIGHT);
/// The buttons' height (points): the hold ring goes under them (dash/guide.rs).
pub const BUTTON_HEIGHT: f32 = 32.0;
const GLYPH: f32 = 10.0;
/// The band the window is moved by: from the window's top down to here (design units), just above the page selector (y 97).
const BAND: f32 = 90.0;
/// How near an edge (points) the pointer resizes the window.
const EDGE: f32 = 5.0;
/// The window's title, drawn where Windows puts a caption's.
const TITLE: &str = "Encore Launcher";
const TITLE_SIZE: f32 = 12.0;
const TITLE_INSET: f32 = 12.0;
/// The family the caption glyph font is added as.
pub const ICON_FAMILY: &str = "caption-icons";

/// Whether the caption glyph font was found (dash.rs adds it).
pub static ICONS: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
}

impl Button {
    /// `--hover <name>` (screenshots): min, max, close.
    pub fn named(s: &str) -> Option<Button> {
        match s {
            "min" => Some(Button::Minimize),
            "max" => Some(Button::Maximize),
            "close" => Some(Button::Close),
            _ => None,
        }
    }
}

/// What the pointer is over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    /// The dash itself.
    Dash,
    /// The band the window is moved by.
    Band,
    Button(Button),
    Edge(ResizeDirection),
}

/// What a drag on the band is doing.
#[derive(Default)]
pub struct State {
    /// The primary button went down on the band.
    band_press: bool,
    /// The window is being moved.
    moving: bool,
}

/// Steam's Gaming Mode: Encore started from Steam's gamepad interface, as a Steam Deck runs everything (gamescope gives its programs
/// GAMESCOPE_WAYLAND_DISPLAY; Steam's gamepad interface gives SteamGamepadUI=1, also in Big Picture on a desktop). The dash is then the
/// whole screen and the pad drives it: it opens full screen and the pointer hides while the mouse is still (dash.rs Both).
pub fn gaming_mode() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| gaming_mode_of(|k| std::env::var(k).ok()))
}

fn gaming_mode_of(var: impl Fn(&str) -> Option<String>) -> bool {
    var("GAMESCOPE_WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) || var("SteamGamepadUI").is_some_and(|v| v == "1")
}

/// How long the pointer stays after the mouse last moved, in Gaming Mode.
pub const POINTER_IDLE: std::time::Duration = std::time::Duration::from_secs(3);

/// The caption glyph font: Segoe Fluent Icons (Windows 11), else Segoe MDL2 Assets (Windows 10). -> its bytes.
pub fn icon_font() -> Option<Vec<u8>> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    ["SegoeIcons.ttf", "segmdl2.ttf"].iter().find_map(|f| std::fs::read(dir.join(f)).ok())
}

/// The three buttons at the window's top right, in points.
fn buttons(full: Rect) -> [(Button, Rect); 3] {
    let (w, h) = BUTTON;
    let at = |n: f32| Rect::from_min_size(Pos2::new(full.right() - n * w, full.top()), Vec2::new(w, h));
    [(Button::Minimize, at(3.0)), (Button::Maximize, at(2.0)), (Button::Close, at(1.0))]
}

fn spot(s: &Surface, full: Rect, maximized: bool, p: Pos2) -> Spot {
    if !maximized {
        let (l, rt) = (p.x - full.left() < EDGE, full.right() - p.x < EDGE);
        let (t, b) = (p.y - full.top() < EDGE, full.bottom() - p.y < EDGE);
        let dir = match (l, rt, t, b) {
            (true, _, true, _) => Some(ResizeDirection::NorthWest),
            (_, true, true, _) => Some(ResizeDirection::NorthEast),
            (true, _, _, true) => Some(ResizeDirection::SouthWest),
            (_, true, _, true) => Some(ResizeDirection::SouthEast),
            (true, ..) => Some(ResizeDirection::West),
            (_, true, ..) => Some(ResizeDirection::East),
            (_, _, true, _) => Some(ResizeDirection::North),
            (_, _, _, true) => Some(ResizeDirection::South),
            _ => None,
        };
        if let Some(d) = dir {
            return Spot::Edge(d);
        }
    }
    if let Some((b, _)) = buttons(full).into_iter().find(|(_, a)| a.contains(p)) {
        return Spot::Button(b);
    }
    if s.design(p).1 < BAND { Spot::Band } else { Spot::Dash }
}

/// Draws the buttons (the one under the pointer, or `hover`, lit in the theme's focus colour). -> what the pointer is over.
pub fn draw(s: &Surface, th: &Theme, ctx: &egui::Context, full: Rect, pointer: Option<Pos2>, hover: Option<Button>) -> Spot {
    // full screen: no caption, no buttons, no edges to resize by (F11 or Alt+Enter leave it)
    if ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
        return Spot::Dash;
    }
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let at = pointer.map_or(Spot::Dash, |p| spot(s, full, maximized, p));
    let px = 1.0 / ctx.pixels_per_point();
    // the window's title at its top left, as Windows sets a caption: Segoe UI 9 pt (12 points), 12 in, centred on the buttons' height
    let family = if s.art.segoe {
        FontFamily::Name("regular".into())
    } else {
        FontFamily::Proportional
    };
    s.p.text(
        Pos2::new(full.left() + TITLE_INSET, full.top() + BUTTON.1 / 2.0),
        Align2::LEFT_CENTER,
        TITLE,
        FontId::new(TITLE_SIZE, family),
        colour(th.text, 1.0),
    );
    for (b, a) in buttons(full) {
        let lit = at == Spot::Button(b) || hover == Some(b);
        if lit {
            s.p.rect_filled(a, 0.0, colour(th.form_bar, 1.0));
        }
        let ink = colour(if lit { th.form_ink_focus } else { th.text }, 1.0);
        let c = a.center();
        if ICONS.load(Ordering::Relaxed) {
            let glyph = match b {
                Button::Minimize => '\u{E921}',
                Button::Maximize if maximized => '\u{E923}',
                Button::Maximize => '\u{E922}',
                Button::Close => '\u{E8BB}',
            };
            let font = FontId::new(GLYPH, FontFamily::Name(ICON_FAMILY.into()));
            s.p.text(c, Align2::CENTER_CENTER, glyph, font, ink);
            continue;
        }
        // the same shapes in one-pixel lines, on the pixel grid
        let stroke = Stroke::new(px, ink);
        let snap = |v: f32| (v / px).round() * px + px / 2.0;
        let (x0, y0) = (snap(c.x - GLYPH / 2.0), snap(c.y - GLYPH / 2.0));
        let (x1, y1) = (x0 + GLYPH, y0 + GLYPH);
        let p = |x: f32, y: f32| Pos2::new(x, y);
        let line = |a: Pos2, b: Pos2| s.p.line_segment([a, b], stroke);
        match b {
            Button::Minimize => {
                let y = snap(c.y);
                line(p(x0, y), p(x1, y));
            }
            Button::Maximize if maximized => {
                // the front box, and the back one's top and right edges
                s.p.rect_stroke(
                    Rect::from_min_max(p(x0, y0 + 2.0), p(x1 - 2.0, y1)),
                    0.0,
                    stroke,
                    egui::StrokeKind::Middle,
                );
                line(p(x0 + 2.0, y0 + 2.0), p(x0 + 2.0, y0));
                line(p(x0 + 2.0, y0), p(x1, y0));
                line(p(x1, y0), p(x1, y1 - 2.0));
                line(p(x1, y1 - 2.0), p(x1 - 2.0, y1 - 2.0));
            }
            Button::Maximize => {
                s.p.rect_stroke(Rect::from_min_max(p(x0, y0), p(x1, y1)), 0.0, stroke, egui::StrokeKind::Middle);
            }
            Button::Close => {
                line(p(x0, y0), p(x1, y1));
                line(p(x1, y0), p(x0, y1));
            }
        }
    }
    at
}

/// What the mouse does to the window at `at`: a click on a button, a press on an edge (resize), a drag or a double-click on the band.
pub fn act(ctx: &egui::Context, at: Spot, st: &mut State) {
    let (pressed, clicked, double, down, dragging, maximized) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_clicked(),
            i.pointer.button_double_clicked(egui::PointerButton::Primary),
            i.pointer.primary_down(),
            i.pointer.is_decidedly_dragging(),
            i.viewport().maximized.unwrap_or(false),
        )
    });
    if let Spot::Edge(d) = at {
        ctx.set_cursor_icon(match d {
            ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
            ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
            ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
            ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
        });
        if pressed {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
    if pressed {
        st.band_press = at == Spot::Band;
    }
    if !down {
        st.band_press = false;
        st.moving = false;
    }
    // the window moves once the press has become a drag, so a double-click stays a double-click
    if st.band_press && dragging && !st.moving {
        st.moving = true;
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    match at {
        Spot::Band if double => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
        Spot::Button(b) if clicked => ctx.send_viewport_cmd(match b {
            Button::Minimize => ViewportCommand::Minimized(true),
            Button::Maximize => ViewportCommand::Maximized(!maximized),
            Button::Close => ViewportCommand::Close,
        }),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// gamescope (a Deck's Gaming Mode, or gamescope on a desktop) or Steam's gamepad interface is Gaming Mode; a desktop Steam, or
    /// none, is not.
    #[test]
    fn gaming_mode_is_gamescope_or_steams_gamepad_interface() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        assert!(gaming_mode_of(env(&[("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0")])));
        assert!(gaming_mode_of(env(&[("SteamGamepadUI", "1"), ("SteamAppId", "3290035370")])));
        assert!(!gaming_mode_of(env(&[("SteamAppId", "3290035370"), ("SteamGamepadUI", "0")])));
        assert!(!gaming_mode_of(env(&[("GAMESCOPE_WAYLAND_DISPLAY", "")])));
        assert!(!gaming_mode_of(env(&[])));
    }
}

//! The window's own frame: the window has none (dash.rs opens it undecorated), so the dash draws minimize, maximize or restore and close
//! at its top right, is moved by dragging the band above the page selector (a double-click there maximizes or restores), and is resized
//! from its edges. Only the mouse uses them; the pad and the keys never reach them.
//!
//! The close and maximize glyphs are the 360's own pictures (dash `ico_40x_Close.png`, `ico_32x_FullScreen.png`); the pack has no
//! minimize or restore glyph, so those are plain shapes (a bar, two overlapping boxes), drawn in the same ink.

use eframe::egui::{self, CursorIcon, Pos2, Rect, ResizeDirection, Stroke, ViewportCommand};

use crate::art::{R, Surface, colour, r};
use crate::theme::Theme;

/// A button, in design units (it scales with the dash), and its glyph.
const BUTTON: (f32, f32) = (46.0, 32.0);
const GLYPH: f32 = 16.0;
/// The band the window is moved by: from the window's top down to here (design units), just above the page selector (y 97).
const BAND: f32 = 90.0;
/// How near an edge (points) the pointer resizes the window.
const EDGE: f32 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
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

/// The three buttons at the window's top right (the visible part of the design plane).
fn buttons(view: R) -> [(Button, R); 3] {
    let (w, h) = BUTTON;
    let right = view.x + view.w;
    [
        (Button::Minimize, r(right - 3.0 * w, view.y, w, h)),
        (Button::Maximize, r(right - 2.0 * w, view.y, w, h)),
        (Button::Close, r(right - w, view.y, w, h)),
    ]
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
    let (x, y) = s.design(p);
    if let Some((b, _)) = buttons(s.visible()).into_iter().find(|(_, a)| a.contains(x, y)) {
        return Spot::Button(b);
    }
    if y < BAND { Spot::Band } else { Spot::Dash }
}

/// Draws the buttons (the one under the pointer lit in the theme's focus colour). -> what the pointer is over.
pub fn draw(s: &Surface, th: &Theme, ctx: &egui::Context, full: Rect, pointer: Option<Pos2>) -> Spot {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let at = pointer.map_or(Spot::Dash, |p| spot(s, full, maximized, p));
    for (b, a) in buttons(s.visible()) {
        let lit = at == Spot::Button(b);
        if lit {
            s.fill(a, th.form_bar, 1.0);
        }
        let (ink, alpha) = if lit { (th.form_ink_focus, 1.0) } else { (th.text, 0.8) };
        let g = r(a.x + (a.w - GLYPH) / 2.0, a.y + (a.h - GLYPH) / 2.0, GLYPH, GLYPH);
        let stroke = Stroke::new(1.5 * s.s, colour(ink, alpha));
        let picture = |name: &str| {
            let there = s.art.tex(&s.ctx, name).is_some();
            if there {
                s.image(name, g, ink, alpha);
            }
            there
        };
        match b {
            Button::Minimize => s.fill(r(g.x + 2.0, g.y + GLYPH / 2.0, GLYPH - 4.0, 1.5), ink, alpha),
            Button::Maximize if maximized => {
                // restore: two boxes, one behind the other
                let back = r(g.x + 5.0, g.y + 2.0, GLYPH - 7.0, GLYPH - 7.0);
                let front = r(g.x + 2.0, g.y + 5.0, GLYPH - 7.0, GLYPH - 7.0);
                s.p.rect_stroke(s.rect(back), 0.0, stroke, egui::StrokeKind::Inside);
                s.fill(front, th.form_bar, if lit { 1.0 } else { 0.0 });
                s.p.rect_stroke(s.rect(front), 0.0, stroke, egui::StrokeKind::Inside);
            }
            Button::Maximize => {
                if !picture("ico_32x_FullScreen.png") {
                    s.p.rect_stroke(s.rect(g.grown(-2.0)), 0.0, stroke, egui::StrokeKind::Inside);
                }
            }
            Button::Close => {
                if !picture("ico_40x_Close.png") {
                    let q = g.grown(-3.0);
                    s.p.line_segment([s.pos(q.x, q.y), s.pos(q.x + q.w, q.y + q.h)], stroke);
                    s.p.line_segment([s.pos(q.x + q.w, q.y), s.pos(q.x, q.y + q.h)], stroke);
                }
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

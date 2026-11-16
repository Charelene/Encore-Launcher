//! A line of text to type (a gamertag, a recovery code), on the settings lists' panel (form.rs): the screen's title as their header, the
//! line where their first row sits in its focused look, a caret after the text, and the right panel's text for what the line is
//! waiting on or what went wrong. Typed from the keyboard (Enter is A, Escape is B); the pad's A and B do the same.

use crate::art::{Al, Face, Surface, r};
use crate::form::{HEADER, HEADER_PT, LIST, META_HEAD, META_W, ORIGIN, PANEL, ROW_H, ROW_PT};
use crate::theme::Theme;

/// The caret is on, then off, this long each (seconds).
const BLINK: f32 = 0.53;

pub struct Input {
    /// What this screen is, for whoever acts on its text.
    pub tag: String,
    pub title: String,
    pub text: String,
    max: usize,
    /// Letters typed are kept in capitals (recovery codes).
    upper: bool,
    /// The right panel: what went wrong, or what is going on.
    pub note: Option<String>,
    /// The text has gone off to be acted on; typing waits until it comes back.
    pub busy: bool,
    pub submitted: bool,
    pub sounds: Vec<String>,
    blink: f32,
}

impl Input {
    pub fn new(tag: impl Into<String>, title: impl Into<String>, max: usize, upper: bool) -> Input {
        Input {
            tag: tag.into(),
            title: title.into(),
            text: String::new(),
            max,
            upper,
            note: None,
            busy: false,
            submitted: false,
            sounds: Vec::new(),
            blink: 0.0,
        }
    }

    /// Typed or pasted text: control characters and line breaks go, the rest fits up to the length the line takes.
    pub fn type_text(&mut self, s: &str) {
        if self.busy {
            return;
        }
        for c in s.chars().filter(|c| !c.is_control()) {
            if self.text.chars().count() >= self.max {
                break;
            }
            if self.upper {
                self.text.extend(c.to_uppercase());
            } else {
                self.text.push(c);
            }
        }
        self.blink = 0.0;
    }

    pub fn backspace(&mut self) {
        if !self.busy {
            self.text.pop();
            self.blink = 0.0;
        }
    }

    /// A or Enter: the text goes to be acted on, when there is any.
    pub fn submit(&mut self) {
        if self.busy {
            return;
        }
        if self.text.trim().is_empty() {
            self.sounds.push("xam/btn_InactiveFocus".into());
            return;
        }
        self.sounds.push("xam/btn_Select".into());
        self.note = None;
        self.busy = true;
        self.submitted = true;
    }

    /// The text came back refused: say why, and let the player type again.
    pub fn refused(&mut self, why: impl Into<String>) {
        self.busy = false;
        self.note = Some(why.into());
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.blink = (self.blink + dt) % (2.0 * BLINK);
        true
    }

    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        vec![("Legend_A.png", "button-done"), ("Legend_B.png", "button-back")]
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
        // the line, in the list's first row with a row's focused look
        let a = r(ox + LIST.x, oy + LIST.y, LIST.w, ROW_H);
        s.fill(r(a.x, a.y - 1.0, a.w, ROW_H + 1.0), th.form_bar, alpha);
        let w = s.text(
            &self.text,
            r(a.x + 14.0, a.y, a.w - 28.0, ROW_H),
            ROW_PT,
            Face::Regular,
            th.form_ink_focus,
            [0; 4],
            Al::Start,
            Al::Center,
            alpha,
        );
        if !self.busy && self.blink < BLINK {
            s.fill(r(a.x + 14.0 + w + 1.0, a.y + 11.0, 2.0, ROW_H - 22.0), th.form_ink_focus, alpha);
        }
        if let Some(note) = &self.note {
            s.text(
                note,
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_keeps_to_the_length_and_drops_control_characters() {
        let mut i = Input::new("t", "T", 15, false);
        i.type_text("Major Nelson\n\tthe second");
        assert_eq!(i.text, "Major Nelsonthe", "15 characters, no line break or tab");
        i.backspace();
        assert_eq!(i.text, "Major Nelsonth");
    }

    #[test]
    fn a_recovery_code_is_typed_in_capitals() {
        let mut i = Input::new("t", "T", 80, true);
        i.type_text("fh2r1-abcde");
        assert_eq!(i.text, "FH2R1-ABCDE");
    }

    #[test]
    fn nothing_typed_is_not_sent_and_typing_waits_while_it_is_out() {
        let mut i = Input::new("t", "T", 15, false);
        i.submit();
        assert!(!i.submitted);
        assert_eq!(i.sounds, ["xam/btn_InactiveFocus"]);
        i.type_text("Tag");
        i.submit();
        assert!(i.submitted && i.busy);
        i.type_text("x");
        i.backspace();
        assert_eq!(i.text, "Tag", "no typing while the text is out");
        i.refused("That gamertag is taken.");
        assert!(!i.busy);
        assert_eq!(i.note.as_deref(), Some("That gamertag is taken."));
    }
}

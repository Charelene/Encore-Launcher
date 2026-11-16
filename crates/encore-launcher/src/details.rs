//! Game Details (X on Home): the selected game's list as a 360 settings screen: Play Online, Play Offline (Forza Horizon 2), Install or
//! Update, then one row per part of the setup with what is installed and what is needed. What takes the network or the disk runs on a
//! thread and reports back through `Msg`.

use std::sync::mpsc::Sender;

use encore_core::i18n::{FluentValue, Strings};

use crate::form::{Form, Row};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Game {
    Fh2,
    Fh3,
}

impl Game {
    pub fn id(self) -> &'static str {
        match self {
            Game::Fh2 => "fh2",
            Game::Fh3 => "fh3",
        }
    }
    pub fn from_id(s: &str) -> Game {
        if s == "fh3" { Game::Fh3 } else { Game::Fh2 }
    }
    pub fn name(self) -> &'static str {
        match self {
            Game::Fh2 => encore_fh2::NAME,
            Game::Fh3 => encore_fh3::NAME,
        }
    }
}

/// (part, installed, needed, fine: Some(true/false), or None when there is nothing to judge)
pub type Line = (String, String, String, Option<bool>);

pub enum Msg {
    Status(Game, Vec<Line>),
    Progress(Game, u64, u64),
    Installed(Game, Result<Vec<String>, String>),
}

pub fn tag(g: Game) -> String {
    format!("details:{}", g.id())
}

/// The screen with the action rows; the setup rows arrive with `Msg::Status`.
pub fn form(g: Game, strings: &Strings) -> Form {
    let mut rows = vec![Row::new("play", strings.tr("row-play-online")).icon("ico_32x_controller.png")];
    if g == Game::Fh2 {
        rows.push(Row::new("offline", strings.tr("row-play-offline")).icon("ico_32x_game.png"));
    }
    rows.push(Row::new("install", strings.tr("row-install")).icon("ico_32x_Download.png"));
    Form::new(tag(g), g.name(), rows, strings.tr("installed-head"), 0)
}

/// Puts the setup rows under the action rows.
pub fn set_status(f: &mut Form, lines: &[Line], strings: &Strings) {
    f.rows.retain(|r| !r.key.starts_with("status:"));
    for (i, (part, have, need, ok)) in lines.iter().enumerate() {
        let icon = match ok {
            Some(true) => "ico_32x_ok.png",
            Some(false) => "ico_32x_warning.png",
            None => "ico_32x_info.png",
        };
        let mut row = Row::new(format!("status:{i}"), part.clone()).icon(icon).value(have.clone());
        if need != "-" && !need.is_empty() {
            row.note = Some(strings.tr_args("needs-version", &[("version", FluentValue::from(need.as_str()))]));
        }
        f.rows.push(row);
    }
    f.resync();
}

fn status_of(g: Game, dev: bool) -> Result<Vec<Line>, String> {
    Ok(match g {
        Game::Fh2 => {
            let mut f = crate::cli::fh2(dev, &[])?;
            if let Err(e) = f.refresh_server() {
                tracing::warn!(target: "details", game = "fh2", error = %e, "details.server_unreachable");
            }
            if let Err(e) = f.check_updates() {
                tracing::warn!(target: "details", game = "fh2", error = %e, "details.release_unreadable");
            }
            f.status_lines()
        }
        Game::Fh3 => {
            let mut f = crate::cli::fh3(dev, &[])?;
            if let Err(e) = f.refresh_status() {
                tracing::warn!(target: "details", game = "fh3", error = %e, "details.server_unreachable");
            }
            if let Err(e) = f.check_updates() {
                tracing::warn!(target: "details", game = "fh3", error = %e, "details.release_unreadable");
            }
            f.status_lines()
        }
    })
}

/// Reads the setup on a thread.
pub fn load(g: Game, dev: bool, tx: Sender<Msg>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        match status_of(g, dev) {
            Ok(lines) => {
                let _ = tx.send(Msg::Status(g, lines));
            }
            Err(e) => {
                let _ = tx.send(Msg::Status(g, vec![("Encore Launcher".into(), e, "-".into(), Some(false))]));
            }
        }
        wake();
    });
}

/// Installs or updates the game's FH2MP / FH3MP part on a thread, then reads the setup again.
pub fn install(g: Game, dev: bool, tx: Sender<Msg>, wake: impl Fn() + Send + Sync + Clone + 'static) {
    std::thread::spawn(move || {
        let w = wake.clone();
        let ptx = tx.clone();
        let mut progress = move |done: u64, total: u64| {
            let _ = ptx.send(Msg::Progress(g, done, total));
            w();
        };
        let r = (|| -> Result<Vec<String>, String> {
            match g {
                Game::Fh2 => crate::cli::fh2(dev, &[])?.install_shim(&mut progress, &|| false),
                Game::Fh3 => crate::cli::fh3(dev, &[])?.install_pack(&mut progress, &|| false),
            }
        })();
        if let Err(e) = &r {
            tracing::warn!(target: "details", game = g.id(), error = %e, "details.install_failed");
        }
        let _ = tx.send(Msg::Installed(g, r));
        wake();
        if let Ok(lines) = status_of(g, dev) {
            let _ = tx.send(Msg::Status(g, lines));
            wake();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_rows_follow_the_actions_and_are_replaced_not_added() {
        let strings = Strings::new("en-US");
        let mut f = form(Game::Fh2, &strings);
        let lines = vec![("Azimuth".to_string(), "1.0.4".to_string(), "1.0.4".to_string(), Some(true))];
        set_status(&mut f, &lines, &strings);
        set_status(&mut f, &lines, &strings);
        let keys: Vec<&str> = f.rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["play", "offline", "install", "status:0"]);
        assert_eq!(f.rows[3].note.as_deref(), Some("Needs 1.0.4"));
    }
}

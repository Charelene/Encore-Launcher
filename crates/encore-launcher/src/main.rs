//! Encore Launcher. Without arguments it opens the dash (dash.rs). `--cli <command>` works without a window (cli.rs). `--dev` is the dev
//! launcher: its own settings, the test server and the dev account key. `--screenshot <file.png>` draws the dash once, saves it and quits; `--theme <key>` (theme.rs),
//! `--page <n>` and `--screen <tile>` choose what it shows, `--size <w>x<h>` the window's size, `--maximized` and
//! `--hover min|max|close` how its buttons look, `--carousel <n>` which picture the carousels show.
//! One dash runs per channel: a later start (not `--cli`, not `--screenshot`) hands `--open` or `--quit` (or just "open") to the running one
//! and exits; the running one comes to the front.
//! `--dash 360|xb1|encore` opens that theme whatever the `dash` setting says (`--xb1` is `--dash xb1`, the Xbox One-style dash, xb1.rs).
//! `--after <pid>`: a restart into an update; this start waits for that Encore to end first (selfupdate.rs restart).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod art;
mod avatar;
mod carousel;
mod chatlink;
mod chrome;
mod cli;
mod dash;
mod desktop;
mod details;
mod driver;
mod encore;
mod faces;
mod feed;
mod firstrun;
mod form;
mod games;
mod guideui;
mod hub;
mod hud;
mod keyboard;
mod liveavatar;
mod livetile;
mod lobbies;
mod modpage;
mod msgbox;
mod notices;
#[allow(dead_code)] // the Guide's pad helpers (window placement) come with the launcher Guide
mod pad;
mod play;
mod presence;
mod progress;
mod savecopy;
mod screen;
mod screens;
mod sfx;
mod socialnet;
mod sound;
mod sounds;
mod theme;
mod timeline;
mod toast;
mod updater;
mod window;
mod xb1;
mod xb1_draw;
mod xb1_settings;

use std::process::ExitCode;

use encore_core::instance::{self, Claim, Request, Server};

/// What a start of the dash is: the one of its channel, or a later start that handed its request over.
enum Start {
    /// This is the one: it serves later starts.
    First(Server),
    /// The running one has the request; this start exits.
    HandedOver,
    /// Another one holds the lock but did not answer.
    NoAnswer(String),
    /// No lock could be taken (the config folder is not writable): this start runs on its own.
    Alone(String),
}

/// One dash per channel: the dev launcher and the player's own are separate (their config folders and lock names differ, so even
/// `ENCORE_HOME` keeps them apart). A later start hands `req` to the running one.
fn one_dash(config: &std::path::Path, dev: bool, req: &Request) -> Start {
    let name = if dev { "encore-dev" } else { "encore" };
    match instance::claim_named(config, name) {
        Ok(Claim::First(s)) => Start::First(s),
        Ok(Claim::Running) => {
            allow_focus();
            match instance::send_named(config, name, req) {
                Ok(()) => Start::HandedOver,
                Err(e) => Start::NoAnswer(e.to_string()),
            }
        }
        Err(e) => Start::Alone(e.to_string()),
    }
}

/// The running dash may take the foreground from this start (Windows lets only the foreground process give it away).
fn allow_focus() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY);
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dev = args.iter().any(|a| a == "--dev") || std::env::var("ENCORE_DEV").as_deref() == Ok("1");
    let cli = args.iter().any(|a| a == "--cli");
    encore_core::logs::start(dev, cli || cfg!(debug_assertions));
    // System > Server: PTR (the dev stack) or Live, for everything the launcher asks a server
    let config = encore_core::paths::config_dir(dev);
    encore_core::api::set_server(&encore_core::settings::Settings::load(&config, None, dev).channel);
    // a game of the Azimuth folders (Forza Horizon 2's, Forza Horizon 3's own when it has one) that this Encore did not start holds the
    // account's session: no sign-in but Play's while it runs (encore_core::session). Read when a sign-in is due, so a folder chosen since
    // counts.
    encore_core::session::global().set_outside_games(move || {
        let s = encore_core::settings::Settings::load(&config, None, dev);
        let fh3 = s.game("fh3")["azimuth_dir"].as_str().unwrap_or_default().to_string();
        [s.azimuth_dir.clone(), fh3]
            .iter()
            .filter(|f| !f.is_empty())
            .any(|f| !encore_core::launch::game_processes(std::path::Path::new(f)).is_empty())
    });
    if let Some(i) = args.iter().position(|a| a == "--cli") {
        return cli::run(dev, &args[i + 1..]);
    }
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    // a restart into an update (selfupdate::restart): the Encore it came from ends first, so this one becomes the one of its channel
    if let Some(pid) = value("--after").and_then(|p| p.parse::<u32>().ok()) {
        let ended = encore_core::selfupdate::wait_for_exit(pid, std::time::Duration::from_secs(30));
        tracing::info!(target: "instance", pid, ended, version = encore_core::VERSION, "instance.after_update");
    }
    let screenshot = value("--screenshot").map(std::path::PathBuf::from);
    // a screenshot run draws beside a running dash; every other start is the one dash of its channel
    let instance = if screenshot.is_some() {
        None
    } else {
        let full: Vec<String> = std::env::args().collect();
        let req = instance::from_args(&full).0.unwrap_or(Request::Open(None));
        match one_dash(&encore_core::paths::config_dir(dev), dev, &req) {
            Start::First(s) if req == Request::Quit => {
                drop(s);
                tracing::info!(target: "instance", reason = "--quit with no Encore running", "instance.nothing_to_quit");
                return ExitCode::SUCCESS;
            }
            Start::First(s) => Some(s),
            Start::HandedOver => {
                tracing::info!(target: "instance", request = ?req, reason = "Encore of this channel is running", "instance.handed_over");
                return ExitCode::SUCCESS;
            }
            Start::NoAnswer(e) => {
                tracing::warn!(target: "instance", request = ?req, error = %e, effect = "this start exits", "instance.no_answer");
                eprintln!("Encore is already running but did not answer: {e}");
                return ExitCode::FAILURE;
            }
            Start::Alone(e) => {
                tracing::warn!(target: "instance", error = %e, effect = "a later start opens a second Encore", "instance.unclaimed");
                None
            }
        }
    };
    let options = dash::Options {
        dev,
        screenshot,
        theme: value("--theme"),
        page: value("--page").and_then(|p| p.parse().ok()),
        screen: value("--screen"),
        size: value("--size").and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some([w.parse().ok()?, h.parse().ok()?])
        }),
        hover: value("--hover").as_deref().and_then(window::Button::named),
        maximized: args.iter().any(|a| a == "--maximized"),
        carousel: value("--carousel").and_then(|n| n.parse().ok()),
        hold: value("--hold").and_then(|n| n.parse().ok()),
        instance,
        dash: value("--dash").or_else(|| args.iter().any(|a| a == "--xb1").then(|| "xb1".to_string())),
        // started by the window (dash::run), beside whichever dash shows
        updater: None,
    };
    match dash::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("the window could not open: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A second start of the same channel reaches the first and exits; the other channel is a dash of its own.
    #[test]
    fn a_second_start_hands_over_and_the_channels_are_separate() {
        let dir = std::env::temp_dir().join(format!("encore-one-dash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let Start::First(stable) = one_dash(&dir, false, &Request::Open(None)) else {
            panic!("the first start is not the one")
        };
        let (tx, rx) = std::sync::mpsc::channel();
        stable.serve(move |r| {
            let _ = tx.send(r);
        });
        assert!(matches!(one_dash(&dir, false, &Request::Open(None)), Start::HandedOver));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap(), Request::Open(None));
        assert!(
            matches!(one_dash(&dir, true, &Request::Open(None)), Start::First(_)),
            "dev is its own dash"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

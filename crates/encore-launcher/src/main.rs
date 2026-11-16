//! Encore Launcher. Without arguments it opens the dash (dash.rs). `--cli <command>` works without a window (cli.rs). `--dev` is the dev
//! launcher: its own settings, the test server and the dev account key. `--screenshot <file.png>` draws the dash once, saves it and quits; `--theme <key>` (theme.rs),
//! `--page <n>` and `--screen <tile>` choose what it shows, `--size <w>x<h>` the window's size, `--maximized` and
//! `--hover min|max|close` how its buttons look, `--carousel <n>` which picture the carousels show.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod art;
mod carousel;
mod chrome;
mod cli;
mod dash;
mod details;
mod form;
mod games;
mod hub;
mod input;
mod livetile;
#[allow(dead_code)] // the Guide's pad helpers (window placement) come with the launcher Guide
mod pad;
mod screen;
mod screens;
mod sfx;
mod sound;
mod theme;
mod timeline;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dev = args.iter().any(|a| a == "--dev") || std::env::var("ENCORE_DEV").as_deref() == Ok("1");
    let cli = args.iter().any(|a| a == "--cli");
    encore_core::logs::start(dev, cli || cfg!(debug_assertions));
    if let Some(i) = args.iter().position(|a| a == "--cli") {
        return cli::run(dev, &args[i + 1..]);
    }
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let options = dash::Options {
        dev,
        screenshot: value("--screenshot").map(std::path::PathBuf::from),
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
    };
    match dash::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("the window could not open: {e}");
            ExitCode::FAILURE
        }
    }
}

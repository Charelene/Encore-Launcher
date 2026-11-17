//! Encore Launcher. Without arguments it opens the dash (dash.rs). `--cli <command>` works without a window (cli.rs). `--dev` is the dev
//! launcher: its own settings, the test server and the dev account key. `--screenshot <file.png>` draws the dash once, saves it and quits.
//! `--xb1` opens the Xbox One-style dash (xb1.rs) whatever the `dash` setting says.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod dash;
mod dash_settings;
#[allow(dead_code)] // the dash's pad focus comes with the screens (P2)
mod pad;
mod sounds;
mod xb1;
mod xb1_settings;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dev = args.iter().any(|a| a == "--dev") || std::env::var("ENCORE_DEV").as_deref() == Ok("1");
    let cli = args.iter().any(|a| a == "--cli");
    encore_core::logs::start(dev, cli || cfg!(debug_assertions));
    if let Some(i) = args.iter().position(|a| a == "--cli") {
        return cli::run(dev, &args[i + 1..]);
    }
    let screenshot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    match dash::run(dev, args.iter().any(|a| a == "--xb1"), screenshot) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("the window could not open: {e}");
            ExitCode::FAILURE
        }
    }
}

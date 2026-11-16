//! Encore Launcher. Without arguments it opens the dash (dash.rs). `--cli <command>` works without a window (cli.rs). `--dev` is the dev
//! launcher: its own settings, the test server and the dev account key. `--screenshot <file.png>` draws the dash once, saves it and quits.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod dash;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dev = args.iter().any(|a| a == "--dev") || std::env::var("ENCORE_DEV").as_deref() == Ok("1");
    let filter = tracing_subscriber::EnvFilter::try_from_env("ENCORE_LOG").unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
    if let Some(i) = args.iter().position(|a| a == "--cli") {
        return cli::run(dev, &args[i + 1..]);
    }
    let screenshot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    match dash::run(dev, screenshot) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("the window could not open: {e}");
            ExitCode::FAILURE
        }
    }
}

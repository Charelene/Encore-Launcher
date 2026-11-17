//! What the servers say between Plays, read every 30 s on a thread (main_window.py refresh_server, every 30 s): the players online for each
//! game, the message of the day and the maintenance text the operator sets from the website's admin panel (`/v1/launcher/config` `motd`,
//! `maintenance`), the Website and Patreon links (`links`), the FH3MP server's count and maintenance (`/fh3mp/v1/status`), and the signed
//! hotfix document's notice when one of its rules matches this setup (`/v1/hotfix`, read at start and every 10 minutes).

use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::details::Game;

/// The website when the server names none (main_window.py).
pub const WEBSITE: &str = "https://forza.scuffed.af";
const EVERY: Duration = Duration::from_secs(30);
/// The hotfix notice is read on every 20th look (10 minutes).
const HOTFIX_EVERY: u32 = 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// Players online, by game (Game::index).
    pub online: [Option<i64>; 2],
    /// Maintenance text, by game ("" when none).
    pub maintenance: [String; 2],
    pub motd: String,
    /// The hotfix document's notice ("" when none applies); None when it was not read this time.
    pub hotfix: Option<String>,
    pub website: String,
    pub patreon: String,
}

pub fn index(g: Game) -> usize {
    match g {
        Game::Fh2 => 0,
        Game::Fh3 => 1,
    }
}

/// The links the Servers screen shows: (name, address).
static LINKS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// The links from the last read (Website always, Patreon when the server names one).
pub fn links() -> Vec<(String, String)> {
    let l = LINKS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if l.is_empty() { vec![("Website".into(), WEBSITE.into())] } else { l }
}

pub fn set_links(i: &Info) {
    let mut v = vec![("Website".to_string(), i.website.clone())];
    if !i.patreon.is_empty() {
        v.push(("Patreon".to_string(), i.patreon.clone()));
    }
    *LINKS.lock().unwrap_or_else(|e| e.into_inner()) = v;
}

/// An https link from the server's word (anything else is left out).
fn https(v: &serde_json::Value) -> String {
    v.as_str().filter(|s| s.starts_with("https://")).unwrap_or("").to_string()
}

/// One read of both servers.
pub fn read(dev: bool, with_hotfix: bool) -> Info {
    let mut i = Info {
        website: WEBSITE.into(),
        ..Default::default()
    };
    match crate::cli::fh2(dev, &[]) {
        Ok(mut f) => match f.refresh_server() {
            Ok(()) => {
                let s = &f.server;
                i.online[0] = s["online"].as_i64();
                i.motd = s["motd"].as_str().unwrap_or("").trim().to_string();
                i.maintenance[0] = s["maintenance"].as_str().unwrap_or("").trim().to_string();
                let site = https(&s["links"]["website"]);
                if !site.is_empty() {
                    i.website = site;
                }
                i.patreon = https(&s["links"]["patreon"]);
                if with_hotfix {
                    i.hotfix = Some(f.hotfix_notice());
                }
            }
            Err(e) => tracing::info!(target: "dash", game = "fh2", error = %e, "notices.server_unreachable"),
        },
        Err(e) => tracing::warn!(target: "dash", game = "fh2", error = %e, "notices.unreadable"),
    }
    if let Ok(mut f) = crate::cli::fh3(dev, &[]) {
        match f.refresh_status() {
            Ok(()) => {
                i.online[1] = f.status["online"].as_i64();
                i.maintenance[1] = f.status["maintenance"].as_str().unwrap_or("").trim().to_string();
            }
            Err(e) => tracing::info!(target: "dash", game = "fh3", error = %e, "notices.server_unreachable"),
        }
    }
    i
}

/// Reads every 30 s until the dash is gone.
pub fn start(dev: bool, tx: Sender<Info>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let mut n = 0u32;
        loop {
            let info = read(dev, n.is_multiple_of(HOTFIX_EVERY));
            n = n.wrapping_add(1);
            if tx.send(info).is_err() {
                return;
            }
            wake();
            std::thread::sleep(EVERY);
        }
    });
}

/// Opens a link in the browser (https only, as the server's links and news cards carry).
pub fn open_link(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let r = if cfg!(windows) {
        std::process::Command::new("explorer").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = r {
        tracing::warn!(target: "dash", error = %e, "dash.link_not_opened");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_links_and_the_website_by_default() {
        assert_eq!(https(&serde_json::json!("https://patreon.com/x")), "https://patreon.com/x");
        assert_eq!(https(&serde_json::json!("javascript:alert(1)")), "");
        assert_eq!(https(&serde_json::Value::Null), "");
        set_links(&Info {
            website: WEBSITE.into(),
            ..Default::default()
        });
        assert_eq!(
            links(),
            [("Website".to_string(), WEBSITE.to_string())],
            "no Patreon row when the server names none"
        );
        set_links(&Info {
            website: WEBSITE.into(),
            patreon: "https://patreon.com/x".into(),
            ..Default::default()
        });
        assert_eq!(links().len(), 2);
    }
}

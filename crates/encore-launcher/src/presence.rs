//! Discord Rich Presence for Encore (FH2MP issue 539): the card under the player's name in Discord. Line one is the Discord application
//! "Encore"; line two is where the player is ("In Launcher", "In Avatar Editor", "Playing Forza Horizon 2"); line three is what they
//! are doing there (encore_core::activity: "Tuning in Sisteron"), the same line their friends see on the social page and in the Guide.
//!
//! The dash says what the card should be each frame ([`Presence::show`]); a thread of its own keeps Discord's copy the same (discord.rs):
//! it sends only a changed card, at most one every few seconds (Discord takes five per 20 s), finds Discord again when it was closed,
//! and takes the card down when the setting is turned off or Encore closes.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use encore_core::activity::Activity;
use encore_core::discord::{self, Answer};
use encore_core::i18n::{FluentValue, Strings};
use serde_json::{Value, json};

use crate::details::Game;

/// Where the player is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Launcher,
    AvatarEditor,
    /// A game runs, since this time (seconds since 1970).
    Playing {
        game: Game,
        since: i64,
    },
}

/// The lobby the player is in, for Discord's "(3 of 12)".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Party {
    pub id: String,
    pub size: i64,
    pub capacity: i64,
}

/// What the dash knows this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// The Discord Rich Presence setting.
    pub on: bool,
    pub at: Where,
    pub activity: Option<Activity>,
    pub party: Option<Party>,
}

impl Input {
    /// The dash with nothing running (the Xbox One dash, which has no Play).
    pub fn launcher(on: bool) -> Input {
        Input {
            on,
            at: Where::Launcher,
            activity: None,
            party: None,
        }
    }
}

/// The picture of the card's game: the art asset of that name in the Discord application.
fn art(at: &Where) -> (&'static str, &'static str) {
    match at {
        Where::Playing { game, .. } => (game.id(), game.name()),
        _ => ("encore", "Encore"),
    }
}

/// The card for Discord's SET_ACTIVITY, or None for no card. `launched`: when Encore started (seconds since 1970), the time a card in
/// the dash counts from.
pub fn card(input: &Input, s: &Strings, launched: i64) -> Option<Value> {
    if !input.on {
        return None;
    }
    let (details, since) = match input.at {
        Where::Launcher => (s.tr("presence-launcher"), launched),
        Where::AvatarEditor => (s.tr("presence-avatar-editor"), launched),
        Where::Playing { game, since } => (s.tr_args("presence-playing", &[("game", FluentValue::from(game.name()))]), since),
    };
    let (image, text) = art(&input.at);
    let mut c = json!({
        "details": details,
        "timestamps": {"start": since},
        "assets": {"large_image": image, "large_text": text},
        "instance": false,
    });
    if matches!(input.at, Where::Playing { .. }) {
        c["assets"]["small_image"] = json!("encore");
        c["assets"]["small_text"] = json!("Encore");
    }
    if let Some(a) = &input.activity {
        c["state"] = json!(a.line(s));
        if let Some(p) = input.party.as_ref().filter(|p| p.size > 0 && p.capacity >= p.size && !p.id.is_empty()) {
            c["party"] = json!({"id": p.id, "size": [p.size, p.capacity]});
        }
    }
    Some(c)
}

/// Seconds since 1970 now.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The dash's side of the card.
pub struct Presence {
    tx: Option<Sender<Option<Value>>>,
    /// The card last handed to the thread.
    last: Option<Option<Value>>,
    strings: Strings,
    language: String,
    launched: i64,
}

impl Presence {
    /// The card's thread; none in a build without the Encore application's id, nor when `live` is false (a screenshot run).
    pub fn start(language: &str, live: bool) -> Presence {
        let tx = (live && !discord::CLIENT_ID.is_empty()).then(|| {
            let (tx, rx) = channel();
            std::thread::Builder::new()
                .name("discord".into())
                .spawn(move || run(rx, discord::CLIENT_ID))
                .map_err(|e| tracing::warn!(target: "discord", error = %e, "discord.no_thread"))
                .ok()
                .map(|_| tx)
        });
        Presence {
            tx: tx.flatten(),
            last: None,
            strings: Strings::new(language),
            language: language.to_string(),
            launched: now(),
        }
    }

    /// The card this frame says; the thread hears only of a change. `language`: the Language setting, for the card's words.
    pub fn show(&mut self, input: &Input, language: &str) {
        let Some(tx) = &self.tx else { return };
        if language != self.language {
            self.language = language.to_string();
            self.strings = Strings::new(language);
        }
        let c = card(input, &self.strings, self.launched);
        if self.last.as_ref() != Some(&c) {
            let _ = tx.send(c.clone());
            self.last = Some(c);
        }
    }
}

/// The least time between two cards sent.
const SPACING: Duration = Duration::from_secs(4);
/// How often a closed Discord is looked for again.
const RETRY: Duration = Duration::from_secs(15);
/// How long an unchanged card goes without being sent again over a live link. Discord closing is only seen on a write, so a card
/// that stays the same (a player who stays in the launcher) is sent again this often: a Discord closed and opened again in between
/// fails that write, and the retry path links to the new one and shows the card there.
const KEEP: Duration = Duration::from_secs(60);

/// Whether the thread sends now: the wanted card is not the one Discord has, or it is but has not been sent over the live link for
/// KEEP (`since_sent`: the time since the last send).
fn due(in_sync: bool, linked: bool, since_sent: Option<Duration>) -> bool {
    !in_sync || (linked && since_sent.is_some_and(|d| d >= KEEP))
}

/// The thread: Discord's card follows the wanted one until the dash goes (then the card comes down with the link).
fn run(rx: Receiver<Option<Value>>, client_id: &str) {
    let pid = std::process::id();
    let mut want: Option<Value> = None;
    // the card Discord has, when known
    let mut shown: Option<Option<Value>> = None;
    let mut link: Option<discord::Client<Box<dyn discord::Stream>>> = None;
    let mut next_try = Instant::now();
    let mut sent_at: Option<Instant> = None;
    loop {
        let pending = shown.as_ref() != Some(&want);
        match rx.recv_timeout(if pending { Duration::from_secs(1) } else { KEEP }) {
            Ok(c) => {
                want = c;
                // only the newest of a burst matters
                while let Ok(c) = rx.try_recv() {
                    want = c;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(c) = link.as_mut() {
                    let _ = c.set_activity(pid, None);
                }
                return;
            }
        }
        let now = Instant::now();
        if !due(shown.as_ref() == Some(&want), link.is_some(), sent_at.map(|t| now.duration_since(t))) {
            continue;
        }
        if link.is_none() {
            // no link and no card wanted: there is nothing on Discord to take down
            if want.is_none() {
                shown = Some(None);
                continue;
            }
            if now < next_try {
                continue;
            }
            match discord::connect(client_id) {
                Ok(c) => {
                    tracing::info!(target: "discord", "discord.linked");
                    link = Some(c);
                }
                Err(e) => {
                    tracing::debug!(target: "discord", error = %e, "discord.not_linked");
                    next_try = now + RETRY;
                    continue;
                }
            }
        }
        if sent_at.is_some_and(|t| now.duration_since(t) < SPACING) {
            continue;
        }
        let Some(c) = link.as_mut() else { continue };
        sent_at = Some(now);
        match c.set_activity(pid, want.as_ref()) {
            Ok(Answer::Set) => shown = Some(want.clone()),
            Ok(Answer::Refused(code, message)) => {
                // the same card would be refused again: wait for the next one
                tracing::warn!(target: "discord", code, message = %message, "discord.card_refused");
                shown = Some(want.clone());
            }
            Err(e) => {
                tracing::info!(target: "discord", error = %e, "discord.unlinked");
                link = None;
                shown = None;
                next_try = now + RETRY;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en() -> Strings {
        Strings::new("en-US")
    }

    /// A changed card goes at once; an unchanged one again after KEEP over a live link (a Discord closed and opened again meanwhile
    /// fails that write and gets the card after the relink), never without a link.
    #[test]
    fn an_unchanged_card_is_sent_again_after_keep() {
        assert!(due(false, false, None), "a new card");
        assert!(!due(true, true, Some(Duration::from_secs(5))), "just sent");
        assert!(due(true, true, Some(KEEP)), "unchanged for KEEP: sent again");
        assert!(!due(true, false, Some(KEEP * 2)), "no link: nothing to check");
        assert!(!due(true, true, None), "never sent");
    }

    #[test]
    fn the_launcher_and_the_avatar_editor() {
        let s = en();
        let c = card(&Input::launcher(true), &s, 1000).unwrap();
        assert_eq!(c["details"], "In Launcher");
        assert_eq!(c["timestamps"]["start"], 1000);
        assert_eq!(c["assets"]["large_image"], "encore");
        assert!(c.get("state").is_none());
        let mut i = Input::launcher(true);
        i.at = Where::AvatarEditor;
        assert_eq!(card(&i, &s, 1000).unwrap()["details"], "In Avatar Editor");
    }

    #[test]
    fn a_game_with_its_activity_and_lobby() {
        let s = en();
        let i = Input {
            on: true,
            at: Where::Playing {
                game: Game::Fh2,
                since: 5000,
            },
            activity: Some(Activity::new("fh2", "freeroam", "Sisteron")),
            party: Some(Party {
                id: "l1".into(),
                size: 3,
                capacity: 12,
            }),
        };
        let c = card(&i, &s, 1000).unwrap();
        assert_eq!(c["details"], "Playing Forza Horizon 2");
        assert_eq!(c["state"], "Free Roaming in Sisteron");
        assert_eq!(c["timestamps"]["start"], 5000);
        assert_eq!(c["assets"]["large_image"], "fh2");
        assert_eq!(c["assets"]["small_image"], "encore");
        assert_eq!(c["party"], json!({"id": "l1", "size": [3, 12]}));
    }

    #[test]
    fn no_party_without_a_lobby_size_and_no_card_when_off() {
        let s = en();
        let mut i = Input {
            on: true,
            at: Where::Playing { game: Game::Fh3, since: 1 },
            activity: Some(Activity::new("fh3", "offline", "")),
            party: Some(Party {
                id: "x".into(),
                size: 0,
                capacity: 8,
            }),
        };
        let c = card(&i, &s, 0).unwrap();
        assert_eq!(c["details"], "Playing Forza Horizon 3");
        assert_eq!(c["state"], "Offline");
        assert!(c.get("party").is_none());
        i.on = false;
        assert_eq!(card(&i, &s, 0), None);
    }
}

//! What a player is doing in a game, the same for every game: an action from one vocabulary and the place it happens, as one line
//! ("Tuning in Sisteron"). Each game's pack turns what its shim reports into one; the community server keeps it on the player's card,
//! where friends' status lines (the dash, the in-game Guide) and Discord Rich Presence read it (FH2MP issue 539).

use crate::i18n::{FluentValue, Strings};
use serde_json::{Value, json};

/// The actions a game can report, by key. Each has its words in the locales as `activity-<key>`; a game that needs another adds it
/// here and there.
pub const ACTIONS: &[&str] = &[
    "online",
    "offline",
    "driving",
    "freeroam",
    "roadtrip",
    "racing",
    "circuit",
    "sprint",
    "cross_country",
    "street_race",
    "showcase",
    "drifting",
    "head_to_head",
    "king",
    "infection",
    "elimination",
    "wager",
    "rivals",
    "tuning",
    "painting",
    "photo",
    "autoshow",
    "auction_house",
    "bucket_list",
    "car_meet",
    "adventure",
    "co_op",
    "campaign",
    "forzavista",
];

/// One player's activity in one game.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Activity {
    /// The game's id (`fh2`, `fh3`, ...).
    pub game: String,
    /// One of [`ACTIONS`].
    pub action: String,
    /// Where, as the game names its places ("Sisteron", "Byron Bay"); empty when the game does not say.
    pub place: String,
}

impl Activity {
    pub fn new(game: &str, action: &str, place: &str) -> Activity {
        Activity {
            game: game.into(),
            action: action.into(),
            place: place.into(),
        }
    }

    /// A card's `activity` (FH2MP community.go), read leniently: None without a known action, so a server that sends none (or one this
    /// launcher has no words for) leaves the old status line in place.
    pub fn from_json(v: &Value) -> Option<Activity> {
        let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
        let action = s("action");
        ACTIONS.contains(&action.as_str()).then(|| Activity {
            game: s("game"),
            action,
            place: s("place"),
        })
    }

    /// The body of `PUT /v1/community/me/activity`.
    pub fn to_json(&self) -> Value {
        json!({"game": self.game, "action": self.action, "place": self.place})
    }

    /// The line people see: "Tuning in Sisteron", or the action alone when there is no place.
    pub fn line(&self, s: &Strings) -> String {
        let action = s.tr(&format!("activity-{}", self.action.replace('_', "-")));
        if self.place.is_empty() {
            action
        } else {
            s.tr_args(
                "activity-in",
                &[("action", FluentValue::from(action)), ("place", FluentValue::from(self.place.clone()))],
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en() -> Strings {
        Strings::new("en-US")
    }

    #[test]
    fn every_action_has_its_words() {
        let s = en();
        for a in ACTIONS {
            let id = format!("activity-{}", a.replace('_', "-"));
            assert_ne!(s.tr(&id), id, "{id} has no English text");
        }
    }

    #[test]
    fn the_line_is_the_action_in_the_place() {
        let s = en();
        assert_eq!(Activity::new("fh2", "tuning", "Sisteron").line(&s), "Tuning in Sisteron");
        assert_eq!(Activity::new("fh3", "racing", "Byron Bay").line(&s), "Racing in Byron Bay");
        assert_eq!(Activity::new("fh2", "roadtrip", "").line(&s), "Road Tripping");
        assert_eq!(Activity::new("fh2", "offline", "").line(&s), "Offline");
    }

    /// The Guide's English words (guide/src/activity.h) are the launcher's, action for action, in this file's order.
    #[test]
    fn guide_words_match_the_launchers() {
        let s = en();
        let header = include_str!("../../../guide/src/activity.h");
        let words: Vec<(String, String)> = header
            .lines()
            .filter_map(|l| {
                let l = l.trim().strip_prefix("{\"")?.strip_suffix("},")?;
                let (k, v) = l.split_once("\", \"")?;
                Some((k.to_string(), v.strip_suffix('"')?.to_string()))
            })
            .collect();
        let keys: Vec<&str> = words.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ACTIONS);
        for (k, v) in &words {
            assert_eq!(&s.tr(&format!("activity-{}", k.replace('_', "-"))), v, "{k}");
        }
    }

    #[test]
    fn a_card_without_a_known_action_has_no_activity() {
        assert_eq!(Activity::from_json(&Value::Null), None);
        assert_eq!(Activity::from_json(&json!({"action": "moonwalking", "place": "Nice"})), None);
        let a = Activity::from_json(&json!({"game": "fh2", "action": "infection", "place": " Castelletto "})).unwrap();
        assert_eq!(a, Activity::new("fh2", "infection", "Castelletto"));
        assert_eq!(Activity::from_json(&a.to_json()), Some(a));
    }
}

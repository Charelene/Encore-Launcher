//! What the player is doing in Forza Horizon 2, from the shim's `encore-activity.json` (FH2MP shim/src/activity_report.inc): the game's
//! own rich presence value, the world loaded and the car's position, turned into encore-core's shared [`Activity`] ("Painting in Nice").
//!
//! The rich presence names are the game's (its table at 0x1e63f40, set from media/stateflow/rich_presence.xml and its Showcases). Which
//! action each one is, is ours: RP_GARAGE (the garage: upgrades, tuning, the car list) reads as Tuning; RP_EVENT_ROADTRIP is a solo Road
//! Trip event. RP_SPLASH (the title screens) and RP_INVALID without a car say nothing, and the card keeps saying Online or Offline.

use std::path::Path;
use std::time::SystemTime;

use encore_core::activity::Activity;
use serde_json::Value;

/// Written by the shim in `data\bin`, rewritten as it changes.
pub const ACTIVITY_FILE: &str = "encore-activity.json";

/// The game's ids of its worlds (scratch/dlc-recon tracks.json): the mainland (Anthem) and Storm Island.
pub const TRACK_MAINLAND: i64 = 542;
pub const TRACK_STORM_ISLAND: i64 = 549;

/// One `encore-activity.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub rp: String,
    pub track: i64,
    /// The car's position on the map plane (x, z), whole metres.
    pub pos: Option<(i64, i64)>,
    pub online: bool,
}

impl Report {
    pub fn parse(text: &str) -> Option<Report> {
        let v: Value = serde_json::from_str(text).ok()?;
        if v["game"] != "fh2" {
            return None;
        }
        let pos = match (v["x"].as_i64(), v["z"].as_i64()) {
            (Some(x), Some(z)) => Some((x, z)),
            _ => None,
        };
        Some(Report {
            rp: v["rp"].as_str()?.to_string(),
            track: v["track"].as_i64().unwrap_or(0),
            pos,
            online: v["online"].as_i64().unwrap_or(0) != 0,
        })
    }
}

/// The shim's report of this game run: none when the file is older than `since` (a leftover of an earlier run, which the shim removes
/// as it starts).
pub fn read(folder: &Path, since: SystemTime) -> Option<Report> {
    let p = crate::shim::bin_dir(folder).join(ACTIVITY_FILE);
    let modified = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?;
    if modified < since {
        return None;
    }
    Report::parse(&std::fs::read_to_string(p).ok()?)
}

/// The shared action of a rich presence name, None for the ones that say nothing.
pub fn action(rp: &str) -> Option<&'static str> {
    let rp = rp.strip_prefix("RP_ISLAND_").map_or(rp.strip_prefix("RP_").unwrap_or(rp), |r| r);
    Some(match rp {
        "FREEROAM" | "ONLINE_FREEROAM" => "freeroam",
        "EVENT_ROADTRIP" | "ONLINE_ROADTRIP" => "roadtrip",
        "EVENT_CIRCUIT_OR_P2P" | "EVENT_P2P" | "EVENT_CIRCUIT" | "EVENT_GAUNTLET" | "ONLINE_RACE" => "racing",
        "EVENT_STREET" => "street_race",
        "EVENT_CROSSCOUNTRY" | "EVENT_CROSSCOUNTRY_P2P" | "EVENT_CROSSCOUNTRY_CIRCUIT" => "cross_country",
        "EVENT_SHOWCASE" | "EVENT_SHOWCASE_GENERIC" => "showcase",
        "BUCKETLIST" | "ONLINE_BUCKETLIST" => "bucket_list",
        "PHOTO" => "photo",
        "AUTOSHOW" => "autoshow",
        "PAINTSHOP" => "painting",
        "GARAGE" => "tuning",
        "ONLINE_KING" => "king",
        "ONLINE_INFECTED" => "infection",
        "ONLINE_WAGER" => "wager",
        "CAR_MEET" => "car_meet",
        "IE_DRIVE" => "driving",
        _ => return None,
    })
}

/// A named place: its centre on the map plane and how far (metres) it reaches.
struct Place {
    name: &'static str,
    x: f64,
    z: f64,
    radius: f64,
}

/// The mainland's places. The names are the game's (RoadTripLocations, through its string tables; the Festival is location 0). Each
/// centre is the game's own: the town's `*_destination_spatial_zone` in media\tracks\anthem\triggerzones\tz_race_activations\triggers.tz,
/// the Festival's `festival_spatial` zone there, Valensole's bucket list zone (tz_bucket_challenges, slot `valensole`). How far each one
/// reaches is ours: towns are 3.5 to 5 km apart, so 2 km each keeps them apart and leaves the open country between them unnamed.
const MAINLAND: &[Place] = &[
    Place {
        name: "Sisteron",
        x: -3743.0,
        z: -1843.0,
        radius: 2000.0,
    },
    Place {
        name: "Nice Masséna",
        x: -347.0,
        z: -5812.0,
        radius: 2000.0,
    },
    Place {
        name: "Saint-Martin",
        x: 1948.0,
        z: -3064.0,
        radius: 2000.0,
    },
    Place {
        name: "San Giovanni",
        x: 5256.0,
        z: -3415.0,
        radius: 2000.0,
    },
    Place {
        name: "Montellino",
        x: 8889.0,
        z: -2861.0,
        radius: 2000.0,
    },
    Place {
        name: "Castelletto",
        x: 9530.0,
        z: -7908.0,
        radius: 2000.0,
    },
    Place {
        name: "the Festival",
        x: 6154.0,
        z: -5936.0,
        radius: 1200.0,
    },
    Place {
        name: "Valensole",
        x: -634.0,
        z: 523.0,
        radius: 1500.0,
    },
];

/// Where the player is: the nearest place of the world whose reach the car is in; Storm Island by name; "" when not known.
pub fn place(track: i64, rp: &str, pos: Option<(i64, i64)>) -> &'static str {
    if track == TRACK_STORM_ISLAND || rp.starts_with("RP_ISLAND_") {
        return "Storm Island";
    }
    let Some((x, z)) = pos else { return "" };
    let (x, z) = (x as f64, z as f64);
    MAINLAND
        .iter()
        .map(|p| (p, (p.x - x).hypot(p.z - z)))
        .filter(|(p, d)| *d <= p.radius)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or("", |(p, _)| p.name)
}

/// Whether the player is in an online session (Free Roam, Road Trip, a Car Meet with others), as the game says it.
pub fn in_session(r: &Report) -> bool {
    r.rp.starts_with("RP_ONLINE_") || r.rp.starts_with("RP_ISLAND_ONLINE_") || r.rp.ends_with("CAR_MEET")
}

/// The report as the shared activity; None while the game says nothing (its title screens).
pub fn activity(r: &Report) -> Option<Activity> {
    let action = action(&r.rp).or_else(|| (r.rp == "RP_INVALID" && r.pos.is_some()).then_some("driving"))?;
    Some(Activity::new("fh2", action, place(r.track, &r.rp, r.pos)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shims_file_is_read() {
        let r = Report::parse(r#"{"v":1,"game":"fh2","rp":"RP_PAINTSHOP","track":542,"x":-1234,"z":5678,"online":1}"#).unwrap();
        assert_eq!(
            r,
            Report {
                rp: "RP_PAINTSHOP".into(),
                track: 542,
                pos: Some((-1234, 5678)),
                online: true
            }
        );
        let r = Report::parse(r#"{"v":1,"game":"fh2","rp":"RP_SPLASH","track":0,"online":0}"#).unwrap();
        assert_eq!((r.pos, r.online), (None, false));
        assert_eq!(Report::parse(r#"{"v":1,"game":"fh3","rp":"RP_SPLASH"}"#), None);
        assert_eq!(Report::parse("{\"v\":1,\"game\":\"fh2\",\"rp\":\"RP_FREEROAM\",\"tra"), None);
    }

    #[test]
    fn every_value_the_game_has_is_an_action_or_nothing() {
        // the game's 38 names (activity_report.inc g_ar_names), in its order
        let names = [
            "RP_INVALID",
            "RP_SPLASH",
            "RP_FREEROAM",
            "RP_EVENT_ROADTRIP",
            "RP_EVENT_CIRCUIT_OR_P2P",
            "RP_EVENT_STREET",
            "RP_EVENT_CROSSCOUNTRY",
            "RP_EVENT_SHOWCASE",
            "RP_EVENT_SHOWCASE_GENERIC",
            "RP_BUCKETLIST",
            "RP_PHOTO",
            "RP_AUTOSHOW",
            "RP_PAINTSHOP",
            "RP_GARAGE",
            "RP_ONLINE_ROADTRIP",
            "RP_ONLINE_FREEROAM",
            "RP_ONLINE_KING",
            "RP_ONLINE_INFECTED",
            "RP_ONLINE_RACE",
            "RP_ONLINE_BUCKETLIST",
            "RP_ONLINE_WAGER",
            "RP_CAR_MEET",
            "RP_ISLAND_IE_DRIVE",
            "RP_ISLAND_FREEROAM",
            "RP_ISLAND_EVENT_P2P",
            "RP_ISLAND_EVENT_CIRCUIT",
            "RP_ISLAND_EVENT_CROSSCOUNTRY_P2P",
            "RP_ISLAND_EVENT_CROSSCOUNTRY_CIRCUIT",
            "RP_ISLAND_EVENT_GAUNTLET",
            "RP_ISLAND_BUCKETLIST",
            "RP_ISLAND_ONLINE_FREEROAM",
            "RP_ISLAND_ONLINE_ROADTRIP",
            "RP_ISLAND_ONLINE_KING",
            "RP_ISLAND_ONLINE_INFECTED",
            "RP_ISLAND_ONLINE_RACE",
            "RP_ISLAND_ONLINE_BUCKETLIST",
            "RP_ISLAND_ONLINE_WAGER",
            "RP_ISLAND_CAR_MEET",
        ];
        for n in names {
            let a = action(n);
            assert_eq!(a.is_none(), n == "RP_INVALID" || n == "RP_SPLASH", "{n}");
            if let Some(a) = a {
                assert!(encore_core::activity::ACTIONS.contains(&a), "{n} -> {a}");
            }
        }
        assert_eq!(action("RP_ISLAND_ONLINE_INFECTED"), Some("infection"));
        assert_eq!(action("RP_GARAGE"), Some("tuning"));
    }

    /// Points from the game's own data: route centroids of town circuits (media\tracks\anthem\trackroutes) and the car meets.
    #[test]
    fn places_from_the_games_routes() {
        let at = |x, z| place(TRACK_MAINLAND, "RP_FREEROAM", Some((x, z)));
        assert_eq!(at(-63, -5580), "Nice Masséna"); // route 2473, Nice Massena Sprint
        assert_eq!(at(-3830, -2040), "Sisteron"); // routes 411-414
        assert_eq!(at(2186, -3187), "Saint-Martin"); // routes 381-389
        assert_eq!(at(4846, -3221), "San Giovanni"); // routes 181/185/186
        assert_eq!(at(8500, -3743), "Montellino"); // routes 146, 161-164
        assert_eq!(at(9941, -7896), "Castelletto"); // its destination hub
        assert_eq!(at(6145, -5938), "the Festival"); // route 3333's start
        assert_eq!(at(3264, -5161), ""); // the temple area, open country between towns
        assert_eq!(place(TRACK_STORM_ISLAND, "RP_FREEROAM", Some((8889, -2861))), "Storm Island");
        assert_eq!(place(0, "RP_ISLAND_ONLINE_KING", None), "Storm Island");
        assert_eq!(place(TRACK_MAINLAND, "RP_FREEROAM", None), "");
    }

    #[test]
    fn the_activity_of_a_report() {
        let r = |rp: &str, track, pos| Report {
            rp: rp.into(),
            track,
            pos,
            online: false,
        };
        assert_eq!(activity(&r("RP_SPLASH", 0, None)), None);
        assert_eq!(activity(&r("RP_INVALID", 542, None)), None);
        assert_eq!(activity(&r("RP_INVALID", 542, Some((0, 1)))).unwrap().action, "driving");
        let a = activity(&r("RP_ISLAND_FREEROAM", 549, Some((10, 10)))).unwrap();
        assert_eq!(
            (a.game.as_str(), a.action.as_str(), a.place.as_str()),
            ("fh2", "freeroam", "Storm Island")
        );
        assert_eq!(activity(&r("RP_PAINTSHOP", 542, None)).unwrap().place, "");
    }
}

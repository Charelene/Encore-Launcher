//! What Home's carousel and Home > News show, read from the servers every 15 minutes so nothing on Home is older than it must be:
//! - each game's home document: FH2MP's `/v1/home` and FH3MP's `/fh3mp/v1/home` (the same shape: encore-core home.rs), for the month's
//!   Rivals events, the newest record and the server's posts; a server without one (FH3MP until it serves it) adds nothing;
//! - the website's garage: the week's three liveries and three photos (encore-core garage.rs), with their pictures;
//! - each game's releases on GitHub (FH2MP, FH3MP) and Azimuth's devlog, for the news.
//!
//! The carousel (`spots`) keeps only what is current: the month's Rivals while the rotation runs (two events a game, a different two each
//! day), a record for three days, a post or a release for a week, the server's message for three days after Encore first saw it (a hotfix
//! notice for as long as it applies), and the garage's picks of the week. Every item says which game it is from. Home > News (`news`) keeps
//! all of the posts, newest first.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

use encore_core::garage::Featured;
use encore_core::home::{self, Card};
use serde_json::Value;

use crate::details::Game;

const DAY: f64 = 86_400.0;
/// A post or a release stays on the carousel this long.
pub const FRESH: f64 = 7.0 * DAY;
/// The server's message of the day stays on the carousel this long after Encore first saw it.
pub const NOTICE_FOR: f64 = 3.0 * DAY;
/// A record stays this long.
const RECORD_FOR: f64 = 3.0 * DAY;
/// Rivals events a game puts on the carousel at once.
const RIVALS_PER_GAME: usize = 2;
/// Posts at most on the carousel.
const NEWS_ON_HOME: usize = 3;
/// The carousel has a marker for each item: no more than there are markers.
pub const MAX_SPOTS: usize = crate::carousel::MARKERS;
const EVERY: Duration = Duration::from_secs(15 * 60);
/// GitHub's releases are read on every 4th round (hourly): its API allows a computer 60 calls an hour, and Encore's updates use it too.
const RELEASES_EVERY: u32 = 4;
const RELEASES_KEPT: u32 = 10;
const PICTURE_LIMIT: u64 = 8 << 20;
const PAGE_LIMIT: u64 = 2 << 20;

/// The website's garage pages the picks of the week are read from.
pub const LIVERY_PAGE: &str = "https://forza.scuffed.af/garage/?kind=livery";
pub const PHOTO_PAGE: &str = "https://forza.scuffed.af/garage/?kind=photo";
/// Where a Rivals card links (the website's Rivals page).
const RIVALS_PAGE: &str = "https://forza.scuffed.af/challenges/";

/// Everything the last read found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sources {
    /// Each game's home document, by `notices::index`; None when there was none.
    pub home: [Option<Value>; 2],
    /// The garage's liveries and photos of the week (Forza Horizon 2's website), best first, each with its picture in the cache (`image`);
    /// a pick whose picture did not come is left out.
    pub livery: Vec<Featured>,
    pub photo: Vec<Featured>,
    /// Each game's releases, newest first (manifest::Releases::list), by `notices::index`.
    pub releases: [Vec<Value>; 2],
    /// Pictures read into the cache: address -> file.
    pub pictures: HashMap<String, String>,
}

/// One item of Home's carousel.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// The game it is from; None for what is about every game (Azimuth's devlog).
    pub game: Option<Game>,
    pub card: Card,
    /// What the panel shows: `file:<path>` (the item's own picture) or `art:splash-<game>`; "" for none (the panel's flat colour).
    pub picture: String,
}

fn games() -> [Game; 2] {
    [Game::Fh2, Game::Fh3]
}

fn idx(g: Game) -> usize {
    crate::notices::index(g)
}

/// A game's splash, the picture of what has none of its own.
fn splash(g: Option<Game>) -> String {
    g.map(|g| format!("art:splash-{}", g.id())).unwrap_or_default()
}

/// A picture's file in the cache, named by its address.
fn picture_file(dir: &Path, url: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hs);
    dir.join(format!("{:016x}", hs.finish()))
}

fn unix(v: &Value) -> Option<f64> {
    v.as_f64().filter(|t| *t > 0.0).or_else(|| {
        v.as_str()
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.timestamp() as f64)
    })
}

impl Sources {
    fn local(&self, url: &str) -> String {
        self.pictures.get(url).cloned().unwrap_or_default()
    }

    /// A game's home cards, each marked with the game, their pictures the cached files.
    fn cards(&self, g: Game, now: f64) -> Vec<Card> {
        let Some(h) = &self.home[idx(g)] else { return Vec::new() };
        let name = if g == Game::Fh2 { "FH2MP" } else { "FH3MP" };
        home::cards(h, now, name, crate::notices::WEBSITE)
            .into_iter()
            .map(|mut c| {
                c.game = if c.tag == "AZIMUTH DEVLOG" {
                    String::new()
                } else {
                    g.name().to_string()
                };
                c.image = self.local(&c.image);
                c
            })
            .collect()
    }
}

/// Every post for Home > News, newest first (undated ones last): each game's server posts, each game's releases (its home document's
/// newest one when GitHub was not read), and every post of Azimuth's devlog.
pub fn news(src: &Sources, now: f64) -> Vec<Card> {
    let mut out: Vec<Card> = Vec::new();
    for g in games() {
        let cards = src.cards(g, now);
        out.extend(
            cards
                .iter()
                .filter(|c| c.kind == "news" && c.tag != "PATCH NOTES" && c.tag != "AZIMUTH DEVLOG")
                .cloned(),
        );
        let rels = &src.releases[idx(g)];
        if rels.is_empty() {
            out.extend(cards.iter().filter(|c| c.tag == "PATCH NOTES").cloned());
        }
        for r in rels.iter().filter(|r| r["prerelease"] != Value::Bool(true)) {
            // one release as home.rs makes its card
            let one = home::cards(
                &serde_json::json!({ "release": r }),
                now,
                if g == Game::Fh2 { "FH2MP" } else { "FH3MP" },
                "",
            );
            out.extend(one.into_iter().map(|mut c| {
                c.game = g.name().to_string();
                c.at = unix(&r["published"]);
                c
            }));
        }
    }
    // Azimuth's devlog, all of it (home.rs puts only the newest on a card)
    let posts = src
        .home
        .iter()
        .flatten()
        .flat_map(|h| h["azimuth"]["posts"].as_array().cloned().unwrap_or_default());
    let mut seen = std::collections::HashSet::new();
    for p in posts {
        let url = p["url"].as_str().unwrap_or("");
        if !url.starts_with("https://") || !seen.insert(url.to_string()) {
            continue;
        }
        let one = home::cards(&serde_json::json!({ "azimuth": { "posts": [p] } }), now, "", "");
        out.extend(one.into_iter().filter(|c| c.tag == "AZIMUTH DEVLOG"));
    }
    out.sort_by(|a, b| b.at.unwrap_or(f64::MIN).total_cmp(&a.at.unwrap_or(f64::MIN)));
    out
}

/// A Rivals event's card for the carousel and the reader: the event's facts and its best times as the reader's text.
fn rivals(mut c: Card, g: Game) -> Card {
    let mut body: Vec<String> = c.facts.iter().map(|(k, v)| format!("**{k}:** {v}")).collect();
    if !c.rows.is_empty() {
        body.push("**Best times**".into());
        body.extend(c.rows.iter().map(|r| {
            let car = if r.extra.is_empty() {
                String::new()
            } else {
                format!(" in a {}", r.extra)
            };
            format!("{}. **{}** {}{car}", r.pos, r.name, r.value)
        }));
    }
    c.body = body.join("\n\n");
    c.kind = "rivals".into();
    c.tag = "RIVALS".into();
    if g == Game::Fh2 {
        c.url = RIVALS_PAGE.into();
    }
    c
}

/// A garage pick of the week as a card.
fn pick(f: &Featured, kind: &str, tag: &str) -> Card {
    // "Mitsubishi Galant VR-4 by V3NUS"
    let by = match (f.car.is_empty(), f.author.is_empty()) {
        (false, false) => format!("{} by {}", f.car, f.author),
        (true, false) => format!("by {}", f.author),
        _ => f.car.clone(),
    };
    let class = if f.class.is_empty() {
        String::new()
    } else {
        format!(" ({} class)", f.class)
    };
    Card {
        kind: kind.into(),
        game: Game::Fh2.name().into(),
        tag: tag.into(),
        title: f.name.clone(),
        text: by,
        url: f.url.clone(),
        link: "Open the garage".into(),
        image: f.image.clone(),
        body: [
            f.note.clone(),
            format!("**{}**{class}, by **{}**", if f.car.is_empty() { &f.name } else { &f.car }, f.author),
        ]
        .into_iter()
        .filter(|l| !l.trim().is_empty() && l != "****, by ****")
        .collect::<Vec<_>>()
        .join("\n\n"),
        ..Default::default()
    }
}

fn spot(g: Option<Game>, card: Card) -> Spot {
    let picture = if card.image.is_empty() {
        splash(g)
    } else {
        format!("file:{}", card.image)
    };
    Spot { game: g, card, picture }
}

fn game_of(c: &Card) -> Option<Game> {
    games().into_iter().find(|g| g.name() == c.game)
}

/// Home's carousel: the notices given (the dash's choice of which are current, marked with their game), then the week's posts, the
/// garage's picks, the month's Rivals of each game in turn, and the newest records; at most `MAX_SPOTS`.
pub fn spots(src: &Sources, notices: &[Card], now: f64) -> Vec<Spot> {
    let mut out: Vec<Spot> = notices.iter().map(|n| spot(game_of(n), n.clone())).collect();
    out.extend(
        news(src, now)
            .into_iter()
            .filter(|c| c.at.is_some_and(|t| now - t <= FRESH && t <= now + DAY))
            // a post shows its own picture or its game's splash: one with neither (Azimuth's devlog) stays in News
            .filter(|c| !c.image.is_empty() || game_of(c).is_some())
            .take(NEWS_ON_HOME)
            .map(|c| spot(game_of(&c), c)),
    );
    // the week's best livery and photo here; their runners-up after Rivals and the records, while there is room
    let picks = |all: &[Featured], kind: &str, tag: &str| -> Vec<Spot> { all.iter().map(|f| spot(Some(Game::Fh2), pick(f, kind, tag))).collect() };
    let (mut liveries, mut photos) = (
        picks(&src.livery, "livery", "LIVERY OF THE WEEK"),
        picks(&src.photo, "photo", "PHOTO OF THE WEEK"),
    );
    let more: Vec<Spot> = liveries
        .split_off(liveries.len().min(1))
        .into_iter()
        .chain(photos.split_off(photos.len().min(1)))
        .collect();
    out.extend(liveries);
    out.extend(photos);
    // the month's Rivals: a different few each day, the games taking turns
    let day = (now / DAY).floor().max(0.0) as usize;
    let per_game: Vec<Vec<Spot>> = games()
        .into_iter()
        .map(|g| {
            let h = src.home[idx(g)].as_ref();
            let ended = h.and_then(|h| h["rotation"]["endsAt"].as_f64()).is_some_and(|e| e <= now);
            if ended {
                return Vec::new();
            }
            let events: Vec<Card> = src.cards(g, now).into_iter().filter(|c| c.kind == "challenge").collect();
            let n = events.len();
            (0..n.min(RIVALS_PER_GAME))
                .map(|i| spot(Some(g), rivals(events[(day * RIVALS_PER_GAME + i) % n].clone(), g)))
                .collect()
        })
        .collect();
    for i in 0..RIVALS_PER_GAME {
        out.extend(per_game.iter().filter_map(|v| v.get(i).cloned()));
    }
    for g in games() {
        let fresh = src.home[idx(g)]
            .as_ref()
            .and_then(|h| {
                h["records"]
                    .as_array()
                    .and_then(|r| r.iter().find(|x| x.is_object()))
                    .map(|r| r["at"].clone())
            })
            .and_then(|t| t.as_f64())
            .is_some_and(|t| now - t <= RECORD_FOR);
        if fresh {
            out.extend(src.cards(g, now).into_iter().filter(|c| c.kind == "record").map(|c| spot(Some(g), c)));
        }
    }
    out.extend(more);
    // an item with no picture of its own and no game to show the splash of (Azimuth's devlog) is not shown: the carousel is pictures
    out.retain(|s| !s.picture.is_empty());
    out.truncate(MAX_SPOTS);
    out
}

/// When Encore first saw each notice (its text -> unix seconds), kept in the cache so a notice leaves the carousel `NOTICE_FOR` after it
/// first came, across restarts. -> that time for `text`, remembered now when it is new.
pub fn first_seen(file: &Path, text: &str, now: f64) -> f64 {
    let mut seen: HashMap<String, f64> = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if let Some(t) = seen.get(text) {
        return *t;
    }
    seen.insert(text.to_string(), now);
    // only the last few are worth keeping
    if seen.len() > 20 {
        let mut v: Vec<(String, f64)> = seen.into_iter().collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v.truncate(20);
        seen = v.into_iter().collect();
    }
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(b) = serde_json::to_vec(&seen)
        && let Err(e) = std::fs::write(file, b)
    {
        tracing::warn!(target: "dash", error = %e, effect = "a notice may stay on Home longer", "feed.seen_unsaved");
    }
    now
}

/// The file `first_seen` keeps.
pub fn seen_file(dev: bool) -> PathBuf {
    encore_core::paths::cache_dir(dev).join("home-notices.json")
}

/// A picture into the cache (once): -> its file, or None when it did not come.
fn keep_picture(api: &encore_core::api::Api, dir: &Path, url: &str) -> Option<String> {
    if !url.starts_with("https://") {
        return None;
    }
    let file = picture_file(dir, url);
    let kept = file.is_file()
        || api
            .image(url, PICTURE_LIMIT)
            .map_err(|e| e.to_string())
            .and_then(|b| {
                std::fs::create_dir_all(dir)
                    .and_then(|_| std::fs::write(&file, b))
                    .map_err(|e| e.to_string())
            })
            .inspect_err(|e| tracing::warn!(target: "dash", url = %url, error = %e, effect = "shown without its picture", "feed.picture_unread"))
            .is_ok();
    kept.then(|| file.display().to_string())
}

/// The garage's picks of the week of a kind (`livery`, `photo`), best first, with their pictures in the cache: the weekly picks' JSON,
/// else the page's old single design of the week (the website before its weekly picks). A pick whose picture did not come is left out.
fn read_picks(api: &encore_core::api::Api, dir: &Path, kind: &str, page: &str) -> Vec<Featured> {
    let get = |url: &str| {
        api.call("GET", url, None, None, PAGE_LIMIT)
            .inspect_err(|e| tracing::info!(target: "dash", url = %url, error = %e, "feed.garage_unread"))
            .ok()
    };
    let json = get(&encore_core::garage::weekly_url(kind)).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let picks = match json {
        Some(doc) if doc["weeks"].is_array() => encore_core::garage::weekly(&doc, page),
        _ => get(page)
            .and_then(|b| encore_core::garage::featured(&String::from_utf8_lossy(&b), page))
            .into_iter()
            .collect(),
    };
    picks
        .into_iter()
        .filter_map(|mut f| {
            f.image = keep_picture(api, dir, &f.image)?;
            Some(f)
        })
        .collect()
}

/// One read of everything. `last`: the previous read, whose releases stay when GitHub is not asked this time.
pub fn read(dev: bool, with_releases: bool, last: &Sources) -> Sources {
    let dir = encore_core::paths::cache_dir(dev).join("news");
    // the server System > Server chose (PTR or Live), as the rest of the launcher reads
    let fh2 = encore_core::api::Api::current();
    let mut s = Sources::default();
    match fh2.home() {
        Ok(h) => s.home[0] = Some(h),
        Err(e) => tracing::warn!(target: "dash", game = "fh2", error = %e, "dash.home_unavailable"),
    }
    // FH3MP's home document, where its server has one (the same shape as FH2MP's)
    if let Ok(f) = crate::cli::fh3(dev, &[])
        && let Ok(api) = encore_core::api::Api::new(&f.server_base(), false)
    {
        match api.get_json("/fh3mp/v1/home") {
            Ok(h) if h.is_object() => s.home[1] = Some(h),
            Ok(_) => {}
            Err(e) => tracing::info!(target: "dash", game = "fh3", error = %e, "dash.home_unavailable"),
        }
    }
    s.livery = read_picks(&fh2, &dir, "livery", LIVERY_PAGE);
    s.photo = read_picks(&fh2, &dir, "photo", PHOTO_PAGE);
    s.releases = if with_releases {
        let list = |r: encore_core::manifest::Releases, g: &str| {
            r.list(RELEASES_KEPT)
                .inspect_err(|e| tracing::info!(target: "dash", game = g, error = %e, "feed.releases_unread"))
                .unwrap_or_default()
        };
        [
            list(encore_core::manifest::Releases::github("Charelene/FH2MP"), "fh2"),
            list(encore_fh3::releases(), "fh3"),
        ]
    } else {
        last.releases.clone()
    };
    // the posts' pictures
    let urls: Vec<String> = s
        .home
        .iter()
        .flatten()
        .flat_map(|h| h["news"].as_array().cloned().unwrap_or_default())
        .filter_map(|n| n["image"].as_str().map(str::to_string))
        .collect();
    for u in urls {
        if let Some(f) = keep_picture(&fh2, &dir, &u) {
            s.pictures.insert(u, f);
        }
    }
    s
}

/// Reads every 15 minutes until the dash is gone.
pub fn start(dev: bool, tx: Sender<Sources>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let mut n = 0u32;
        let mut last = Sources::default();
        loop {
            let s = read(dev, n.is_multiple_of(RELEASES_EVERY), &last);
            n = n.wrapping_add(1);
            if s != last {
                last = s.clone();
                if tx.send(s).is_err() {
                    return;
                }
                wake();
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// `--screen home` (screenshots): what the servers said on 2026-11-26 (FH2MP's home document, cut down, and the garage's livery of
/// the week), its pictures left out.
pub fn sample() -> Sources {
    let home = serde_json::json!({
        "release": {"tag": "v1.5.2", "name": "FH2MP v1.5.2 (hotfix)", "url": "https://github.com/Charelene/FH2MP/releases/tag/v1.5.2",
                    "published": "2026-11-24T15:38:14Z", "body": "- **Police lightbars online.** With the optional PoliceLightbars add-on."},
        "azimuth": {"posts": [{"title": "Horizon is relative", "url": "https://almost-there-games.itch.io/azimuth/devlog/1808134/horizon-is-relative",
                               "date": 1795686314, "summary": "As we do roughly every two weeks, here's a short status update."}]},
        "rotation": {"label": "November 2026", "endsAt": 1796083200},
        "events": [
            {"name": "One-Make: F1 GT: Short Circuit", "track": "Saint-Martin Short Circuit", "laps": 1, "km": 1.96, "class": "S2",
             "description": "One lap of Saint-Martin Short Circuit (2.0 km). F1 GT only.",
             "rows": [{"position": 1, "gamertag": "ACIDSIDE444", "score": 38.20368576049805, "car": "F1 GT"},
                      {"position": 2, "gamertag": "pork lost it", "score": 38.423789978027344, "car": "F1 GT"}]},
            {"name": "S1 Class Dash: Promenade Circuit", "track": "Nice Promenade Circuit", "laps": 1, "km": 1.66, "class": "S1",
             "rows": [{"position": 1, "gamertag": "Cprl Punishment", "score": 33.13067626953125, "car": "Impreza WRX STI"}]},
            {"name": "Toyota Showdown: Vitesse Circuit", "track": "Sisteron Vitesse Circuit", "laps": 1, "km": 2.94, "class": "D",
             "rows": [{"position": 1, "gamertag": "Cprl Punishment", "score": 74.02620697021484, "car": "Celica GT"}]}
        ]
    });
    Sources {
        home: [Some(home), None],
        livery: vec![Featured {
            rank: 1,
            heading: "Livery of the week #1: Modern Rally".into(),
            name: "Modern Rally".into(),
            author: "V3NUS".into(),
            car: "Mitsubishi Galant VR-4".into(),
            class: "C".into(),
            note: "#1 this week: 101 downloads, 0 likes.".into(),
            image: String::new(),
            url: LIVERY_PAGE.into(),
        }],
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: f64 = 1_796_000_000.0;

    fn fh2_home() -> Value {
        json!({
            "news": [{"title": "Server move", "text": "Tonight", "date": NOW - 2.0 * DAY},
                     {"title": "Old post", "text": "Long ago", "date": NOW - 30.0 * DAY}],
            "release": {"tag": "v1.5.2", "name": "FH2MP v1.5.2 (hotfix)", "body": "- Lightbars", "published": "2026-11-24T15:38:14Z",
                        "url": "https://github.com/Charelene/FH2MP/releases/tag/v1.5.2"},
            "rotation": {"endsAt": NOW + 5.0 * DAY},
            "events": [{"name": "One", "track": "Nice", "rows": [{"gamertag": "Fox", "score": 88.25, "car": "Viper"}]},
                       {"name": "Two", "rows": []}, {"name": "Three", "rows": []}],
            "records": [{"gamertag": "Wolf", "event": "One", "score": 87.0, "at": NOW - DAY}],
            "azimuth": {"posts": [{"title": "New", "url": "https://itch.io/a/1", "date": NOW - DAY},
                                  {"title": "Older", "url": "https://itch.io/a/2", "date": NOW - 20.0 * DAY}]}
        })
    }

    fn livery() -> Featured {
        Featured {
            rank: 1,
            heading: "Livery of the week: Modern Rally".into(),
            name: "Modern Rally".into(),
            author: "V3NUS".into(),
            car: "Mitsubishi Galant VR-4".into(),
            class: "C".into(),
            note: "Most downloaded new livery this week.".into(),
            image: "/cache/news/abc".into(),
            url: LIVERY_PAGE.into(),
        }
    }

    #[test]
    fn the_carousel_keeps_only_what_is_current_and_names_each_items_game() {
        let src = Sources {
            home: [
                Some(fh2_home()),
                Some(json!({"rotation": {"endsAt": NOW - 1.0}, "events": [{"name": "Ended", "rows": []}]})),
            ],
            livery: vec![livery()],
            ..Default::default()
        };
        let notice = Card {
            kind: "notice".into(),
            game: Game::Fh2.name().into(),
            title: "FH2MP".into(),
            text: "Voice chat".into(),
            ..Default::default()
        };
        let s = spots(&src, &[notice], NOW);
        let what: Vec<(&str, &str)> = s.iter().map(|x| (x.card.kind.as_str(), x.card.title.as_str())).collect();
        assert_eq!(
            what,
            [
                ("notice", "FH2MP"),
                ("news", "Server move"),
                ("news", "FH2MP v1.5.2 (hotfix)"),
                ("livery", "Modern Rally"),
                // two of the month's three events, by the day; FH3's rotation has ended
                ("rivals", s[4].card.title.as_str()),
                ("rivals", s[5].card.title.as_str()),
                ("record", "Wolf"),
            ]
        );
        assert!(s.iter().all(|x| !x.card.title.contains("Old")), "a month-old post stays in News only");
        assert!(s[4..6].iter().all(|x| x.game == Some(Game::Fh2) && x.picture == "art:splash-fh2"));
        assert_ne!(s[4].card.title, s[5].card.title);
        assert_eq!(s[3].picture, "file:/cache/news/abc", "the livery shows its own picture");
        assert!(
            s.iter().all(|x| !x.picture.is_empty()),
            "every item has a picture: Azimuth's devlog stays in News"
        );
        assert_eq!(s[0].game, Some(Game::Fh2));
        assert_eq!(s[3].card.text, "Mitsubishi Galant VR-4 by V3NUS");
        assert!(s.len() <= MAX_SPOTS);
    }

    /// The user, 2026-11-27: three liveries and three photos of the week. The best of each comes early, the runners-up after Rivals.
    #[test]
    fn the_weeks_best_livery_and_photo_come_first_and_their_runners_up_after_rivals() {
        let three = |kind: &str| -> Vec<Featured> {
            (1..=3)
                .map(|n| Featured {
                    rank: n,
                    name: format!("{kind} {n}"),
                    image: format!("/cache/news/{kind}{n}"),
                    ..livery()
                })
                .collect()
        };
        let src = Sources {
            home: [Some(fh2_home()), None],
            livery: three("livery"),
            photo: three("photo"),
            ..Default::default()
        };
        let s = spots(&src, &[], NOW);
        let titles: Vec<&str> = s.iter().map(|x| x.card.title.as_str()).collect();
        let at = |t: &str| titles.iter().position(|x| *x == t).unwrap();
        assert!(at("livery 1") < at("photo 1") && at("photo 1") < at(s.iter().find(|x| x.card.kind == "rivals").unwrap().card.title.as_str()));
        assert!(at("Wolf") < at("livery 2"), "the record before the runners-up");
        assert_eq!(
            &titles[at("livery 2")..],
            &["livery 2", "livery 3", "photo 2", "photo 3"][..titles.len() - at("livery 2")]
        );
        assert_eq!(s[at("photo 1")].card.kind, "photo");
        assert_eq!(s.len(), MAX_SPOTS);
    }

    #[test]
    fn rivals_turn_over_by_the_day_and_read_with_their_best_times() {
        let src = Sources {
            home: [Some(fh2_home()), None],
            ..Default::default()
        };
        let titles = |now: f64| -> Vec<String> {
            spots(&src, &[], now)
                .into_iter()
                .filter(|s| s.card.kind == "rivals")
                .map(|s| s.card.title)
                .collect()
        };
        assert_ne!(titles(NOW), titles(NOW + DAY));
        let one = spots(&src, &[], NOW)
            .into_iter()
            .find(|s| s.card.title == "Nice" || s.card.title == "One");
        if let Some(one) = one {
            assert!(one.card.body.contains("1. **Fox** 1:28.250 in a Viper"), "{}", one.card.body);
            assert_eq!(one.card.url, RIVALS_PAGE);
        }
    }

    #[test]
    fn news_has_every_post_newest_first_with_older_releases_and_the_whole_devlog() {
        let src = Sources {
            home: [Some(fh2_home()), None],
            releases: [
                vec![
                    json!({"tag": "v1.5.2", "name": "FH2MP v1.5.2 (hotfix)", "body": "- a", "url": "https://github.com/Charelene/FH2MP/releases/tag/v1.5.2", "published": "2026-11-24T15:38:14Z"}),
                    json!({"tag": "v1.5.1", "name": "", "body": "- b", "url": "https://github.com/Charelene/FH2MP/releases/tag/v1.5.1", "published": "2026-11-20T10:00:00Z"}),
                    json!({"tag": "v1.6.0-rc1", "name": "", "body": "", "url": "", "published": "2026-11-25T10:00:00Z", "prerelease": true}),
                ],
                vec![
                    json!({"tag": "v0.1.9", "name": "", "body": "- c", "url": "https://github.com/Charelene/FH3MP/releases/tag/v0.1.9", "published": "2026-11-22T10:00:00Z"}),
                ],
            ],
            ..Default::default()
        };
        let n = news(&src, NOW);
        let titles: Vec<&str> = n.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "New",
                "Server move",
                "FH2MP v1.5.2 (hotfix)",
                "FH3MP v0.1.9",
                "FH2MP v1.5.1",
                "Older",
                "Old post"
            ]
        );
        assert_eq!(n[3].game, "Forza Horizon 3");
        assert_eq!(n[0].game, "", "the devlog is no one game's");
        assert!(n.windows(2).all(|w| w[0].at >= w[1].at));
    }

    #[test]
    fn a_notice_is_first_seen_once() {
        let d = std::env::temp_dir().join(format!("encore-feed-{}", std::process::id()));
        let f = d.join("seen.json");
        assert_eq!(first_seen(&f, "hello", 100.0), 100.0);
        assert_eq!(first_seen(&f, "hello", 900.0), 100.0);
        assert_eq!(first_seen(&f, "other", 900.0), 900.0);
        let _ = std::fs::remove_dir_all(d);
    }
}

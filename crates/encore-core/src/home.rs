//! What the home page shows (launcher/fh2mp_launcher/core.py home_cards and its helpers): the server's /v1/home document, or the same
//! shape put together from the server config, GitHub's release notes and the website's stats for a server that has no /v1/home. Cards come
//! most interesting first: news, the latest release, this month's first Rivals event, the newest record, the newest Azimuth devlog post,
//! the car of the week, the community, then the other events.

use serde_json::{Value, json};

/// One card: what it says, its picture and link, and what its detail view shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub kind: String,
    /// The game it is from, as its name is shown ("Forza Horizon 2"); "" when it is about no one game (Azimuth's devlog).
    pub game: String,
    pub tag: String,
    pub title: String,
    pub text: String,
    pub url: String,
    pub link: String,
    pub image: String,
    /// Big letters on the card's art.
    pub glyph: String,
    /// Markdown for the detail view.
    pub body: String,
    pub facts: Vec<(String, String)>,
    pub rows: Vec<Row>,
    /// "play" when the detail view offers to start the game, with its label.
    pub action: String,
    pub action_label: String,
    /// When it was posted (unix seconds): a release's `published`, a devlog post's or a news item's `date`.
    pub at: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub pos: i64,
    pub name: String,
    pub value: String,
    pub extra: String,
}

/// Release notes (markdown) -> their first bullet as plain text, shortened to `limit` characters.
pub fn release_summary(body: &str, limit: usize) -> String {
    let lines: Vec<&str> = body.lines().map(str::trim).collect();
    let pick = lines
        .iter()
        .find_map(|l| l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")))
        .or_else(|| {
            lines
                .iter()
                .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('>'))
                .copied()
        })
        .unwrap_or("");
    let pick = regex::Regex::new(r"\[([^\]]*)\]\([^)]*\)").unwrap().replace_all(pick, "$1");
    let pick: String = pick.chars().filter(|c| !"*_`".contains(*c)).collect::<String>().trim().to_string();
    if pick.chars().count() <= limit {
        return pick;
    }
    let cut: String = pick.chars().take(limit - 1).collect();
    format!("{}…", cut.trim_end_matches([' ', ',', '.', ';', ':']))
}

/// 88.25 -> "1:28.250"; "" for anything that is not a time.
pub fn lap_time(seconds: &Value) -> String {
    match seconds.as_f64() {
        Some(s) if s > 0.0 => format!("{}:{:06.3}", (s / 60.0).floor() as i64, s % 60.0),
        _ => String::new(),
    }
}

/// unix time -> "just now" / "5 min ago" / "3 h ago" / "2 days ago"; "" when unknown.
pub fn ago(t: &Value, now: f64) -> String {
    let Some(t) = t.as_f64().filter(|t| *t > 0.0) else {
        return String::new();
    };
    let d = (now - t) as i64;
    match d {
        d if d < 60 => "just now".into(),
        d if d < 3600 => format!("{} min ago", d / 60),
        d if d < 2 * 86400 => format!("{} h ago", d / 3600),
        d => format!("{} days ago", d / 86400),
    }
}

/// unix time -> "ends in 9 days" / "ends in 5 h" / "ends in 20 min"; "" when unknown or past.
pub fn countdown(ends_at: &Value, now: f64) -> String {
    let Some(e) = ends_at.as_f64() else { return String::new() };
    let left = (e - now) as i64;
    match left {
        l if l <= 0 => String::new(),
        l if l >= 2 * 86400 => format!("ends in {} days", l / 86400),
        l if l >= 3600 => format!("ends in {} h", l / 3600),
        l => format!("ends in {} min", (l / 60).max(1)),
    }
}

/// GitHub release notes for the detail view: quotes become plain paragraphs, headings one level smaller.
pub fn notes_markdown(body: &str) -> String {
    let unquoted = regex::Regex::new(r"(?m)^> ?").unwrap().replace_all(body, "");
    regex::Regex::new(r"(?m)^(#{1,5}) ")
        .unwrap()
        .replace_all(&unquoted, |c: &regex::Captures| format!("{} ", "#".repeat((c[1].len() + 1).min(6))))
        .into_owned()
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A time as the server writes it: unix seconds, or an RFC 3339 string (GitHub's `published`). None when it is neither or not after 1970.
fn posted(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| {
            v.as_str()
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .map(|t| t.timestamp() as f64)
        })
        .filter(|t| *t > 0.0)
}

fn https(v: &Value, prefix: &str) -> String {
    v.as_str().filter(|u| u.starts_with(prefix)).unwrap_or("").to_string()
}

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn event_card(e: &Value, ends: &str) -> Card {
    let rows: Vec<&Value> = e["rows"]
        .as_array()
        .map(|r| r.iter().filter(|x| x.is_object()).collect())
        .unwrap_or_default();
    let text = match rows.first() {
        Some(r) => format!("Best: {} · {}", s(&r["gamertag"]), lap_time(&r["score"])),
        None => "No times yet. Set the first one!".into(),
    };
    let km = e["km"]
        .as_f64()
        .filter(|k| *k != 0.0)
        .map(|k| format!("{} km", Value::from(k).to_string().trim_end_matches(".0")))
        .unwrap_or_default();
    let laps = e["laps"].as_i64().filter(|l| *l != 0).map(|l| l.to_string()).unwrap_or_default();
    let facts: Vec<(String, String)> = [
        ("Track", s(&e["track"])),
        ("Length", km),
        ("Laps", laps),
        ("Cars", s(&e["description"])),
        ("Ends", ends.replace("ends ", "")),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let title = [s(&e["name"]), s(&e["track"])]
        .into_iter()
        .find(|x| !x.is_empty())
        .unwrap_or_else(|| "Monthly Rivals".into());
    Card {
        kind: "challenge".into(),
        tag: "MONTHLY CHALLENGE".into(),
        title,
        text,
        glyph: s(&e["class"]),
        facts,
        rows: rows
            .iter()
            .enumerate()
            .map(|(i, r)| Row {
                pos: r["position"].as_i64().unwrap_or(i as i64 + 1),
                name: s(&r["gamertag"]),
                value: lap_time(&r["score"]),
                extra: s(&r["car"]),
            })
            .collect(),
        action: "play".into(),
        action_label: if rows.is_empty() {
            "Set the first time".into()
        } else {
            "Beat these times".into()
        },
        ..Default::default()
    }
}

/// The /v1/home shape for a server without it: from the launcher config, GitHub's newest release and the website's stats.
pub fn fallback(server: &Value, release: Option<&Value>, stats: &Value) -> Value {
    let st = if stats["available"].as_bool() == Some(true) {
        stats.clone()
    } else {
        json!({})
    };
    json!({
        "motd": server["motd"].as_str().unwrap_or(""), "news": server["news"].as_array().cloned().unwrap_or_default(),
        "heroImage": server["heroImage"].as_str().unwrap_or(""), "release": release.cloned().unwrap_or(Value::Null),
        "azimuth": {"latest": "", "supported": server["latestAzimuth"].as_str().unwrap_or(""), "posts": []},
        "rotation": {}, "events": [], "records": [], "cars": [],
        "stats": if st.as_object().is_some_and(|o| !o.is_empty()) {
            json!({"online": server["online"], "accounts": st["accounts"], "clubs": st["clubs"], "runs": st["scores"], "designs": st["userContent"]})
        } else { json!({}) },
    })
}

/// The home carousel. `game_name` names the release card ("<game> v1.4.1" when the release has no name); `website` is the community
/// card's link.
pub fn cards(h: &Value, now: f64, game_name: &str, website: &str) -> Vec<Card> {
    let mut out = Vec::new();
    for n in h["news"].as_array().into_iter().flatten().filter(|n| n["title"].is_string()) {
        let url = s(&n["url"]);
        out.push(Card {
            kind: "news".into(),
            tag: [s(&n["tag"]), "NEWS".into()].into_iter().find(|x| !x.is_empty()).unwrap().to_uppercase(),
            title: s(&n["title"]),
            text: s(&n["text"]),
            url: if url.starts_with("https://") || url.starts_with("http://") {
                url
            } else {
                String::new()
            },
            link: "Read more".into(),
            image: https(&n["image"], "https://"),
            body: s(&n["text"]),
            at: posted(&n["date"]),
            ..Default::default()
        });
    }
    let rel = &h["release"];
    if rel["tag"].as_str().is_some_and(|t| !t.is_empty()) {
        out.push(Card {
            kind: "news".into(),
            tag: "PATCH NOTES".into(),
            title: rel["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("{game_name} {}", s(&rel["tag"]))),
            text: release_summary(rel["body"].as_str().unwrap_or(""), 110),
            url: https(&rel["url"], "https://github.com/"),
            link: "View on GitHub".into(),
            body: notes_markdown(rel["body"].as_str().unwrap_or("")),
            at: posted(&rel["published"]),
            ..Default::default()
        });
    }
    let ends = countdown(&h["rotation"]["endsAt"], now);
    let events: Vec<Card> = h["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e.is_object())
        .map(|e| event_card(e, &ends))
        .collect();
    out.extend(events.iter().take(1).cloned());
    if let Some(r) = h["records"].as_array().and_then(|r| r.iter().find(|x| x.is_object())) {
        let when = ago(&r["at"], now);
        let facts = [
            ("Event", s(&r["event"])),
            ("Time", lap_time(&r["score"])),
            ("Car", s(&r["car"])),
            ("Class", s(&r["class"])),
            ("Set", when.clone()),
        ]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        out.push(Card {
            kind: "record".into(),
            tag: "NEW RECORD".into(),
            title: s(&r["gamertag"]),
            text: format!(
                "{} · {}{}",
                s(&r["event"]),
                lap_time(&r["score"]),
                if when.is_empty() { String::new() } else { format!(" · {when}") }
            ),
            glyph: "#1".into(),
            facts,
            action: "play".into(),
            action_label: "Beat it".into(),
            ..Default::default()
        });
    }
    if let Some(p) = h["azimuth"]["posts"]
        .as_array()
        .and_then(|p| p.iter().find(|x| !https(&x["url"], "https://").is_empty()))
    {
        let when = ago(&p["date"], now);
        out.push(Card {
            kind: "news".into(),
            tag: "AZIMUTH DEVLOG".into(),
            title: s(&p["title"]),
            text: s(&p["summary"]),
            url: s(&p["url"]),
            link: "Read on itch.io".into(),
            body: format!(
                "{}{}",
                s(&p["summary"]),
                if when.is_empty() {
                    String::new()
                } else {
                    format!("\n\n*Posted {when}*")
                }
            ),
            at: posted(&p["date"]),
            ..Default::default()
        });
    }
    let cars: Vec<&Value> = h["cars"]
        .as_array()
        .map(|c| c.iter().filter(|x| x["car"].is_string()).collect())
        .unwrap_or_default();
    if let Some(first) = cars.first() {
        out.push(Card {
            kind: "car".into(),
            tag: "CAR OF THE WEEK".into(),
            title: s(&first["car"]),
            text: format!("{} Rivals runs this week", thousands(first["runs"].as_i64().unwrap_or(0))),
            body: "Most raced in Rivals over the last seven days.".into(),
            rows: cars
                .iter()
                .enumerate()
                .map(|(i, c)| Row {
                    pos: i as i64 + 1,
                    name: s(&c["car"]),
                    value: format!("{} runs", thousands(c["runs"].as_i64().unwrap_or(0))),
                    extra: String::new(),
                })
                .collect(),
            ..Default::default()
        });
    }
    let st = &h["stats"];
    if let Some(accounts) = st["accounts"].as_i64() {
        let facts: Vec<(&str, Option<i64>)> = vec![
            ("Online now", st["online"].as_i64()),
            ("Drivers", Some(accounts)),
            ("Car clubs", st["clubs"].as_i64()),
            ("Rivals times", st["runs"].as_i64()),
            ("Shared designs", st["designs"].as_i64()),
        ];
        let text = facts[2..4]
            .iter()
            .filter_map(|(k, v)| v.map(|v| format!("{} {}", thousands(v), k.to_lowercase())))
            .collect::<Vec<_>>()
            .join(" · ");
        out.push(Card {
            kind: "community".into(),
            tag: "COMMUNITY".into(),
            title: format!("{} drivers", thousands(accounts)),
            text,
            url: website.into(),
            link: "Open the website".into(),
            facts: facts.iter().filter_map(|(k, v)| v.map(|v| (k.to_string(), thousands(v)))).collect(),
            ..Default::default()
        });
    }
    out.extend(events.into_iter().skip(1));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_formats_as_core_py() {
        assert_eq!(lap_time(&json!(88.25)), "1:28.250");
        assert_eq!(lap_time(&json!(0)), "");
        assert_eq!(ago(&json!(1000.0), 1030.0), "just now");
        assert_eq!(ago(&json!(1000.0), 1000.0 + 3.0 * 3600.0), "3 h ago");
        assert_eq!(ago(&json!(1000.0), 1000.0 + 5.0 * 86400.0), "5 days ago");
        assert_eq!(countdown(&json!(1000.0 + 9.5 * 86400.0), 1000.0), "ends in 9 days");
        assert_eq!(countdown(&json!(1000.0 + 59.0), 1000.0), "ends in 1 min");
        assert_eq!(countdown(&json!(10.0), 1000.0), "");
        assert_eq!(
            release_summary("## FH2MP 1.4.1\n- **Guide** fixes, see [#476](https://x)\n- more", 110),
            "Guide fixes, see #476"
        );
        assert_eq!(release_summary("- abcdefghij klmnop", 12), "abcdefghij…");
        assert_eq!(notes_markdown("# Title\n> quoted\n## Sub"), "## Title\nquoted\n### Sub");
        assert_eq!(thousands(1234567), "1,234,567");
    }

    #[test]
    fn the_carousel_in_its_order() {
        let h = json!({
            "news": [{"title": "Server move", "tag": "ops", "text": "Tonight", "url": "javascript:x"}],
            "release": {"tag": "v1.4.1", "name": "", "body": "- Guide fixes", "published": "2026-11-16T20:22:03Z","url": "https://github.com/Charelene/FH2MP/releases/tag/v1.4.1"},
            "rotation": {"endsAt": 1000.0 + 3.0 * 86400.0},
            "events": [{"name": "Coast Sprint", "track": "Nice", "km": 4.2, "laps": 2, "class": "A", "rows": [{"gamertag": "Fox", "score": 88.25, "car": "Viper"}]},
                       {"name": "Second", "rows": []}],
            "records": [{"gamertag": "Wolf", "event": "Coast Sprint", "score": 87.0, "at": 900.0}],
            "azimuth": {"posts": [{"title": "1.0.5", "summary": "faster", "url": "https://almost-there-games.itch.io/azimuth/devlog/1", "date": 0}]},
            "cars": [{"car": "Viper", "runs": 1234}],
            "stats": {"accounts": 5120, "clubs": 40, "runs": 9000, "online": 21}
        });
        let c = cards(&h, 1000.0, "FH2MP", "https://forza.scuffed.af");
        let tags: Vec<&str> = c.iter().map(|x| x.tag.as_str()).collect();
        assert_eq!(
            tags,
            [
                "OPS",
                "PATCH NOTES",
                "MONTHLY CHALLENGE",
                "NEW RECORD",
                "AZIMUTH DEVLOG",
                "CAR OF THE WEEK",
                "COMMUNITY",
                "MONTHLY CHALLENGE"
            ]
        );
        assert_eq!(c[0].url, "", "only http(s) links");
        assert_eq!(c[1].title, "FH2MP v1.4.1");
        assert_eq!(c[2].text, "Best: Fox · 1:28.250");
        assert!(c[2].facts.contains(&("Ends".to_string(), "in 3 days".to_string())));
        assert_eq!(c[3].text, "Coast Sprint · 1:27.000 · 1 min ago");
        assert_eq!(c[5].text, "1,234 Rivals runs this week");
        assert_eq!(
            (c[6].title.as_str(), c[6].text.as_str()),
            ("5,120 drivers", "40 car clubs · 9,000 rivals times")
        );
        assert_eq!(c[7].action_label, "Set the first time");
        // 2026-11-16T20:22:03Z: 20 773 days after 1970-01-01, plus 20:22:03
        assert_eq!(c[1].at, Some(20_773.0 * 86_400.0 + 73_323.0), "GitHub's published time");
        assert_eq!((c[0].at, c[4].at), (None, None), "no date, or a date of 0");
    }
}

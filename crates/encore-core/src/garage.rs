//! The website's garage: its picks of the week. Since the weekly picks (three liveries and three photos, fixed for the week) it serves them
//! as JSON (`/api/garage/weekly/?kind=livery|photo`, read by `weekly`). Before them it had one design of the week, read from the page's own
//! markup by `featured` (`<section class="fz-featured">`: the preview, `fh-featured-title`, the
//! `fz-by` line with the author in `<b>` and the car after it, the `fz-muted` note under it). A page without the block (the photos page
//! has none yet) gives nothing, and so does a page whose markup changed: the home carousel then simply has no card for it.

/// A garage page's design of the week.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Featured {
    /// Its place among the week's picks (1 to 3); 1 for the old single design of the week.
    pub rank: u32,
    /// The heading as the page writes it ("Livery of the week: Modern Rally").
    pub heading: String,
    /// The design's own name ("Modern Rally"): the heading after its colon, else the picture's alt text.
    pub name: String,
    pub author: String,
    pub car: String,
    /// The car's class badge ("C"), "" when none.
    pub class: String,
    /// The line under it ("Most downloaded new livery this week: 101 downloads, 0 likes.").
    pub note: String,
    /// Its preview, absolute (https).
    pub image: String,
    /// The page it was read from.
    pub url: String,
}

fn decode(s: &str) -> String {
    let tags = regex::Regex::new(r"<[^>]*>").unwrap();
    let plain = tags.replace_all(s, " ");
    let out = plain
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `https://host/garage/?kind=livery` + `/garage/7106/preview.png` -> `https://host/garage/7106/preview.png`; only https comes back.
fn absolute(page: &str, src: &str) -> String {
    if src.starts_with("https://") {
        return src.to_string();
    }
    let Some(rest) = page.strip_prefix("https://") else {
        return String::new();
    };
    let host = rest.split('/').next().unwrap_or("");
    match src.strip_prefix('/') {
        Some(path) if !host.is_empty() && !path.starts_with('/') => format!("https://{host}/{path}"),
        _ => String::new(),
    }
}

/// The design of the week on the garage page `html` read from `page` (its address, for the picture's).
pub fn featured(html: &str, page: &str) -> Option<Featured> {
    let start = html.find("class=\"fz-featured")?;
    let section = &html[start..];
    let section = &section[..section.find("</section>").unwrap_or(section.len())];
    let grab = |re: &str| {
        regex::Regex::new(re)
            .unwrap()
            .captures(section)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
    };
    let src = grab(r#"<img[^>]*\ssrc="([^"]+)""#)?;
    let image = absolute(page, &decode(&src));
    if image.is_empty() {
        return None;
    }
    let alt = grab(r#"<img[^>]*\salt="([^"]*)""#).map(|a| decode(&a)).unwrap_or_default();
    let heading = grab(r"(?s)<h2[^>]*>(.*?)</h2>").map(|h| decode(&h)).unwrap_or_default();
    let name = heading
        .split_once(':')
        .map(|(_, n)| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or(alt);
    let by = grab(r#"(?s)<div class="fz-by[^"]*">(.*?)</div>"#).unwrap_or_default();
    let author = regex::Regex::new(r"(?s)<b>(.*?)</b>")
        .unwrap()
        .captures(&by)
        .map(|c| decode(&c[1]))
        .unwrap_or_default();
    let class = regex::Regex::new(r#"(?s)<span class="fz-badge[^"]*">(.*?)</span>"#)
        .unwrap()
        .captures(&by)
        .map(|c| decode(&c[1]))
        .unwrap_or_default();
    // the car: what follows the author, without the class badge
    let car = by
        .split_once("</b>")
        .map(|(_, rest)| {
            let rest = regex::Regex::new(r#"(?s)<span class="fz-badge.*?</span>"#).unwrap().replace_all(rest, "");
            decode(&rest)
        })
        .unwrap_or_default();
    let note = grab(r#"(?s)<p class="fz-muted[^"]*">(.*?)</p>"#).map(|p| decode(&p)).unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    Some(Featured {
        rank: 1,
        heading,
        name,
        author,
        car,
        class,
        note,
        image,
        url: page.to_string(),
    })
}

/// The garage's JSON of the weekly picks of a kind (`livery` or `photo`).
pub fn weekly_url(kind: &str) -> String {
    format!("https://forza.scuffed.af/api/garage/weekly/?kind={kind}")
}

/// This week's picks in the website's `/api/garage/weekly/` answer (`{"kind", "weeks": [{"week", "picks": [...]}]}`, this week first),
/// in their order; `page` is the garage page each links to. A pick with no preview (`preview` null, or not https) has no `image`.
pub fn weekly(doc: &serde_json::Value, page: &str) -> Vec<Featured> {
    let kind = doc["kind"].as_str().unwrap_or("");
    let what = if kind == "photo" { "Photo" } else { "Livery" };
    let mut picks: Vec<Featured> = doc["weeks"][0]["picks"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|p| {
            let name = p["title"].as_str().unwrap_or("").trim().to_string();
            if name.is_empty() {
                return None;
            }
            let rank = p["rank"].as_u64().unwrap_or(1) as u32;
            let n = |k: &str| p[k].as_u64().unwrap_or(0);
            let plural = |v: u64, one: &str| format!("{v} {one}{}", if v == 1 { "" } else { "s" });
            Some(Featured {
                rank,
                heading: format!("{what} of the week #{rank}: {name}"),
                name,
                author: p["gamertag"].as_str().unwrap_or("").to_string(),
                car: p["car"].as_str().unwrap_or("").to_string(),
                class: p["class"].as_str().unwrap_or("").to_string(),
                note: format!(
                    "#{rank} this week: {}, {}.",
                    plural(n("downloads"), "download"),
                    plural(n("likes"), "like")
                ),
                image: p["preview"].as_str().filter(|u| u.starts_with("https://")).unwrap_or("").to_string(),
                url: page.to_string(),
            })
        })
        .collect();
    picks.sort_by_key(|f| f.rank);
    picks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The livery page as the website served it on 2026-11-26.
    const PAGE: &str = r##"<div class="fz-wrap"><nav class="fz-kind"></nav>
    <section class="fz-featured fh-section-gap" aria-label="Livery of the week">
        <div class="fz-shot"><img src="/garage/7106/preview.png?v=2" alt="Modern Rally" loading="lazy"></div>
        <div class="fz-featured-body">
            <h2 class="fh-featured-title">Livery of the week: Modern Rally</h2>
            <div class="fz-by"><span class="fz-avatar" style="--c: var(--ctp-yellow)">V</span><b>V3NUS</b> Mitsubishi Galant VR-4 <span class="fz-badge fz-class fz-class-c">C</span></div>
            <p class="fz-muted fh-mb-0">Most downloaded new livery this week: 101 downloads, 0 likes.</p>
            <div class="fz-row"><a class="fz-btn fz-btn-secondary" href="#how-to-get">How to get it in game</a></div>
        </div>
    </section>
    <div class="fh-garage"><article class="fz-design"><img src="/garage/186/preview.png?v=2" alt=""></article></div>"##;

    #[test]
    fn the_livery_of_the_week_from_the_garage_page() {
        let f = featured(PAGE, "https://forza.scuffed.af/garage/?kind=livery").unwrap();
        assert_eq!(f.name, "Modern Rally");
        assert_eq!(f.heading, "Livery of the week: Modern Rally");
        assert_eq!(f.author, "V3NUS");
        assert_eq!(f.car, "Mitsubishi Galant VR-4");
        assert_eq!(f.class, "C");
        assert_eq!(f.note, "Most downloaded new livery this week: 101 downloads, 0 likes.");
        assert_eq!(f.image, "https://forza.scuffed.af/garage/7106/preview.png?v=2");
    }

    #[test]
    fn the_weeks_three_picks_from_the_garage_json() {
        let doc = serde_json::json!({"kind": "livery", "weeks": [
            {"week": "2026-11-23", "picks": [
                {"rank": 2, "id": 9, "title": "Second", "gamertag": "B", "car": "Celica GT", "class": "D", "likes": 1, "downloads": 3,
                 "preview": null},
                {"rank": 1, "id": 123, "title": "Modern Rally", "gamertag": "V3NUS", "car": "Mitsubishi Galant VR-4", "class": "C",
                 "likes": 8, "downloads": 14, "shared": 1763500000, "preview": "https://forza.scuffed.af/garage/123/preview.png?v=2"},
                {"rank": 3, "id": 5, "title": " ", "gamertag": "C"}
            ]},
            {"week": "2026-11-16", "picks": [{"rank": 1, "title": "Last week"}]}
        ]});
        let w = weekly(&doc, "https://forza.scuffed.af/garage/?kind=livery");
        assert_eq!(
            w.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["Modern Rally", "Second"],
            "this week's, by rank; untitled left out"
        );
        assert_eq!(w[0].heading, "Livery of the week #1: Modern Rally");
        assert_eq!(
            (w[0].author.as_str(), w[0].car.as_str(), w[0].class.as_str()),
            ("V3NUS", "Mitsubishi Galant VR-4", "C")
        );
        assert_eq!(w[0].note, "#1 this week: 14 downloads, 8 likes.");
        assert_eq!(w[0].image, "https://forza.scuffed.af/garage/123/preview.png?v=2");
        assert_eq!((w[1].image.as_str(), w[1].note.as_str()), ("", "#2 this week: 3 downloads, 1 like."));
        // no picks while the game server is away, or a page that is not the JSON
        assert!(weekly(&serde_json::json!({"kind": "photo", "weeks": [{"week": "2026-11-23", "picks": []}]}), "").is_empty());
        assert!(weekly(&serde_json::json!("<html>"), "").is_empty());
    }

    #[test]
    fn a_page_without_a_design_of_the_week_gives_nothing() {
        assert_eq!(
            featured(
                r#"<div class="fh-garage"><img src="/x.png"></div>"#,
                "https://forza.scuffed.af/garage/?kind=photo"
            ),
            None
        );
        // a picture that would not be https is left out with its design
        let odd = PAGE.replace("/garage/7106/preview.png?v=2", "//elsewhere/x.png");
        assert_eq!(featured(&odd, "https://forza.scuffed.af/garage/?kind=livery"), None);
    }

    #[test]
    fn entities_and_tags_come_out_of_the_words() {
        assert_eq!(decode("Tom &amp; Jerry&#39;s <i>R34</i>"), "Tom & Jerry's R34");
        assert_eq!(
            absolute("https://forza.scuffed.af/garage/?kind=photo", "/garage/1/preview.png"),
            "https://forza.scuffed.af/garage/1/preview.png"
        );
        assert_eq!(absolute("https://forza.scuffed.af/garage/", "preview.png"), "");
    }
}

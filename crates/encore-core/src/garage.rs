//! The website's garage pages (`/garage/?kind=livery`, `?kind=photo`): the design of the week the page puts over its grid. The website has
//! no JSON for it, so it is read from the page's own markup (`<section class="fz-featured">`: the preview, `fh-featured-title`, the
//! `fz-by` line with the author in `<b>` and the car after it, the `fz-muted` note under it). A page without the block (the photos page
//! has none yet) gives nothing, and so does a page whose markup changed: the home carousel then simply has no card for it.

/// A garage page's design of the week.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Featured {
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

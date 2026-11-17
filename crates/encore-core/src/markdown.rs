//! The little of Markdown the server's posts are written in (GitHub release notes, news text, Azimuth devlog summaries), as blocks the
//! launcher's news reader lays out: headings, paragraphs and list items. Links keep their words, emphasis and code marks go, pictures,
//! rules and HTML line breaks are left out. Lines of one paragraph join with a space, as Markdown joins them.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(String),
    Para(String),
    /// A list item: its mark ("•", or "1." for a numbered one) and its text.
    Item(String, String),
}

static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[[^\]]*\]\([^)]*\)").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]*)\]\([^)]*\)").unwrap());
static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{1,3})[.)]\s+(.*)$").unwrap());

/// A line's words as they read: links as their text, no emphasis or code marks, no pictures, spaces collapsed.
pub fn inline(text: &str) -> String {
    let t = IMAGE.replace_all(text, "");
    let t = LINK.replace_all(&t, "$1");
    let t = BREAK.replace_all(&t, " ");
    let t = t.replace("**", "").replace("__", "").replace(['*', '`'], "");
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn blocks(md: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let mut fence = false;
    let flush = |para: &mut Vec<&str>, out: &mut Vec<Block>| {
        let t = inline(&para.join(" "));
        if !t.is_empty() {
            out.push(Block::Para(t));
        }
        para.clear();
    };
    for raw in md.lines() {
        let line = raw.trim();
        if line.starts_with("```") {
            flush(&mut para, &mut out);
            fence = !fence;
            continue;
        }
        if fence {
            // code keeps its lines, one paragraph each
            if !line.is_empty() {
                out.push(Block::Para(line.to_string()));
            }
            continue;
        }
        let line = line.trim_start_matches('>').trim();
        if line.is_empty() {
            flush(&mut para, &mut out);
            continue;
        }
        // a rule: three or more of the same mark and nothing else
        if line.len() >= 3 && line.chars().filter(|c| !c.is_whitespace()).all(|c| c == '-' || c == '*' || c == '_') {
            flush(&mut para, &mut out);
            continue;
        }
        if let Some(h) = line.strip_prefix('#') {
            flush(&mut para, &mut out);
            let h = inline(h.trim_start_matches('#'));
            if !h.is_empty() {
                out.push(Block::Heading(h));
            }
            continue;
        }
        let item = ["- ", "* ", "+ "]
            .iter()
            .find_map(|m| line.strip_prefix(m))
            .map(|rest| ("•".to_string(), rest.to_string()))
            .or_else(|| NUMBERED.captures(line).map(|c| (format!("{}.", &c[1]), c[2].to_string())));
        if let Some((mark, rest)) = item {
            flush(&mut para, &mut out);
            out.push(Block::Item(mark, inline(&rest)));
            continue;
        }
        // an indented line straight under a list item goes on with that item
        if para.is_empty()
            && raw.starts_with([' ', '\t'])
            && let Some(Block::Item(_, text)) = out.last_mut()
        {
            let more = inline(line);
            if !more.is_empty() {
                text.push(' ');
                text.push_str(&more);
            }
            continue;
        }
        para.push(line);
    }
    flush(&mut para, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(t: &str) -> Block {
        Block::Heading(t.into())
    }
    fn p(t: &str) -> Block {
        Block::Para(t.into())
    }
    fn i(m: &str, t: &str) -> Block {
        Block::Item(m.into(), t.into())
    }

    #[test]
    fn release_notes_read_as_headings_paragraphs_and_items() {
        // FH2MP v1.4.4's notes as GitHub returns them, shortened
        let md = "## Fixed\n\n- **The game freezing right after joining an online Free Roam, on some PCs.** Voice chat opened your speakers.\n  It now opens nothing while voice chat is off.\n- See [the guide](https://forza.scuffed.af/guide) and `logs`.\n\nIf your game still freezes,\nsend your logs.<br>Thanks!";
        assert_eq!(
            blocks(md),
            [
                h("Fixed"),
                i(
                    "•",
                    "The game freezing right after joining an online Free Roam, on some PCs. Voice chat opened your speakers. It now opens nothing while voice chat is off."
                ),
                i("•", "See the guide and logs."),
                p("If your game still freezes, send your logs. Thanks!"),
            ]
        );
    }

    #[test]
    fn numbered_items_keep_their_numbers_and_quotes_rules_and_pictures_go() {
        let md = "> quoted line\n\n---\n\n1. first\n2) second\n\n![shot](https://x/y.png)\n\n```\ncargo run\n```\n#\n";
        assert_eq!(blocks(md), [p("quoted line"), i("1.", "first"), i("2.", "second"), p("cargo run")]);
    }

    #[test]
    fn snake_case_words_and_single_underscores_are_kept() {
        assert_eq!(inline("set FH2MP_MT=on in __bold__ *it*"), "set FH2MP_MT=on in bold it");
        assert!(blocks("").is_empty());
    }
}

//! The Guide's look is the dash's: one set of appearance settings for both (the user, 2026-11-26: "shared settings between dash and
//! guide, dash has prio"). The dash's Theme (the `dash` setting) is the Guide's layout and the dash's Type and Color (the `theme`
//! setting) its theme, so whatever the player picks shows the same in the dash, in the Guide over the dash and in the game's Guide.
//!
//! | dash's Theme | Guide's layout (theme.h theme_layout)   |
//! |--------------|-----------------------------------------|
//! | `360`        | 0, the Xbox 360's blades                |
//! | `xb1`        | 1, the Xbox One's panel                 |
//! | `encore`     | 2, the Encore look (encore_look.cpp)    |
//!
//! The colour is the Guide's theme key of the same name (Encore is the Guide's `fh2mp`), except that the Xbox 360 theme's Xbox is the
//! 360's own light look, which the Guide calls `xbox360`.
//!
//! The game's Guide (overlay.cpp) reads its look from Azimuth's data\bin (fh2mp-guide-layout.txt, fh2mp-guide-theme.txt) when the game
//! starts: [`write`] puts the dash's there, over whatever the game's Guide chose, since the dash's settings come first.

use std::path::Path;

/// The colours the Guide knows (theme.cpp g_presets, the Guide's `fh2mp` being the dash's `encore`), and which have a plastic version.
const COLOURS: [(&str, bool); 8] = [
    ("xbox", false),
    ("encore", false),
    ("red", true),
    ("orange", true),
    ("yellow", true),
    ("green", true),
    ("blue", true),
    ("pink", true),
];

/// The Guide's layout for the dash's Theme: 0 Xbox 360, 1 Xbox One, 2 Encore (the default, as the dash's).
pub fn layout(dash: &str) -> u8 {
    match dash {
        "360" => 0,
        "xb1" => 1,
        _ => 2,
    }
}

/// The dash's Theme for a Guide layout (a choice on the Guide's Settings > System).
pub fn dash_of_layout(layout: u8) -> &'static str {
    match layout {
        0 => "360",
        1 => "xb1",
        _ => "encore",
    }
}

/// The dash's colour key as the dash keeps it ("red-plastic", "encore", "xbox"), from the dash's or the Guide's key: the Guide's
/// `fh2mp` is `encore`, its `xbox360` and anything unknown `xbox`.
pub fn colour(key: &str) -> String {
    let (base, plastic) = match key.strip_suffix("-plastic") {
        Some(b) if !b.is_empty() => (b, true),
        _ => (key, false),
    };
    let base = if base == "fh2mp" { "encore" } else { base };
    match COLOURS.iter().find(|(k, _)| *k == base) {
        Some((k, true)) if plastic => format!("{k}-plastic"),
        Some((k, _)) if !plastic => k.to_string(),
        _ => "xbox".into(),
    }
}

/// The Guide's theme key for the dash's Theme and colour: the colour's own (Encore as `fh2mp`), the Xbox 360 theme's Xbox as the 360's
/// light `xbox360`.
pub fn theme(dash: &str, colour_key: &str) -> String {
    match colour(colour_key).as_str() {
        "xbox" if layout(dash) == 0 => "xbox360".into(),
        "encore" => "fh2mp".into(),
        c => c.to_string(),
    }
}

/// The dash's look into the game's Guide's files in Azimuth's data\bin (when there is one). -> whether a file changed.
pub fn write(azimuth: &Path, dash: &str, colour_key: &str) -> std::io::Result<bool> {
    let bin = azimuth.join("data").join("bin");
    if !bin.is_dir() {
        return Ok(false);
    }
    let mut changed = false;
    for (name, text) in [
        ("fh2mp-guide-layout.txt", format!("{}\n", layout(dash))),
        ("fh2mp-guide-theme.txt", format!("{}\n", theme(dash, colour_key))),
    ] {
        let p = bin.join(name);
        if std::fs::read_to_string(&p).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&p, text)?;
            changed = true;
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dashs_theme_is_the_guides_layout() {
        assert_eq!(layout("360"), 0);
        assert_eq!(layout("xb1"), 1);
        assert_eq!(layout("encore"), 2);
        assert_eq!(layout(""), 2, "the dash's default");
        for l in 0..3 {
            assert_eq!(layout(dash_of_layout(l)), l);
        }
    }

    /// Any colour in any layout: the Guide wears the dash's, the 360 theme's Xbox being the 360's own look.
    #[test]
    fn the_dashs_colour_is_the_guides_theme_in_every_layout() {
        assert_eq!(theme("360", "xbox"), "xbox360");
        assert_eq!(theme("encore", "xbox"), "xbox");
        assert_eq!(theme("xb1", "xbox"), "xbox");
        assert_eq!(theme("360", "red"), "red");
        assert_eq!(theme("xb1", "pink-plastic"), "pink-plastic");
        assert_eq!(theme("encore", "encore"), "fh2mp");
        assert_eq!(theme("360", "encore"), "fh2mp");
        assert_eq!(theme("360", "fh2mp"), "fh2mp");
        assert_eq!(theme("encore", "xbox360"), "xbox");
        assert_eq!(theme("encore", "nonsense"), "xbox");
        assert_eq!(theme("encore", "xbox-plastic"), "xbox", "Xbox has no plastic");
    }

    #[test]
    fn the_game_guides_files_are_the_dashs() {
        let dir = std::env::temp_dir().join(format!("encore-guide-look-{}", std::process::id()));
        let bin = dir.join("data").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("fh2mp-guide-layout.txt"), "1\n").unwrap();
        std::fs::write(bin.join("fh2mp-guide-theme.txt"), "blue\n").unwrap();
        assert!(write(&dir, "360", "red-plastic").unwrap());
        assert_eq!(std::fs::read_to_string(bin.join("fh2mp-guide-layout.txt")).unwrap(), "0\n");
        assert_eq!(std::fs::read_to_string(bin.join("fh2mp-guide-theme.txt")).unwrap(), "red-plastic\n");
        assert!(!write(&dir, "360", "red-plastic").unwrap(), "nothing to change");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!write(&dir, "360", "red").unwrap(), "no Azimuth there");
    }
}

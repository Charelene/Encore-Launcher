//! The dash's colours: the in-game Guide's own (guide/src/theme.h, theme.cpp), so a player's colour looks the same in the dash and in the
//! Guide. Eight presets in the Guide's order, each an accent, a bright and a dark of it and the ink for text on the accent; the six colours
//! also come as "<key>-plastic", every neutral tinted by the accent's hue (theme.cpp plastic_of).
//!
//! Preferences has them apart (the user, 2026-11-17): Theme is the dash's layout (the `dash` setting: Xbox 360, Xbox One, Encore), Type is
//! Normal or Plastic and Color is the preset; Type and Color together are the `theme` setting's key ("red-plastic"). Encore is the FH2MP
//! Guide's own flat look for the whole dash (`Theme::encore`); its preset, the Guide's "fh2mp", is called Encore here and keyed "encore".
//!
//! In the Xbox 360 theme, colour "xbox" is the 360's own look as XB360_DASH measured it off the console (hub_build.py: the backdrop, the
//! tiles' fills, the panel) and as the 360's skin files have it (skin.xur's light settings panels); every other key maps the Guide's
//! colours onto the dash's surfaces the way the Guide paints its own (see `Theme::guide`).

use std::sync::LazyLock;

use crate::art::{Rgba, rgb};

const fn hex(v: u32) -> Rgba {
    rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// theme.h ThemeDef.
pub struct Preset {
    pub key: &'static str,
    pub name: &'static str,
    pub accent: Rgba,
    pub bright: Rgba,
    /// The Guide draws it as the line under its focus bar; the dash's lists have no such line (the 360's rows do not).
    #[allow(dead_code)]
    pub dark: Rgba,
    pub ink: Rgba,
    /// The colours have a plastic version, Xbox and Encore do not.
    pub plastic_too: bool,
}

const fn p(key: &'static str, name: &'static str, accent: u32, bright: u32, dark: u32, ink: u32, plastic_too: bool) -> Preset {
    Preset {
        key,
        name,
        accent: hex(accent),
        bright: hex(bright),
        dark: hex(dark),
        ink: hex(ink),
        plastic_too,
    }
}

/// theme.cpp g_presets, in the canvas' order (the Guide's "fh2mp" is "encore" here).
pub const PRESETS: [Preset; 8] = [
    p("xbox", "Xbox", 0x108A10, 0x8ED61E, 0x0A4F0A, 0xFFFFFF, false),
    p("encore", "Encore", 0xC9A0F7, 0xFF9F6E, 0x2E2A48, 0x1A1630, false),
    p("red", "Red", 0xC4262E, 0xFF6B6B, 0x5C0F13, 0xFFFFFF, true),
    p("orange", "Orange", 0xC2500A, 0xFFA347, 0x5E2604, 0xFFFFFF, true),
    p("yellow", "Yellow", 0xE0A100, 0xFFD84A, 0x5C4300, 0x14120A, true),
    p("green", "Green", 0x00875A, 0x47E0A0, 0x00402B, 0xFFFFFF, true),
    p("blue", "Blue", 0x1E6FD9, 0x5CB8FF, 0x0B3366, 0xFFFFFF, true),
    p("pink", "Pink", 0xC22872, 0xFF7DB8, 0x5E0D35, 0xFFFFFF, true),
];

/// theme.cpp Neutrals: the Guide's surfaces (ui.h PANEL, PANE, LINE, TAB, RAISED, MUTED, MUTED2, MUTED3, TAB_TEXT, DISABLED, KEY,
/// KEY_LINE).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Neutrals {
    pub panel: Rgba,
    pub pane: Rgba,
    pub line: Rgba,
    pub tab: Rgba,
    pub raised: Rgba,
    pub muted: Rgba,
    pub muted2: Rgba,
    pub muted3: Rgba,
    pub tab_text: Rgba,
    pub disabled: Rgba,
    pub key: Rgba,
    pub key_line: Rgba,
}

#[allow(clippy::too_many_arguments)]
const fn n(
    panel: u32,
    pane: u32,
    line: u32,
    tab: u32,
    raised: u32,
    muted: u32,
    muted2: u32,
    muted3: u32,
    tab_text: u32,
    disabled: u32,
    key: u32,
    key_line: u32,
) -> Neutrals {
    Neutrals {
        panel: hex(panel),
        pane: hex(pane),
        line: hex(line),
        tab: hex(tab),
        raised: hex(raised),
        muted: hex(muted),
        muted2: hex(muted2),
        muted3: hex(muted3),
        tab_text: hex(tab_text),
        disabled: hex(disabled),
        key: hex(key),
        key_line: hex(key_line),
    }
}

/// theme.cpp BASE: Xbox's and the colours' neutrals.
pub const BASE: Neutrals = n(
    0x2a2b2e, 0x1e1f22, 0x3a3b3f, 0x45474c, 0x34363a, 0xb4b6bb, 0x9c9fa5, 0xc9ccd2, 0xd4d6da, 0x6e7076, 0x2f3034, 0x48494e,
);
/// theme.cpp FH2MP: Encore's neutrals (the FH2MP Guide's).
pub const ENCORE: Neutrals = n(
    0x242740, 0x1f2134, 0x31344e, 0x363a54, 0x2a2e4a, 0xb5bad8, 0xa3a8c8, 0xc9cdea, 0xd5d9f5, 0x6e7394, 0x2f3350, 0x3a3e5c,
);

/// theme.cpp plastic_of: the canvas' plastic neutrals, the accent's hue with its saturation capped at 0.62 (or less where a surface asks
/// for less), each surface at its own lightness. The same f32 arithmetic as the C++, so both round to the same bytes.
pub fn plastic_of(accent: Rgba) -> Neutrals {
    let (r, g, b) = (accent[0] as f32 / 255.0, accent[1] as f32 / 255.0, accent[2] as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let d = mx - mn;
    let l = (mx + mn) / 2.0;
    let s = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    let mut h = 0.0;
    if d != 0.0 {
        h = if mx == r {
            ((g - b) / d) % 6.0
        } else if mx == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h *= 60.0;
        if h < 0.0 {
            h += 360.0;
        }
    }
    let cap = s.min(0.62);
    let c = |lum: f32, sat: f32| -> Rgba {
        let ss = if sat < 0.0 { cap } else { sat.min(s) };
        let ch = (1.0 - (2.0 * lum - 1.0).abs()) * ss;
        let x = ch * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = lum - ch / 2.0;
        let (r1, g1, b1) = if h < 60.0 {
            (ch, x, 0.0)
        } else if h < 120.0 {
            (x, ch, 0.0)
        } else if h < 180.0 {
            (0.0, ch, x)
        } else if h < 240.0 {
            (0.0, x, ch)
        } else if h < 300.0 {
            (x, 0.0, ch)
        } else {
            (ch, 0.0, x)
        };
        let q = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
        rgb(q(r1), q(g1), q(b1))
    };
    Neutrals {
        panel: c(0.17, -1.0),
        pane: c(0.11, -1.0),
        line: c(0.26, -1.0),
        tab: c(0.31, -1.0),
        raised: c(0.22, -1.0),
        muted: c(0.8, 0.45),
        muted2: c(0.72, 0.4),
        muted3: c(0.85, 0.45),
        tab_text: c(0.88, 0.5),
        disabled: c(0.5, 0.3),
        key: c(0.2, -1.0),
        key_line: c(0.35, -1.0),
    }
}

/// theme.cpp theme_plastic.
pub fn is_plastic(key: &str) -> bool {
    key.len() > "-plastic".len() && key.ends_with("-plastic")
}

/// theme.cpp theme_preset: the preset of a key ("red-plastic" -> Red); Xbox for "" or a key it does not know (the dash's old "xbox360"
/// among them). The Guide's and older Encore builds' "fh2mp" is Encore.
pub fn preset(key: &str) -> &'static Preset {
    let plastic = is_plastic(key);
    let base = if plastic { &key[..key.len() - "-plastic".len()] } else { key };
    let base = if base == "fh2mp" { "encore" } else { base };
    PRESETS
        .iter()
        .find(|t| t.key == base && (!plastic || t.plastic_too))
        .unwrap_or(&PRESETS[0])
}

/// The key a theme is in use as (theme.cpp theme_apply's g_current): "red-plastic", "red", "xbox" for anything unknown.
pub fn canonical(key: &str) -> String {
    let t = preset(key);
    if is_plastic(key) && t.plastic_too {
        format!("{}-plastic", t.key)
    } else {
        t.key.to_string()
    }
}

/// Every theme in the Guide's order (theme_page.cpp theme_keys): its Themes tab (the eight), then its Plastic tab (the six colours).
pub fn keys() -> Vec<String> {
    let mut out: Vec<String> = PRESETS.iter().map(|t| t.key.to_string()).collect();
    out.extend(PRESETS.iter().filter(|t| t.plastic_too).map(|t| format!("{}-plastic", t.key)));
    out
}

/// theme.cpp theme_apply's neutrals for a key: plastic ones, Encore's, or BASE.
pub fn neutrals(key: &str) -> Neutrals {
    let t = preset(key);
    if is_plastic(key) && t.plastic_too {
        plastic_of(t.accent)
    } else if t.key == "encore" {
        ENCORE
    } else {
        BASE
    }
}

/// The key with its type changed (Preferences > Type): "red" -> "red-plastic" and back; Xbox and Encore have no plastic and stay.
pub fn typed(key: &str, plastic: bool) -> String {
    let t = preset(key);
    if plastic && t.plastic_too {
        format!("{}-plastic", t.key)
    } else {
        t.key.to_string()
    }
}

/// The key with its colour changed (Preferences > Color), keeping Plastic where the new colour has it.
pub fn colored(key: &str, color: &str) -> String {
    typed(color, is_plastic(&canonical(key)))
}

/// The Guide's colours of a key as the Guide paints with them (theme.h ThemeDef and Neutrals), for the Encore theme's screens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    pub accent: Rgba,
    pub bright: Rgba,
    pub dark: Rgba,
    /// Text on the accent.
    pub ink: Rgba,
    pub n: Neutrals,
}

impl Guide {
    pub fn of(key: &str) -> Guide {
        let t = preset(key);
        Guide {
            accent: t.accent,
            bright: t.bright,
            dark: t.dark,
            ink: t.ink,
            n: neutrals(key),
        }
    }
}

/// Colours of a theme. `x360`: the 360's look (its tiles' flash, its list rows' shadow, a flat backdrop). `encore`: the Encore theme's
/// flat layout, painted with `guide`.
pub struct Theme {
    pub backdrop: Vec<(f32, Rgba)>,
    pub x360: bool,
    pub encore: bool,
    pub guide: Guide,
    /// A tile at rest (top to bottom), focused (from its top-left corner, faded in over the resting fill), and focused while disabled
    /// (empty: the focused fill at the disabled tile's weaker highlight).
    pub tile_rest: &'static [(f32, Rgba)],
    pub tile_focus: &'static [(f32, Rgba)],
    pub tile_focus_disabled: &'static [(f32, Rgba)],
    pub ink: Rgba,
    pub ink_focus: Rgba,
    pub text: Rgba,
    pub panel: Rgba,
    /// The panel's focus: a wash from its top-left corner laid over it.
    pub panel_focus: &'static [(f32, Rgba)],
    pub legend: Rgba,
    /// A settings screen: the list panel, the darker description panel, the row ink at rest, dimmed and focused, the focus bar, the
    /// rules between rows, the description panel's text.
    pub form_panel: &'static [(f32, Rgba)],
    pub form_shader: &'static [(f32, Rgba)],
    pub form_ink: Rgba,
    pub form_ink_dim: Rgba,
    pub form_ink_focus: Rgba,
    pub form_bar: Rgba,
    pub form_bar_press: Rgba,
    pub form_rule: Rgba,
    pub form_meta: Rgba,
}

/// xur_cook.py BACKDROP_STOPS: the dash's backdrop as captured (AuraScene's background, floor and vignettes, composited), drawn as
/// XB360_DASH draws it: the captured levels as they are (black 16, white 235), like every fill measured beside it.
const BACKDROP_CAPTURED: [(f32, [u8; 3]); 8] = [
    (0.0, [73, 73, 75]),
    (0.0833, [81, 81, 83]),
    (0.2778, [104, 104, 107]),
    (0.5556, [166, 166, 168]),
    (0.6111, [177, 177, 178]),
    (0.7222, [185, 185, 186]),
    (0.7778, [179, 179, 179]),
    (1.0, [142, 141, 143]),
];

/// hub_build.py TILE_NORMAL_STOPS, TILE_FOCUS_STOPS, TILE_DISABLED_FOCUS_STOPS: the tiles sampled off console captures.
const X360_TILE: &[(f32, Rgba)] = &[(0.0, rgb(25, 120, 25)), (1.0, rgb(29, 128, 29))];
const X360_TILE_FOCUS: &[(f32, Rgba)] = &[(0.0, rgb(80, 160, 80)), (0.85, rgb(16, 134, 16)), (1.0, rgb(16, 134, 16))];
const X360_TILE_FOCUS_DISABLED: &[(f32, Rgba)] = &[(0.0, rgb(52, 140, 52)), (0.35, rgb(25, 120, 25)), (1.0, rgb(29, 128, 29))];
/// hub_build.py PANEL_FOCUS_STOPS: white over the panel, the focus lift (a judgment of XB360_DASH's: no capture has it focused).
const PANEL_WASH: &[(f32, Rgba)] = &[(0.0, [255, 255, 255, 42]), (0.55, [255, 255, 255, 10]), (1.0, [255, 255, 255, 5])];

const X360_PANEL: &[(f32, Rgba)] = &[(0.0, rgb(232, 235, 235)), (1.0, rgb(201, 207, 209))];
const X360_SHADER: &[(f32, Rgba)] = &[(0.0, rgb(151, 157, 161)), (1.0, rgb(105, 110, 115))];

/// The gradients of a Guide theme, made once per key so a Theme can lend them out for the life of the program.
struct Fills {
    key: String,
    rest: [(f32, Rgba); 2],
    focus: Vec<(f32, Rgba)>,
    panel: [(f32, Rgba); 2],
    shader: [(f32, Rgba); 2],
}

const fn flat(c: Rgba) -> [(f32, Rgba); 2] {
    [(0.0, c), (1.0, c)]
}

static FILLS: LazyLock<Vec<Fills>> = LazyLock::new(|| {
    keys()
        .into_iter()
        .map(|key| {
            let (t, n) = (preset(&key), neutrals(&key));
            Fills {
                // Encore: the canvas's focused tile (approved), the wordmark's gradient; the other themes take the same shape from their own
                // colours, bright into accent (my mapping)
                focus: if key == "encore" {
                    vec![(0.0, hex(0xFF9F6E)), (0.5, hex(0xF5BDE6)), (1.0, hex(0xC78CF7))]
                } else {
                    vec![(0.0, t.bright), (1.0, t.accent)]
                },
                rest: flat(n.tab),
                panel: flat(n.raised),
                shader: flat(n.pane),
                key,
            }
        })
        .collect()
});

impl Theme {
    /// The Lobbies are drawn in the Encore look, the FH2MP Guide's flat page frame (lobbies/encore.rs, canvas B1), in the Encore theme and
    /// in every Guide colour of the Xbox 360 theme; only the Xbox colour keeps the 360 HUD's textured blade (B1's "xbox 360" variant).
    pub fn encore_lobbies(&self) -> bool {
        self.encore || !self.x360
    }

    /// The theme of the `dash` and `theme` settings: Encore in that colour, or the Xbox 360 theme in it.
    pub fn of(dash: &str, key: &str) -> Theme {
        if dash == "encore" { Theme::encore(key) } else { Theme::named(key) }
    }

    /// The Xbox 360 theme in the colour of a settings value or `--theme`: the Guide's keys; anything else is Xbox, as in the Guide.
    pub fn named(key: &str) -> Theme {
        let key = canonical(key);
        if key == "xbox" { Theme::xbox360() } else { Theme::guide(&key) }
    }

    /// The Encore theme in a colour: the FH2MP Guide's flat look; Xbox among the colours is the Guide's own green, not the 360's glass.
    pub fn encore(key: &str) -> Theme {
        let mut t = Theme::guide(&canonical(key));
        t.encore = true;
        t
    }

    /// Xbox: the 360's own look, as XB360_DASH measured it and as its skin files have it.
    pub fn xbox360() -> Theme {
        Theme {
            backdrop: BACKDROP_CAPTURED.iter().map(|&(p, c)| (p, rgb(c[0], c[1], c[2]))).collect(),
            x360: true,
            encore: false,
            guide: Guide::of("xbox"),
            tile_rest: X360_TILE,
            tile_focus: X360_TILE_FOCUS,
            tile_focus_disabled: X360_TILE_FOCUS_DISABLED,
            // hub_build.py TILE_LABEL_COLOR, TILE_ICON_TINT
            ink: rgb(235, 235, 235),
            ink_focus: rgb(235, 235, 235),
            text: rgb(235, 235, 235),
            // hub_build.py PANEL_COLOR: the promo panel's background (15) as captured
            panel: rgb(29, 29, 29),
            panel_focus: PANEL_WASH,
            legend: rgb(255, 255, 255),
            // skin.xur BackgroundPanel, RightPanelShader, btn_1line_icon_1text
            form_panel: X360_PANEL,
            form_shader: X360_SHADER,
            form_ink: rgb(51, 58, 64),
            form_ink_dim: rgb(101, 109, 114),
            form_ink_focus: rgb(235, 235, 235),
            form_bar: rgb(0, 138, 0),
            form_bar_press: rgb(28, 182, 28),
            form_rule: rgb(159, 172, 178),
            form_meta: rgb(235, 235, 235),
        }
    }

    /// Encore, the six colours and their plastic versions (and, in the Encore theme, Xbox): flat tiles (no glass), the Guide's colours where the Guide paints them.
    /// Copied from the Guide (ui.h, guide.cpp, messages.cpp): a resting tile is an unselected blade tab (TAB, TAB_TEXT on it); focus is the
    /// accent bar with INK on it (option_list), flat; a settings list has WHITE rows, LINE rules, the ACCENT bar with INK on it, and its
    /// description half is the darker PANE beside the list (the Messages page); header text is WHITE.
    /// My mapping (the Guide has no such surface): the backdrop runs PANE into PANEL (the FH2MP launcher's page under its header bar, which
    /// are exactly FH2MP's PANE and PANEL); the hub's panel is PANE; the settings list is RAISED, not the Guide's PANEL, because PANEL is
    /// the backdrop here and the list vanished into it; a focused greyed row's ink is MUTED (the Guide never focuses a greyed row); the
    /// press flash is BRIGHT.
    fn guide(key: &str) -> Theme {
        let (t, n) = (preset(key), neutrals(key));
        let f = FILLS.iter().find(|f| f.key == key).expect("every Guide key has its fills");
        const WHITE: Rgba = rgb(255, 255, 255);
        // Encore keeps the canvas's inks (approved): #ebebeb on the page, #d5d9f5 on tiles and in lists
        let encore = key == "encore";
        let page_text = if encore { hex(0xEBEBEB) } else { WHITE };
        let list_ink = if encore { hex(0xD5D9F5) } else { WHITE };
        Theme {
            backdrop: vec![(0.0, n.pane), (0.35, n.panel), (1.0, n.panel)],
            x360: false,
            encore: false,
            guide: Guide::of(key),
            tile_rest: &f.rest,
            tile_focus: &f.focus,
            tile_focus_disabled: &[],
            ink: n.tab_text,
            ink_focus: t.ink,
            text: page_text,
            panel: n.pane,
            panel_focus: PANEL_WASH,
            legend: WHITE,
            form_panel: &f.panel,
            form_shader: &f.shader,
            form_ink: list_ink,
            form_ink_dim: n.muted,
            form_ink_focus: t.ink,
            form_bar: t.accent,
            form_bar_press: t.bright,
            form_rule: n.line,
            form_meta: list_ink,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presets_are_the_guides() {
        // theme.cpp g_presets, value for value
        let want: [(&str, &str, u32, u32, u32, u32, bool); 8] = [
            ("xbox", "Xbox", 0x108A10, 0x8ED61E, 0x0A4F0A, 0xFFFFFF, false),
            ("encore", "Encore", 0xC9A0F7, 0xFF9F6E, 0x2E2A48, 0x1A1630, false),
            ("red", "Red", 0xC4262E, 0xFF6B6B, 0x5C0F13, 0xFFFFFF, true),
            ("orange", "Orange", 0xC2500A, 0xFFA347, 0x5E2604, 0xFFFFFF, true),
            ("yellow", "Yellow", 0xE0A100, 0xFFD84A, 0x5C4300, 0x14120A, true),
            ("green", "Green", 0x00875A, 0x47E0A0, 0x00402B, 0xFFFFFF, true),
            ("blue", "Blue", 0x1E6FD9, 0x5CB8FF, 0x0B3366, 0xFFFFFF, true),
            ("pink", "Pink", 0xC22872, 0xFF7DB8, 0x5E0D35, 0xFFFFFF, true),
        ];
        for (t, w) in PRESETS.iter().zip(want) {
            assert_eq!((t.key, t.name, t.plastic_too), (w.0, w.1, w.6));
            assert_eq!([t.accent, t.bright, t.dark, t.ink], [hex(w.2), hex(w.3), hex(w.4), hex(w.5)]);
        }
        assert_eq!(hex(0xC4262E), rgb(0xC4, 0x26, 0x2E));
        assert_eq!(
            (BASE.panel, BASE.pane, BASE.key_line),
            (rgb(0x2a, 0x2b, 0x2e), rgb(0x1e, 0x1f, 0x22), rgb(0x48, 0x49, 0x4e))
        );
        assert_eq!(
            (ENCORE.panel, ENCORE.tab, ENCORE.tab_text),
            (rgb(0x24, 0x27, 0x40), rgb(0x36, 0x3a, 0x54), rgb(0xd5, 0xd9, 0xf5))
        );
    }

    #[test]
    fn red_plastic_is_what_the_cpp_formula_gives() {
        // By hand from theme.cpp for #C4262E: r .768627, g .149020, b .180392; max .768627, min .149020, d .619608, l .458824;
        // s = d / (1 - |2l - 1|) = .675214; h = fmod((g - b) / d, 6) * 60 = -3.038 -> 356.962; S = min(s, .62) = .62;
        // |fmod(h / 60, 2) - 1| = .949367, so X = C * .050633, and h >= 300 puts (C, 0, X).
        // panel  L .17: C = .34 * .62 = .2108, X = .010673, m = .0646  -> (.2754, .0646, .0753) * 255 = (70.23, 16.47, 19.19) -> 70, 16, 19
        // pane   L .11: C = .1364, X = .006906, m = .0418               -> (45.44, 10.66, 12.42)  -> 45, 11, 12
        // tab    L .31: C = .3844, X = .019463, m = .1178               -> (128.06, 30.04, 35.00) -> 128, 30, 35
        // muted  L .80, sat min(.45, s) = .45: C = .18, X = .009114, m = .71 -> (226.95, 181.05, 183.37) -> 227, 181, 183
        // disabled L .50, sat .30: C = .3, X = .01519, m = .35         -> (165.75, 89.25, 93.12)  -> 166, 89, 93
        let n = plastic_of(PRESETS[2].accent);
        assert_eq!(n.panel, rgb(70, 16, 19));
        assert_eq!(n.pane, rgb(45, 11, 12));
        assert_eq!(n.tab, rgb(128, 30, 35));
        assert_eq!(n.muted, rgb(227, 181, 183));
        assert_eq!(n.disabled, rgb(166, 89, 93));
        assert_eq!(neutrals("red-plastic"), n);
        assert_eq!(neutrals("red"), BASE);
        assert_eq!((neutrals("encore"), neutrals("fh2mp")), (ENCORE, ENCORE), "the Guide's key is Encore's");
    }

    #[test]
    fn keys_names_and_unknown_keys_are_the_guides() {
        assert_eq!(
            keys(),
            [
                "xbox",
                "encore",
                "red",
                "orange",
                "yellow",
                "green",
                "blue",
                "pink",
                "red-plastic",
                "orange-plastic",
                "yellow-plastic",
                "green-plastic",
                "blue-plastic",
                "pink-plastic"
            ]
        );
        assert_eq!(
            (preset("red-plastic").name, preset("encore").name, preset("fh2mp").name),
            ("Red", "Encore", "Encore")
        );
        // no plastic Xbox or Encore, and an unknown key is Xbox
        assert_eq!(canonical("fh2mp-plastic"), "xbox");
        assert_eq!(canonical("-plastic"), "xbox");
        assert_eq!(canonical("xbox360"), "xbox");
        assert_eq!(canonical("blue-plastic"), "blue-plastic");
    }

    #[test]
    fn xbox_is_the_360s_look_and_encore_takes_the_guides_colours() {
        let x = Theme::named("xbox");
        assert!(x.x360);
        assert_eq!((x.tile_rest[0].1, x.form_bar), (rgb(25, 120, 25), rgb(0, 138, 0)));
        assert_eq!(x.backdrop[0].1, rgb(73, 73, 75));
        assert!(Theme::named("xbox360").x360);
        let f = Theme::named("fh2mp");
        assert!(!f.x360);
        assert_eq!(
            (f.tile_rest[0].1, f.ink, f.ink_focus, f.panel),
            (ENCORE.tab, ENCORE.tab_text, hex(0x1A1630), ENCORE.pane)
        );
        assert_eq!((f.form_bar, f.form_rule, f.tile_focus[0].1), (hex(0xC9A0F7), ENCORE.line, hex(0xFF9F6E)));
        let p = Theme::named("green-plastic");
        assert_eq!((p.tile_rest[0].1, p.form_bar), (plastic_of(hex(0x00875A)).tab, hex(0x00875A)));
    }

    /// The user, 2026-11-17: "Theme (xb1, xb360, encore) section and then for each Type (normal, plastic), and then Color".
    #[test]
    fn type_and_color_change_one_half_of_the_key_and_encore_is_its_own_layout() {
        assert_eq!(typed("red", true), "red-plastic");
        assert_eq!(typed("red-plastic", false), "red");
        assert_eq!(typed("encore", true), "encore", "Encore has no plastic");
        assert_eq!(typed("xbox", true), "xbox");
        assert_eq!(colored("red-plastic", "blue"), "blue-plastic", "the type stays");
        assert_eq!(colored("red-plastic", "encore"), "encore", "a colour without plastic is Normal");
        assert_eq!(colored("encore", "pink"), "pink");
        assert_eq!(colored("fh2mp", "green"), "green");

        let e = Theme::of("encore", "encore");
        assert!(e.encore && !e.x360);
        assert_eq!((e.guide.accent, e.guide.ink, e.guide.n), (hex(0xC9A0F7), hex(0x1A1630), ENCORE));
        let x = Theme::of("encore", "xbox");
        assert!(x.encore && !x.x360, "Xbox in Encore is the Guide's flat green, not the 360's glass");
        assert_eq!((x.guide.accent, x.guide.n, x.form_bar), (hex(0x108A10), BASE, hex(0x108A10)));
        assert!(Theme::of("360", "xbox").x360);
        assert!(!Theme::of("360", "encore").encore, "the Encore colour on the 360's layout");
        assert_eq!(Theme::of("360", "red-plastic").guide.n, plastic_of(hex(0xC4262E)));
    }
}

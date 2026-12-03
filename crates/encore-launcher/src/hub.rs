//! The hub: Encore's pages on one sliding surface, as the 360 dashboard lays out its own (ControlPackHorizonControl). Where the numbers
//! come from:
//! - the 360's files (17559, read with `xurdump`): the sound each tile and the selector plays, the page selector's glow
//!   (`HubScene_TwistSelButton`), its unselected entries at half opacity in Segoe Light, the pictures (icons, legend buttons, gamer
//!   pictures, the avatar silhouette);
//! - XB360_DASH's motion (Navigator.cpp, Scene.cpp; timeline.rs): focus weights easing at 18/s, the press, the hub's arrival, the glow's
//!   breathing;
//! - XB360_DASH's measurements of the console (hub_build.py, xur_cook.py), because the hub's layout lives in Lua and not in a scene: the tile
//!   block and its division, page origins, the selector's flow, the gamertag and gamer picture, the panel, the legend row, the backdrop
//!   ramp, the tiles' fills and their gaussian shadow (livetile.rs), all in the captured levels XB360_DASH draws them in, the 52 % fade of
//!   the pages beside the current one, and the camera's slide (XB360_DASH's tuning against a console recording, k = 14/s);
//! - Encore's canvas "360 Style Launcher": which tiles each page has and their icons (all of them the 360's own pictures).
//!
//! The Encore theme draws this same hub in its flat colours (canvas A1-A4).

use std::collections::HashMap;

use crate::art::{Al, Face, R, Rgba, Surface, r, rgb};
use crate::carousel::{Carousel, MARKERS};
use crate::livetile;
use crate::theme::Theme;
use crate::timeline::{CAMERA_K, FOCUS_K, Focus, Intro, chase, live_tile as lt, pulse, side_button};

// --- measured layout (hub_build.py) ---------------------------------------------------------------------------------------------------

const TILE_W: f32 = 174.5;
const TILE_TOP: f32 = 178.0;
const TILE_BLOCK_H: f32 = 400.0;
const TILE_GAP: f32 = 4.0;
/// The settings page's two rows of four, as the canvas draws them: tiles as wide as the column pages' (174.5) from x 230.6, 197.9 high,
/// 4 apart (the console's own settings grid has 197-wide tiles from 238.7; Encore's page follows the approved board).
const GRID: (f32, f32, f32, f32) = (230.6, 178.0, 174.5, 197.9);
const GRID_PITCH: (f32, f32) = (178.5, 201.9);
/// The social page's News block, as the canvas places it (page coordinates): its heading at (731, 226) in 28 px Segoe Light (21 pt),
/// buttons 312 x 48 from y 270, 54 apart (btn_Offline's size and focus), each a 32-unit icon 4 in and its headline after it, resting on
/// white at 12 %.
const NEWS_HEAD: R = r(731.0, 226.0, 400.0, 34.0);
const NEWS_HEAD_PT: f32 = 21.0;
const NEWS_ROW: R = r(731.0, 270.0, 312.0, 48.0);
const NEWS_PITCH: f32 = 54.0;
const NEWS_ROWS: usize = 3;
const NEWS_REST: Rgba = [255, 255, 255, 31];
const LABEL_PT: f32 = 14.0;
const ICON_MAX: f32 = 48.0;
const ICON_CENTRE: f32 = 0.42;
const CORNER_ICON: (f32, f32, f32) = (32.0, 40.0, 8.0);
const TWIST_Y: f32 = 97.0;
const TWIST_H: f32 = 84.0;
const TWIST_PT: f32 = 24.0;
const TWIST_X: f32 = 155.0;
const TWIST_GAP: f32 = 44.0;
const GAMERTAG: R = r(900.0, 30.0, 247.2, 40.0);
const GAMERTAG_PT: f32 = 18.0;
const GAMERPIC: R = r(1158.1, 37.5, 32.6, 32.6);
const PANEL: R = r(411.0, 180.0, 639.0, 397.2);
/// The caption band's height (skin.xur HubSlotContainer `_descPromo` `fade`).
const BAND_H: f32 = 33.0;
/// The flag naming the shown item's game and what it is (the home redesign, 2026-11-26; one flag for both since 2026-12-01): 26 high, 14
/// below the panel's top, its words in 12 pt.
const BADGE_TOP: f32 = 14.0;
const BADGE_H: f32 = 26.0;
const BADGE_PT: f32 = 12.0;
/// What is left of the flag's first words and right of its last: 5, the margin above and below them ((BADGE_H - 12 pt's 16) / 2). It was
/// 10 (the user, 2026-12-01: "the gap is way too big").
const BADGE_PAD: f32 = 5.0;
/// What the flag has between its two words besides their two paddings: 4, what the gap between the two flags was (as the 360's hub puts
/// its tiles side by side, TILE_GAP, hub_build.py). The user, 2026-12-01, over the two flags with that gap between them: "JOIN THEM
/// TOGETHER. I ASK YOU TO MAKE IT SO". The flag now fills it, so the words stand where they did: 2 * BADGE_PAD + BADGE_GAP apart.
const BADGE_GAP: f32 = 4.0;
/// What the flag is filled with: black at 59 % over the picture (the user, 2026-12-01, over a livery of the week: "should be same
/// color", the colour the flag naming what the item is always had).
const BADGE_FILL: Rgba = [0, 0, 0, 150];
/// The two-line caption's band (`_descHero` `fade`, 57 high at y 93 of its 150-high grid placed at 42 of the 192 slot).
const HERO_BAND_H: f32 = 57.0;
/// The Encore theme's panel fade instead of the band (canvas A1: `linear-gradient(180deg, transparent 62%, rgba(0,0,0,0.62))`).
const ENCORE_FADE: &[(f32, Rgba)] = &[(0.0, [0, 0, 0, 0]), (0.62, [0, 0, 0, 0]), (1.0, [0, 0, 0, 158])];
/// The counts beside the gamertag: 16 pt, 26 left of it, 20 between them, the icons 4 from their numbers.
const STATUS_PT: f32 = 16.0;
const STATUS_GAP: f32 = 26.0;
const STATUS_SPACE: f32 = 20.0;
/// The 360's own Friends and Messages icons, as the Social page's tiles draw them.
const ICON_FRIENDS: &str = "ico_64x_friend.png";
const ICON_MESSAGES: &str = "ico_64x_Messages.png";

/// The aurora behind a cut-out picture (a livery's car on nothing; the user's pick, 2026-11-27): Encore's panel colour, three soft lights
/// drifting slowly across it (Encore's peach and lavender and the car's own colour), a glow of the car's colour on the
/// floor and the car's shadow under it.
const AURORA_BASE: Rgba = rgb(38, 41, 68);
/// Encore's tile colours: the peach and the lavender its focused tiles fade between.
const AURORA_PEACH: Rgba = rgb(0xFF, 0x9F, 0x6E);
const AURORA_LAVENDER: Rgba = rgb(0xC9, 0xA0, 0xF7);
/// The floor under the car, down the panel, and the middle of its glow and shadow across it.
const AURORA_FLOOR: f32 = 0.86;
const AURORA_MID: f32 = 0.525;

/// The panel pops by the edge movement a tile's 1.08 gives a tile (hub_build.py: 1.025 against the tiles' 1.077).
const PANEL_POP: f32 = 0.025 / 0.08;
/// Origins of home, social, games and settings along the surface: XB360_DASH's measured gaps for home->social->games; games->settings
/// is the canvas's (the console has its apps page there).
const PAGE_GAPS: [f32; 3] = [975.6, 952.4, 952.5];
const PAGE_FADE: f32 = 0.52;
const PAGE_FADE_SPAN: f32 = 950.0;
// the social page's profile block (HubChannelLayout.xur / MeAvatarSlotScene.xur, placed as hub_build.py measured it)
const ME_NUDGE: (f32, f32) = (1.0, 0.6);
const ME_GAMERTAG: R = r(40.0 + 48.0 + 128.0, 142.0 - 138.0 + 29.0, 331.0, 46.0);
const ME_GAMERTAG_PT: f32 = 21.0;
const ME_AVATAR_CENTRE: (f32, f32) = (40.0 + 48.0 - 54.0 + 334.0, 142.0 - 138.0 - 143.0 + 334.0);
const ME_AVATAR_SIDE: f32 = 668.0 * 0.84;
const ME_SHADOW: (f32, f32, f32, f32) = (368.0, 360.0, 72.0, 16.0);
/// How the dash draws the avatar in this slot (read from dash.xex 17559, 2026-11-20: XuiAvatar's camera, FUN_9276d698): a right-handed
/// look-at from (-1.435, 0.89, 3.4645) to (0, 0.89, 0), 3.75 m away, with a 45 degree vertical perspective filling the control's square
/// box, so the avatar's axis sits ys / 3.75 = 2.41421 / 3.75 of the half box per metre, and the feet (y = 0) are 0.89 m under the box's
/// centre. The box is 668 at scale 0.84.
const ME_VIEW_K: f32 = 2.414_213_6 / 3.75;
/// Units per metre on the avatar's own axis (180.62), and the row of its feet in the block (355.75).
const ME_PPM: f32 = ME_VIEW_K * ME_AVATAR_SIDE / 2.0;
const ME_FEET_Y: f32 = ME_AVATAR_CENTRE.1 + ME_AVATAR_SIDE / 2.0 * ME_VIEW_K * 0.89;
/// The player's own avatar: body.png (avatar.rs, work::BODY_PICTURE 256 x 512) is drawn with 245.76 pixels to the metre and the feet on
/// row 501.76 (work::shoot, Framing::Stand, two metres over 0.96 of the height), so it goes in at the dash's own scale and on its feet.
const ME_BODY_SCALE: f32 = ME_PPM / 245.76;
const ME_BODY: R = r(
    ME_AVATAR_CENTRE.0 - 128.0 * ME_BODY_SCALE,
    ME_FEET_Y - 501.76 * ME_BODY_SCALE,
    256.0 * ME_BODY_SCALE,
    512.0 * ME_BODY_SCALE,
);
/// AvatarSilhouette.png (436 x 730, its figure rows 267-607) stands in until an avatar is saved, as tall as a default avatar (rows
/// 118-501 of body.png, 1.558 m) would be here, on the same feet.
const ME_SILHOUETTE_SCALE: f32 = 383.0 / 245.76 * ME_PPM / 340.0;
const ME_SILHOUETTE: R = r(
    ME_AVATAR_CENTRE.0 - 218.0 * ME_SILHOUETTE_SCALE,
    ME_FEET_Y - 607.0 * ME_SILHOUETTE_SCALE,
    436.0 * ME_SILHOUETTE_SCALE,
    730.0 * ME_SILHOUETTE_SCALE,
);
const ME_SHADOW_STOPS: &[(f32, Rgba)] = &[
    (0.0, [0, 0, 0, 29]),
    (0.5, [0, 0, 0, 28]),
    (0.7, [0, 0, 0, 23]),
    (0.85, [0, 0, 0, 13]),
    (1.0, [0, 0, 0, 0]),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A column of tiles beside the panel.
    Column,
    /// A column of tiles with their icon in the corner, beside the player's profile (LiveTile_Social_Corner).
    Social,
    /// Rows of four.
    Grid,
}

pub struct TileDef {
    pub id: &'static str,
    /// Message id of its caption.
    pub label: &'static str,
    pub icon: &'static str,
    pub enabled: bool,
}

const fn t(id: &'static str, label: &'static str, icon: &'static str) -> TileDef {
    TileDef {
        id,
        label,
        icon,
        enabled: true,
    }
}

pub struct PageDef {
    pub name: &'static str,
    pub kind: Kind,
    pub column_x: f32,
    pub panel: bool,
    pub tiles: Vec<TileDef>,
}

/// A tile that does nothing yet: the skin's disabled look and its InactiveFocus / InactiveSelect sounds.
const fn off(d: TileDef) -> TileDef {
    TileDef { enabled: false, ..d }
}

/// Encore's hub (the canvas's pages and tiles). Tiles with nothing behind them yet are disabled; Home's News is enabled once the server's
/// headlines have come (`Hub::set_news`). `dev`: the developer build, whose settings page also has the test servers.
pub fn pages(dev: bool) -> Vec<PageDef> {
    // one place per kind of setting (the user's structure, 2026-11-16): you, the dash, this PC; a game's own settings are in its Game
    // Details. The test servers are a row of System in the developer build.
    let _ = dev;
    let settings = vec![
        t("profile", "tile-profile", "ico_64x_pic.png"),
        t("preferences", "tile-preferences", "ico_64x_SettingsPreferences.png"),
        t("system", "tile-system", "ico_64x_console.png"),
        t("exit", "tile-exit", "ico_64x_TurnOff.png"),
    ];
    vec![
        PageDef {
            name: "page-home",
            kind: Kind::Column,
            column_x: 230.6,
            panel: true,
            tiles: vec![
                t("play", "tile-play-game", "ico_64x_controller.png"),
                // Lobbies: xam's Xbox Live globe; News: Zune's Xbox Music news megaphone, made without its ring for the pack (xurdump
                // pack.rs MADE). Both picked over the canvas's ico_32x_lobby and ico_64x_ActivityFeed (2026-11-17).
                t("lobbies", "tile-lobbies", "ico_64x_xboxlive.png"),
                off(t("news", "tile-news", "encore/news.png")),
            ],
        },
        PageDef {
            name: "page-social",
            kind: Kind::Social,
            column_x: 207.0,
            panel: false,
            tiles: vec![
                t("friends", "tile-friends", "ico_64x_friend.png"),
                off(t("party", "tile-party", "ico_64x_StartParty.png")),
                t("messages", "tile-messages", "ico_64x_Messages.png"),
                t("lobbies", "tile-lobbies", "ico_64x_xboxlive.png"),
            ],
        },
        PageDef {
            name: "page-games",
            kind: Kind::Column,
            column_x: 229.7,
            panel: true,
            tiles: vec![
                t("mygames", "tile-my-games", "ico_64x_controller.png"),
                off(t("browse", "tile-browse-games", "ico_64x_Marketplace.png")),
                off(t("search", "tile-search-games", "ico_64x_Search.png")),
            ],
        },
        PageDef {
            name: "page-settings",
            kind: Kind::Grid,
            column_x: GRID.0,
            panel: false,
            tiles: settings,
        },
    ]
}

impl PageDef {
    fn rects(&self) -> Vec<R> {
        let n = self.tiles.len();
        if self.kind == Kind::Grid {
            // two rows of four fill the tile block as the canvas draws them; a third row (the developer build's ninth tile) shares the same
            // block, the rows sharing it as a column's tiles share theirs (my extension of the canvas)
            let rows = n.div_ceil(4).max(1) as f32;
            let gap = GRID_PITCH.1 - GRID.3;
            let block = 2.0 * GRID.3 + gap;
            let h = (block - gap * (rows - 1.0)) / rows;
            return (0..n)
                .map(|i| {
                    let (c, rr) = ((i % 4) as f32, (i / 4) as f32);
                    r(GRID.0 + c * GRID_PITCH.0, GRID.1 + rr * (h + gap), GRID.2, h)
                })
                .collect();
        }
        let h = (TILE_BLOCK_H - TILE_GAP * (n as f32 - 1.0)) / n as f32;
        (0..n)
            .map(|i| r(self.column_x, TILE_TOP + i as f32 * (h + TILE_GAP), TILE_W, h))
            .collect()
    }

    fn row_of(&self, i: usize) -> usize {
        if self.kind == Kind::Grid { i / 4 } else { i }
    }

    /// The tile you land on arriving at this page at `row`, from the left or the right (hub_build.py entry_index).
    fn entry(&self, row: usize, from_left: bool) -> usize {
        let n = self.tiles.len();
        if self.kind == Kind::Grid {
            let rows = n.div_ceil(4);
            let row = row.min(rows - 1);
            return (row * 4 + if from_left { 0 } else { 3 }).min(n - 1);
        }
        row.min(n - 1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    Twist(usize),
    Tile(usize, usize),
    Panel(usize),
    /// A button beside the social page's tiles (News).
    Side(usize, usize),
    /// The player's avatar on the social page: it opens the avatar editor.
    Me(usize),
}

impl Item {
    pub fn page(self) -> usize {
        match self {
            Item::Twist(p) | Item::Tile(p, _) | Item::Panel(p) | Item::Side(p, _) | Item::Me(p) => p,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

pub struct Hub {
    /// The Guide is open over the hub: the carousel's caption and markers are not drawn under its page (the user, 2026-11-27).
    pub quiet: bool,
    pub pages: Vec<PageDef>,
    origins: Vec<f32>,
    pub focus: Item,
    /// Where focus was when it went up onto the selector: coming back down returns there.
    ret: Option<Item>,
    /// The camera: where along the surface the screen looks (XB360_DASH Navigator m_scrollX).
    cam: f32,
    /// Every item's focus weight, the press in flight with it (timeline::Focus).
    weights: Focus<Item>,
    /// The hub's arrival (timeline::Intro).
    intro: Intro,
    /// Seconds the hub has been drawn while moving: the clock the selector's glow breathes by.
    clock: f32,
    /// Sounds to play, by pack name.
    pub sounds: Vec<String>,
    /// An item whose press finished: the dash acts on it.
    pub activated: Option<Item>,
    /// The panels' carousels by page (Home: what is current, feed.rs, or the installed games until the servers said anything; games: every title), filled by the dash.
    pub carousels: HashMap<usize, Carousel>,
    /// The news on the social page: (what the row says, the item's index in Home > News).
    pub news: Vec<(String, usize)>,
    /// The player's saved avatar picture (an `Art::tex` name), drawn in the silhouette's place; None: the silhouette.
    pub me_picture: Option<String>,
    /// The live avatar's picture (liveavatar.rs, the texture `liveavatar::NAME`): the part of the 668 box it covers, in the box's pixels.
    /// Drawn instead of `me_picture` while there is one.
    pub me_live: Option<[f32; 4]>,
    /// Where the pointer last was over the dash (design units), for the live avatar's look: the dash takes it each frame.
    pub pointer: std::cell::Cell<Option<(f32, f32)>>,
    /// Where the avatar's head was drawn (design units), the pointer's centre for the look.
    pub me_head: std::cell::Cell<Option<(f32, f32)>>,
    /// The social page's tile row focus left for the avatar: Left from the avatar goes back to it.
    me_row: usize,
    /// The counts beside the gamertag (the 360's: friends online, unread messages, Gamerscore), once the community was read.
    pub status: Option<Status>,
}

/// A panel's caption: its title, the line under it, the game it is from and what it is (flags in its corner), and what goes at the end
/// of its last line (a game's players online).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caption {
    pub title: String,
    pub line: String,
    pub game: String,
    pub kind: String,
    pub aside: String,
}

/// What the header says beside the gamertag, as the 360's dash did (the user, 2026-11-27).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub friends_online: usize,
    pub unread: i64,
    /// The player's Gamerscore, when the community says it.
    pub gamerscore: Option<i64>,
}

impl Status {
    pub fn of(s: &encore_core::community::Snapshot) -> Status {
        Status {
            friends_online: s.online(),
            unread: s.chats.iter().map(|c| c.unread.max(0)).sum(),
            gamerscore: s.me.gamerscore,
        }
    }
}

impl Hub {
    pub fn new(pages: Vec<PageDef>) -> Hub {
        let mut origins = vec![0.0];
        for g in PAGE_GAPS.iter().take(pages.len().saturating_sub(1)) {
            origins.push(origins.last().unwrap() + g);
        }
        let focus = Item::Tile(0, 0);
        // hubhomepage.xur: the hub's SoundXACT plays control_kinect on TransTo's first frame (XB360_DASH main.cpp: as its intro begins)
        let sounds = vec!["cue/control_kinect".to_string()];
        Hub {
            quiet: false,
            pages,
            origins,
            focus,
            ret: None,
            cam: 0.0,
            weights: Focus::new(focus),
            intro: Intro { t: 0.0 },
            clock: 0.0,
            sounds,
            activated: None,
            news: Vec::new(),
            carousels: HashMap::new(),
            me_picture: None,
            me_live: None,
            pointer: std::cell::Cell::new(None),
            me_head: std::cell::Cell::new(None),
            me_row: 0,
            status: None,
        }
    }

    /// Starts on `it`, settled, as if it had always had the focus (`--page`).
    pub fn start_at(&mut self, it: Item) {
        self.focus = it;
        self.weights.snap(it);
        self.snap_camera();
    }

    /// The hub is already there (a screen is open over it from the start: XB360_DASH plays an intro only for the scene it starts on).
    pub fn skip_intro(&mut self) {
        self.intro = Intro::done();
    }

    /// True while the hub is arriving: it takes no input until it has (XB360_DASH Navigator Move / Activate).
    pub fn arriving(&self) -> bool {
        self.intro.playing()
    }

    /// (opacity, how far below their place the pages are) while the hub arrives; (1, 0) after.
    pub fn intro_now(&self) -> (f32, f32) {
        self.intro.now()
    }

    /// Every picture the hub draws, to load while its arrival holds black: a picture is decoded the first time it is drawn, and doing
    /// that as a page slides into view holds the frame up (40 ms and more).
    pub fn pictures(&self, gamerpic: u32) -> Vec<String> {
        let mut v: Vec<String> = [
            "hubslotshadow.png",
            "postcard_placeholder_Glass.png",
            "focus_state_white.png",
            "twist_glow.png",
            "ico_64x_NewReleases.png",
            "AvatarSilhouette.png",
            "Legend_A.png",
            "Legend_B.png",
            "Legend_X.png",
            "Legend_Y.png",
        ]
        .map(String::from)
        .to_vec();
        v.push(crate::art::player_picture(gamerpic));
        v.extend(self.pages.iter().flat_map(|p| p.tiles.iter().map(|t| t.icon.to_string())));
        v.sort();
        v.dedup();
        v
    }

    /// The news items, announcements first (at most three are shown on the social page); Home's News tile opens them all once there are
    /// any.
    pub fn set_news(&mut self, news: Vec<(String, usize)>) {
        let any = !news.is_empty();
        for tile in self.pages.iter_mut().take(1).flat_map(|p| p.tiles.iter_mut()) {
            if tile.id == "news" {
                tile.enabled = any;
            }
        }
        self.news = news.into_iter().take(NEWS_ROWS).collect();
        if let Item::Side(_, i) = self.focus
            && i >= self.news.len()
        {
            self.focus = Item::Tile(1, 0);
            self.weights.snap(self.focus);
        }
    }

    /// `it` as btn_LiveTile draws it now (timeline::live_tile::look), for a tile or a panel.
    pub fn look(&self, it: Item) -> [f32; 7] {
        lt::look(self.weights.weight(it), self.enabled(it))
    }

    /// News button `i` as btn_Offline draws it now: [plate, scale x, scale y].
    pub fn side_look(&self, i: usize) -> [f32; 3] {
        side_button::look(self.weights.weight(Item::Side(1, i)))
    }

    /// The selector's glow: breathing while the selector is the item drawn focused (it is on the fixed layer), else 0.
    pub fn glow(&self) -> f32 {
        if let Some(Item::Twist(_)) = self.weights.top() {
            pulse(self.clock)
        } else {
            0.0
        }
    }

    /// The page the selector and the legend show: the page of the item drawn focused (both are the fixed layer's: XB360_DASH Scene.cpp
    /// draws them from the top weight only).
    pub fn shown_page(&self) -> usize {
        self.weights.top().unwrap_or(self.focus).page()
    }

    /// The draw order of a page's items: at rest first, then those with any weight from the lowest (Scene.cpp Draw).
    pub fn order(&self, items: Vec<Item>) -> Vec<Item> {
        let mut v = items;
        v.sort_by(|a, b| self.weights.weight(*a).total_cmp(&self.weights.weight(*b)));
        v
    }

    /// The Home > News item a social page news row reads.
    pub fn news_item(&self, it: Item) -> Option<usize> {
        match it {
            Item::Side(_, i) => self.news.get(i).map(|n| n.1),
            _ => None,
        }
    }

    fn social_side(&self, p: usize, row: usize) -> Option<Item> {
        (self.pages[p].kind == Kind::Social && !self.news.is_empty()).then(|| Item::Side(p, row.min(self.news.len() - 1)))
    }

    fn enabled(&self, it: Item) -> bool {
        match it {
            Item::Tile(p, i) => self.pages[p].tiles[i].enabled,
            _ => true,
        }
    }

    pub fn tile_id(&self, it: Item) -> Option<&'static str> {
        match it {
            Item::Tile(p, i) => Some(self.pages[p].tiles[i].id),
            _ => None,
        }
    }

    fn link(&self, page: Option<usize>, row: usize, from_left: bool) -> Option<Item> {
        let p = page?;
        let pg = self.pages.get(p)?;
        if !from_left && pg.panel {
            return Some(Item::Panel(p));
        }
        if !from_left && let Some(side) = self.social_side(p, row) {
            return Some(side);
        }
        if !from_left && pg.kind == Kind::Social {
            return Some(Item::Me(p));
        }
        Some(Item::Tile(p, pg.entry(row, from_left)))
    }

    fn page_entry(&self, p: usize) -> Item {
        Item::Tile(p, self.pages[p].entry(0, true))
    }

    /// Where `dir` goes from `it` (hub_build.py nav_for, panel_nav and the selector's links).
    pub fn neighbour(&self, it: Item, dir: Dir) -> Option<Item> {
        let n = self.pages.len();
        let prev = |p: usize| p.checked_sub(1);
        let next = |p: usize| (p + 1 < n).then_some(p + 1);
        match it {
            Item::Twist(p) => match dir {
                Dir::Left => Some(Item::Twist((p + n - 1) % n)),
                Dir::Right => Some(Item::Twist((p + 1) % n)),
                Dir::Down => Some(self.ret.filter(|r| r.page() == p).unwrap_or(self.page_entry(p))),
                Dir::Up => None,
            },
            Item::Panel(p) => match dir {
                Dir::Up => Some(Item::Twist(p)),
                Dir::Down => None,
                Dir::Left => Some(Item::Tile(p, 0)),
                Dir::Right => self.link(next(p), 0, true),
            },
            Item::Side(p, i) => match dir {
                Dir::Up => Some(if i > 0 { Item::Side(p, i - 1) } else { Item::Twist(p) }),
                Dir::Down => (i + 1 < self.news.len()).then_some(Item::Side(p, i + 1)),
                // the avatar stands between the tiles and the news
                Dir::Left => Some(Item::Me(p)),
                Dir::Right => self.link(next(p), i, true),
            },
            Item::Me(p) => match dir {
                Dir::Up => Some(Item::Twist(p)),
                Dir::Down => None,
                Dir::Left => Some(Item::Tile(p, self.me_row.min(self.pages[p].tiles.len() - 1))),
                Dir::Right => self.social_side(p, 0).or_else(|| self.link(next(p), self.me_row, true)),
            },
            Item::Tile(p, i) => {
                let pg = &self.pages[p];
                let cnt = pg.tiles.len();
                let row = pg.row_of(i);
                if pg.kind == Kind::Grid {
                    let col = i % 4;
                    return match dir {
                        Dir::Up => Some(if i >= 4 { Item::Tile(p, i - 4) } else { Item::Twist(p) }),
                        Dir::Down => (i + 4 < cnt).then_some(Item::Tile(p, i + 4)),
                        Dir::Left => {
                            if col > 0 {
                                Some(Item::Tile(p, i - 1))
                            } else {
                                self.link(prev(p), row, false)
                            }
                        }
                        Dir::Right => {
                            if col < 3 && i + 1 < cnt {
                                Some(Item::Tile(p, i + 1))
                            } else {
                                self.link(next(p), row, true)
                            }
                        }
                    };
                }
                match dir {
                    Dir::Up => Some(if i > 0 { Item::Tile(p, i - 1) } else { Item::Twist(p) }),
                    Dir::Down => (i + 1 < cnt).then_some(Item::Tile(p, i + 1)),
                    Dir::Left => self.link(prev(p), row, false),
                    Dir::Right => {
                        if pg.panel {
                            Some(Item::Panel(p))
                        } else if pg.kind == Kind::Social {
                            Some(Item::Me(p))
                        } else {
                            self.link(next(p), row, true)
                        }
                    }
                }
            }
        }
    }

    /// Focus moves to `to`: the weights ease there in `tick` (nothing snaps). Not while the hub is arriving or a press is playing
    /// (XB360_DASH Navigator Move: a screen change waiting on its press takes no input).
    pub fn set_focus(&mut self, to: Item) {
        if to == self.focus || self.weights.pressing().is_some() || self.arriving() {
            return;
        }
        let from = self.focus;
        if let Item::Twist(_) = to {
            if !matches!(from, Item::Twist(_)) {
                self.ret = Some(from);
                self.sounds.push(crate::sfx::tiles(crate::sfx::Cue::TwistFocus).into()); // HubScene_Twist Focus
            } else {
                // along the selector: the page sound alone (XB360_DASH Navigator.cpp:816-821)
                let right = (to.page() + self.pages.len() - from.page()) % self.pages.len() == 1;
                self.sounds.push(crate::sfx::page(right).into());
            }
        }
        if matches!(to, Item::Tile(..) | Item::Panel(_)) {
            let seg = if self.enabled(to) { lt::FOCUS } else { lt::FOCUS_DISABLE };
            if let Some(c) = lt::cue(seg) {
                self.sounds.push(format!("cue/{c}"));
            }
        }
        // btn_Offline: btn_LiveTile's segments and cues
        if let Item::Side(_, i) = to
            && i < self.news.len()
        {
            self.sounds.push("cue/slot_roll_on".into());
        }
        // the avatar's slot (MeAvatarSlotScene) rolls on as a slot does; Left from it goes back to the row it came from
        if let Item::Me(_) = to {
            self.sounds.push("cue/slot_roll_on".into());
            if let Item::Tile(p, i) = from
                && p == to.page()
            {
                self.me_row = i;
            }
        }
        // off a page's edge the surface slides: the page sound on top of the focus sound (XB360_DASH Navigator.cpp:831-851)
        if !matches!(to, Item::Twist(_)) && self.origins[to.page()] != self.origins[from.page()] {
            self.sounds
                .push(crate::sfx::page(self.origins[to.page()] > self.origins[from.page()]).into());
        }
        self.focus = to;
    }

    pub fn go(&mut self, dir: Dir) {
        if let Some(to) = self.neighbour(self.focus, dir) {
            self.set_focus(to);
        }
    }

    /// LB / RB: a whole page sideways, onto its entry tile; on the selector, the selector's neighbour (which wraps).
    pub fn shoulder(&mut self, right: bool) {
        let p = self.focus.page();
        let n = self.pages.len();
        let to = match self.focus {
            Item::Twist(_) => Some(Item::Twist(if right { (p + 1) % n } else { (p + n - 1) % n })),
            _ => {
                let q = if right { (p + 1 < n).then_some(p + 1) } else { p.checked_sub(1) };
                q.map(|q| self.page_entry(q))
            }
        };
        if let Some(to) = to {
            let (before, queued) = (self.focus, self.sounds.len());
            self.set_focus(to);
            // LB / RB: the page sound alone, not the focus sound (XB360_DASH Navigator.cpp:972-975)
            if self.focus != before {
                self.sounds.truncate(queued);
                self.sounds.push(crate::sfx::page(right).into());
            }
        }
    }

    /// A on the focused item and its sound. An enabled tile, panel or news button presses (its weight sinks to rest and springs back,
    /// PRESS_IN + PRESS_OUT) and is activated when the press has played (XB360_DASH Navigator Activate: the screen change waits for it);
    /// a disabled tile only answers with its sound (Activate returns before any press).
    pub fn press(&mut self) {
        if self.weights.pressing().is_some() || self.arriving() {
            return;
        }
        let it = self.focus;
        if let Item::Twist(p) = it {
            // HubScene_TwistButton Press: into the page
            self.sounds.push("cue/snd_buttonselect".into());
            let to = self.page_entry(p);
            // A plays the select sound alone (XB360_DASH Navigator.cpp:1007; its selector has no action, hub_build.py:1377)
            let queued = self.sounds.len();
            self.set_focus(to);
            self.sounds.truncate(queued);
            return;
        }
        if matches!(it, Item::Me(_)) || matches!(it, Item::Side(_, i) if i < self.news.len()) {
            self.sounds.push("cue/snd_buttonselect".into());
            self.weights.press(it);
            return;
        }
        let enabled = self.enabled(it);
        let seg = if enabled { lt::PRESS } else { lt::PRESS_DISABLE };
        if let Some(c) = lt::cue(seg) {
            self.sounds.push(format!("cue/{c}"));
        }
        if enabled {
            self.weights.press(it);
        }
    }

    /// Advances `dt` seconds (XB360_DASH Navigator Update): the camera toward the focused page, every weight toward where it belongs, the
    /// arrival, the press and what it activates. True while anything is still moving.
    pub fn tick(&mut self, dt: f32) -> bool {
        let target = self.origins[self.focus.page()];
        let mut moving = chase(&mut self.cam, target, CAMERA_K, dt);
        let (eased, done) = self.weights.tick(self.focus, dt, |_| FOCUS_K);
        moving |= eased;
        if let Some(it) = done {
            self.activated = Some(it);
        }
        moving |= self.intro.tick(dt);
        // the glow breathes for as long as the selector has the focus
        if matches!(self.focus, Item::Twist(_)) || self.glow() > 0.0 {
            self.clock += dt;
            moving = true;
        }
        moving
    }

    pub fn snap_camera(&mut self) {
        self.cam = self.origins[self.focus.page()];
    }

    /// The legend's buttons for the focused page: (picture, message id).
    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        // Home shows no X Game Details: its panel is the carousel, not a game (the user, 2026-11-27); a game's details are on Games
        vec![("Legend_A.png", "button-select")]
    }

    fn page_alpha(&self, p: usize) -> f32 {
        1.0 - (1.0 - PAGE_FADE) * ((self.origins[p] - self.cam).abs() / PAGE_FADE_SPAN).min(1.0)
    }

    /// The selector's entries: (page, x, width in the Light face).
    fn twist_slots(&self, s: &Surface, tr: &dyn Fn(&str) -> String) -> Vec<(usize, f32, String)> {
        let mut x = TWIST_X;
        let mut out = Vec::new();
        for (p, pg) in self.pages.iter().enumerate() {
            let name = tr(pg.name);
            let w = s.measure(&name, TWIST_PT, Face::Light);
            out.push((p, x, name));
            x += w + TWIST_GAP;
        }
        out
    }

    /// What is under (x, y) in design units: a tile or panel of a page in view, or a selector entry.
    pub fn hit(&self, s: &Surface, tr: &dyn Fn(&str) -> String, x: f32, y: f32) -> Option<Item> {
        self.pointer.set(Some((x, y)));
        for (p, sx, name) in self.twist_slots(s, tr) {
            let w = s.measure(&name, TWIST_PT, Face::Regular);
            if r(sx, TWIST_Y, w, TWIST_H).contains(x, y) {
                return Some(Item::Twist(p));
            }
        }
        for (p, pg) in self.pages.iter().enumerate() {
            let dx = self.origins[p] - self.cam;
            if dx.abs() > 640.0 {
                continue;
            }
            for (i, rr) in pg.rects().into_iter().enumerate() {
                if rr.moved(dx, 0.0).contains(x, y) {
                    return Some(Item::Tile(p, i));
                }
            }
            if pg.panel && PANEL.moved(dx, 0.0).contains(x, y) {
                return Some(Item::Panel(p));
            }
            if pg.kind == Kind::Social {
                for i in 0..self.news.len() {
                    if NEWS_ROW.moved(dx, i as f32 * NEWS_PITCH).contains(x, y) {
                        return Some(Item::Side(p, i));
                    }
                }
                let (ox, oy) = (dx + pg.column_x + ME_NUDGE.0, TILE_TOP + ME_NUDGE.1);
                if ME_BODY.moved(ox, oy).contains(x, y) {
                    return Some(Item::Me(p));
                }
            }
        }
        None
    }

    /// The social page's News: its heading and a btn_Offline per headline.
    fn news_block(&self, s: &Surface, th: &Theme, tr: &dyn Fn(&str) -> String, dx: f32, alpha: f32) {
        if self.news.is_empty() {
            return;
        }
        s.text(
            &tr("tile-news"),
            NEWS_HEAD.moved(dx, 0.0),
            NEWS_HEAD_PT,
            Face::Light,
            th.text,
            [0; 4],
            Al::Start,
            Al::Center,
            alpha,
        );
        let order = self.order((0..self.news.len()).map(|i| Item::Side(1, i)).collect());
        for i in order.into_iter().filter_map(|it| if let Item::Side(_, i) = it { Some(i) } else { None }) {
            let v = self.side_look(i);
            let rest = NEWS_ROW.moved(dx, i as f32 * NEWS_PITCH);
            let b = rest.scaled(v[1], v[2]);
            s.fill(rest, NEWS_REST, alpha);
            let lit = v[0];
            // btn_Offline's plate: the tiles' focus fill, faded in (hub_build.py me_slot)
            s.gradient(b, th.tile_focus, -45.0, lit * alpha);
            let ink = crate::art::at(&[(0.0, th.ink), (1.0, th.ink_focus)], lit);
            let (kx, ky) = (b.w / rest.w, b.h / rest.h);
            s.image(
                "ico_64x_NewReleases.png",
                r(b.x + 4.0 * kx, b.y + 8.0 * ky, 32.0 * kx, 32.0 * ky),
                ink,
                alpha,
            );
            // a notice is a sentence or more: one line, cut short
            s.text(
                &crate::chrome::fit(s, &self.news[i].0, b.w - 44.0 * kx, LABEL_PT * kx, Face::Regular),
                r(b.x + 40.0 * kx, b.y, b.w - 44.0 * kx, b.h),
                LABEL_PT * kx,
                Face::Regular,
                ink,
                [0; 4],
                Al::Start,
                Al::Center,
                alpha,
            );
        }
    }

    /// Draws the hub (not the backdrop or the legend). `panel`: a page's panel caption lines. `layer`: (scale, opacity) of the hub as a
    /// whole while a screen change plays.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        s: &Surface,
        th: &Theme,
        tr: &dyn Fn(&str) -> String,
        gamertag: &str,
        gamerpic: u32,
        panel: &dyn Fn(usize) -> Caption,
        layer: (f32, f32),
    ) {
        // the hub arriving (XB360_DASH: everything fades up, the pages rise into place; timeline::Intro)
        let (arrive, rise) = self.intro.now();
        let alpha = arrive * layer.1;
        // the screen change scales the hub about the screen's centre
        let k = layer.0;
        let hs = Surface {
            p: s.p.clone(),
            origin: s.pos(640.0, 360.0) - eframe::egui::Vec2::new(640.0, 360.0) * s.s * k,
            s: s.s * k,
            art: s.art,
            ctx: s.ctx.clone(),
        };
        let s = &hs;
        if alpha <= 0.0 {
            return;
        }

        // gamertag and gamer picture
        if !gamertag.is_empty() {
            s.text(
                gamertag,
                GAMERTAG,
                GAMERTAG_PT,
                Face::Regular,
                th.text,
                [0; 4],
                Al::End,
                Al::Center,
                alpha,
            );
        }
        let pic = crate::art::player_picture(gamerpic);
        s.image(&pic, GAMERPIC, rgb(255, 255, 255), alpha);
        if let Some(st) = self.status {
            let tag_w = if gamertag.is_empty() {
                0.0
            } else {
                s.measure(gamertag, GAMERTAG_PT, Face::Regular)
            };
            status(
                s,
                th,
                &st,
                GAMERTAG.x + GAMERTAG.w - tag_w - STATUS_GAP,
                GAMERTAG.y + GAMERTAG.h / 2.0,
                alpha,
            );
        }

        // pages in view; on each, everything resting first and then by focus weight, so the one gaining focus grows over its neighbours.
        // While the hub arrives the pages rise into place; the gamertag and the selector only fade (XB360_DASH BuildLayers).
        let ps = Surface {
            p: s.p.clone(),
            origin: s.origin + eframe::egui::Vec2::new(0.0, rise * s.s),
            s: s.s,
            art: s.art,
            ctx: s.ctx.clone(),
        };
        // the window may be wider than the canvas: the neighbours show into it
        let view = s.visible();
        for (p, pg) in self.pages.iter().enumerate() {
            let s = &ps;
            let dx = self.origins[p] - self.cam;
            if dx + 1250.0 < view.x || dx + 150.0 > view.x + view.w {
                continue;
            }
            let pa = alpha * self.page_alpha(p);
            if pg.kind == Kind::Social {
                self.me(s, th, gamertag, dx, pg.column_x, self.look(Item::Me(p)), pa);
                self.news_block(s, th, tr, dx, pa);
            }
            let mut order: Vec<Item> = Vec::new();
            if pg.panel {
                order.push(Item::Panel(p));
            }
            order.extend((0..pg.tiles.len()).map(|i| Item::Tile(p, i)));
            let order = self.order(order);
            let rects = pg.rects();
            // what a focused tile's shadow falls on at full strength (hub_build.py page_surfaces): the page's tiles and its panel, one
            // block, their gaps being no wider than the grout; a focused panel's falls on the column beside it
            let column = livetile::bounds(&rects).moved(dx, 0.0);
            let mut surfaces = rects.clone();
            if pg.panel {
                surfaces.push(PANEL);
            }
            let block = [livetile::bounds(&surfaces).moved(dx, 0.0)];
            let beside = [column.grown(livetile::GROUT)];
            for it in order {
                let v = self.look(it);
                match it {
                    Item::Tile(_, i) => {
                        let d = &pg.tiles[i];
                        let corner = pg.kind == Kind::Social;
                        self.tile(s, th, rects[i].moved(dx, 0.0), d, &tr(d.label), corner, v, &block, pa);
                    }
                    Item::Panel(_) => {
                        let lines = panel(p);
                        self.panel(s, th, PANEL.moved(dx, 0.0), &lines, v, &beside, self.carousels.get(&p), pa);
                    }
                    Item::Twist(_) | Item::Side(..) | Item::Me(_) => {}
                }
            }
        }

        // the page selector: fixed; the focused item's page picked out
        let sel = self.shown_page();
        let glow = self.glow();
        for (p, x, name) in self.twist_slots(s, tr) {
            let bx = r(x, TWIST_Y, 600.0, TWIST_H);
            if p == sel {
                if glow > 0.0 {
                    let w = s.measure(&name, TWIST_PT, Face::Regular);
                    s.nine(
                        "twist_glow.png",
                        r(x - 20.0, TWIST_Y + 18.0, w + 40.0, 54.0),
                        0.0,
                        20.0,
                        0.0,
                        14.0,
                        true,
                        rgb(255, 255, 255),
                        glow * alpha,
                    );
                }
                s.text(
                    &name,
                    bx,
                    TWIST_PT,
                    Face::Regular,
                    th.text,
                    [15, 15, 15, 127],
                    Al::Start,
                    Al::Center,
                    alpha,
                );
            } else {
                s.text(
                    &name,
                    bx,
                    TWIST_PT,
                    Face::Light,
                    th.text,
                    [15, 15, 15, 127],
                    Al::Start,
                    Al::Center,
                    alpha * 0.5,
                );
            }
        }
    }

    /// One tile in btn_LiveTile's state `v` (see timeline::live_tile), drawn as XB360_DASH draws a hub tile (livetile.rs); its shadow falls
    /// on `receivers` at full strength.
    #[allow(clippy::too_many_arguments)]
    fn tile(&self, s: &Surface, th: &Theme, rest: R, d: &TileDef, label: &str, corner: bool, v: [f32; 7], receivers: &[R], alpha: f32) {
        let k = v[lt::I_SCALE];
        let box_ = rest.scaled(k, k);
        livetile::shadow(s, box_, receivers, v[lt::I_SHADOW], alpha);
        let ink = livetile::fill(s, th, box_, v, d.enabled, alpha);
        // contents (the slot group): scaled with the tile, at its opacity
        let ca = v[lt::I_CONTENT] * alpha;
        if corner {
            let (sz, from_right, top) = CORNER_ICON;
            s.image(d.icon, r(box_.x + box_.w - from_right * k, box_.y + top * k, sz * k, sz * k), ink, ca);
        } else {
            let size = (ICON_MAX * k).min(box_.h * 0.5);
            s.image(
                d.icon,
                r(box_.x + (box_.w - size) / 2.0, box_.y + box_.h * ICON_CENTRE - size / 2.0, size, size),
                ink,
                ca,
            );
        }
        livetile::caption(s, box_, k, label, ink, ca);
        livetile::flash(s, th, rest, v, alpha);
    }

    /// The panel beside a column (hub_build.py content_panel): flat, its focus a white wash from the top-left corner, popping by the edge
    /// movement a tile's focus gives a tile, its shadow falling on the column beside it.
    #[allow(clippy::too_many_arguments)]
    fn panel(&self, s: &Surface, th: &Theme, rest: R, cap: &Caption, v: [f32; 7], receivers: &[R], car: Option<&Carousel>, alpha: f32) {
        let k = 1.0 + (v[lt::I_SCALE] - 1.0) * PANEL_POP;
        let box_ = rest.scaled(k, k);
        livetile::shadow(s, box_, receivers, v[lt::I_SHADOW], alpha);
        s.fill(box_, th.panel, alpha);
        // the carousel's pictures, filling the panel and sliding inside it (carousel.rs)
        if let Some(c) = car.filter(|c| !c.items.is_empty()) {
            let clip = Surface {
                p: s.p.with_clip_rect(s.rect(box_).intersect(s.p.clip_rect())),
                origin: s.origin,
                s: s.s,
                art: s.art,
                ctx: s.ctx.clone(),
            };
            let (leaving, moved) = c.at();
            aurora(&clip, &c.items[leaving], box_.moved(moved * box_.w, 0.0), alpha);
            clip.photo_at(
                &c.items[leaving],
                box_.moved(moved * box_.w, 0.0),
                crate::games::splash_x(&c.items[leaving]),
                alpha,
            );
            if let Some(forward) = c.direction() {
                let side = if forward { 1.0 } else { -1.0 };
                aurora(&clip, &c.items[c.incoming()], box_.moved((moved + side) * box_.w, 0.0), alpha);
                clip.photo_at(
                    &c.items[c.incoming()],
                    box_.moved((moved + side) * box_.w, 0.0),
                    crate::games::splash_x(&c.items[c.incoming()]),
                    alpha,
                );
            }
        }
        let hero = !cap.line.is_empty();
        // the caption's stripe: flat black at 57 % with a hard top, as a 360 recording shows it (the user's capture: grey 221 behind it reads
        // 96 inside it, top to bottom; the user's choice over the files' gradients). 33 units high (HubSlotContainer `_descPromo`), 57 with a
        // second line (`_descHero`)
        let band = if hero { HERO_BAND_H } else { BAND_H };
        if th.encore {
            // canvas A1 (the Encore theme): no band, the art fades to 62 % black from 62 % of the way down
            s.gradient(box_, ENCORE_FADE, -90.0, alpha);
        } else {
            s.fill(r(box_.x, box_.y + box_.h - band * k, box_.w, band * k), [0, 0, 0, 145], alpha);
        }
        // the game the shown item is from and what it is: ONE flag in the panel's top-left corner holding both (BADGE_FILL; the user,
        // 2026-12-01: "JOIN THEM TOGETHER"). The words keep the places they had in their own flags: the first BADGE_PAD in from the corner,
        // the second 2 * BADGE_PAD + BADGE_GAP after it, the fill running on through what was the gap; with only one of them, the flag is
        // that one's as it was.
        let words: Vec<&str> = [cap.game.as_str(), cap.kind.as_str()].into_iter().filter(|w| !w.is_empty()).collect();
        if !words.is_empty() {
            let widths: Vec<f32> = words.iter().map(|w| s.measure(w, BADGE_PT * k, Face::Regular)).collect();
            let apart = (2.0 * BADGE_PAD + BADGE_GAP) * k;
            let total = 2.0 * BADGE_PAD * k + widths.iter().sum::<f32>() + apart * (words.len() - 1) as f32;
            let flag = r(box_.x, box_.y + BADGE_TOP * k, total, BADGE_H * k);
            s.fill(flag, BADGE_FILL, alpha);
            let mut wx = flag.x + BADGE_PAD * k;
            for (w, width) in words.iter().zip(&widths) {
                s.text(
                    w,
                    r(wx, flag.y, *width, flag.h),
                    BADGE_PT * k,
                    Face::Regular,
                    th.ink,
                    [0; 4],
                    Al::Start,
                    Al::Center,
                    alpha,
                );
                wx += width + apart;
            }
        }
        s.gradient(box_, th.panel_focus, -45.0, alpha * livetile::lit(v, true));
        if let Some(c) = car.filter(|c| c.items.len() > 1 && !self.quiet) {
            markers(s, box_, c, alpha);
        }
        // its caption (`slotDescription`: 10 in, 27 high, 4 above the bottom, 235 with a 127 shadow); in `_descHero` the caption is 25
        // high 55 above the bottom and `slotDescription2` (170, 170, 170) 26 high 30 above it
        if self.quiet {
            return;
        }
        let bottom = box_.y + box_.h;
        let (y0, h0) = if hero { (55.0, 25.0) } else { (31.0, 27.0) };
        // the game's players online, at the end of the last line
        let aside_w = if cap.aside.is_empty() {
            0.0
        } else {
            let (y, h) = if hero { (30.0, 26.0) } else { (y0, h0) };
            let (c, a) = if th.encore { (th.ink, alpha * 0.8) } else { (rgb(170, 170, 170), alpha) };
            s.text(
                &cap.aside,
                r(box_.x + 10.0 * k, bottom - y * k, box_.w - 20.0 * k, h * k),
                LABEL_PT * k,
                Face::Regular,
                c,
                [15, 15, 15, 127],
                Al::End,
                Al::Center,
                a,
            );
            s.measure(&cap.aside, LABEL_PT * k, Face::Regular) + 24.0 * k
        };
        // each line cut to what is left of it beside the players online (Surface::text does not cut)
        let title_w = box_.w - 20.0 * k - if hero { 0.0 } else { aside_w };
        s.text(
            &crate::chrome::fit(s, &cap.title, title_w, LABEL_PT * k, Face::Regular),
            r(box_.x + 10.0 * k, bottom - y0 * k, title_w, h0 * k),
            LABEL_PT * k,
            Face::Regular,
            th.ink,
            [15, 15, 15, 127],
            Al::Start,
            Al::Center,
            alpha,
        );
        if hero {
            // canvas A1: the second line is the first's white at 80 %; the 360's is grey 170
            let (c, a) = if th.encore { (th.ink, alpha * 0.8) } else { (rgb(170, 170, 170), alpha) };
            let line_w = box_.w - 20.0 * k - aside_w;
            s.text(
                &crate::chrome::fit(s, &cap.line, line_w, LABEL_PT * k, Face::Regular),
                r(box_.x + 10.0 * k, bottom - 30.0 * k, line_w, 26.0 * k),
                LABEL_PT * k,
                Face::Regular,
                c,
                [15, 15, 15, 127],
                Al::Start,
                Al::Center,
                a,
            );
        }
    }

    /// The social page's profile: the player's gamertag and their avatar (its saved picture, else the silhouette) on its shadow. With the
    /// focus the avatar grows about its feet as a tile grows (`v`: its btn_LiveTile look).
    #[allow(clippy::too_many_arguments)]
    fn me(&self, s: &Surface, th: &Theme, gamertag: &str, dx: f32, column_x: f32, v: [f32; 7], alpha: f32) {
        let (ox, oy) = (dx + column_x + ME_NUDGE.0, TILE_TOP + ME_NUDGE.1);
        let (sx, sy, rx, ry) = ME_SHADOW;
        s.radial(r(ox + sx - rx, oy + sy - ry, 2.0 * rx, 2.0 * ry), ME_SHADOW_STOPS, alpha);
        let at_rest = match (&self.me_live, &self.me_picture) {
            // the live avatar's picture covers the part of the dash's box the figure fills (liveavatar.rs), the box drawn as the dash draws it
            (Some([rx, ry, rw, rh]), _) => {
                let f0 = ME_AVATAR_SIDE / crate::liveavatar::BOX as f32;
                r(
                    ox + ME_AVATAR_CENTRE.0 - ME_AVATAR_SIDE / 2.0 + rx * f0,
                    oy + ME_AVATAR_CENTRE.1 - ME_AVATAR_SIDE / 2.0 + ry * f0,
                    rw * f0,
                    rh * f0,
                )
            }
            (None, Some(_)) => ME_BODY.moved(ox, oy),
            (None, None) => ME_SILHOUETTE.moved(ox, oy),
        };
        // grown about the feet (where the dash's camera puts them)
        let k = v[lt::I_SCALE];
        let feet = oy + ME_FEET_Y;
        let a = r(
            ox + ME_AVATAR_CENTRE.0 - (ox + ME_AVATAR_CENTRE.0 - at_rest.x) * k,
            feet - (feet - at_rest.y) * k,
            at_rest.w * k,
            at_rest.h * k,
        );
        match (&self.me_live, &self.me_picture) {
            (Some(_), _) => s.image(crate::liveavatar::NAME, a, rgb(255, 255, 255), alpha),
            (None, Some(pic)) => s.image(pic, a, rgb(255, 255, 255), alpha),
            (None, None) => s.image("AvatarSilhouette.png", a, rgb(255, 255, 255), alpha),
        }
        // where the pointer reads the avatar's head, for the live avatar's look (the head is 1.38 m up, about 0.92 of the avatar's height)
        self.me_head.set(Some((ox + ME_AVATAR_CENTRE.0, feet - 1.38 * ME_PPM * k)));
        s.text(
            gamertag,
            ME_GAMERTAG.moved(ox, oy),
            ME_GAMERTAG_PT,
            Face::Light,
            th.text,
            [0; 4],
            Al::Start,
            Al::Start,
            alpha,
        );
    }
}

/// The carousel's markers (CarouselSlotScene `Markers` at (-4, 305) of its 300-high slot: 5 under the slot, from 4 left of it, 16-unit
/// ctl_CarouselMarker discs 12 apart). Each is skin.xur's figure: 235 white, solid to 40 % of its radius (stop 0), then stops 1 and 2
/// (60 %, 84 %) at the alpha its timeline gives, clear at the rim. The shown picture's marker has the Normal look (scale 1, stops 1-2 at
/// 80: a dot in a faint ring 16 across); the others are the same dot 1.7 times smaller with stops 1-2 clear. Which look is which and
/// the smaller size are from a 360 recording at 720p (youtube HWaLixLK_5Q, 0:44-0:47.5, steady frames: the current dot solid 9 across
/// in a ring 16 across, the others solid 4-5 and 6 across in all, no ring, centres 12 apart); the file's 1.7 is a scale up, so the
/// recording's shrink is my reading of it, not the file's. Each is scaled about its centre, as the recording has it.
fn markers(s: &Surface, slot: R, c: &Carousel, alpha: f32) {
    for i in 0..c.items.len().min(MARKERS) {
        let w = c.marker(i);
        let (k, ring) = (1.0 / 1.7 + (1.0 - 1.0 / 1.7) * w, (80.0_f32 * w).round() as u8);
        let (cx, cy) = (slot.x - 4.0 + i as f32 * 12.0 + 8.0, slot.y + slot.h + 5.0 + 8.0);
        let half = 8.0 * k;
        s.radial(
            r(cx - half, cy - half, 2.0 * half, 2.0 * half),
            &[
                (0.0, [235, 235, 235, 255]),
                (0.4, [235, 235, 235, 255]),
                (0.6, [235, 235, 235, ring]),
                (0.84, [235, 235, 235, ring]),
                (1.0, [235, 235, 235, 0]),
            ],
            alpha,
        );
    }
}

/// The 360's header counts ending at `right`, centred on `cy`, right to left: the Gamerscore with its G, the unread messages by an
/// envelope, the friends online by a silhouette.
fn status(s: &Surface, th: &Theme, st: &Status, right: f32, cy: f32, alpha: f32) {
    let ink = th.text;
    let mut x = right;
    // the numbers by their drawn height, so that they sit level with the icons and the G
    let number = |x: f32, n: &str| -> f32 { x - s.text_mid(n, x, cy, STATUS_PT, Face::Regular, ink, Al::End, alpha) };
    let d = STATUS_PT * 4.0 / 3.0;
    if let Some(g) = st.gamerscore {
        crate::details::g_mark(s, x - d / 2.0, cy, d, ink, alpha);
        x = number(x - d - 6.0, &g.to_string()) - STATUS_SPACE;
    }
    for (n, icon) in [(st.unread.to_string(), ICON_MESSAGES), (st.friends_online.to_string(), ICON_FRIENDS)] {
        x = number(x, &n);
        s.image(icon, r(x - 4.0 - d, cy - d / 2.0, d, d), ink, alpha);
        x -= 4.0 + d + STATUS_SPACE;
    }
}

/// The aurora behind `picture` in `a` when the picture is a cut-out; nothing for a picture that fills its frame. It moves, so it asks for
/// the next frame.
fn aurora(s: &Surface, picture: &str, a: R, alpha: f32) {
    let Some(car) = s.art.cutout(&s.ctx, picture) else { return };
    let t = s.ctx.input(|i| i.time) as f32;
    s.ctx.request_repaint_after(std::time::Duration::from_millis(33));
    s.fill(a, AURORA_BASE, alpha);
    let with = |c: Rgba, o: f32| -> Rgba { [c[0], c[1], c[2], (o * 255.0) as u8] };
    // (colour, strength, phase, size across the panel)
    // three lights a third of a turn apart: peach, lavender and the livery's own colour (the user, 2026-11-27)
    let lights = [(AURORA_PEACH, 0.42, 0.0, 0.95), (AURORA_LAVENDER, 0.45, 2.1, 1.0), (car, 0.55, 4.2, 0.95)];
    for (c, o, p, size) in lights {
        let cx = a.x + a.w * (0.5 + (t * 0.25 + p).cos() * 0.325);
        let cy = a.y + a.h * (0.433 + (t * 0.33 + p * 1.7).sin() * 0.244);
        let (w, h) = (a.w * size, a.w * size);
        s.radial(r(cx - w / 2.0, cy - h / 2.0, w, h), &[(0.0, with(c, o)), (1.0, with(c, 0.0))], alpha);
    }
    let (fx, fy) = (a.x + a.w * AURORA_MID, a.y + a.h * AURORA_FLOOR);
    let (gw, gh) = (a.w * 0.875, a.h * 0.28);
    s.radial(
        r(fx - gw / 2.0, fy - gh / 2.0, gw, gh),
        &[(0.0, with(car, 0.45)), (1.0, with(car, 0.0))],
        alpha,
    );
    let (sw, sh) = (a.w * 0.775, a.h * 0.165);
    s.radial(
        r(fx - sw / 2.0, fy - sh / 2.0, sw, sh),
        &[(0.0, [0, 0, 0, 140]), (1.0, [0, 0, 0, 0])],
        alpha,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub() -> Hub {
        let mut h = Hub::new(pages(false));
        h.skip_intro();
        h
    }

    fn settle(h: &mut Hub) {
        for _ in 0..120 {
            h.tick(1.0 / 60.0);
        }
    }

    #[test]
    fn the_hub_takes_no_input_while_it_arrives() {
        let mut h = Hub::new(pages(false));
        assert_eq!(h.intro_now(), (0.0, 90.0));
        h.go(Dir::Down);
        h.press();
        assert_eq!(h.focus, Item::Tile(0, 0));
        for _ in 0..70 {
            h.tick(1.0 / 60.0);
        }
        assert!(!h.arriving(), "0.40 s black and 0.76 s arriving");
        assert_eq!(h.intro_now(), (1.0, 0.0));
        h.go(Dir::Down);
        assert_eq!(h.focus, Item::Tile(0, 1));
    }

    #[test]
    fn a_disabled_tile_is_dim_before_during_and_after_its_focus() {
        let mut h = hub();
        let party = Item::Tile(1, 1);
        let dim = |h: &Hub| h.look(party)[lt::I_CONTENT];
        assert!((dim(&h) - 0.3).abs() < 1e-6);
        h.set_focus(party);
        settle(&mut h);
        assert!((dim(&h) - 0.3).abs() < 1e-6);
        assert_eq!(h.look(party)[lt::I_SCALE], 1.0, "a disabled tile does not grow");
        h.go(Dir::Up);
        settle(&mut h);
        assert!((dim(&h) - 0.3).abs() < 1e-6, "it stays dim after the focus has gone");
    }

    #[test]
    fn focus_morphs_both_tiles_at_once_and_the_camera_slides() {
        // two enabled tiles side by side: Profile and Preferences
        let mut h = hub();
        h.start_at(Item::Tile(3, 0));
        h.go(Dir::Right);
        h.tick(1.0 / 60.0);
        let (a, b) = (h.look(Item::Tile(3, 0))[lt::I_SCALE], h.look(Item::Tile(3, 1))[lt::I_SCALE]);
        assert!(a < 1.08 && a > 1.0 && b > 1.0 && b < 1.08, "{a} {b}");
        settle(&mut h);
        assert_eq!(h.look(Item::Tile(3, 1))[lt::I_SCALE], 1.08);
        let mut h = hub();
        h.shoulder(true);
        h.tick(1.0 / 60.0);
        let cam = h.cam;
        assert!((cam - 975.6 * (1.0 - (-14.0f32 / 60.0).exp())).abs() < 1e-2, "{cam}");
        settle(&mut h);
        assert_eq!(h.cam, 975.6);
    }

    #[test]
    fn three_tiles_fill_the_block_to_its_bottom() {
        let p = &pages(false)[0];
        let rs = p.rects();
        assert_eq!(rs.len(), 3);
        assert!((rs[2].y + rs[2].h - 578.0).abs() < 0.01);
        assert!((rs[0].h - 130.666).abs() < 0.01);
    }

    #[test]
    fn the_settings_page_is_profile_preferences_system_and_exit_in_one_row_filling_the_block() {
        // the user's map (2026-11-16): you, the dash, this PC, and Exit; the test servers are a row of System
        let ids = |dev: bool| pages(dev)[3].tiles.iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(false), ["profile", "preferences", "system", "exit"]);
        assert_eq!(ids(true), ids(false));
        let rs = pages(false)[3].rects();
        let block = 2.0 * GRID.3 + (GRID_PITCH.1 - GRID.3);
        for (i, r) in rs.iter().enumerate() {
            assert_eq!(
                (r.y, r.h),
                (GRID.1, block),
                "tile {i}: one row, as high as the canvas's two rows with their grout"
            );
        }
    }

    #[test]
    fn tiles_with_nothing_behind_them_are_disabled_and_news_opens_once_there_are_headlines() {
        let mut h = hub();
        let off: Vec<&str> = h.pages.iter().flat_map(|p| p.tiles.iter().filter(|t| !t.enabled).map(|t| t.id)).collect();
        assert_eq!(off, ["news", "party", "browse", "search"]);
        h.set_focus(Item::Tile(0, 2));
        assert_eq!(h.sounds.last().map(String::as_str), Some("cue/btn_InactiveFocus"));
        h.set_news(vec![("FH2MP v1.4.4".into(), 0)]);
        assert_eq!(h.news_item(Item::Side(1, 0)), Some(0), "a news row reads its item");
        assert!(h.pages[0].tiles[2].enabled);
        h.set_news(vec![]);
        assert!(!h.pages[0].tiles[2].enabled, "no headlines, nothing to open");
    }

    #[test]
    fn right_from_a_column_goes_to_its_panel_then_the_next_page() {
        let h = hub();
        assert_eq!(h.neighbour(Item::Tile(0, 1), Dir::Right), Some(Item::Panel(0)));
        assert_eq!(h.neighbour(Item::Panel(0), Dir::Right), Some(Item::Tile(1, 0)));
        // social has no panel: right off its column is the player's avatar, then (no news) the games page
        assert_eq!(h.neighbour(Item::Tile(1, 2), Dir::Right), Some(Item::Me(1)));
        assert_eq!(h.neighbour(Item::Me(1), Dir::Right), Some(Item::Tile(2, 0)));
        // left into a page with a panel lands on the panel
        assert_eq!(h.neighbour(Item::Tile(1, 0), Dir::Left), Some(Item::Panel(0)));
        // into the grid from the left: its first column at the same row (clamped)
        assert_eq!(h.neighbour(Item::Panel(2), Dir::Right), Some(Item::Tile(3, 0)));
        assert_eq!(h.neighbour(Item::Tile(3, 4), Dir::Left), Some(Item::Panel(2)));
    }

    #[test]
    fn the_avatar_stands_between_the_social_tiles_and_the_news_and_left_returns_to_the_row() {
        let mut h = hub();
        h.set_focus(Item::Tile(1, 2));
        h.go(Dir::Right);
        assert_eq!(h.focus, Item::Me(1));
        assert_eq!(h.sounds.last().map(String::as_str), Some("cue/slot_roll_on"));
        h.go(Dir::Left);
        assert_eq!(h.focus, Item::Tile(1, 2), "back to the row it came from");
        h.go(Dir::Right);
        h.go(Dir::Up);
        assert_eq!(h.focus, Item::Twist(1));
        // with news the avatar leads on to it, and the news leads back to the avatar
        h.set_news(vec![("FH2MP v1.5.0".into(), 0), ("Beyond the Horizon".into(), 1)]);
        assert_eq!(h.neighbour(Item::Me(1), Dir::Right), Some(Item::Side(1, 0)));
        assert_eq!(h.neighbour(Item::Side(1, 1), Dir::Left), Some(Item::Me(1)));
        // from the games page leftwards: the news when there is some, else the avatar
        assert_eq!(h.neighbour(Item::Tile(2, 1), Dir::Left), Some(Item::Side(1, 1)));
        h.set_news(vec![]);
        assert_eq!(h.neighbour(Item::Tile(2, 1), Dir::Left), Some(Item::Me(1)));
        assert_eq!(h.neighbour(Item::Me(1), Dir::Down), None);
    }

    #[test]
    fn a_press_on_the_avatar_activates_it() {
        let mut h = hub();
        h.set_focus(Item::Me(1));
        settle(&mut h);
        assert!(h.look(Item::Me(1))[lt::I_SCALE] > 1.0, "the focused avatar grows as a tile does");
        h.press();
        assert_eq!(h.sounds.last().map(String::as_str), Some("cue/snd_buttonselect"));
        for _ in 0..30 {
            h.tick(1.0 / 60.0);
        }
        assert_eq!(h.activated, Some(Item::Me(1)));
        assert_eq!(h.tile_id(Item::Me(1)), None);
    }

    #[test]
    fn the_saved_avatar_stands_where_the_dash_camera_puts_its_feet() {
        // dash.xex's XuiAvatar camera: 180.62 units to the metre on the avatar's axis, the feet at row 355.75 of the block
        assert!((ME_PPM - 180.62).abs() < 0.01, "{ME_PPM}");
        assert!((ME_FEET_Y - 355.75).abs() < 0.01, "{ME_FEET_Y}");
        // body.png's feet row (501.76 of 512) and the silhouette's (607 of 730) both land on them
        let body_feet = ME_BODY.y + 501.76 * ME_BODY.h / 512.0;
        let sil_feet = ME_SILHOUETTE.y + 607.0 * ME_SILHOUETTE.h / 730.0;
        assert!((body_feet - ME_FEET_Y).abs() < 0.01, "{body_feet}");
        assert!((sil_feet - ME_FEET_Y).abs() < 0.01, "{sil_feet}");
        // a default avatar (rows 118-501, 1.558 m) is as tall as the silhouette's figure (rows 267-607)
        let body_figure = (501.0 - 118.0) * ME_BODY.h / 512.0;
        let sil_figure = (607.0 - 267.0) * ME_SILHOUETTE.h / 730.0;
        assert!((body_figure - sil_figure).abs() < 0.2, "{body_figure} {sil_figure}");
        assert!((ME_BODY.x + ME_BODY.w / 2.0 - ME_AVATAR_CENTRE.0).abs() < 0.01);
        assert!((ME_BODY.w * 2.0 - ME_BODY.h).abs() < 0.01, "body.png is 256 x 512");
    }

    #[test]
    fn up_from_the_top_is_the_selector_and_down_comes_back() {
        let mut h = hub();
        h.set_focus(Item::Tile(0, 0));
        h.go(Dir::Up);
        assert_eq!(h.focus, Item::Twist(0));
        h.go(Dir::Down);
        assert_eq!(h.focus, Item::Tile(0, 0));
        // the selector wraps, the shoulders do not
        h.go(Dir::Up);
        h.go(Dir::Left);
        assert_eq!(h.focus, Item::Twist(3));
        h.go(Dir::Down);
        assert_eq!(h.focus, Item::Tile(3, 0));
        h.shoulder(true);
        assert_eq!(h.focus, Item::Tile(3, 0));
    }

    #[test]
    fn a_press_activates_when_it_has_played_and_a_disabled_tile_never_does() {
        let mut h = hub();
        h.press();
        assert_eq!(h.sounds.last().map(String::as_str), Some("cue/snd_buttonselect"));
        for _ in 0..30 {
            h.tick(1.0 / 60.0);
        }
        assert_eq!(h.activated, Some(Item::Tile(0, 0)));
        h.activated = None;
        h.set_focus(Item::Tile(1, 1));
        assert!(h.sounds.ends_with(&["cue/btn_InactiveFocus".into(), "cue/snd_channelup".into()]));
        h.press();
        for _ in 0..30 {
            h.tick(1.0 / 60.0);
        }
        assert_eq!(h.activated, None);
    }

    #[test]
    fn the_backdrop_keeps_the_captured_levels() {
        // XB360_DASH draws every measured colour as captured (black 16, white 235), the backdrop with them
        let b = Theme::xbox360().backdrop;
        assert_eq!((b[0].1, b[5].1, b[7].1), (rgb(73, 73, 75), rgb(185, 185, 186), rgb(142, 141, 143)));
    }

    /// What `Hub::panel` draws in the panel's top-left corner for `cap` under `th`, left to right: for each flag, the colours its box was
    /// filled with (a plain fill is one colour; a gradient has its vertices').
    fn flags(ctx: &eframe::egui::Context, art: &crate::art::Art, h: &Hub, th: &Theme, cap: &Caption) -> Vec<Vec<eframe::egui::Color32>> {
        drawn_flags(ctx, art, h, th, cap).into_iter().map(|f| f.1).collect()
    }

    /// Each flag `Hub::panel` draws for `cap` under `th`, left to right: its box and the colours it was filled with, and where each of the
    /// words in it starts and ends across, left to right (a card has one flag, holding its game and what it is).
    #[allow(clippy::type_complexity)]
    fn drawn_flags(
        ctx: &eframe::egui::Context,
        art: &crate::art::Art,
        h: &Hub,
        th: &Theme,
        cap: &Caption,
    ) -> Vec<(eframe::egui::Rect, Vec<eframe::egui::Color32>, Vec<(f32, f32)>)> {
        use eframe::egui::{Pos2, RawInput, Shape};
        let v = h.look(Item::Panel(0));
        let k = 1.0 + (v[lt::I_SCALE] - 1.0) * PANEL_POP;
        let (top, high) = (PANEL.scaled(k, k).y + BADGE_TOP * k, BADGE_H * k);
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let s = Surface {
                p: ui.painter().clone(),
                origin: Pos2::ZERO,
                s: 1.0,
                art,
                ctx: ctx.clone(),
            };
            h.panel(&s, th, PANEL, cap, v, &[], None, 1.0);
        });
        // egui panics when a frame's texture changes are dropped unapplied; nothing paints them here
        out.textures_delta.clear();
        let mut found: Vec<(eframe::egui::Rect, Vec<eframe::egui::Color32>, Vec<(f32, f32)>)> = Vec::new();
        let mut words: Vec<(f32, f32)> = Vec::new();
        for clipped in &out.shapes {
            let b = clipped.shape.visual_bounding_rect();
            // the words of a flag start as far down as the flag, and a flag is the only fill that starts that far down and is that high
            if let Shape::Text(t) = &clipped.shape {
                if t.pos.y >= top - 0.01 && t.pos.y <= top + high && t.pos.x < PANEL.x + PANEL.w / 2.0 {
                    words.push((t.pos.x, t.pos.x + t.galley.size().x));
                }
                continue;
            }
            if (b.min.y - top).abs() > 0.01 || (b.height() - high).abs() > 0.01 {
                continue;
            }
            match &clipped.shape {
                Shape::Rect(rect) => found.push((b, vec![rect.fill], Vec::new())),
                Shape::Mesh(mesh) => found.push((b, mesh.vertices.iter().map(|vx| vx.color).collect(), Vec::new())),
                _ => {}
            }
        }
        found.sort_by(|a, b| a.0.min.x.total_cmp(&b.0.min.x));
        words.sort_by(|a, b| a.0.total_cmp(&b.0));
        // each word belongs to the flag whose box it starts in
        for w in words {
            if let Some(flag) = found.iter_mut().find(|f| w.0 >= f.0.min.x - 0.01 && w.0 <= f.0.max.x) {
                flag.2.push(w);
            }
        }
        found
    }

    /// The user (2026-12-01), over the Home carousel's card: "should be same color - the Livery of the Week in is correct". The flag naming
    /// the game ("Forza Horizon 2") was the tile's blue-grey (a gradient of the theme's tile fill at 92 %) beside the flag naming what the
    /// item is ("Livery of the week"), black at 59 %. Every flag of every card, of every kind and in every theme, is the black one.
    #[test]
    fn all_the_flags_of_a_card_are_the_colour_of_the_kind_flag() {
        use eframe::egui::Color32;
        let ctx = eframe::egui::Context::default();
        let art = crate::art::Art::new(None, false);
        let h = hub();
        // every kind of card the dash has words for (dash.rs spot_kind: home-kind-<kind>)
        let strings = encore_core::i18n::Strings::new("en-US");
        let kinds: Vec<String> = encore_core::i18n::ids(encore_core::i18n::SOURCE)
            .keys()
            .filter(|id| id.starts_with("home-kind-"))
            .map(|id| strings.tr(id))
            .collect();
        assert!(
            kinds.len() >= 8,
            "rivals, record, livery, photo, notice, patch notes, devlog and news: {kinds:?}"
        );
        let mut themes = vec![Theme::xbox360()];
        for key in crate::theme::keys() {
            themes.push(Theme::named(&key));
            themes.push(Theme::encore(&key));
        }
        // the kind flag's own colour, as it was and as the user called it correct
        let black = Color32::from_rgba_unmultiplied(0, 0, 0, 150);
        for th in &themes {
            // a game's item, and an Azimuth one (no game: the flag says "Azimuth")
            for game in ["Forza Horizon 2", "Azimuth"] {
                for kind in &kinds {
                    let cap = Caption {
                        title: "Modern Rally".into(),
                        line: "A livery by Charelene".into(),
                        game: game.into(),
                        kind: kind.clone(),
                        aside: String::new(),
                    };
                    assert_eq!(
                        flags(&ctx, &art, &h, th, &cap),
                        [vec![black]],
                        "the one flag of {game} / {kind} (Encore theme: {}, Xbox 360 theme: {})",
                        th.encore,
                        th.x360
                    );
                }
            }
        }
    }

    /// The user (2026-12-01), over the card's two flags ("Forza Horizon 2" and "Rivals") with a gap between them: "JOIN THEM TOGETHER. I ASK
    /// YOU TO MAKE IT SO". A card has one flag, holding its game and what it is: at the panel's corner, the words standing where they did
    /// (BADGE_PAD in, then 2 * BADGE_PAD + BADGE_GAP apart: under the 20 that was too big, 2026-12-01), the fill running on between them;
    /// a card with only one of the two has the flag of that one, as it was.
    #[test]
    fn a_card_has_one_flag_holding_its_game_and_what_it_is() {
        let ctx = eframe::egui::Context::default();
        let art = crate::art::Art::new(None, false);
        let h = hub();
        let strings = encore_core::i18n::Strings::new("en-US");
        let kinds: Vec<String> = encore_core::i18n::ids(encore_core::i18n::SOURCE)
            .keys()
            .filter(|id| id.starts_with("home-kind-"))
            .map(|id| strings.tr(id))
            .collect();
        assert!(kinds.len() >= 8, "every kind of card: {kinds:?}");
        for th in [Theme::xbox360(), Theme::encore("encore"), Theme::named("red")] {
            for game in ["Forza Horizon 2", "Forza Horizon 3", "Forza Motorsport 6", "Azimuth"] {
                for kind in &kinds {
                    let cap = Caption {
                        title: "Modern Rally".into(),
                        line: "A livery".into(),
                        game: game.into(),
                        kind: kind.clone(),
                        aside: String::new(),
                    };
                    let flags = drawn_flags(&ctx, &art, &h, &th, &cap);
                    assert_eq!(flags.len(), 1, "one flag for {game} / {kind}, not two with a gap between them");
                    let flag = &flags[0];
                    assert!(
                        (flag.0.min.x - PANEL.x).abs() < 0.01,
                        "the flag is at the panel's corner: {game} / {kind}"
                    );
                    assert!(
                        (flag.0.height() - BADGE_H).abs() < 0.01,
                        "{game} / {kind}: the flag is as high as each was"
                    );
                    // both words are in it, the game's first
                    assert_eq!(flag.2.len(), 2, "{game} / {kind}: its two words: {:?}", flag.2);
                    let ((first_start, first_end), (second_start, second_end)) = (flag.2[0], flag.2[1]);
                    // between the words: what the user sees, where it was
                    let between = second_start - first_end;
                    assert!(
                        (between - (2.0 * BADGE_PAD + BADGE_GAP)).abs() < 0.5,
                        "{game} / {kind}: {between} between the words"
                    );
                    assert!(between < 20.0, "less than the 20 that was too big: {between}");
                    // and the same padding at both ends
                    assert!(
                        (first_start - flag.0.min.x - BADGE_PAD).abs() < 0.5,
                        "{game} / {kind}: the first word is {} in from the flag's edge",
                        first_start - flag.0.min.x
                    );
                    assert!(
                        (flag.0.max.x - second_end - BADGE_PAD).abs() < 0.5,
                        "{game} / {kind}: the last word is {} short of the flag's end",
                        flag.0.max.x - second_end
                    );
                    // a card with no activity: the flag of the game alone, as it was
                    let alone = Caption {
                        kind: String::new(),
                        ..cap.clone()
                    };
                    let flags = drawn_flags(&ctx, &art, &h, &th, &alone);
                    assert_eq!(flags.len(), 1, "{game} without its activity");
                    assert_eq!(flags[0].2.len(), 1, "{game} without its activity: just its title");
                    assert!(
                        (flags[0].0.width() - (flags[0].2[0].1 - flags[0].2[0].0 + 2.0 * BADGE_PAD)).abs() < 0.5,
                        "{game} without its activity: its words and the padding each side"
                    );
                    assert_eq!(flags[0].1, flag.1, "the same fill with one word or two");
                }
            }
        }
    }
}

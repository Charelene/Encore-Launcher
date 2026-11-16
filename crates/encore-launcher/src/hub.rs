//! The hub: Encore's pages on one sliding surface, as the 360 dashboard lays out its own (ControlPackHorizonControl). Where the numbers
//! come from:
//! - the 360's files (17559, read with `xurdump`): the tiles' look and motion (skin.xur `btn_LiveTile`: the glass fill, the nine-grid
//!   shadow, the corner highlight, the flash, every focus/press/disabled frame and the sound each one plays), the page selector's glow
//!   (`HubScene_TwistSelButton`), its unselected entries at half opacity in Segoe Light, the hub's arrival (hubscene.xur `HostScene`), the
//!   pictures (icons, legend buttons, gamer pictures, the avatar silhouette);
//! - XB360_DASH's measurements of the console (hub_build.py, xur_cook.py), because the hub's layout lives in Lua and not in a scene: the tile
//!   block and its division, page origins, the selector's flow, the gamertag and gamer picture, the panel, the legend row, the backdrop
//!   ramp (measured in video levels and expanded back to full range here, as the files' own colours are), the 52 % fade of the pages
//!   beside the current one, and the camera's slide (XB360_DASH's tuning against a console recording, k = 14/s);
//! - Encore's canvas "360 Style Launcher": which tiles each page has and their icons (all of them the 360's own pictures).

use std::collections::HashMap;

use crate::art::{Al, Face, R, Rgba, Surface, r, rgb};
use crate::timeline::{Player, host_scene, live_tile as lt, side_button, twist_sel};

/// Colours of a theme. `glass`: the 360's look (fill times postcard_placeholder_Glass.png, the corner highlight, the flash).
pub struct Theme {
    pub backdrop: Vec<(f32, Rgba)>,
    pub glass: bool,
    pub tile: Rgba,
    pub tile_focus: &'static [(f32, Rgba)],
    pub ink: Rgba,
    pub ink_focus: Rgba,
    pub text: Rgba,
    pub panel: Rgba,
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

/// Video levels (16..235, how every capture XB360_DASH measured is stored) back to full range.
fn full_range(v: u8) -> u8 {
    ((v as f32 - 16.0) * 255.0 / 219.0).round().clamp(0.0, 255.0) as u8
}

/// xur_cook.py BACKDROP_STOPS: the dash's backdrop as captured (AuraScene's background, floor and vignettes, composited).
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

const X360_PANEL: &[(f32, Rgba)] = &[(0.0, rgb(232, 235, 235)), (1.0, rgb(201, 207, 209))];
const X360_SHADER: &[(f32, Rgba)] = &[(0.0, rgb(151, 157, 161)), (1.0, rgb(105, 110, 115))];
const FH2MP_PANEL: &[(f32, Rgba)] = &[(0.0, rgb(0x1f, 0x21, 0x34)), (1.0, rgb(0x1f, 0x21, 0x34))];
const FH2MP_SHADER: &[(f32, Rgba)] = &[(0.0, rgb(0x26, 0x29, 0x44)), (1.0, rgb(0x26, 0x29, 0x44))];

impl Theme {
    pub fn xbox360() -> Theme {
        Theme {
            backdrop: BACKDROP_CAPTURED
                .iter()
                .map(|&(p, c)| (p, rgb(full_range(c[0]), full_range(c[1]), full_range(c[2]))))
                .collect(),
            glass: true,
            // btn_LiveTile Background FillColor
            tile: rgb(0, 138, 0),
            tile_focus: &[],
            // slotDescription TextColor
            ink: rgb(235, 235, 235),
            ink_focus: rgb(235, 235, 235),
            text: rgb(235, 235, 235),
            // SlotBackground FillColor
            panel: rgb(15, 15, 15),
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

    /// The FH2MP launcher's colours (Forza design system, launcher tokens): page #242740 under #1f2134, controls #363a54, text #d5d9f5, the
    /// wordmark's gradient for the focused tile with #1a1630 on it.
    pub fn fh2mp() -> Theme {
        const FOCUS: &[(f32, Rgba)] = &[(0.0, rgb(0xff, 0x9f, 0x6e)), (0.5, rgb(0xf5, 0xbd, 0xe6)), (1.0, rgb(0xc7, 0x8c, 0xf7))];
        Theme {
            backdrop: vec![(0.0, rgb(0x1f, 0x21, 0x34)), (0.35, rgb(0x24, 0x27, 0x40)), (1.0, rgb(0x24, 0x27, 0x40))],
            glass: false,
            tile: rgb(0x36, 0x3a, 0x54),
            tile_focus: FOCUS,
            ink: rgb(0xd5, 0xd9, 0xf5),
            ink_focus: rgb(0x1a, 0x16, 0x30),
            text: rgb(0xd5, 0xd9, 0xf5),
            panel: rgb(0x1f, 0x21, 0x34),
            legend: rgb(255, 255, 255),
            // surface, card head, text, muted, accent and its ink, border (the press colour is the accent lightened, mine)
            form_panel: FH2MP_PANEL,
            form_shader: FH2MP_SHADER,
            form_ink: rgb(0xd5, 0xd9, 0xf5),
            form_ink_dim: rgb(0xb5, 0xba, 0xd8),
            form_ink_focus: rgb(0x1a, 0x16, 0x30),
            form_bar: rgb(0xc9, 0xa0, 0xf7),
            form_bar_press: rgb(0xdd, 0xc4, 0xfa),
            form_rule: rgb(0x31, 0x34, 0x4e),
            form_meta: rgb(0xd5, 0xd9, 0xf5),
        }
    }

    pub fn named(id: &str) -> Theme {
        if id == "xbox360" { Theme::xbox360() } else { Theme::fh2mp() }
    }
}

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
const LABEL_INSET: f32 = 10.0;
const LABEL_BASELINE: f32 = 32.0;
const LABEL_BOX_H: f32 = 28.0;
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
const PANEL_CAPTION: (f32, f32, f32) = (9.0, 50.55, 23.5);
/// The panel pops by the edge movement a tile's 1.08 gives a tile (hub_build.py: 1.025 against the tiles' 1.077).
const PANEL_POP: f32 = 0.025 / 0.08;
/// Origins of home, social, games and settings along the surface: XB360_DASH's measured gaps for home->social->games; games->settings
/// is the canvas's (the console has its apps page there).
const PAGE_GAPS: [f32; 3] = [975.6, 952.4, 952.5];
const PAGE_FADE: f32 = 0.52;
const PAGE_FADE_SPAN: f32 = 950.0;
const CAMERA_K: f32 = 14.0;
// the social page's profile block (HubChannelLayout.xur / MeAvatarSlotScene.xur, placed as hub_build.py measured it)
const ME_NUDGE: (f32, f32) = (1.0, 0.6);
const ME_GAMERTAG: R = r(40.0 + 48.0 + 128.0, 142.0 - 138.0 + 29.0, 331.0, 46.0);
const ME_GAMERTAG_PT: f32 = 21.0;
const ME_AVATAR_CENTRE: (f32, f32) = (40.0 + 48.0 - 54.0 + 334.0, 142.0 - 138.0 - 143.0 + 334.0);
const ME_AVATAR_SIDE: f32 = 668.0 * 0.84;
const ME_AVATAR_ASPECT: f32 = 436.0 / 730.0;
const ME_SHADOW: (f32, f32, f32, f32) = (368.0, 360.0, 72.0, 16.0);
const ME_SHADOW_STOPS: &[(f32, Rgba)] = &[
    (0.0, [0, 0, 0, 29]),
    (0.5, [0, 0, 0, 28]),
    (0.7, [0, 0, 0, 23]),
    (0.85, [0, 0, 0, 13]),
    (1.0, [0, 0, 0, 0]),
];
// the tile skin's pieces, in the 148-unit tile they were authored on
const SHADOW_EDGE: f32 = 31.0;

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

/// Encore's hub (the canvas's pages and tiles).
pub fn pages() -> Vec<PageDef> {
    vec![
        PageDef {
            name: "page-home",
            kind: Kind::Column,
            column_x: 230.6,
            panel: true,
            tiles: vec![
                t("play", "tile-play-game", "ico_64x_controller.png"),
                t("lobbies", "tile-lobbies", "ico_32x_lobby.png"),
                t("news", "tile-news", "ico_64x_ActivityFeed.png"),
            ],
        },
        PageDef {
            name: "page-social",
            kind: Kind::Social,
            column_x: 207.0,
            panel: false,
            tiles: vec![
                t("friends", "tile-friends", "ico_64x_friend.png"),
                TileDef {
                    enabled: false,
                    ..t("party", "tile-party", "ico_64x_StartParty.png")
                },
                t("messages", "tile-messages", "ico_64x_Messages.png"),
                t("lobbies", "tile-lobbies", "ico_32x_lobby.png"),
            ],
        },
        PageDef {
            name: "page-games",
            kind: Kind::Column,
            column_x: 229.7,
            panel: true,
            tiles: vec![
                t("mygames", "tile-my-games", "ico_64x_controller.png"),
                TileDef {
                    enabled: false,
                    ..t("browse", "tile-browse-games", "ico_64x_Marketplace.png")
                },
                TileDef {
                    enabled: false,
                    ..t("search", "tile-search-games", "ico_64x_Search.png")
                },
            ],
        },
        PageDef {
            name: "page-settings",
            kind: Kind::Grid,
            column_x: GRID.0,
            panel: false,
            tiles: vec![
                t("profile", "tile-profile", "ico_64x_pic.png"),
                t("preferences", "tile-preferences", "ico_64x_SettingsPreferences.png"),
                t("account", "tile-account", "ico_64x_AccountManagement.png"),
                t("servers", "tile-servers", "ico_64x_network.png"),
                t("folders", "tile-game-folders", "ico_64x_HD.png"),
                t("controller", "tile-controller", "ico_64x_controller.png"),
                t("sounds", "tile-sounds", "ico_64x_music.png"),
                t("exit", "tile-exit", "ico_64x_TurnOff.png"),
            ],
        },
    ]
}

impl PageDef {
    fn rects(&self) -> Vec<R> {
        let n = self.tiles.len();
        if self.kind == Kind::Grid {
            return (0..n)
                .map(|i| {
                    let (c, rr) = ((i % 4) as f32, (i / 4) as f32);
                    r(GRID.0 + c * GRID_PITCH.0, GRID.1 + rr * GRID_PITCH.1, GRID.2, GRID.3)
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
}

impl Item {
    pub fn page(self) -> usize {
        match self {
            Item::Twist(p) | Item::Tile(p, _) | Item::Panel(p) | Item::Side(p, _) => p,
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
    pub pages: Vec<PageDef>,
    origins: Vec<f32>,
    pub focus: Item,
    /// Where focus was when it went up onto the selector: coming back down returns there.
    ret: Option<Item>,
    cam: f32,
    tiles: HashMap<Item, Player<7>>,
    twist: Player<1>,
    pub host: Player<2>,
    /// The item whose press is playing; it is activated when the press has played out.
    pressing: Option<Item>,
    /// Sounds to play, by pack name.
    pub sounds: Vec<String>,
    /// An item whose press finished: the dash acts on it.
    pub activated: Option<Item>,
    /// The News headlines on the social page: (title, link).
    pub news: Vec<(String, String)>,
    sides: HashMap<usize, Player<3>>,
}

impl Hub {
    pub fn new(pages: Vec<PageDef>) -> Hub {
        let mut origins = vec![0.0];
        for g in PAGE_GAPS.iter().take(pages.len().saturating_sub(1)) {
            origins.push(origins.last().unwrap() + g);
        }
        let mut tiles = HashMap::new();
        for (p, page) in pages.iter().enumerate() {
            for (i, d) in page.tiles.iter().enumerate() {
                tiles.insert(Item::Tile(p, i), Player::at_rest(if d.enabled { lt::NORMAL } else { lt::NORMAL_DISABLE }));
            }
            if page.panel {
                tiles.insert(Item::Panel(p), Player::at_rest(lt::NORMAL));
            }
        }
        let focus = Item::Tile(0, 0);
        if let Some(pl) = tiles.get_mut(&focus) {
            pl.play(lt::INIT_FOCUS, &lt::TRACKS);
        }
        let mut host = Player::at_rest(host_scene::TRANS_TO);
        host.play(host_scene::TRANS_TO, &host_scene::TRACKS);
        // hubhomepage.xur: the hub's SoundXACT plays control_kinect on TransTo's first frame
        let sounds = vec!["cue/control_kinect".to_string()];
        Hub {
            pages,
            origins,
            focus,
            ret: None,
            cam: 0.0,
            tiles,
            twist: Player::at_rest(twist_sel::NORMAL),
            host,
            pressing: None,
            sounds,
            activated: None,
            news: Vec::new(),
            sides: HashMap::new(),
        }
    }

    /// The headlines arrived (at most three are shown).
    pub fn set_news(&mut self, news: Vec<(String, String)>) {
        self.news = news.into_iter().take(NEWS_ROWS).collect();
        self.sides = (0..self.news.len()).map(|i| (i, Player::at_rest(lt::NORMAL))).collect();
        if let Item::Side(_, i) = self.focus
            && i >= self.news.len()
        {
            self.focus = Item::Tile(1, 0);
        }
    }

    pub fn news_link(&self, it: Item) -> Option<&str> {
        match it {
            Item::Side(_, i) => self.news.get(i).map(|n| n.1.as_str()),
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
                Dir::Left => Some(Item::Tile(p, i.min(self.pages[p].tiles.len() - 1))),
                Dir::Right => self.link(next(p), i, true),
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
                        } else if let Some(side) = self.social_side(p, row) {
                            Some(side)
                        } else {
                            self.link(next(p), row, true)
                        }
                    }
                }
            }
        }
    }

    pub fn set_focus(&mut self, to: Item) {
        if to == self.focus || self.pressing.is_some() {
            return;
        }
        let from = self.focus;
        if let Item::Twist(_) = to {
            if !matches!(from, Item::Twist(_)) {
                self.ret = Some(from);
                self.twist.play(twist_sel::FOCUS, &twist_sel::TRACKS);
                self.sounds.push("cue/roll_on".into()); // HubScene_Twist Focus
            } else {
                // HubScene_TwistButton rolls; the bank names a cue for each direction
                let right = (to.page() + self.pages.len() - from.page()) % self.pages.len() == 1;
                self.sounds.push(if right { "cue/twist_roll_R" } else { "cue/twist_roll_L" }.into());
            }
        } else if let Item::Twist(_) = from {
            self.twist.play(twist_sel::KILL_FOCUS, &twist_sel::TRACKS);
        }
        let from_enabled = self.enabled(from);
        if let Some(pl) = self.tiles.get_mut(&from) {
            pl.play(if from_enabled { lt::KILL_FOCUS } else { lt::KILL_FOCUS_DISABLE }, &lt::TRACKS);
        }
        let to_enabled = self.enabled(to);
        if let Some(pl) = self.tiles.get_mut(&to) {
            let seg = if to_enabled { lt::FOCUS } else { lt::FOCUS_DISABLE };
            pl.play(seg, &lt::TRACKS);
            if let Some(c) = lt::cue(seg) {
                self.sounds.push(format!("cue/{c}"));
            }
        }
        // btn_Offline: btn_LiveTile's segments and cues
        if let Item::Side(_, i) = from
            && let Some(pl) = self.sides.get_mut(&i)
        {
            pl.play(lt::KILL_FOCUS, &side_button::TRACKS);
        }
        if let Item::Side(_, i) = to
            && let Some(pl) = self.sides.get_mut(&i)
        {
            pl.play(lt::FOCUS, &side_button::TRACKS);
            self.sounds.push("cue/slot_roll_on".into());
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
            self.set_focus(to);
        }
    }

    /// A on the focused item: its press plays (and its sound); an enabled tile or panel is activated when the press ends.
    pub fn press(&mut self) {
        if self.pressing.is_some() {
            return;
        }
        let it = self.focus;
        if let Item::Twist(p) = it {
            // HubScene_TwistButton Press: into the page
            self.sounds.push("cue/snd_buttonselect".into());
            let to = self.page_entry(p);
            self.set_focus(to);
            return;
        }
        if let Item::Side(_, i) = it
            && let Some(pl) = self.sides.get_mut(&i)
        {
            pl.play(lt::PRESS, &side_button::TRACKS);
            self.sounds.push("cue/snd_buttonselect".into());
            self.pressing = Some(it);
            return;
        }
        let enabled = self.enabled(it);
        if let Some(pl) = self.tiles.get_mut(&it) {
            let seg = if enabled { lt::PRESS } else { lt::PRESS_DISABLE };
            pl.play(seg, &lt::TRACKS);
            if let Some(c) = lt::cue(seg) {
                self.sounds.push(format!("cue/{c}"));
            }
            if enabled {
                self.pressing = Some(it);
            }
        }
    }

    /// Advances `dt` seconds; true while anything is still moving.
    pub fn tick(&mut self, dt: f32) -> bool {
        let mut moving = false;
        for pl in self.tiles.values_mut() {
            moving |= pl.tick(dt);
        }
        for pl in self.sides.values_mut() {
            moving |= pl.tick(dt);
        }
        moving |= self.twist.tick(dt);
        moving |= self.host.tick(dt);
        let pressed_done = |it: Item| match it {
            Item::Side(_, i) => self.sides.get(&i).is_none_or(|pl| pl.done()),
            _ => self.tiles.get(&it).is_none_or(|pl| pl.done()),
        };
        if let Some(it) = self.pressing
            && pressed_done(it)
        {
            self.pressing = None;
            self.activated = Some(it);
        }
        let target = self.origins[self.focus.page()];
        if (target - self.cam).abs() < 0.05 {
            self.cam = target;
        } else {
            self.cam += (target - self.cam) * (1.0 - (-CAMERA_K * dt).exp());
            moving = true;
        }
        moving
    }

    pub fn snap_camera(&mut self) {
        self.cam = self.origins[self.focus.page()];
    }

    /// The legend's buttons for the focused page: (picture, message id).
    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        let mut v = vec![("Legend_A.png", "button-select")];
        if self.focus.page() == 0 {
            v.push(("Legend_X.png", "button-game-details"));
            v.push(("Legend_Y.png", "button-switch-game"));
        }
        v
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
        let mut order: Vec<usize> = (0..self.news.len()).collect();
        order.sort_by_key(|i| self.focus == Item::Side(1, *i));
        for i in order {
            let v = self.sides.get(&i).map(|pl| pl.values(&side_button::TRACKS)).unwrap_or([0.0, 1.0, 1.0]);
            let rest = NEWS_ROW.moved(dx, i as f32 * NEWS_PITCH);
            let b = rest.scaled(v[1], v[2]);
            s.fill(rest, NEWS_REST, alpha);
            let lit = v[0];
            if th.glass {
                s.fill(b, th.tile, lit * alpha);
                s.image("postcard_placeholder_Glass.png", b, th.tile, lit * alpha);
            } else if !th.tile_focus.is_empty() {
                s.gradient(b, th.tile_focus, -45.0, lit * alpha);
            }
            let ink = if th.glass {
                th.ink
            } else {
                crate::art::at(&[(0.0, th.ink), (1.0, th.ink_focus)], lit)
            };
            let (kx, ky) = (b.w / rest.w, b.h / rest.h);
            s.image(
                "ico_64x_NewReleases.png",
                r(b.x + 4.0 * kx, b.y + 8.0 * ky, 32.0 * kx, 32.0 * ky),
                ink,
                alpha,
            );
            s.text(
                &self.news[i].0,
                r(b.x + 40.0 * kx, b.y, b.w - 44.0 * kx, b.h),
                LABEL_PT * kx,
                Face::Regular,
                ink,
                if th.glass { [15, 15, 15, 127] } else { [0; 4] },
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
        panel: &dyn Fn(usize) -> [String; 2],
        layer: (f32, f32),
    ) {
        let host = self.host.values(&host_scene::TRACKS);
        let alpha = host[0] * layer.1;
        // HostScene scales the hub about the screen's centre (Pivot 640,360)
        let k = host[1] * layer.0;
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
        let pic = format!("64_fffe07d10002{n:04x}0001{n:04x}.png", n = gamerpic.min(12));
        s.image(&pic, GAMERPIC, rgb(255, 255, 255), alpha);

        // pages in view; on each, everything resting first and the focused item last, so it grows over its neighbours
        for (p, pg) in self.pages.iter().enumerate() {
            let dx = self.origins[p] - self.cam;
            if dx.abs() > 1400.0 {
                continue;
            }
            let pa = alpha * self.page_alpha(p);
            if pg.kind == Kind::Social {
                self.me(s, th, gamertag, dx, pg.column_x, pa);
                self.news_block(s, th, tr, dx, pa);
            }
            let mut order: Vec<Item> = Vec::new();
            if pg.panel {
                order.push(Item::Panel(p));
            }
            order.extend((0..pg.tiles.len()).map(|i| Item::Tile(p, i)));
            order.sort_by_key(|it| *it == self.focus);
            let rects = pg.rects();
            for it in order {
                let v = self
                    .tiles
                    .get(&it)
                    .map(|pl| pl.values(&lt::TRACKS))
                    .unwrap_or([1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0]);
                match it {
                    Item::Tile(_, i) => {
                        let d = &pg.tiles[i];
                        self.tile(s, th, rects[i].moved(dx, 0.0), d, &tr(d.label), pg.kind == Kind::Social, v, pa);
                    }
                    Item::Panel(_) => {
                        let lines = panel(p);
                        self.panel(s, th, PANEL.moved(dx, 0.0), &lines, v, pa);
                    }
                    Item::Twist(_) | Item::Side(..) => {}
                }
            }
        }

        // the page selector: fixed; the focused item's page picked out
        let sel = self.focus.page();
        let glow = self.twist.values(&twist_sel::TRACKS)[0];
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
                    [15, 15, 15, 150],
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
                    [15, 15, 15, 90],
                    Al::Start,
                    Al::Center,
                    alpha * 0.5,
                );
            }
        }
    }

    /// One tile in btn_LiveTile's state `v` (see timeline::live_tile).
    #[allow(clippy::too_many_arguments)]
    fn tile(&self, s: &Surface, th: &Theme, rest: R, d: &TileDef, label: &str, corner: bool, v: [f32; 7], alpha: f32) {
        let scale = v[lt::I_SCALE];
        let box_ = rest.scaled(scale, scale);
        // Shadow: 31 units past the tile on every side, no centre, black
        s.nine(
            "hubslotshadow.png",
            rest.grown(SHADOW_EDGE).scaled(scale, scale),
            SHADOW_EDGE,
            SHADOW_EDGE,
            SHADOW_EDGE,
            SHADOW_EDGE,
            false,
            rgb(0, 0, 0),
            v[lt::I_SHADOW] * alpha,
        );
        let lit = (v[lt::I_HIGHLIGHT] / 0.44).clamp(0.0, 1.0);
        self.fill(s, th, box_, th.tile, lit, alpha);
        let ink = if th.glass {
            th.ink
        } else {
            crate::art::at(&[(0.0, th.ink), (1.0, th.ink_focus)], lit)
        };
        // contents (the slot group): scaled with the tile, at its opacity
        let ca = v[lt::I_CONTENT] * alpha;
        let k = scale;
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
        let inset = LABEL_INSET * k;
        let shadow = if th.glass { [15, 15, 15, 127] } else { [0; 4] };
        s.text(
            label,
            r(
                box_.x + inset,
                box_.y + box_.h - LABEL_BASELINE * k,
                box_.w - 2.0 * inset,
                LABEL_BOX_H * k,
            ),
            LABEL_PT * k,
            Face::Regular,
            ink,
            shadow,
            Al::Start,
            Al::End,
            ca,
        );
        self.shine(s, th, rest, v, alpha);
    }

    /// The tile's background: the 360's fill times its glass, or the theme's flat fill with its focus gradient faded in by `lit`.
    fn fill(&self, s: &Surface, th: &Theme, box_: R, base: Rgba, lit: f32, alpha: f32) {
        if th.glass {
            s.fill(box_, base, alpha);
            s.image("postcard_placeholder_Glass.png", box_, base, alpha);
        } else {
            s.fill(box_, base, alpha);
            if lit > 0.0 && !th.tile_focus.is_empty() {
                s.gradient(box_, th.tile_focus, -45.0, alpha * lit);
            }
        }
    }

    /// The flash and the corner highlight (360 only).
    fn shine(&self, s: &Surface, th: &Theme, rest: R, v: [f32; 7], alpha: f32) {
        if !th.glass {
            return;
        }
        let fs = v[lt::I_FLASH_SCALE];
        // figFlash: 235 grey, 150 -> 0 alpha down a fill 1.29 times the figure's height
        s.gradient(
            rest.scaled(fs, fs),
            &[(0.0, [235, 235, 235, 150]), (1.0, [235, 235, 235, (150.0 * (1.0 - 1.0 / 1.29167)) as u8])],
            -90.0,
            v[lt::I_FLASH] * alpha,
        );
        let hs = v[lt::I_HIGHLIGHT_SCALE];
        // imgCornerHighlight: focus_state_white.png covering the tile from its corner (see Surface::image_cover)
        s.image_cover(
            "focus_state_white.png",
            rest.scaled(hs, hs),
            rgb(255, 255, 255),
            v[lt::I_HIGHLIGHT] * alpha,
        );
    }

    fn panel(&self, s: &Surface, th: &Theme, rest: R, lines: &[String; 2], v: [f32; 7], alpha: f32) {
        let k = 1.0 + (v[lt::I_SCALE] - 1.0) * PANEL_POP;
        let box_ = rest.scaled(k, k);
        s.nine(
            "hubslotshadow.png",
            rest.grown(SHADOW_EDGE).scaled(k, k),
            SHADOW_EDGE,
            SHADOW_EDGE,
            SHADOW_EDGE,
            SHADOW_EDGE,
            false,
            rgb(0, 0, 0),
            v[lt::I_SHADOW] * alpha,
        );
        let lit = (v[lt::I_HIGHLIGHT] / 0.44).clamp(0.0, 1.0);
        if th.glass {
            self.fill(s, th, box_, th.panel, lit, alpha);
        } else {
            s.fill(box_, th.panel, alpha);
        }
        // the canvas darkens the panel's lower part under its caption: black from 0 at 62 % to 62 % at the bottom
        s.gradient(box_, &[(0.0, [0, 0, 0, 0]), (0.62, [0, 0, 0, 0]), (1.0, [0, 0, 0, 158])], -90.0, alpha);
        let (inset, rise, pitch) = PANEL_CAPTION;
        let ink = th.ink;
        for (i, line) in lines.iter().enumerate() {
            s.text(
                line,
                r(
                    box_.x + inset * k,
                    box_.y + box_.h - (rise - i as f32 * pitch) * k,
                    box_.w - 2.0 * inset * k,
                    24.0 * k,
                ),
                LABEL_PT * k,
                Face::Regular,
                ink,
                [15, 15, 15, 127],
                Al::Start,
                Al::Center,
                alpha,
            );
        }
        if th.glass {
            s.image_cover("focus_state_white.png", box_, rgb(255, 255, 255), v[lt::I_HIGHLIGHT] * alpha);
        } else if lit > 0.0 {
            s.gradient(
                box_,
                &[(0.0, [255, 255, 255, 42]), (0.55, [255, 255, 255, 10]), (1.0, [255, 255, 255, 5])],
                -45.0,
                alpha * lit,
            );
        }
    }

    /// The social page's profile: the player's gamertag and the avatar's stand-in on its shadow.
    fn me(&self, s: &Surface, th: &Theme, gamertag: &str, dx: f32, column_x: f32, alpha: f32) {
        let (ox, oy) = (dx + column_x + ME_NUDGE.0, TILE_TOP + ME_NUDGE.1);
        let (sx, sy, rx, ry) = ME_SHADOW;
        s.radial(r(ox + sx - rx, oy + sy - ry, 2.0 * rx, 2.0 * ry), ME_SHADOW_STOPS, alpha);
        let side = ME_AVATAR_SIDE;
        s.image(
            "AvatarSilhouette.png",
            r(
                ox + ME_AVATAR_CENTRE.0 - side * ME_AVATAR_ASPECT / 2.0,
                oy + ME_AVATAR_CENTRE.1 - side / 2.0,
                side * ME_AVATAR_ASPECT,
                side,
            ),
            rgb(255, 255, 255),
            alpha,
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    fn hub() -> Hub {
        Hub::new(pages())
    }

    #[test]
    fn three_tiles_fill_the_block_to_its_bottom() {
        let p = &pages()[0];
        let rs = p.rects();
        assert_eq!(rs.len(), 3);
        assert!((rs[2].y + rs[2].h - 578.0).abs() < 0.01);
        assert!((rs[0].h - 130.666).abs() < 0.01);
    }

    #[test]
    fn right_from_a_column_goes_to_its_panel_then_the_next_page() {
        let h = hub();
        assert_eq!(h.neighbour(Item::Tile(0, 1), Dir::Right), Some(Item::Panel(0)));
        assert_eq!(h.neighbour(Item::Panel(0), Dir::Right), Some(Item::Tile(1, 0)));
        // social has no panel: right off its column is the games page, keeping the row
        assert_eq!(h.neighbour(Item::Tile(1, 2), Dir::Right), Some(Item::Tile(2, 2)));
        // left into a page with a panel lands on the panel
        assert_eq!(h.neighbour(Item::Tile(1, 0), Dir::Left), Some(Item::Panel(0)));
        // into the grid from the left: its first column at the same row (clamped)
        assert_eq!(h.neighbour(Item::Panel(2), Dir::Right), Some(Item::Tile(3, 0)));
        assert_eq!(h.neighbour(Item::Tile(3, 4), Dir::Left), Some(Item::Panel(2)));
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
        assert_eq!(h.sounds.last().map(String::as_str), Some("cue/btn_InactiveFocus"));
        h.press();
        for _ in 0..30 {
            h.tick(1.0 / 60.0);
        }
        assert_eq!(h.activated, None);
    }

    #[test]
    fn the_backdrop_is_expanded_from_video_levels() {
        assert_eq!(full_range(16), 0);
        assert_eq!(full_range(235), 255);
        assert_eq!(Theme::xbox360().backdrop[0].1, rgb(66, 66, 69));
    }
}

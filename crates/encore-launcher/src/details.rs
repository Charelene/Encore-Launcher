//! Game Details (X on Home, or a game in My Games), drawn as Encore's canvas board "GameDetails": the game's cover box and state on the
//! left, and its pages switched with LB / RB: overview (Play Game, Play Offline and the server's links as live tiles; the server, the
//! versions, when it was last played), achievements, mods (Forza Horizon 2's Mods page, board "A1-3. Mods": modpage.rs draws the whole
//! screen and has its own two halves, which LB and RB walk through on the way), options (the game's settings in groups), saves (the
//! profiles in the Azimuth folder), setup (each part with what is installed and what is needed, and Repair). Positions, sizes and colours
//! are the board's; the tiles are skin.xur's btn_LiveTile and the rows btn_1line_icon_1text's frames and sounds (timeline.rs) in the
//! board's colours; tiles move as the hub's, rows as a settings list's.
//!
//! What takes the network or the disk runs on a thread and reports back through `Msg`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use encore_core::i18n::{FluentValue, Strings};
use encore_core::settings::Settings;

use crate::art::{Al, Face, R, Rgba, Surface, colour, r, rgb};
use crate::chrome::{self, INK, SHADOW, WASH, WASH_FOCUS, WHITE};
use crate::livetile;
pub use crate::modpage::Said;
use crate::modpage::{Mods, Source};
use crate::pad::PadEvent;
use crate::theme::Theme;
use crate::timeline::{FOCUS_K, Focus, LIST_FOCUS_K, list_row as lr, live_tile as lt};

/// Where the Mods page reads its registry: fh2mods.com; in the tests a registry of their own, never the network.
fn mods_source() -> std::sync::Arc<dyn Source> {
    #[cfg(not(test))]
    return std::sync::Arc::new(crate::modpage::Live);
    #[cfg(test)]
    return std::sync::Arc::new(crate::modpage::tests::Fixture::default());
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Game {
    Fh2,
    Fh3,
}

impl Game {
    pub fn id(self) -> &'static str {
        match self {
            Game::Fh2 => "fh2",
            Game::Fh3 => "fh3",
        }
    }
    pub fn from_id(s: &str) -> Game {
        if s == "fh3" { Game::Fh3 } else { Game::Fh2 }
    }
    pub fn name(self) -> &'static str {
        match self {
            Game::Fh2 => encore_fh2::NAME,
            Game::Fh3 => encore_fh3::NAME,
        }
    }
    /// The game as Azimuth knows it (its [title-<id>] in azimuth.ini).
    pub fn title(self) -> &'static encore_core::azimuth::Title {
        match self {
            Game::Fh2 => &encore_fh2::TITLE,
            Game::Fh3 => &encore_fh3::TITLE,
        }
    }
    fn title_dir(self) -> &'static str {
        match self {
            Game::Fh2 => encore_fh2::TITLE_DIR,
            Game::Fh3 => encore_fh3::TITLE_DIR,
        }
    }
    /// The multiplayer part's name on the overview ("FH2MP").
    fn mp(self) -> &'static str {
        match self {
            Game::Fh2 => "FH2MP",
            Game::Fh3 => "FH3MP",
        }
    }
    /// The part in `status_lines` that is the multiplayer shim.
    pub(crate) fn shim_part(self) -> &'static str {
        match self {
            Game::Fh2 => "FH2MP shim",
            Game::Fh3 => "FH3MP shim",
        }
    }
}

/// Whether this Encore runs Forza Horizon 2: on in every run since the cutover (the user, 2026-11-19, "Turn on and pack"); before it,
/// developer runs only ("forget about FH2 for now, Encore is testing grounds with FH3", 2026-11-17). The one switch that hides Forza
/// Horizon 2 again.
pub static FH2_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn fh2_on() -> bool {
    FH2_ON.load(std::sync::atomic::Ordering::Relaxed)
}

impl Game {
    /// The game a saved `selected_game` stands for: Forza Horizon 3 whenever this Encore does not run Forza Horizon 2.
    pub fn chosen(id: &str) -> Game {
        Game::pick(id, fh2_on())
    }

    fn pick(id: &str, fh2: bool) -> Game {
        if fh2 { Game::from_id(id) } else { Game::Fh3 }
    }
}

/// The game's Azimuth folder (FH3 may have its own).
pub fn folder(g: Game, settings: &Settings, dev: bool) -> PathBuf {
    match g {
        Game::Fh2 => PathBuf::from(&settings.azimuth_dir),
        Game::Fh3 => encore_fh3::play::Fh3::new(
            settings.clone(),
            dev,
            encore_core::paths::config_dir(dev),
            encore_core::paths::cache_dir(dev),
        )
        .folder(),
    }
}

/// When a game Encore started last ended (epoch seconds, `games.<id>.last_played`); for Forza Horizon 2 the FH2MP launcher's record
/// counts too (its memory watch's `last_game_memory.ended`). None when never.
pub fn last_played(settings: &Settings, g: Game) -> Option<f64> {
    // the memory record is the last game's of either: Encore marks whose it is, the FH2MP launcher's has no mark
    let m = &settings.last_game_memory;
    let legacy = match g {
        Game::Fh2 if m["game"].as_str().is_none_or(|w| w == "fh2") => m["ended"].as_f64().unwrap_or(0.0),
        _ => 0.0,
    };
    Some(settings.last_played(g.id()).max(legacy)).filter(|t| *t > 0.0)
}

pub fn load_settings(dev: bool) -> Settings {
    Settings::load(&encore_core::paths::config_dir(dev), Some(&encore_core::keystore::config_dir(dev)), dev)
}

/// (part, installed, needed, fine: Some(true/false), or None when there is nothing to judge)
/// The Lobbies row's picture: the hub's Lobbies tile's (hub.rs).
const LOBBIES_ICON: &str = "ico_64x_xboxlive.png";

pub type Line = (String, String, String, Option<bool>);

/// What reading a game's setup found: the setup, and whether its server answered and how many play on it.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub lines: Vec<Line>,
    pub reachable: bool,
    pub players: Option<i64>,
}

impl Report {
    /// Every part that can be judged is fine.
    pub fn ready(&self) -> bool {
        self.lines.iter().all(|l| l.3 != Some(false))
    }
    fn have(&self, part: &str) -> Option<&str> {
        self.lines.iter().find(|l| l.0 == part).map(|l| l.1.as_str())
    }
}

pub enum Msg {
    Status(Game, Report),
    Progress(Game, u64, u64),
    Installed(Game, Result<Vec<String>, String>),
}

fn status_of(g: Game, dev: bool) -> Result<Report, String> {
    Ok(match g {
        Game::Fh2 => {
            let mut f = crate::cli::fh2(dev, &[])?;
            let reachable = f
                .refresh_server()
                .inspect_err(|e| tracing::warn!(target: "details", game = "fh2", error = %e, "details.server_unreachable"))
                .is_ok();
            if let Err(e) = f.check_updates() {
                tracing::warn!(target: "details", game = "fh2", error = %e, "details.release_unreadable");
            }
            Report {
                lines: f.status_lines(),
                reachable,
                players: f.server["online"].as_i64(),
            }
        }
        Game::Fh3 => {
            let mut f = crate::cli::fh3(dev, &[])?;
            let reachable = f
                .refresh_status()
                .inspect_err(|e| tracing::warn!(target: "details", game = "fh3", error = %e, "details.server_unreachable"))
                .is_ok();
            if let Err(e) = f.check_updates() {
                tracing::warn!(target: "details", game = "fh3", error = %e, "details.release_unreadable");
            }
            Report {
                lines: f.status_lines(),
                reachable,
                players: f.status["online"].as_i64(),
            }
        }
    })
}

/// Reads the setup on a thread.
pub fn load(g: Game, dev: bool, tx: Sender<Msg>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let report = status_of(g, dev).unwrap_or_else(|e| Report {
            lines: vec![("Encore Launcher".into(), e, "-".into(), Some(false))],
            reachable: false,
            players: None,
        });
        let _ = tx.send(Msg::Status(g, report));
        wake();
    });
}

/// Installs or updates the game's FH2MP / FH3MP part on a thread, then reads the setup again.
pub fn install(g: Game, dev: bool, tx: Sender<Msg>, wake: impl Fn() + Send + Sync + Clone + 'static) {
    std::thread::spawn(move || {
        let w = wake.clone();
        let ptx = tx.clone();
        let mut progress = move |done: u64, total: u64| {
            let _ = ptx.send(Msg::Progress(g, done, total));
            w();
        };
        let r = (|| -> Result<Vec<String>, String> {
            match g {
                Game::Fh2 => crate::cli::fh2(dev, &[])?.install_shim(&mut progress, &|| false),
                Game::Fh3 => crate::cli::fh3(dev, &[])?.install_pack(&mut progress, &|| false),
            }
        })();
        if let Err(e) = &r {
            tracing::warn!(target: "details", game = g.id(), error = %e, "details.install_failed");
        }
        let _ = tx.send(Msg::Installed(g, r));
        wake();
        if let Ok(report) = status_of(g, dev) {
            let _ = tx.send(Msg::Status(g, report));
            wake();
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Overview,
    /// The game's achievements as the in-game Guide shows them (guide/src/achievements.cpp `draw_achievements`).
    Achievements,
    /// The game's mods (modpage.rs): the add-ons FH2MP pins, the ones a player turns on, and the mod registry.
    Mods,
    /// The game's own settings, in groups that open as lists (Azimuth, Online).
    Options,
    Saves,
    Setup,
}

impl Page {
    fn word(self) -> &'static str {
        match self {
            Page::Overview => "details-overview",
            Page::Achievements => "details-achievements",
            Page::Mods => "details-mods",
            Page::Options => "details-options",
            Page::Saves => "details-saves",
            Page::Setup => "details-setup",
        }
    }
    /// `--screen details:<page>` (the Mods page's own state after it: `mods:browse:3`).
    pub fn named(s: &str) -> Page {
        match s.split(':').next().unwrap_or("") {
            "achievements" => Page::Achievements,
            "mods" => Page::Mods,
            "options" => Page::Options,
            "saves" => Page::Saves,
            "setup" => Page::Setup,
            _ => Page::Overview,
        }
    }
}

/// What a tile asks the dash to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Play,
    Offline,
    /// Play with Azimuth's own window first (its settings).
    AzimuthWindow,
    Repair,
    /// One of the server's links (Website, Patreon), by its place in `Details::links`.
    Link(usize),
    /// The setup as text onto the clipboard (Setup's Y): the FH2MP launcher's Check my setup > Copy.
    CopySetup,
    /// The save the focus is on, copied into the account's profile.
    ImportSave,
    /// The account's profile copied to plain Azimuth's (for playing offline).
    ExportSave,
    /// The folder the copies keep their backups in.
    Backups,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Target {
    Tile(usize),
    Opt(usize),
    /// The Mods page, which keeps its own focus (modpage.rs).
    Mods,
    Save(usize),
    SaveTile(usize),
    Repair,
    /// An achievement of the grid.
    Ach(usize),
    /// Forza Horizon 2's Copy a Save row, under the saves.
    CopySave,
}

impl Target {
    fn is_tile(self) -> bool {
        matches!(self, Target::Tile(_) | Target::SaveTile(_) | Target::Repair)
    }
    /// The pointer's id of this item (page names are 1000 + page).
    fn id(self) -> usize {
        match self {
            Target::Tile(i) => i,
            Target::Opt(i) => 100 + i,
            Target::Save(i) => 200 + i,
            Target::SaveTile(i) => 300 + i,
            Target::Repair => 400,
            Target::Mods => 500,
            Target::Ach(i) => 600 + i,
            Target::CopySave => 700,
        }
    }
    fn from_id(id: usize) -> Option<Target> {
        Some(match id {
            0..100 => Target::Tile(id),
            100..200 => Target::Opt(id - 100),
            200..300 => Target::Save(id - 200),
            300..400 => Target::SaveTile(id - 300),
            400 => Target::Repair,
            500 => Target::Mods,
            600..700 => Target::Ach(id - 600),
            700 => Target::CopySave,
            _ => return None,
        })
    }
}

struct Tile {
    act: Option<Act>,
    label: String,
    icon: &'static str,
    enabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OptKey {
    /// A group of the game's settings that opens as a list (screens.rs `game-azimuth:<game>`, `game-online:<game>`).
    Group(&'static str),
}

struct Opt {
    key: OptKey,
    label: String,
}

struct Save {
    name: String,
    sub: String,
    mine: bool,
    path: PathBuf,
}

/// A save Copy a Save's lists offer: where it is, its name and picture, and what the right panel says of it (when it last saved, and
/// where it is).
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub path: PathBuf,
    pub name: String,
    pub icon: &'static str,
    pub value: String,
    pub note: String,
    /// It can be chosen: a save to copy holds one (copy_profile refuses an empty profile); a profile to copy onto is not that save.
    pub enabled: bool,
}

/// `--screen details:saves:copy|from|to|ask...`: Copy a Save's row, its lists or its box.
pub fn copy_screen(id: &str) -> bool {
    let mut p = id.split(':');
    p.next() == Some("saves") && matches!(p.next(), Some("copy" | "from" | "to" | "ask"))
}

// --- the board's layout (GameDetails.dc.html) ------------------------------------------------------------------------------------------

const COVER: R = r(155.0, 178.0, 219.0, 300.0);
/// The caption under the cover: 10 below it, 16 px lines of 22.
const CAPTION_Y: f32 = 478.0 + 10.0;
const CAPTION_LINE: f32 = 22.0;
const CAPTION_PT: f32 = 12.0;
/// Overview tiles: left 410, from 178 every 101, 300 x 97, the icon 40 square 14 from the top right corner.
const TILE: (f32, f32, f32, f32, f32) = (410.0, 178.0, 300.0, 97.0, 101.0);
const TILE_ICON: livetile::Place = (300.0 - 14.0 - 40.0, 14.0, 40.0);
/// Facts: left 746, from 178, 384 wide, rows of 48 every 52, padding 12, a 28-wide icon column with 24 icons, 10 apart.
const FACT: (f32, f32, f32, f32, f32) = (746.0, 178.0, 384.0, 48.0, 52.0);
/// Options: left 410, from 178, 720 wide, rows of 52 every 56, padding 14, 12 apart; the box 26 square with a 2 border.
const OPT: (f32, f32, f32, f32, f32) = (410.0, 178.0, 720.0, 52.0, 56.0);
/// Saves: left 410, from 178, 440 wide, rows of 84 every 88, padding 14, the picture 56 square, 14 apart.
const SAVE: (f32, f32, f32, f32, f32) = (410.0, 178.0, 440.0, 84.0, 88.0);
/// Save tiles: left 882, from 178 every 101, 248 x 97, the icon 36 square 14 from the top right corner.
const SAVE_TILE: (f32, f32, f32, f32, f32) = (882.0, 178.0, 248.0, 97.0, 101.0);
const SAVE_TILE_ICON: livetile::Place = (248.0 - 14.0 - 36.0, 14.0, 36.0);
/// Setup: the table at left 410, 560 wide; the header row from 178 (15 px, 2 under it), then rows of 38 every 42 (border-spacing 4).
const TABLE: (f32, f32, f32) = (410.0, 178.0, 560.0);
const TABLE_HEAD_H: f32 = 22.0;
const TABLE_ROW_H: f32 = 38.0;
const TABLE_STATE_W: f32 = 40.0;
const REPAIR: R = r(1000.0, 178.0, 174.5, 197.0);
const REPAIR_ICON: livetile::Place = (63.0, 58.0, 48.0);
/// Achievements (the Guide's `draw_achievements` in the board's 720-wide column): the game, its count and Gamerscore in a strip 44 high;
/// the grid of 64 tiles 8 apart, three rows on screen (the Guide's 11 across do not fit 720: 10 do), 12 under the strip; the focused
/// achievement under the grid, its tile 96 square. The Guide's panel colours become the board's washes, its accent the theme's focus.
const ACH: (f32, f32, f32) = (410.0, 178.0, 720.0);
const ACH_HEAD_H: f32 = 44.0;
const ACH_COLS: usize = 10;
const ACH_ROWS: usize = 3;
const ACH_TILE: f32 = 64.0;
/// The Guide's 8 apart, widened so the ten columns fill the strip edge to edge (8.9): the grid lines up with the strip and the box under it.
const ACH_GAP: f32 = (720.0 - 10.0 * 64.0) / 9.0;
const ACH_GRID_Y: f32 = 178.0 + 44.0 + 12.0;
const ACH_DETAIL: R = r(410.0, ACH_GRID_Y + 3.0 * 64.0 + 2.0 * 8.0 + 32.0, 720.0, 124.0);
const I_LOCK: u32 = 0xe897;

fn ach_rect(i: usize, top: usize) -> R {
    let gx = ACH.0 + (ACH.2 - (ACH_COLS as f32 * ACH_TILE + (ACH_COLS - 1) as f32 * ACH_GAP)) / 2.0;
    let (c, row) = (i % ACH_COLS, (i / ACH_COLS) as f32 - top as f32);
    r(
        gx + c as f32 * (ACH_TILE + ACH_GAP),
        ACH_GRID_Y + row * (ACH_TILE + ACH_GAP),
        ACH_TILE,
        ACH_TILE,
    )
}

/// The Gamerscore mark (achievements.cpp `g_mark`): a ring a tenth of its width thick with a bold G, `d` across, centred on (cx, cy).
pub(crate) fn g_mark(s: &Surface, cx: f32, cy: f32, d: f32, ink: Rgba, alpha: f32) {
    let c = colour(ink, alpha);
    crate::guideui::circle(s, eframe::egui::Pos2::new(cx, cy), d * 0.45, c, d * 0.1);
    // the G's drawn shape in the ring's middle (its line box sat it off-centre: the user, 2026-11-27)
    s.text_mid("G", cx, cy, d * 0.62 * 0.75, Face::Bold, ink, Al::Center, alpha);
}

/// A Gamerscore (`g_score`): the number ending at `right`, the mark before it, both centred on `cy`. -> where the mark starts.
#[allow(clippy::too_many_arguments)]
fn g_score(s: &Surface, right: f32, cy: f32, pt: f32, points: u32, ink: Rgba, alpha: f32) -> f32 {
    let num = points.to_string();
    let w = s.measure(&num, pt, Face::Regular);
    s.text(
        &num,
        r(right - w, cy - pt, w, 2.0 * pt),
        pt,
        Face::Regular,
        ink,
        [0; 4],
        Al::End,
        Al::Center,
        alpha,
    );
    let d = pt * 4.0 / 3.0;
    g_mark(s, right - w - 7.0 - d / 2.0, cy, d, ink, alpha);
    right - w - 7.0 - d
}

/// The board's warning colour for a part that needs repair.
const AMBER: Rgba = rgb(0xff, 0xd2, 0x3f);
const SUB_INK: Rgba = rgb(0xf0, 0xf0, 0xf0);

/// The glyphs (white on alpha, tinted). The board's `check_circle`, `check` and `error` are coloured pictures in the pack
/// (ico_32x_check, ico_32x_warning), so the white tick and the gears stand in for them.
const ICON_OK: &str = "ico_64x_ok.png";
const ICON_REPAIR: &str = "ico_64x_Manage.png";

fn tile_rect(i: usize) -> R {
    r(TILE.0, TILE.1 + i as f32 * TILE.4, TILE.2, TILE.3)
}
fn opt_rect(i: usize) -> R {
    r(OPT.0, OPT.1 + i as f32 * OPT.4, OPT.2, OPT.3)
}
fn save_rect(i: usize) -> R {
    r(SAVE.0, SAVE.1 + i as f32 * SAVE.4, SAVE.2, SAVE.3)
}
fn save_tile_rect(i: usize) -> R {
    r(SAVE_TILE.0, SAVE_TILE.1 + i as f32 * SAVE_TILE.4, SAVE_TILE.2, SAVE_TILE.3)
}
/// Copy a Save: an options row (52 high, its label and the chevron of a row that opens a list) in the saves' column, in the place of the
/// next save (`shown`: the saves on the page, or the one line saying there are none).
fn copy_rect(shown: usize) -> R {
    r(SAVE.0, SAVE.1 + shown.max(1) as f32 * SAVE.4, SAVE.2, OPT.3)
}

/// The whole setup as the FH2MP launcher copies it for a support request (dialogs.py `_status_text`): one line a part, marked `ok `,
/// `!! ` or nothing, its name padded to the longest, what is installed, and what is needed where that differs and there is a verdict.
pub fn setup_text(lines: &[Line]) -> String {
    let width = lines.iter().map(|l| l.0.chars().count()).max().unwrap_or(0);
    lines
        .iter()
        .map(|(name, have, need, ok)| {
            let mark = match ok {
                Some(true) => "ok ",
                Some(false) => "!! ",
                None => "   ",
            };
            let pad = " ".repeat(width - name.chars().count());
            let needs = if need != "-" && need != have && ok.is_some() {
                format!("   (needs {need})")
            } else {
                String::new()
            };
            format!("{mark}{name}{pad}  {have}{needs}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The setup table's rows: the parts with a version or a verdict (not the notes about the session, the car database, the connection).
pub fn setup_rows(lines: &[Line]) -> Vec<&Line> {
    lines
        .iter()
        .filter(|l| l.3.is_some() || l.2.starts_with(|c: char| c.is_ascii_digit()))
        .collect()
}

pub struct Details {
    pub game: Game,
    pages: Vec<Page>,
    names: Vec<String>,
    page: usize,
    gamertag: String,
    gamerpic: u32,
    tiles: Vec<Tile>,
    tile_f: usize,
    opts: Vec<Opt>,
    opt_f: usize,
    /// Forza Horizon 2's Mods page.
    mods: Option<Box<Mods>>,
    /// A page the Mods page asked for (the dash opens it), and what it tells the player (the dash raises it).
    pub open_link: Option<String>,
    pub said: Vec<Said>,
    /// The server's links the overview's tiles open (Website, and Patreon when it names one).
    links: Vec<String>,
    /// The game's Azimuth folder and the account, for the save manager.
    folder: PathBuf,
    xuid: u64,
    /// A settings list an options row asked for (screens.rs builds it; the dash opens it over this screen).
    pub open_form: Option<String>,
    saves: Vec<Save>,
    save_f: usize,
    save_tiles: Vec<Tile>,
    save_side: Option<usize>,
    no_saves: String,
    /// Forza Horizon 2's Copy a Save row under the saves (the save manager's More options: any profile or backup onto any profile), whether
    /// it has the list's focus, and whether there is anything to copy.
    copy_row: Option<String>,
    copy_f: bool,
    copy_any: bool,
    repair_label: String,
    heads: [String; 3],
    /// The items' focus weights and the press in flight (timeline::Focus): tiles morph and press as the hub's do, rows are drawn as a
    /// list's (the highest weight focused).
    weights: Focus<Target>,
    report: Option<Report>,
    /// (icon, name, value)
    facts: Vec<(&'static str, String, String)>,
    /// Ready / Needs repair, once the setup is read.
    state: Option<(&'static str, String)>,
    /// What Play is doing (set by the dash), over the state.
    pub busy: Option<String>,
    /// What Repair is doing or did, over the state.
    pub install: Option<String>,
    pub repairing: bool,
    pub activated: Option<Act>,
    pub sounds: Vec<String>,
    tabs: RefCell<Vec<R>>,
    /// The Achievements mod's unlocks (None: no file yet), the focused achievement, the grid's first row on screen, and the strip's
    /// count line ("12 of 88 Achievements", or that the mod is off).
    ach: Option<encore_fh2::achievements::Unlocks>,
    ach_f: usize,
    ach_top: usize,
    ach_count: String,
    ach_off: String,
    ach_on: bool,
    /// The setup table's values as its rows say them; the players online, at the foot of the overview's card.
    setup_values: Vec<String>,
    pane: String,
}

impl Details {
    pub fn new(game: Game, strings: &Strings, dev: bool, gamertag: &str, gamerpic: u32, start: Page) -> Details {
        let settings = load_settings(dev);
        let mut pages = vec![Page::Overview];
        if game == Game::Fh2 {
            pages.extend([Page::Achievements, Page::Mods]);
        }
        pages.extend([Page::Options, Page::Saves, Page::Setup]);
        let names = pages.iter().map(|p| strings.tr(p.word())).collect();
        let page = pages.iter().position(|p| *p == start).unwrap_or(0);
        let tile = |act: Act, label: &str, icon: &'static str| Tile {
            act: Some(act),
            label: strings.tr(label),
            icon,
            enabled: true,
        };
        // the board's icons: play_circle_outline = ico_64x_controller, tune = ico_64x_SettingsPreferences, extension =
        // ico_64x_gameAddOn; its wifi_off is the coloured ico_32x_OfflineCapability, so the 360's "play without signing in" stands in
        let mut tiles = vec![tile(Act::Play, "tile-play-game", "ico_64x_controller.png")];
        if game == Game::Fh2 {
            tiles.push(tile(Act::Offline, "tile-play-offline", "ico_64x_SkipSignIn.png"));
        }
        // the server's links (the FH2MP launcher's header: Website, and Patreon when the server names one)
        let links: Vec<(String, String)> = crate::notices::links();
        for (i, (name, _)) in links.iter().enumerate() {
            let icon = if name == "Patreon" { "ico_64x_Gift.png" } else { "ico_64x_internet.png" };
            tiles.push(Tile {
                act: Some(Act::Link(i)),
                label: name.clone(),
                icon,
                enabled: true,
            });
        }
        let links = links.into_iter().map(|(_, url)| url).collect();
        let opt = |key: OptKey, label: String| Opt { key, label };
        // the Mods page: the add-ons FH2MP pins and the registry's mods (it reads the registry once it is first shown)
        let mods = (game == Game::Fh2).then(|| {
            let paths = crate::modpage::Paths {
                folder: folder(game, &settings, dev),
                config: encore_core::paths::config_dir(dev),
                cache: encore_core::paths::cache_dir(dev),
            };
            Box::new(Mods::new(paths, dev, strings, mods_source()))
        });
        // the game's settings, in groups that open as lists
        let mut opts = vec![
            opt(OptKey::Group("azimuth"), "Azimuth".into()),
            opt(OptKey::Group("online"), strings.tr("row-online")),
        ];
        if game == Game::Fh2 {
            // Extra Options' own settings, once it has written its file (Play installs it)
            if encore_fh2::extra::read_ini(&folder(game, &settings, dev)).is_some() {
                let name = encore_fh2::pins::EXTRA_OPTIONS.name.to_string();
                opts.push(opt(OptKey::Group("extra"), name));
            }
        }
        let saves = read_saves(&folder(game, &settings, dev), game.title_dir(), settings.xuid, gamertag, strings);
        // the board's file_download = ico_32x_Download, file_upload = ico_64x_share, history = ico_64x_clock (the old launcher's save
        // manager: import a save into the account's profile, export it to plain Azimuth's, the backups)
        let save_tiles = vec![
            tile(Act::ImportSave, "tile-import-save", "ico_32x_Download.png"),
            tile(Act::ExportSave, "tile-export-save", "ico_64x_share.png"),
            tile(Act::Backups, "tile-backups", "ico_64x_clock.png"),
        ];
        let last = last_played(&settings, game)
            .map(|t| chrome::day(std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(t)))
            .unwrap_or_else(|| strings.tr("never-played"));
        let mut d = Details {
            game,
            pages,
            names,
            page,
            gamertag: gamertag.to_string(),
            gamerpic,
            tiles,
            tile_f: 0,
            opts,
            opt_f: 0,
            mods,
            open_link: None,
            said: Vec::new(),
            links,
            open_form: None,
            folder: folder(game, &settings, dev),
            xuid: settings.xuid,
            saves,
            save_f: 0,
            save_tiles,
            save_side: None,
            no_saves: strings.tr("saves-none"),
            copy_row: (game == Game::Fh2).then(|| strings.tr("row-copy-save")),
            copy_f: false,
            copy_any: false,
            repair_label: strings.tr("tile-repair"),
            heads: [
                strings.tr("column-component"),
                strings.tr("column-installed"),
                strings.tr("column-needed"),
            ],
            weights: Focus::new(Target::Tile(0)),
            report: None,
            facts: vec![],
            state: None,
            busy: None,
            install: None,
            repairing: false,
            activated: None,
            sounds: vec![],
            tabs: RefCell::new(vec![]),
            ach: None,
            ach_f: 0,
            ach_top: 0,
            ach_count: String::new(),
            ach_off: strings.tr("ach-mod-off"),
            ach_on: serde_json::from_value::<encore_fh2::play::Fh2Settings>(settings.game("fh2")).is_ok_and(|f| f.achievements),
            setup_values: Vec::new(),
            pane: String::new(),
        };
        if game == Game::Fh2 {
            d.read_achievements(strings);
        }
        d.copy_any = d.copy_row.is_some() && !d.copy_sources(strings).is_empty();
        if d.saves.is_empty() {
            d.save_side = Some(0);
        }
        d.set_facts(strings, last);
        // a screen arrives settled on its focus (XB360_DASH SetScene)
        d.weights.snap(d.current());
        if d.pages[d.page] == Page::Mods
            && let Some(m) = &mut d.mods
        {
            m.enter(false);
        }
        d
    }

    /// `--screen details:<page>...`: the Mods page's half, focused row and tile (`mods:browse:3:act`; screenshots); on the Saves page Copy
    /// a Save focused (`saves:copy`, and under its lists `saves:from...`).
    pub fn screen(&mut self, id: &str) {
        if self.pages[self.page] == Page::Mods
            && let Some(m) = &mut self.mods
        {
            m.screen(id);
        }
        if self.pages[self.page] == Page::Saves && copy_screen(id) && self.copy_row.is_some() {
            self.copy_f = true;
            self.save_side = None;
            self.weights.snap(self.current());
        }
    }

    /// Copy a Save's first list: what can be copied (`copy_sources`).
    pub fn copy_sources(&self, strings: &Strings) -> Vec<Pick> {
        copy_sources(self.game, &self.folder, self.xuid, &self.gamertag, strings)
    }

    /// The game's Azimuth folder, the account and its gamertag as a test's own (a temporary folder), the saves read from it.
    #[cfg(test)]
    pub(crate) fn with_saves_of(&mut self, folder: &Path, xuid: u64, gamertag: &str, strings: &Strings) {
        self.folder = folder.to_path_buf();
        self.xuid = xuid;
        self.gamertag = gamertag.to_string();
        self.reload_saves(strings);
        self.save_f = 0;
        self.save_side = self.saves.is_empty().then_some(0);
        self.copy_f = false;
        self.weights.snap(self.current());
    }

    /// What the Mods page asked for and said, and its sounds, taken up into this screen's.
    fn take_mods(&mut self) {
        if let Some(m) = &mut self.mods {
            self.sounds.append(&mut m.sounds);
            self.said.append(&mut m.said);
            if let Some(u) = m.open_link.take() {
                self.open_link = Some(u);
            }
        }
    }

    /// The Mods page, while it is the page shown.
    fn mods_page(&mut self) -> Option<&mut Mods> {
        if self.pages[self.page] == Page::Mods {
            self.mods.as_deref_mut()
        } else {
            None
        }
    }

    /// What a save tile copies: (from, to, the save's name). Import: the save the focus last rested on into the account's profile (not
    /// the account's own); Export: the account's profile to plain Azimuth's. None when there is nothing to copy (no account, no such
    /// save).
    pub fn save_copy(&self, a: Act) -> Option<(PathBuf, PathBuf, String)> {
        use encore_core::saves;
        if self.xuid == 0 {
            return None;
        }
        let account = saves::account_save_path(&self.folder, self.game.title_dir(), self.xuid);
        match a {
            Act::ImportSave => {
                let s = self.saves.get(self.save_f).filter(|s| !s.mine)?;
                Some((s.path.clone(), account, s.name.clone()))
            }
            Act::ExportSave => {
                let plain = account.parent()?.join(saves::LEGACY_SAVE_DIR);
                account.is_dir().then(|| (account, plain, self.gamertag.clone()))
            }
            _ => None,
        }
    }

    /// Where the save copies keep their backups (saves::copy_profile: `fh2mp-save-backups` beside the account's profile).
    pub fn backups_dir(&self) -> PathBuf {
        let account = encore_core::saves::account_save_path(&self.folder, self.game.title_dir(), self.xuid.max(1));
        account.parent().map_or(account.clone(), |p| p.join("fh2mp-save-backups"))
    }

    /// The saves again, after a copy.
    pub fn reload_saves(&mut self, strings: &Strings) {
        self.saves = read_saves(&self.folder, self.game.title_dir(), self.xuid, &self.gamertag, strings);
        self.save_f = self.save_f.min(self.saves.len().saturating_sub(1));
        self.copy_any = self.copy_row.is_some() && !self.copy_sources(strings).is_empty();
    }

    /// The Achievements mod's file read again (the page shows it as it is now: the mod writes it while the game runs).
    pub fn read_achievements(&mut self, strings: &Strings) {
        self.ach = encore_fh2::achievements::read(&self.folder);
        let count = self.ach.as_ref().map_or(0, |u| u.count());
        let total = encore_fh2::achievements::defs().len();
        self.ach_count = strings.tr_args("ach-count", &[("count", FluentValue::from(count)), ("total", FluentValue::from(total))]);
    }

    /// The server's link a link tile opens (`Act::Link`).
    pub fn link(&self, i: usize) -> Option<&str> {
        self.links.get(i).map(String::as_str)
    }

    pub fn tag(&self) -> String {
        format!("details:{}", self.game.id())
    }

    fn set_facts(&mut self, strings: &Strings, last: String) {
        let server = match &self.report {
            None => String::new(),
            Some(r) if !r.reachable => strings.tr("server-unreachable"),
            Some(Report { players: Some(n), .. }) => strings.tr_args("server-online", &[("count", FluentValue::from(*n))]),
            Some(_) => strings.tr("server-online-plain"),
        };
        self.pane = match &self.report {
            Some(Report { players: Some(n), .. }) => strings.tr_args("players-online", &[("count", FluentValue::from(*n))]),
            _ => String::new(),
        };
        let have = |part: &str| self.report.as_ref().and_then(|r| r.have(part)).unwrap_or("").to_string();
        // the board's dns = ico_64x_network, memory = ico_32x_advanced, apps = ico_64x_Apps, schedule = ico_64x_clock; FH3's Lobbies row
        // (canvas A1-2) has the hub's Lobbies picture, its count read as the signed-in player (the dash's `details_lobbies`)
        let lobbies = self.facts.iter().find(|f| f.0 == LOBBIES_ICON).map(|f| f.2.clone()).unwrap_or_default();
        self.facts = vec![("ico_64x_network.png", strings.tr("fact-server"), server)];
        if self.game == Game::Fh3 {
            self.facts.push((LOBBIES_ICON, strings.tr("tile-lobbies"), lobbies));
        }
        self.facts.extend([
            ("ico_32x_advanced.png", self.game.mp().to_string(), have(self.game.shim_part())),
            ("ico_64x_Apps.png", "Azimuth".to_string(), have("Azimuth")),
            ("ico_64x_clock.png", strings.tr("fact-last-played"), last),
        ]);
    }

    /// FH3's Lobbies row: how many are open (empty while unknown).
    pub fn set_lobbies(&mut self, words: String) {
        if let Some(f) = self.facts.iter_mut().find(|f| f.0 == LOBBIES_ICON) {
            f.2 = words;
        }
    }

    /// The setup was read.
    pub fn set_report(&mut self, report: Report, strings: &Strings) {
        self.state = Some(if report.ready() {
            (ICON_OK, strings.tr("game-ready"))
        } else {
            (ICON_REPAIR, strings.tr("state-needs-repair"))
        });
        let last = self.facts.last().map(|f| f.2.clone()).unwrap_or_default();
        // the Encore theme's setup rows: what is installed, and what is needed beside it where that part is not right
        self.setup_values = setup_rows(&report.lines)
            .into_iter()
            .map(|l| {
                let version = l.2.starts_with(|c: char| c.is_ascii_digit());
                if l.3 == Some(false) && version && l.2 != l.1 {
                    strings.tr_args(
                        "setup-needs",
                        &[
                            ("installed", FluentValue::from(l.1.as_str())),
                            ("needed", FluentValue::from(l.2.as_str())),
                        ],
                    )
                } else if l.3 == Some(false) && !l.2.is_empty() {
                    // what to do rather than a version: said after what is there
                    format!("{} ({})", l.1, l.2)
                } else {
                    l.1.clone()
                }
            })
            .collect();
        self.report = Some(report);
        self.set_facts(strings, last);
    }

    /// Repair runs (`on`) or ended: the tile is unavailable meanwhile (it is drawn dimmed from the next frame: XB360_DASH has no motion
    /// for an item becoming disabled).
    pub fn set_repairing(&mut self, on: bool) {
        self.repairing = on;
    }

    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        if self.pages[self.page] == Page::Mods
            && let Some(m) = &self.mods
        {
            return m.legend();
        }
        let mut v = vec![
            ("Legend_A.png", "button-select"),
            ("Legend_B.png", "button-back"),
            ("ico_32x_LB.png", ""),
            ("ico_32x_RB.png", "button-switch"),
        ];
        // the achievements are only looked at (the Guide's page has Back alone)
        if self.pages[self.page] == Page::Achievements {
            v.remove(0);
        }
        // Setup's Y copies it all, the notes the table leaves out among it
        if self.pages[self.page] == Page::Setup && self.report.is_some() {
            v.insert(2, ("Legend_Y.png", "row-copy"));
        }
        v
    }

    /// The setup as text for the clipboard, once it has been read.
    pub fn setup_copy(&self) -> Option<String> {
        self.report.as_ref().map(|r| setup_text(&r.lines))
    }

    fn enabled(&self, t: Target) -> bool {
        match t {
            Target::Tile(i) => self.tiles.get(i).is_some_and(|x| x.enabled),
            Target::SaveTile(i) => self.save_tiles.get(i).is_some_and(|x| x.enabled),
            Target::Repair => !self.repairing,
            Target::CopySave => self.copy_any,
            _ => true,
        }
    }

    fn current(&self) -> Target {
        match self.pages[self.page] {
            Page::Overview => Target::Tile(self.tile_f),
            Page::Achievements => Target::Ach(self.ach_f),
            Page::Mods => Target::Mods,
            Page::Options => Target::Opt(self.opt_f),
            Page::Saves => match self.save_side {
                Some(i) => Target::SaveTile(i),
                None if self.copy_f => Target::CopySave,
                None => Target::Save(self.save_f),
            },
            Page::Setup => Target::Repair,
        }
    }

    fn exists(&self, t: Target) -> bool {
        match t {
            Target::Tile(i) => i < self.tiles.len(),
            Target::Opt(i) => i < self.opts.len(),
            Target::Mods => self.mods.is_some(),
            Target::Save(i) => i < self.saves.len(),
            Target::SaveTile(i) => i < self.save_tiles.len(),
            Target::Repair => true,
            Target::Ach(i) => i < encore_fh2::achievements::defs().len(),
            Target::CopySave => self.copy_row.is_some(),
        }
    }

    fn on_page(&self, t: Target) -> bool {
        let p = self.pages[self.page];
        matches!(
            (p, t),
            (Page::Overview, Target::Tile(_))
                | (Page::Options, Target::Opt(_))
                | (Page::Mods, Target::Mods)
                | (Page::Saves, Target::Save(_) | Target::SaveTile(_) | Target::CopySave)
                | (Page::Setup, Target::Repair)
                | (Page::Achievements, Target::Ach(_))
        )
    }

    /// The sound of `t` taking the focus.
    fn focus_sound(&mut self, t: Target) {
        // a grid of pictures, as the gamer picture grid's btn_tileGrid: btn_Focus
        if let Target::Ach(_) = t {
            self.sounds.push("xam/btn_Focus".into());
            return;
        }
        let s = if t.is_tile() {
            lt::cue(if self.enabled(t) { lt::FOCUS } else { lt::FOCUS_DISABLE }).map(|c| format!("cue/{c}"))
        } else {
            lr::sound(if self.enabled(t) { lr::FOCUS } else { lr::FOCUS_DISABLE }).map(String::from)
        };
        self.sounds.extend(s);
    }

    /// Focus moves to `t`: the weights ease there in `tick`. Not while a press is playing.
    fn move_to(&mut self, t: Target) {
        let cur = self.current();
        if t == cur || self.weights.pressing().is_some() || !self.exists(t) || !self.on_page(t) {
            return;
        }
        match t {
            Target::Tile(i) => self.tile_f = i,
            Target::Opt(i) => self.opt_f = i,
            Target::Mods => {}
            Target::Save(i) => {
                self.save_f = i;
                self.save_side = None;
                self.copy_f = false;
            }
            Target::SaveTile(i) => self.save_side = Some(i),
            Target::CopySave => {
                self.copy_f = true;
                self.save_side = None;
            }
            Target::Repair => {}
            Target::Ach(i) => {
                self.ach_f = i;
                // the grid scrolls only as far as keeps the focused row on screen (handle_achievements)
                let row = i / ACH_COLS;
                self.ach_top = self.ach_top.clamp((row + 1).saturating_sub(ACH_ROWS), row);
            }
        }
        self.focus_sound(t);
    }

    /// LB / RB: the page before or after (no wrap), with the page sound. The new page arrives settled, as a screen does
    /// (XB360_DASH SetScene snaps the focus weights: a tile of the old page has nothing to shrink back into on the new one).
    fn switch_page(&mut self, to: usize) {
        if to == self.page || to >= self.pages.len() || self.weights.pressing().is_some() {
            return;
        }
        // the page sound alone, as XB360_DASH's LB / RB (Navigator.cpp:972-975)
        let from_right = to < self.page;
        self.sounds.push(crate::sfx::page(!from_right).into());
        self.page = to;
        self.weights.snap(self.current());
        // the Mods page's halves continue the pivot: arriving from the left on "installed", from the right on "browse"
        if let Some(m) = self.mods_page() {
            m.enter(from_right);
        }
    }

    pub fn pad(&mut self, e: PadEvent) {
        // the Mods page takes every key but Start (which starts nothing here, below); LB and RB past its halves are the pages beside it
        if e != PadEvent::Start
            && let Some(m) = self.mods_page()
        {
            let leave = m.pad(e);
            self.take_mods();
            if let Some(right) = leave {
                self.switch_page(if right { self.page + 1 } else { self.page.wrapping_sub(1) });
            }
            return;
        }
        let cur = self.current();
        let step = |i: usize, n: usize, down: bool, wrap: bool| -> usize {
            if n == 0 {
                return i;
            }
            match (down, wrap) {
                (true, true) => (i + 1) % n,
                (false, true) => (i + n - 1) % n,
                (true, false) => (i + 1).min(n - 1),
                (false, false) => i.saturating_sub(1),
            }
        };
        match e {
            PadEvent::Lb => self.switch_page(self.page.wrapping_sub(1)),
            PadEvent::Rb => self.switch_page(self.page + 1),
            PadEvent::A => self.press(),
            // a short Start starts no game, from no page (the user, 2026-12-01: "it shouldnt start a game at all"; gamepad.py had Start =
            // Play): the game starts from the Play tiles, and Start held opens the Guide (pad.rs)
            PadEvent::Start => {}
            PadEvent::Y if self.pages[self.page] == Page::Setup && self.report.is_some() => {
                self.sounds.push("cue/snd_buttonselect".into());
                self.activated = Some(Act::CopySetup);
            }
            // the grid as the Guide's handle_achievements moves it: no wrap; down from a row over the shorter last one lands on its end
            PadEvent::Up | PadEvent::Down | PadEvent::Left | PadEvent::Right if matches!(cur, Target::Ach(_)) => {
                let (f, n) = (self.ach_f, encore_fh2::achievements::defs().len());
                let to = match e {
                    PadEvent::Left if f % ACH_COLS > 0 => f - 1,
                    PadEvent::Right if f % ACH_COLS < ACH_COLS - 1 && f + 1 < n => f + 1,
                    PadEvent::Up if f >= ACH_COLS => f - ACH_COLS,
                    PadEvent::Down if f + ACH_COLS < n => f + ACH_COLS,
                    PadEvent::Down if f / ACH_COLS < (n - 1) / ACH_COLS => n - 1,
                    _ => f,
                };
                self.move_to(Target::Ach(to));
            }
            PadEvent::Up | PadEvent::Down => {
                let down = e == PadEvent::Down;
                let to = match cur {
                    Target::Tile(i) => Target::Tile(step(i, self.tiles.len(), down, false)),
                    // lists wrap (List_1line_icon_1text Wrap); tile columns do not
                    Target::Opt(i) => Target::Opt(step(i, self.opts.len(), down, true)),
                    Target::Mods => Target::Mods,
                    // the saves and Copy a Save under them are one list
                    Target::Save(_) | Target::CopySave => {
                        let n = self.saves.len();
                        let at = if cur == Target::CopySave { n } else { self.save_f };
                        match step(at, n + usize::from(self.copy_row.is_some()), down, true) {
                            i if i < n => Target::Save(i),
                            _ => Target::CopySave,
                        }
                    }
                    Target::SaveTile(i) => Target::SaveTile(step(i, self.save_tiles.len(), down, false)),
                    Target::Repair => Target::Repair,
                    Target::Ach(i) => Target::Ach(i),
                };
                self.move_to(to);
            }
            PadEvent::Right => {
                let at = match cur {
                    Target::Save(i) => i,
                    Target::CopySave => self.saves.len(),
                    _ => return,
                };
                self.move_to(Target::SaveTile(at.min(self.save_tiles.len() - 1)));
            }
            PadEvent::Left => {
                if let Target::SaveTile(_) = cur {
                    if self.copy_f || (self.saves.is_empty() && self.copy_row.is_some()) {
                        self.move_to(Target::CopySave);
                    } else if !self.saves.is_empty() {
                        self.move_to(Target::Save(self.save_f));
                    }
                }
            }
            _ => {}
        }
    }

    /// A: its sound; an enabled tile presses as the hub's do and acts when the press has played, a row acts at once (XB360_DASH's
    /// lists declare no PRESS), a disabled tile only answers with its sound.
    pub fn press(&mut self) {
        if self.weights.pressing().is_some() {
            return;
        }
        let t = self.current();
        // an achievement is only looked at: A does nothing there, as on the Guide's page
        if !self.exists(t) || matches!(t, Target::Ach(_)) {
            return;
        }
        let enabled = self.enabled(t);
        if t.is_tile() {
            let seg = if enabled { lt::PRESS } else { lt::PRESS_DISABLE };
            if let Some(c) = lt::cue(seg) {
                self.sounds.push(format!("cue/{c}"));
            }
            if enabled {
                self.weights.press(t);
            }
        } else {
            if let Some(s) = lr::sound(if enabled { lr::PRESS } else { lr::PRESS_DISABLE }) {
                self.sounds.push(s.into());
            }
            if enabled {
                self.act(t);
            }
        }
    }

    fn act(&mut self, t: Target) {
        match t {
            Target::Tile(i) => self.activated = self.tiles[i].act,
            Target::Opt(i) => {
                if let Some(OptKey::Group(g)) = self.opts.get(i).map(|o| o.key) {
                    self.open_form = Some(match g {
                        "azimuth" | "online" => format!("game-{g}:{}", self.game.id()),
                        other => format!("game-{other}"),
                    });
                }
            }
            Target::Repair => self.activated = Some(Act::Repair),
            Target::SaveTile(i) => self.activated = self.save_tiles[i].act,
            // its first list over this screen (screens.rs builds it)
            Target::CopySave => self.open_form = Some(format!("savefrom:{}", self.game.id())),
            Target::Save(_) | Target::Ach(_) | Target::Mods => {}
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let k = |t: Target| if t.is_tile() { FOCUS_K } else { LIST_FOCUS_K };
        let (moving, done) = self.weights.tick(self.current(), dt, k);
        if let Some(t) = done {
            self.act(t);
        }
        // the Mods page's threads report whichever page is shown (an install ends while another page is)
        let mods = self.mods.as_mut().is_some_and(|m| m.tick(dt));
        self.take_mods();
        moving || mods
    }

    /// What is under (x, y): an item of the page, or a page name (1000 + page); on the Mods page, its own.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if self.pages[self.page] == Page::Mods
            && let Some(m) = &self.mods
        {
            return m.hit(x, y);
        }
        if let Some(i) = self.tabs.borrow().iter().position(|t| t.contains(x, y)) {
            return Some(1000 + i);
        }
        let found = match self.pages[self.page] {
            Page::Overview => (0..self.tiles.len()).find(|&i| tile_rect(i).contains(x, y)).map(Target::Tile),
            Page::Options => (0..self.opts.len()).find(|&i| opt_rect(i).contains(x, y)).map(Target::Opt),
            Page::Mods => None,
            Page::Saves => (0..self.saves.len())
                .find(|&i| save_rect(i).contains(x, y))
                .map(Target::Save)
                .or_else(|| {
                    (0..self.save_tiles.len())
                        .find(|&i| save_tile_rect(i).contains(x, y))
                        .map(Target::SaveTile)
                })
                .or_else(|| (self.copy_row.is_some() && copy_rect(self.saves.len()).contains(x, y)).then_some(Target::CopySave)),
            Page::Setup => REPAIR.contains(x, y).then_some(Target::Repair),
            Page::Achievements => (self.ach_top * ACH_COLS..encore_fh2::achievements::defs().len().min((self.ach_top + ACH_ROWS) * ACH_COLS))
                .find(|&i| ach_rect(i, self.ach_top).contains(x, y))
                .map(Target::Ach),
        };
        found.map(Target::id)
    }

    pub fn hover(&mut self, id: usize) {
        if let Some(m) = self.mods_page() {
            m.hover(id);
            self.take_mods();
            return;
        }
        if let Some(t) = Target::from_id(id) {
            self.move_to(t);
        }
    }

    pub fn click(&mut self, id: usize) {
        if let Some(m) = self.mods_page() {
            m.click(id);
            self.take_mods();
            return;
        }
        if id >= 1000 {
            self.switch_page(id - 1000);
        } else if Target::from_id(id) == Some(self.current()) {
            self.press();
        }
    }

    /// `t` as it is drawn now: a tile at its focus weight (timeline::live_tile::look), a row focused when it has the highest weight
    /// (timeline::list_row::look).
    fn values(&self, t: Target) -> [f32; 7] {
        if t.is_tile() {
            lt::look(self.weights.weight(t), self.enabled(t))
        } else {
            lr::look(self.weights.top() == Some(t), self.enabled(t))
        }
    }

    /// A row's wash: the board's 12 % white at rest and 26 % focused, following btn_1line_icon_1text's focus bar.
    fn wash(&self, t: Target) -> f32 {
        WASH + (WASH_FOCUS - WASH) * self.values(t)[lr::I_BAR].clamp(0.0, 1.0)
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        // the Mods page is a screen of its own (board A1-3): its pivot, the game's name, its list and pane
        if self.pages[self.page] == Page::Mods
            && let Some(m) = &self.mods
        {
            m.draw(s, th, alpha);
            return;
        }
        chrome::gamer(s, &self.gamertag, self.gamerpic, alpha);
        *self.tabs.borrow_mut() = chrome::twist(s, &self.names, self.page, alpha);
        self.draw_cover(s, alpha);
        match self.pages[self.page] {
            Page::Overview => self.draw_overview(s, th, alpha),
            Page::Mods => {}
            Page::Options => self.draw_opts(s, &self.opts, Target::Opt, alpha),
            Page::Saves => self.draw_saves(s, th, alpha),
            Page::Setup => self.draw_setup(s, th, alpha),
            Page::Achievements => self.draw_achievements(s, th, alpha),
        }
    }

    /// The Guide's achievements page (achievements.cpp `draw_achievements`): the game with its count and Gamerscore, the grid (unlocked
    /// tiles in the theme's focus with a trophy, locked ones washed with a lock, the focused one ringed), and the focused achievement's
    /// tile, name, date when unlocked, points and description.
    fn draw_achievements(&self, s: &Surface, th: &Theme, alpha: f32) {
        use crate::guideui::{I_TROPHY, icon_mid};
        let defs = encore_fh2::achievements::defs();
        let (x, y, w) = ACH;
        let got = |id: &str| self.ach.as_ref().is_some_and(|u| u.has(id));
        let tile = |a: R, on: bool| {
            if on {
                s.gradient(a, th.tile_focus, -45.0, alpha);
            } else {
                s.fill(a, WHITE, WASH * alpha);
            }
            let ink = colour(WHITE, alpha * if on { 1.0 } else { 0.35 });
            icon_mid(
                s,
                a.w * 0.56 * s.s,
                a.x + a.w / 2.0,
                a.y + a.h / 2.0,
                ink,
                if on { I_TROPHY } else { I_LOCK },
            );
        };
        // the strip: the game on the left; the count and the Gamerscore on the right
        s.fill(r(x, y, w, ACH_HEAD_H), WHITE, WASH * alpha);
        s.text(
            self.game.name(),
            r(x + 14.0, y, w, ACH_HEAD_H),
            16.0,
            Face::Regular,
            INK,
            [0; 4],
            Al::Start,
            Al::Center,
            alpha,
        );
        let cy = y + ACH_HEAD_H / 2.0;
        let (count, before) = if self.ach.is_none() && !self.ach_on {
            (&self.ach_off, x + w - 14.0)
        } else {
            let score = self.ach.as_ref().map_or(0, |u| u.gamerscore());
            (&self.ach_count, g_score(s, x + w - 14.0, cy, 16.0, score, INK, alpha) - 14.0)
        };
        s.text(
            count,
            r(x, y, before - x, ACH_HEAD_H),
            14.0,
            Face::Regular,
            INK,
            [0; 4],
            Al::End,
            Al::Center,
            alpha * 0.7,
        );
        // the grid, three rows on screen
        for (i, def) in defs.iter().enumerate().skip(self.ach_top * ACH_COLS).take(ACH_ROWS * ACH_COLS) {
            let a = ach_rect(i, self.ach_top);
            tile(a, got(&def.id));
            if i == self.ach_f {
                // the Guide's ring: 3 wide, 2.5 outside the tile
                let (o, k) = (2.5, 3.0);
                for b in [
                    r(a.x - o, a.y - o, a.w + 2.0 * o, k),
                    r(a.x - o, a.y + a.h + o - k, a.w + 2.0 * o, k),
                    r(a.x - o, a.y - o, k, a.h + 2.0 * o),
                    r(a.x + a.w + o - k, a.y - o, k, a.h + 2.0 * o),
                ] {
                    s.fill(b, WHITE, alpha);
                }
            }
        }
        // the scroll marks under the grid's right end, while rows are above or below it
        let rows = defs.len().div_ceil(ACH_COLS);
        let my = (ACH_GRID_Y + ACH_ROWS as f32 * (ACH_TILE + ACH_GAP) - ACH_GAP + ACH_DETAIL.y) / 2.0;
        let mark = colour(INK, alpha * 0.7);
        if self.ach_top + ACH_ROWS < rows {
            icon_mid(s, 28.0 * s.s, x + w - 14.0, my, mark, 0xe5cf);
        }
        if self.ach_top > 0 {
            icon_mid(s, 28.0 * s.s, x + w - 42.0, my, mark, 0xe5ce);
        }
        // the focused achievement
        let Some(d) = defs.get(self.ach_f) else { return };
        let on = got(&d.id);
        let b = ACH_DETAIL;
        s.fill(b, WHITE, WASH * alpha);
        let t = r(b.x + 14.0, b.y + 14.0, 96.0, 96.0);
        tile(t, on);
        let (ix, right) = (t.x + t.w + 18.0, b.x + b.w - 14.0);
        let mut name_w = right - ix;
        let line = r(ix, t.y, right - ix, 26.0);
        if let Some(when) = self.ach.as_ref().and_then(|u| u.when.get(&d.id)) {
            let date = encore_fh2::achievements::date(when);
            name_w -= s.text(&date, line, 14.0, Face::Regular, INK, [0; 4], Al::End, Al::Center, alpha) + 20.0;
        }
        let name = chrome::fit(s, &d.name, name_w, 18.0, Face::Bold);
        s.text(&name, line, 18.0, Face::Bold, INK, [0; 4], Al::Start, Al::Center, alpha);
        // the points: the mark, then the number
        let ink = if on { 1.0 } else { 0.6 };
        let px = 16.0 * 4.0 / 3.0;
        g_mark(s, ix + px / 2.0, t.y + 26.0 + 14.0, px, INK, alpha * ink);
        s.text(
            &d.g.to_string(),
            r(ix + px + 8.0, t.y + 26.0, 80.0, 28.0),
            16.0,
            Face::Regular,
            INK,
            [0; 4],
            Al::Start,
            Al::Center,
            alpha * ink,
        );
        chrome::wrapped(s, &d.desc, ix, t.y + 58.0, right - ix, 14.0, INK, alpha * 0.7);
    }

    fn draw_cover(&self, s: &Surface, alpha: f32) {
        chrome::soft_shadow(s, COVER, 14.0, 0.35 * alpha);
        chrome::cover(s, COVER, &format!("art:cover-{}", self.game.id()), alpha);
        let x = COVER.x;
        s.text(
            self.game.name(),
            r(x, CAPTION_Y, COVER.w, CAPTION_LINE),
            CAPTION_PT,
            Face::Regular,
            INK,
            SHADOW,
            Al::Start,
            Al::Center,
            alpha,
        );
        let y = CAPTION_Y + CAPTION_LINE;
        if let Some(line) = self.busy.as_ref().or(self.install.as_ref()) {
            chrome::wrapped(s, line, x, y, COVER.w, CAPTION_PT, INK, alpha);
        } else if let Some((icon, text)) = &self.state {
            s.image(icon, r(x, y + 1.0, 20.0, 20.0), INK, alpha);
            s.text(
                text,
                r(x + 26.0, y, COVER.w - 26.0, CAPTION_LINE),
                CAPTION_PT,
                Face::Regular,
                INK,
                SHADOW,
                Al::Start,
                Al::Center,
                alpha,
            );
        }
    }

    fn draw_overview(&self, s: &Surface, th: &Theme, alpha: f32) {
        let mut order: Vec<usize> = (0..self.tiles.len()).collect();
        order.sort_by_key(|i| *i == self.tile_f);
        // a focused tile's shadow falls on the tiles of its column (livetile::shadow)
        let block = [livetile::bounds(&(0..self.tiles.len()).map(tile_rect).collect::<Vec<_>>())];
        for i in order {
            let t = &self.tiles[i];
            let t_ = Target::Tile(i);
            livetile::draw(
                s,
                th,
                tile_rect(i),
                t.icon,
                TILE_ICON,
                &t.label,
                self.values(t_),
                self.enabled(t_),
                &block,
                alpha,
            );
        }
        let (x, y0, w, h, pitch) = FACT;
        for (i, (icon, k, v)) in self.facts.iter().enumerate() {
            let y = y0 + i as f32 * pitch;
            s.fill(r(x, y, w, h), WHITE, WASH * alpha);
            s.image(icon, r(x + 12.0 + 2.0, y + 12.0, 24.0, 24.0), INK, alpha);
            let kx = x + 12.0 + 28.0 + 10.0;
            let kw = s.text(k, r(kx, y, w, h), 14.0, Face::Regular, INK, [0; 4], Al::Start, Al::Center, alpha);
            let room = (x + w - 12.0) - (kx + kw + 10.0);
            let v = chrome::fit(s, v, room, 14.0, Face::Regular);
            s.text(&v, r(x, y, w - 12.0, h), 14.0, Face::Regular, WHITE, [0; 4], Al::End, Al::Center, alpha);
        }
    }

    /// A page's rows: a group of the game's settings, which opens as a list (a chevron at its right).
    fn draw_opts(&self, s: &Surface, opts: &[Opt], target: fn(usize) -> Target, alpha: f32) {
        for (i, o) in opts.iter().enumerate() {
            let a = opt_rect(i);
            s.fill(a, WHITE, self.wash(target(i)) * alpha);
            s.text(
                &o.label,
                r(a.x + 14.0, a.y, a.w, a.h),
                14.0,
                Face::Regular,
                INK,
                [0; 4],
                Al::Start,
                Al::Center,
                alpha,
            );
            crate::guideui::icon_mid(s, 26.0 * s.s, a.x + a.w - 14.0 - 13.0, a.y + a.h / 2.0, colour(INK, alpha), 0xe5cc);
        }
    }

    fn draw_saves(&self, s: &Surface, th: &Theme, alpha: f32) {
        if self.saves.is_empty() {
            s.text(
                &self.no_saves,
                r(SAVE.0 + 14.0, SAVE.1, SAVE.2, SAVE.3),
                14.0,
                Face::Regular,
                INK,
                SHADOW,
                Al::Start,
                Al::Center,
                alpha,
            );
        }
        for (i, sv) in self.saves.iter().enumerate() {
            let a = save_rect(i);
            s.fill(a, WHITE, self.wash(Target::Save(i)) * alpha);
            let pic = r(a.x + 14.0, a.y + 14.0, 56.0, 56.0);
            if sv.mine {
                s.image(&crate::art::player_picture(self.gamerpic), pic, WHITE, alpha);
            } else {
                s.fill(pic, rgb(0x9a, 0xa0, 0xa6), alpha);
                s.text(
                    "?",
                    pic,
                    19.5,
                    Face::Regular,
                    rgb(0x14, 0x16, 0x1f),
                    [0; 4],
                    Al::Center,
                    Al::Center,
                    alpha,
                );
            }
            let tx = a.x + 14.0 + 56.0 + 14.0;
            let tw = a.x + a.w - 14.0 - 26.0 - 14.0 - tx;
            let name = chrome::fit(s, &sv.name, tw, 15.0, Face::Regular);
            s.text(
                &name,
                r(tx, a.y + 17.0, tw, 27.0),
                15.0,
                Face::Regular,
                INK,
                [0; 4],
                Al::Start,
                Al::Center,
                alpha,
            );
            s.text(
                &sv.sub,
                r(tx, a.y + 46.0, tw, 20.0),
                11.25,
                Face::Regular,
                SUB_INK,
                [0; 4],
                Al::Start,
                Al::Center,
                alpha,
            );
            if sv.mine {
                // the board's verified_user = ico_32x_Friend
                s.image("ico_32x_Friend.png", r(a.x + a.w - 14.0 - 26.0, a.y + 29.0, 26.0, 26.0), INK, alpha);
            }
        }
        // Copy a Save as the options' rows are drawn, its label and chevron at half when there is nothing to copy
        if let Some(label) = &self.copy_row {
            let a = copy_rect(self.saves.len());
            s.fill(a, WHITE, self.wash(Target::CopySave) * alpha);
            let ink = alpha * self.values(Target::CopySave)[lr::I_TEXT_OPACITY];
            s.text(
                label,
                r(a.x + 14.0, a.y, a.w, a.h),
                14.0,
                Face::Regular,
                INK,
                [0; 4],
                Al::Start,
                Al::Center,
                ink,
            );
            crate::guideui::icon_mid(s, 26.0 * s.s, a.x + a.w - 14.0 - 13.0, a.y + a.h / 2.0, colour(INK, ink), 0xe5cc);
        }
        let mut order: Vec<usize> = (0..self.save_tiles.len()).collect();
        order.sort_by_key(|i| Some(*i) == self.save_side);
        let block = [livetile::bounds(&(0..self.save_tiles.len()).map(save_tile_rect).collect::<Vec<_>>())];
        for i in order {
            let t = &self.save_tiles[i];
            livetile::draw(
                s,
                th,
                save_tile_rect(i),
                t.icon,
                SAVE_TILE_ICON,
                &t.label,
                self.values(Target::SaveTile(i)),
                self.enabled(Target::SaveTile(i)),
                &block,
                alpha,
            );
        }
    }

    fn draw_setup(&self, s: &Surface, th: &Theme, alpha: f32) {
        let (x, y, w) = TABLE;
        let rows = self.report.as_ref().map(|r| setup_rows(&r.lines)).unwrap_or_default();
        // the three text columns laid out as a browser lays out the board's table (560 wide, auto layout): each as wide as its widest
        // cell, the room left over shared in that proportion; squeezed the same way when the cells are wider than the table
        let pad = 24.0;
        let mut want = [0.0f32; 3];
        for (c, head) in self.heads.iter().enumerate() {
            want[c] = s.measure(head, 11.25, Face::Regular) + pad;
        }
        for l in &rows {
            for (c, text) in [&l.0, &l.1, &l.2].into_iter().enumerate() {
                want[c] = want[c].max(s.measure(text, 12.75, Face::Regular) + pad);
            }
        }
        let room = w - TABLE_STATE_W;
        let sum: f32 = want.iter().sum();
        let k = if sum > 0.0 { room / sum } else { 1.0 };
        let widths = want.map(|v| v * k);
        let mut xs = [x; 4];
        for c in 0..3 {
            xs[c + 1] = xs[c] + widths[c];
        }
        for (c, head) in self.heads.iter().enumerate() {
            s.text(
                head,
                r(xs[c] + 12.0, y, widths[c], TABLE_HEAD_H - 2.0),
                11.25,
                Face::Regular,
                WHITE,
                SHADOW,
                Al::Start,
                Al::Center,
                alpha,
            );
        }
        for (i, l) in rows.iter().enumerate() {
            let ry = y + TABLE_HEAD_H + 4.0 + i as f32 * (TABLE_ROW_H + 4.0);
            s.fill(r(x, ry, w, TABLE_ROW_H), WHITE, WASH * alpha);
            for (c, text) in [&l.0, &l.1, &l.2].into_iter().enumerate() {
                let t = chrome::fit(s, text, widths[c] - pad, 12.75, Face::Regular);
                s.text(
                    &t,
                    r(xs[c] + 12.0, ry, widths[c], TABLE_ROW_H),
                    12.75,
                    Face::Regular,
                    INK,
                    [0; 4],
                    Al::Start,
                    Al::Center,
                    alpha,
                );
            }
            let icon = match l.3 {
                Some(true) => Some((ICON_OK, WHITE)),
                Some(false) => Some((ICON_REPAIR, AMBER)),
                None => None,
            };
            if let Some((pic, tint)) = icon {
                s.image(pic, r(xs[3] + (TABLE_STATE_W - 24.0) / 2.0, ry + 7.0, 24.0, 24.0), tint, alpha);
            }
        }
        livetile::draw(
            s,
            th,
            REPAIR,
            ICON_REPAIR,
            REPAIR_ICON,
            &self.repair_label,
            self.values(Target::Repair),
            self.enabled(Target::Repair),
            &[],
            alpha,
        );
    }
}

/// The profiles in the game's Azimuth folder (not the backups Azimuth made when it moved them): this account's first, then the most
/// recently saved.
fn read_saves(folder: &Path, title_dir: &str, xuid: u64, gamertag: &str, strings: &Strings) -> Vec<Save> {
    use encore_core::saves;
    if folder.as_os_str().is_empty() || !folder.is_dir() {
        return vec![];
    }
    let mine = (xuid != 0).then(|| saves::account_save_path(folder, title_dir, xuid));
    let mut found: Vec<(PathBuf, std::time::SystemTime, bool)> = profiles(folder, title_dir)
        .into_iter()
        .filter(|p| !saves::kept_by_azimuth(p))
        .map(|p| {
            let at = saves::saved_at(&p);
            let m = mine.as_ref() == Some(&p);
            (p, at, m)
        })
        .collect();
    found.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)));
    found
        .into_iter()
        .map(|(p, at, m)| {
            let date = [("date", FluentValue::from(chrome::day(at)))];
            Save {
                name: profile_name(&p, m, gamertag),
                sub: strings.tr_args(if m { "saved-on-mine" } else { "saved-on" }, &date),
                mine: m,
                path: p,
            }
        })
        .collect()
}

/// Every profile of the folder (saves::save_profiles), none when it cannot be read.
fn profiles(folder: &Path, title_dir: &str) -> Vec<PathBuf> {
    encore_core::saves::save_profiles(folder, title_dir)
        .inspect_err(|e| tracing::warn!(target: "details", error = %e, "details.saves_unreadable"))
        .unwrap_or_default()
}

/// What the Saves page calls a profile: the account's by its gamertag, plain Azimuth's "Azimuth", any other by its folder.
fn profile_name(p: &Path, mine: bool, gamertag: &str) -> String {
    let dir = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if mine && !gamertag.is_empty() {
        gamertag.to_string()
    } else if dir == encore_core::saves::LEGACY_SAVE_DIR {
        "Azimuth".to_string()
    } else {
        dir
    }
}

/// A save as Copy a Save's lists show it: its name and picture; when it last saved (as the Saves page says it), or that it holds none;
/// its folder.
fn pick(path: PathBuf, name: String, mine: bool, strings: &Strings) -> Pick {
    use encore_core::saves;
    let value = if saves::holds_save(&path) {
        let date = [("date", FluentValue::from(chrome::day(saves::saved_at(&path))))];
        strings.tr_args(if mine { "saved-on-mine" } else { "saved-on" }, &date)
    } else {
        strings.tr("save-empty")
    };
    Pick {
        note: path.display().to_string(),
        enabled: saves::holds_save(&path),
        icon: if mine { "ico_32x_Friend.png" } else { "ico_32x_MU.png" },
        path,
        name,
        value,
    }
}

/// A copy's time as its backup's folder name has it (`20261119-013000`, the FH2MP launcher's with more after it), as "2026-11-19 01:30";
/// a name that is not one, as it is.
fn backup_time(when: &str) -> String {
    when.get(..15)
        .and_then(|t| chrono::NaiveDateTime::parse_from_str(t, "%Y%m%d-%H%M%S").ok())
        .map_or_else(|| when.to_string(), |t| t.format("%Y-%m-%d %H:%M").to_string())
}

/// Copy a Save's first list, what can be copied: the FH2MP launcher's save manager offered every profile of the Azimuth folder and any
/// backup's half (dialogs.py SaveManagerDialog: Source profile, "Choose profile / backup folder"). The profiles as the Saves page lists
/// them, then the ones Azimuth kept when it moved them, then the copies' backups, newest first (saves::save_backups). One that holds no
/// save is listed, not chosen.
pub fn copy_sources(game: Game, folder: &Path, xuid: u64, gamertag: &str, strings: &Strings) -> Vec<Pick> {
    if folder.as_os_str().is_empty() || !folder.is_dir() {
        return vec![];
    }
    let t = game.title_dir();
    let mut out: Vec<Pick> = read_saves(folder, t, xuid, gamertag, strings)
        .into_iter()
        .map(|s| pick(s.path, s.name, s.mine, strings))
        .collect();
    for p in profiles(folder, t).into_iter().filter(|p| encore_core::saves::kept_by_azimuth(p)) {
        let name = strings.tr_args("save-azimuth-backup", &[("name", FluentValue::from(profile_name(&p, false, "")))]);
        out.push(Pick {
            icon: "ico_64x_clock.png",
            ..pick(p, name, false, strings)
        });
    }
    let backups = encore_core::saves::save_backups(folder, t)
        .inspect_err(|e| tracing::warn!(target: "details", error = %e, "details.backups_unreadable"))
        .unwrap_or_default();
    for b in backups {
        let id = if b.replaced { "save-backup-replaced" } else { "save-backup-copied" };
        let name = strings.tr_args(id, &[("when", FluentValue::from(backup_time(&b.when)))]);
        out.push(Pick {
            icon: "ico_64x_clock.png",
            ..pick(b.path, name, false, strings)
        });
    }
    out
}

/// Copy a Save's second list, the profiles to copy onto: the game's profiles as the Saves page lists them, and the save manager's two
/// destinations before they exist, the account's (first) and plain Azimuth's (dialogs.py: "FH2MP account", "Azimuth default"). `from`
/// itself is listed, not chosen: a profile is never copied onto itself.
pub fn copy_targets(game: Game, folder: &Path, xuid: u64, gamertag: &str, from: &Path, strings: &Strings) -> Vec<Pick> {
    use encore_core::saves;
    if folder.as_os_str().is_empty() || !folder.is_dir() {
        return vec![];
    }
    let t = game.title_dir();
    let mut out: Vec<Pick> = read_saves(folder, t, xuid, gamertag, strings)
        .into_iter()
        .map(|s| pick(s.path, s.name, s.mine, strings))
        .collect();
    let plain = saves::account_save_path(folder, t, 1).with_file_name(saves::LEGACY_SAVE_DIR);
    if !out.iter().any(|p| p.path == plain) {
        out.push(pick(plain.clone(), profile_name(&plain, false, gamertag), false, strings));
    }
    let account = (xuid != 0).then(|| saves::account_save_path(folder, t, xuid));
    if let Some(a) = account.filter(|a| !out.iter().any(|p| p.path == *a)) {
        out.insert(0, pick(a.clone(), profile_name(&a, true, gamertag), true, strings));
    }
    for p in &mut out {
        p.enabled = p.path != from;
    }
    out
}

/// A temporary Azimuth folder with Forza Horizon 2's saves (tests): in `player-1` the account 0x123's profile, User_ABC, plain Azimuth's
/// (saved in that order, newest first) and User_DEF with no save; the profile Azimuth 0.9.10 kept when it moved them; one copy's backup
/// made 2026-11-18 21:05, both halves.
#[cfg(test)]
pub(crate) fn save_fixture(name: &str) -> PathBuf {
    let az = std::env::temp_dir().join(format!("encore-details-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&az);
    let slot = encore_core::saves::account_save_path(&az, encore_fh2::TITLE_DIR, 1)
        .parent()
        .unwrap()
        .to_path_buf();
    let profile = |dir: &Path, age_days: u64| {
        let data = dir.join("revisions/1a/data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("BinarySaveState"), vec![7u8; 2048]).unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(age_days * 86_400);
        std::fs::File::options()
            .write(true)
            .open(data.join("BinarySaveState"))
            .unwrap()
            .set_modified(at)
            .unwrap();
    };
    profile(&slot.join("User_123"), 30);
    profile(&slot.join("User_ABC"), 1);
    profile(&slot.join(encore_core::saves::LEGACY_SAVE_DIR), 2);
    std::fs::create_dir_all(slot.join("User_DEF/revisions/1a/data")).unwrap();
    profile(
        &az.join("data/saves-backup-20250301/player-1").join(encore_core::saves::LEGACY_SAVE_DIR),
        300,
    );
    let backup = slot.join(encore_core::saves::BACKUPS_DIR).join("20261118-210500");
    profile(&backup.join("source"), 3);
    profile(&backup.join("destination"), 4);
    az
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(p: &[Pick]) -> Vec<(&str, bool)> {
        p.iter().map(|p| (p.name.as_str(), p.enabled)).collect()
    }

    /// Copy a Save's lists, as the save manager offered (dialogs.py SaveManagerDialog: every profile and any backup's half as the source,
    /// the account's and plain Azimuth's profiles as destinations): what can be copied is the profiles as the Saves page lists them
    /// (the account's first, then the newest), the one Azimuth kept, then the copy's backup, the empty profile listed but not chosen;
    /// what it is copied onto is the profiles, never the save itself, never a backup.
    #[test]
    fn copy_a_saves_lists_hold_the_profiles_and_their_backups() {
        let strings = Strings::new("en-US");
        let az = save_fixture("lists");
        let slot = encore_core::saves::account_save_path(&az, encore_fh2::TITLE_DIR, 1)
            .parent()
            .unwrap()
            .to_path_buf();
        let from = copy_sources(Game::Fh2, &az, 0x123, "Tester", &strings);
        assert_eq!(
            names(&from),
            [
                ("Tester", true),
                ("User_ABC", true),
                ("Azimuth", true),
                ("User_DEF", false),
                ("Azimuth Backup (Azimuth)", true),
                ("Copied Save from 2026-11-18 21:05", true),
                ("Replaced Save from 2026-11-18 21:05", true),
            ]
        );
        let backup = slot.join(encore_core::saves::BACKUPS_DIR).join("20261118-210500");
        assert_eq!(from[5].path, backup.join("source"));
        assert_eq!(from[6].path, backup.join("destination"));
        assert_eq!(
            (from[3].value.as_str(), from[3].note.clone()),
            ("Empty", slot.join("User_DEF").display().to_string())
        );
        assert!(
            from[0].value.ends_with("on this account") && from[1].value.starts_with("Saved "),
            "{from:?}"
        );
        assert_eq!(
            (from[0].icon, from[1].icon, from[6].icon),
            ("ico_32x_Friend.png", "ico_32x_MU.png", "ico_64x_clock.png")
        );

        // onto: the profiles, the one copied listed but not chosen
        let to = copy_targets(Game::Fh2, &az, 0x123, "Tester", &slot.join("User_ABC"), &strings);
        assert_eq!(names(&to), [("Tester", true), ("User_ABC", false), ("Azimuth", true), ("User_DEF", true)]);
        // a backup copies onto any of them
        let to = copy_targets(Game::Fh2, &az, 0x123, "Tester", &backup.join("destination"), &strings);
        assert!(to.iter().all(|p| p.enabled));
        // an account without a profile yet, and no plain Azimuth's: both are there to copy onto, the account's first, empty
        std::fs::remove_dir_all(slot.join(encore_core::saves::LEGACY_SAVE_DIR)).unwrap();
        let to = copy_targets(Game::Fh2, &az, 0x456, "Tester", &slot.join("User_ABC"), &strings);
        assert_eq!(
            names(&to),
            [
                ("Tester", true),
                ("User_ABC", false),
                ("User_123", true),
                ("User_DEF", true),
                ("Azimuth", true)
            ]
        );
        assert_eq!((to[0].path.clone(), to[0].value.as_str()), (slot.join("User_456"), "Empty"));
        assert_eq!(to[4].path, slot.join(encore_core::saves::LEGACY_SAVE_DIR));
        assert!(copy_sources(Game::Fh2, &az.join("none"), 0x123, "", &strings).is_empty());
        std::fs::remove_dir_all(&az).ok();
    }

    /// Copy a Save is Forza Horizon 2's row under the saves, one list with them (Up from the first save wraps onto it); Right goes to the
    /// tiles and Left comes back to it; A opens its first list; with nothing to copy it is there at half and A only answers that.
    /// `--screen details:saves:copy` opens on it. Forza Horizon 3's Saves page has none.
    #[test]
    fn copy_a_save_is_forza_horizon_2s_row_under_the_saves() {
        let strings = Strings::new("en-US");
        let az = save_fixture("row");
        let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::Saves);
        d.with_saves_of(&az, 0x123, "Tester", &strings);
        assert_eq!((d.saves.len(), d.current()), (4, Target::Save(0)));
        d.pad(PadEvent::Up);
        assert_eq!(d.current(), Target::CopySave);
        d.pad(PadEvent::Down);
        assert_eq!(d.current(), Target::Save(0));
        for _ in 0..4 {
            d.pad(PadEvent::Down);
        }
        assert_eq!(d.current(), Target::CopySave);
        d.pad(PadEvent::Right);
        assert_eq!(d.current(), Target::SaveTile(2));
        d.pad(PadEvent::Left);
        assert_eq!(d.current(), Target::CopySave);
        d.pad(PadEvent::A);
        assert_eq!(d.open_form.take().as_deref(), Some("savefrom:fh2"));
        assert_eq!(d.sounds.last().map(String::as_str), Some("xam/btn_Select"));
        let a = copy_rect(4);
        assert_eq!(d.hit(a.x + 1.0, a.y + 1.0), Some(Target::CopySave.id()));

        let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::named("saves:copy"));
        d.with_saves_of(&az, 0x123, "Tester", &strings);
        d.screen("saves:copy");
        assert_eq!(d.current(), Target::CopySave);
        // nothing to copy: the row stays, A does nothing but its sound
        d.with_saves_of(&az.join("none"), 0x123, "Tester", &strings);
        d.screen("saves:copy");
        d.pad(PadEvent::A);
        assert_eq!(
            (d.open_form.as_deref(), d.sounds.last().map(String::as_str)),
            (None, Some("xam/btn_InactiveSelect"))
        );

        let fh3 = Details::new(Game::Fh3, &strings, true, "", 0, Page::Saves);
        assert!(fh3.copy_row.is_none() && !fh3.exists(Target::CopySave));
        std::fs::remove_dir_all(&az).ok();
    }

    /// Canvas A1-2: FH3's overview has the Lobbies row after Server, its count kept when the setup is read again; FH2's has none yet.
    #[test]
    fn fh3s_overview_counts_its_lobbies() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh3, &strings, true, "", 0, Page::Overview);
        let names: Vec<&str> = d.facts.iter().map(|f| f.1.as_str()).collect();
        assert_eq!(names, ["Server", "Lobbies", "FH3MP", "Azimuth", "Last played"]);
        d.set_lobbies("4 open".into());
        d.set_report(Report::default(), &strings);
        assert_eq!(d.facts[1].2, "4 open");
        let fh2 = Details::new(Game::Fh2, &strings, true, "", 0, Page::Overview);
        assert!(!fh2.facts.iter().any(|f| f.0 == LOBBIES_ICON));
    }

    /// dialogs.py `_status_text`, as it copies a setup for a support request: marks, names padded to the longest, and "(needs ..)" only
    /// where there is a verdict and something else is needed.
    #[test]
    fn the_setup_copies_as_the_fh2mp_launcher_copies_it() {
        let l = |a: &str, b: &str, c: &str, d: Option<bool>| (a.to_string(), b.to_string(), c.to_string(), d);
        let text = setup_text(&[
            l("FH3MP shim", "24", "25", Some(false)),
            l("Azimuth", "1.0.4", "1.0.4", Some(true)),
            l("Mode", "online", "-", None),
            l("Achievements", "not installed", "1.2", None),
        ]);
        assert_eq!(
            text,
            "!! FH3MP shim    24   (needs 25)
ok Azimuth       1.0.4
   Mode          online
   Achievements  not installed"
        );

        // Setup's Y copies it once it has been read, and the legend says so
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh3, &strings, true, "", 0, Page::Setup);
        d.pad(PadEvent::Y);
        assert_eq!(d.activated, None, "nothing to copy before the setup is read");
        assert!(!d.legend().contains(&("Legend_Y.png", "row-copy")));
        d.set_report(
            Report {
                lines: vec![l("FH3MP shim", "24", "25", Some(false))],
                reachable: true,
                players: None,
            },
            &strings,
        );
        assert!(d.legend().contains(&("Legend_Y.png", "row-copy")));
        d.pad(PadEvent::Y);
        assert_eq!(d.activated, Some(Act::CopySetup));
        assert_eq!(d.setup_copy().as_deref(), Some("!! FH3MP shim  24   (needs 25)"));
    }

    fn line(part: &str, need: &str, ok: Option<bool>) -> Line {
        (part.into(), "x".into(), need.into(), ok)
    }

    /// Last played is each game's own: what Encore's Play wrote for it, and for FH2 also what the FH2MP launcher left.
    #[test]
    fn last_played_is_each_games_own() {
        let mut s = Settings::default();
        assert_eq!(last_played(&s, Game::Fh2), None);
        s.set_game("fh3", serde_json::json!({"last_played": 1_800_000_000.0}));
        assert_eq!(last_played(&s, Game::Fh3), Some(1_800_000_000.0));
        assert_eq!(last_played(&s, Game::Fh2), None);
        s.last_game_memory = serde_json::json!({"ended": 1_700_000_000.0});
        assert_eq!(last_played(&s, Game::Fh2), Some(1_700_000_000.0));
        s.set_game("fh2", serde_json::json!({"last_played": 1_750_000_000.0}));
        assert_eq!(last_played(&s, Game::Fh2), Some(1_750_000_000.0));
        assert_eq!(last_played(&s, Game::Fh3), Some(1_800_000_000.0));
        // Forza Horizon 3's memory record (now that its game is watched too) is not Forza Horizon 2's Last played
        s.set_game("fh2", serde_json::json!({}));
        s.last_game_memory = serde_json::json!({"ended": 1_900_000_000.0, "game": "fh3"});
        assert_eq!(last_played(&s, Game::Fh2), None);
    }

    #[test]
    fn the_setup_table_keeps_parts_with_a_version_or_a_verdict() {
        let lines = vec![
            line("Azimuth", "1.0.4", Some(true)),
            line("Achievements", "1.0.2", None),
            line("Session for the game", "Play writes it", None),
            line("Mode", "-", None),
        ];
        let kept: Vec<&str> = setup_rows(&lines).iter().map(|l| l.0.as_str()).collect();
        assert_eq!(kept, ["Azimuth", "Achievements"]);
    }

    #[test]
    fn a_part_that_is_not_fine_needs_repair_and_one_without_a_verdict_does_not() {
        let mut r = Report {
            lines: vec![line("Azimuth", "1.0.4", Some(true)), line("Achievements", "1.0.2", None)],
            ..Default::default()
        };
        assert!(r.ready());
        r.lines.push(line("FH2 Mod Platform", "2.9.0", Some(false)));
        assert!(!r.ready());
    }

    #[test]
    fn pointer_ids_round_trip() {
        for t in [
            Target::Tile(3),
            Target::Opt(4),
            Target::Save(1),
            Target::SaveTile(2),
            Target::Repair,
            Target::CopySave,
        ] {
            assert_eq!(Target::from_id(t.id()), Some(t));
        }
        assert_eq!(Target::from_id(1000), None);
    }

    #[test]
    fn every_word_of_game_details_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        let mut used = vec![
            "button-select",
            "button-back",
            "button-switch",
            "tile-play-game",
            "tile-play-offline",
            "tile-azimuth-settings",
            "tile-mods",
            "game-ready",
            "state-needs-repair",
            "fact-server",
            "server-online",
            "server-online-plain",
            "server-unreachable",
            "fact-last-played",
            "never-played",
            "saved-on",
            "saved-on-mine",
            "saves-none",
            "tile-import-save",
            "tile-export-save",
            "tile-backups",
            "row-copy-save",
            "title-copy-from",
            "title-copy-to",
            "save-empty",
            "save-azimuth-backup",
            "save-backup-copied",
            "save-backup-replaced",
            "save-copy-question",
            "column-component",
            "column-installed",
            "column-needed",
            "tile-repair",
            "install-progress",
        ];
        used.extend([Page::Overview, Page::Options, Page::Saves, Page::Setup].map(Page::word));
        for id in used {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }

    #[test]
    fn a_tile_acts_when_its_press_has_played() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh3, &strings, true, "", 0, Page::Overview);
        d.pad(PadEvent::Down);
        assert_eq!(d.sounds.last().map(String::as_str), Some("cue/slot_roll_on"));
        d.pad(PadEvent::A);
        assert_eq!(d.sounds.last().map(String::as_str), Some("cue/snd_buttonselect"));
        for _ in 0..30 {
            d.tick(1.0 / 60.0);
        }
        assert!(
            matches!(d.activated, Some(Act::Link(0))),
            "Forza Horizon 3 has no Play Offline: Website follows Play"
        );
    }

    #[test]
    fn the_shoulders_switch_pages_without_wrapping_and_play_the_pivot_sounds() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::Overview);
        d.pad(PadEvent::Lb);
        assert_eq!(d.page, 0);
        d.pad(PadEvent::Rb);
        assert_eq!((d.pages[d.page], d.current()), (Page::Achievements, Target::Ach(0)));
        assert_eq!(d.sounds.last().map(String::as_str), Some("cue/snd_channelup"));
        d.pad(PadEvent::Rb);
        assert_eq!((d.pages[d.page], d.current()), (Page::Mods, Target::Mods));
        d.pad(PadEvent::Up);
        assert_eq!(d.sounds.last().map(String::as_str), Some("xam/btn_Focus"), "the Mods page's list moves");
        // the Mods page's two halves, then options, saves, setup
        for _ in 0..4 {
            d.pad(PadEvent::Rb);
        }
        assert_eq!((d.pages[d.page], d.current()), (Page::Setup, Target::Repair));
        d.pad(PadEvent::Lb);
        assert_eq!(d.sounds.last().map(String::as_str), Some("cue/snd_channeldown"));
        // back through options onto the Mods page's last half
        d.pad(PadEvent::Lb);
        d.pad(PadEvent::Lb);
        assert_eq!(d.pages[d.page], Page::Mods);
        assert!(d.legend().contains(&("ico_32x_RB.png", "button-switch")));
        d.pad(PadEvent::Lb);
        d.pad(PadEvent::Lb);
        assert_eq!(d.pages[d.page], Page::Achievements, "LB from browse is installed, then the page before");
    }

    /// The user, 2026-11-17: Encore runs Forza Horizon 3 only for now; a saved Forza Horizon 2 (or nothing saved) opens on Forza Horizon 3
    /// then, and as before in a developer run.
    #[test]
    fn without_forza_horizon_2_every_saved_choice_is_forza_horizon_3() {
        for id in ["", "fh2", "fh3"] {
            assert_eq!(Game::pick(id, false), Game::Fh3, "saved {id:?}");
        }
        assert_eq!((Game::pick("", true), Game::pick("fh3", true)), (Game::Fh2, Game::Fh3));
    }

    /// The user's map (2026-11-16): a game's pages are overview, achievements, mods, options, saves, setup; Forza Horizon 3 has no add-ons
    /// or achievements yet.
    #[test]
    fn a_games_pages_are_overview_achievements_mods_options_saves_and_setup() {
        let strings = Strings::new("en-US");
        let fh2 = Details::new(Game::Fh2, &strings, true, "", 0, Page::Overview);
        assert_eq!(
            fh2.pages,
            [Page::Overview, Page::Achievements, Page::Mods, Page::Options, Page::Saves, Page::Setup]
        );
        let fh3 = Details::new(Game::Fh3, &strings, true, "", 0, Page::Overview);
        assert_eq!(fh3.pages, [Page::Overview, Page::Options, Page::Saves, Page::Setup]);
    }

    /// Achievements as the Guide's page moves (achievements.cpp handle_achievements): 10 across here, no wrap, down onto the shorter last
    /// row lands on its end, the grid scrolls only as far as keeps the focus on screen; A does nothing and the legend has no A.
    #[test]
    fn the_achievement_grid_moves_as_the_guides_and_is_only_looked_at() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::Achievements);
        assert_eq!(d.current(), Target::Ach(0));
        assert!(!d.legend().iter().any(|l| l.0 == "Legend_A.png"));
        d.pad(PadEvent::Left);
        d.pad(PadEvent::Up);
        assert_eq!(d.current(), Target::Ach(0), "no wrap at the edges");
        d.pad(PadEvent::Right);
        assert_eq!(d.sounds.last().map(String::as_str), Some("xam/btn_Focus"));
        for _ in 0..3 {
            d.pad(PadEvent::Down);
        }
        assert_eq!((d.current(), d.ach_top), (Target::Ach(31), 1), "row 3 on screen: one row scrolled");
        d.move_to(Target::Ach(79));
        d.pad(PadEvent::Down);
        assert_eq!(
            d.current(),
            Target::Ach(87),
            "88 achievements: down from the end of row 7 lands on the last one"
        );
        assert_eq!(d.ach_top, 6, "rows 6, 7 and 8 on screen");
        d.pad(PadEvent::Right);
        assert_eq!(d.current(), Target::Ach(87), "nothing after the last");
        let before = d.sounds.len();
        d.pad(PadEvent::A);
        assert_eq!((d.sounds.len(), d.activated), (before, None), "A does nothing");
        let hit = ach_rect(87, d.ach_top);
        assert_eq!(d.hit(hit.x + 1.0, hit.y + 1.0), Some(600 + 87), "the pointer finds a tile on screen");
    }

    /// Mods: Forza Horizon 2's page is the Mods page (board A1-3), drawn whole by modpage.rs, with A Select, B Back, Y Website and LB RB
    /// Switch; a required add-on is locked there (modpage.rs tests the rest); `--screen details:mods:browse:2:act` opens it on that state.
    #[test]
    fn the_mods_page_is_the_mod_manager() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::named("mods:browse:2:act"));
        assert_eq!(d.pages[d.page], Page::Mods);
        d.screen("mods:installed:1");
        let legend: Vec<&str> = d.legend().iter().map(|l| l.0).collect();
        assert_eq!(
            legend,
            ["Legend_A.png", "Legend_B.png", "Legend_Y.png", "ico_32x_LB.png", "ico_32x_RB.png"]
        );
        // Extra Options, locked: A gives its tile the focus, A on the tile only answers that it is not available
        d.pad(PadEvent::A);
        d.sounds.clear();
        d.pad(PadEvent::A);
        assert_eq!(d.sounds, ["cue/btn_InactiveSelect"]);
        // Y: its author's page, for the dash to open
        d.pad(PadEvent::Y);
        assert_eq!(
            d.open_link.take().as_deref(),
            Some("https://github.com/RokkuDayo/ForzaHorizon2_ExtraOptions")
        );
        assert!(
            Details::new(Game::Fh3, &strings, true, "", 0, Page::Overview).mods.is_none(),
            "Forza Horizon 3 has no Mods page yet"
        );
    }

    /// Options: the game's settings in groups that open as lists (Azimuth's own settings; FH2MP's online ones; Extra Options' once its
    /// file is in the Azimuth folder, which this PC's settings decide, so either way is checked).
    #[test]
    fn an_options_group_asks_the_dash_for_its_list() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::Options);
        let groups: Vec<OptKey> = d.opts.iter().map(|o| o.key).collect();
        assert_eq!(groups[..2], [OptKey::Group("azimuth"), OptKey::Group("online")]);
        let extra = encore_fh2::extra::read_ini(&d.folder).is_some();
        assert_eq!(
            groups[2..] == [OptKey::Group("extra")],
            extra,
            "Extra Options' group exactly when its file is there"
        );
        d.pad(PadEvent::A);
        assert_eq!(d.open_form.as_deref(), Some("game-azimuth:fh2"));
        d.open_form = None;
        d.pad(PadEvent::Down);
        d.pad(PadEvent::A);
        assert_eq!(d.open_form.as_deref(), Some("game-online:fh2"));
        if extra {
            d.open_form = None;
            d.pad(PadEvent::Down);
            d.pad(PadEvent::A);
            assert_eq!(d.open_form.as_deref(), Some("game-extra"));
        }
    }

    /// Forza Horizon 3's options have its own Online list, which holds Offer Crash Reports: FH3 crashes are offered now. Before, the switch
    /// was in Forza Horizon 2's list only, which a player's Encore does not show.
    #[test]
    fn forza_horizon_3_has_its_online_list_with_the_crash_reports() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh3, &strings, true, "", 0, Page::Options);
        let groups: Vec<OptKey> = d.opts.iter().map(|o| o.key).collect();
        assert_eq!(groups, [OptKey::Group("azimuth"), OptKey::Group("online")]);
        d.pad(PadEvent::Down);
        d.pad(PadEvent::A);
        assert_eq!(d.open_form.as_deref(), Some("game-online:fh3"));
        let c = crate::screens::Ctx {
            dev: false,
            strings: &strings,
            update: None,
        };
        let f = crate::screens::build(&c, &Settings::default(), "game-online:fh3").unwrap();
        assert_eq!(f.rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["crash-reports"]);
    }

    /// The user (2026-12-01): "if you press the start button in dash it starts a game. it shouldnt start a game at all". A short Start on
    /// any page of Game Details starts nothing (it was Play, gamepad.py: Start = Play); A on the Play tile still does. Not the Mods page:
    /// it asks the registry over the network when it is entered, which a test does not do; Start skips its keys and reaches the same arm.
    #[test]
    fn start_starts_nothing_on_any_page_and_a_on_the_play_tile_still_plays() {
        let strings = Strings::new("en-US");
        for game in [Game::Fh2, Game::Fh3] {
            let pages = Details::new(game, &strings, true, "", 0, Page::Overview).pages;
            for page in pages.into_iter().filter(|p| *p != Page::Mods) {
                let mut d = Details::new(game, &strings, true, "", 0, page);
                d.pad(PadEvent::Start);
                assert_eq!(d.activated, None, "{game:?} {page:?}");
                assert!(
                    d.sounds.is_empty() && d.open_form.is_none() && d.open_link.is_none(),
                    "{game:?} {page:?}: nothing happened"
                );
            }
        }
        let mut d = Details::new(Game::Fh3, &strings, true, "", 0, Page::Overview);
        d.pad(PadEvent::A);
        for _ in 0..30 {
            d.tick(1.0 / 60.0);
        }
        assert_eq!(d.activated, Some(Act::Play), "the first tile of the Overview is Play");
    }

    #[test]
    fn the_overview_is_play_play_offline_and_the_servers_links() {
        let strings = Strings::new("en-US");
        let d = Details::new(Game::Fh2, &strings, true, "", 0, Page::Overview);
        let acts: Vec<Option<Act>> = d.tiles.iter().map(|t| t.act).collect();
        assert_eq!(acts[..2], [Some(Act::Play), Some(Act::Offline)]);
        assert!(
            acts.len() > 2 && acts[2..].iter().enumerate().all(|(i, a)| *a == Some(Act::Link(i))),
            "{acts:?}"
        );
        assert_eq!(d.tiles[2].label, "Website");
        assert!(d.links[0].starts_with("https://"));
    }
}

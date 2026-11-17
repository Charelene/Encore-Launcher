//! Game Details (X on Home, or a game in My Games), drawn as Encore's canvas board "GameDetails": the game's cover box and state on the
//! left, and four pages switched with LB / RB: overview (Play Game, Play Offline, Azimuth Settings, Mods as live tiles; the server, the
//! versions, when it was last played), options (the optional mods, ticked on and off), saves (the profiles in the Azimuth
//! folder), setup (each part with what is installed and what is needed, and Repair). Positions, sizes and colours are the board's; the
//! tiles are skin.xur's btn_LiveTile and the rows btn_1line_icon_1text's frames and sounds (timeline.rs) in the board's colours; tiles
//! move as the hub's, rows as a settings list's.
//!
//! What takes the network or the disk runs on a thread and reports back through `Msg`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use encore_core::i18n::{FluentValue, Strings};
use encore_core::settings::Settings;

use crate::art::{Al, Face, R, Rgba, Surface, r, rgb};
use crate::chrome::{self, INK, SHADOW, WASH, WASH_FOCUS, WHITE};
use crate::livetile;
use crate::pad::PadEvent;
use crate::theme::Theme;
use crate::timeline::{FOCUS_K, Focus, LIST_FOCUS_K, list_row as lr, live_tile as lt};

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
    let legacy = match g {
        Game::Fh2 => settings.last_game_memory["ended"].as_f64().unwrap_or(0.0),
        Game::Fh3 => 0.0,
    };
    Some(settings.last_played(g.id()).max(legacy)).filter(|t| *t > 0.0)
}

pub fn load_settings(dev: bool) -> Settings {
    Settings::load(&encore_core::paths::config_dir(dev), Some(&encore_core::keystore::config_dir(dev)), dev)
}

/// (part, installed, needed, fine: Some(true/false), or None when there is nothing to judge)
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
    Options,
    Saves,
    Setup,
}

impl Page {
    fn word(self) -> &'static str {
        match self {
            Page::Overview => "details-overview",
            Page::Options => "details-options",
            Page::Saves => "details-saves",
            Page::Setup => "details-setup",
        }
    }
    /// `--screen details:<page>`.
    pub fn named(s: &str) -> Page {
        match s {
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
    Mods,
    Repair,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Target {
    Tile(usize),
    Opt(usize),
    Save(usize),
    SaveTile(usize),
    Repair,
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
        }
    }
    fn from_id(id: usize) -> Option<Target> {
        Some(match id {
            0..100 => Target::Tile(id),
            100..200 => Target::Opt(id - 100),
            200..300 => Target::Save(id - 200),
            300..400 => Target::SaveTile(id - 300),
            400 => Target::Repair,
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
    ExtraOptions,
    Achievements,
    NitroSystem,
    Underglow,
    /// settings `tcp_fallback`: the game's UDP over TCP (experimental, for networks that block UDP)
    Tcp,
    /// settings `crash_report_ask`: offer to send a report when the game crashes
    CrashReports,
    /// a link the server names (Website, Patreon): A opens it in the browser, no box
    Link,
}

struct Opt {
    key: OptKey,
    label: String,
    by: String,
    on: bool,
    /// For `OptKey::Link`: where it goes.
    link: Option<String>,
}

struct Save {
    name: String,
    sub: String,
    mine: bool,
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

/// The setup table's rows: the parts with a version or a verdict (not the notes about the session, the car database, the connection).
pub fn setup_rows(lines: &[Line]) -> Vec<&Line> {
    lines
        .iter()
        .filter(|l| l.3.is_some() || l.2.starts_with(|c: char| c.is_ascii_digit()))
        .collect()
}

pub struct Details {
    pub game: Game,
    dev: bool,
    pages: Vec<Page>,
    names: Vec<String>,
    page: usize,
    gamertag: String,
    gamerpic: u32,
    tiles: Vec<Tile>,
    tile_f: usize,
    opts: Vec<Opt>,
    opt_f: usize,
    saves: Vec<Save>,
    save_f: usize,
    save_tiles: Vec<Tile>,
    save_side: Option<usize>,
    no_saves: String,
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
}

impl Details {
    pub fn new(game: Game, strings: &Strings, dev: bool, gamertag: &str, gamerpic: u32, start: Page) -> Details {
        let settings = load_settings(dev);
        let mut pages = vec![Page::Overview];
        if game == Game::Fh2 {
            pages.push(Page::Options);
        }
        pages.extend([Page::Saves, Page::Setup]);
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
        tiles.push(tile(Act::AzimuthWindow, "tile-azimuth-settings", "ico_64x_SettingsPreferences.png"));
        // Mods has no screen yet: the skin's disabled tile
        tiles.push(Tile {
            enabled: false,
            ..tile(Act::Mods, "tile-mods", "ico_64x_gameAddOn.png")
        });
        let opts = if game == Game::Fh2 {
            use encore_fh2::pins;
            let fh2: encore_fh2::play::Fh2Settings = serde_json::from_value(settings.game("fh2")).unwrap_or_default();
            let pin = |key: OptKey, p: &pins::Upstream, on: bool| Opt {
                key,
                label: p.name.to_string(),
                by: format!("{} · {}", p.author, p.license),
                on,
                link: None,
            };
            let mut v = vec![
                pin(OptKey::ExtraOptions, &pins::EXTRA_OPTIONS, fh2.extra_options),
                pin(OptKey::Achievements, &pins::ACHIEVEMENTS, fh2.achievements),
                pin(OptKey::NitroSystem, &pins::NITRO_SYSTEM, fh2.nitro_system),
                pin(OptKey::Underglow, &pins::UNDERGLOW, fh2.underglow),
            ];
            // the rest of the FH2MP launcher's Settings dialog (dialogs.py), and its header's Website / Patreon links
            let opt = |key: OptKey, label: String, by: String, on: bool| Opt {
                key,
                label,
                by,
                on,
                link: None,
            };
            v.push(opt(
                OptKey::Tcp,
                strings.tr("row-tcp"),
                strings.tr("note-experimental"),
                settings.tcp_fallback,
            ));
            v.push(opt(
                OptKey::CrashReports,
                strings.tr("row-crash-reports"),
                String::new(),
                settings.crash_report_ask,
            ));
            v.extend(crate::notices::links().into_iter().map(|(name, url)| Opt {
                key: OptKey::Link,
                label: name,
                by: url.trim_start_matches("https://").to_string(),
                on: false,
                link: Some(url),
            }));
            v
        } else {
            vec![]
        };
        let saves = read_saves(&folder(game, &settings, dev), game.title_dir(), settings.xuid, gamertag, strings);
        // the board's file_download = ico_32x_Download, file_upload = ico_64x_share, history = ico_64x_clock; none of them works yet
        let off = |label: &str, icon: &'static str| Tile {
            act: None,
            label: strings.tr(label),
            icon,
            enabled: false,
        };
        let save_tiles = vec![
            off("tile-import-save", "ico_32x_Download.png"),
            off("tile-export-save", "ico_64x_share.png"),
            off("tile-backups", "ico_64x_clock.png"),
        ];
        let last = last_played(&settings, game)
            .map(|t| chrome::day(std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(t)))
            .unwrap_or_else(|| strings.tr("never-played"));
        let mut d = Details {
            game,
            dev,
            pages,
            names,
            page,
            gamertag: gamertag.to_string(),
            gamerpic,
            tiles,
            tile_f: 0,
            opts,
            opt_f: 0,
            saves,
            save_f: 0,
            save_tiles,
            save_side: None,
            no_saves: strings.tr("saves-none"),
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
        };
        if d.saves.is_empty() {
            d.save_side = Some(0);
        }
        d.set_facts(strings, last);
        // a screen arrives settled on its focus (XB360_DASH SetScene)
        d.weights.snap(d.current());
        d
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
        let have = |part: &str| self.report.as_ref().and_then(|r| r.have(part)).unwrap_or("").to_string();
        // the board's dns = ico_64x_network, memory = ico_32x_advanced, apps = ico_64x_Apps, schedule = ico_64x_clock. Its "Lobbies"
        // row is left out: the server counts lobbies only for a signed-in player.
        self.facts = vec![
            ("ico_64x_network.png", strings.tr("fact-server"), server),
            ("ico_32x_advanced.png", self.game.mp().to_string(), have(self.game.shim_part())),
            ("ico_64x_Apps.png", "Azimuth".to_string(), have("Azimuth")),
            ("ico_64x_clock.png", strings.tr("fact-last-played"), last),
        ];
    }

    /// The setup was read.
    pub fn set_report(&mut self, report: Report, strings: &Strings) {
        self.state = Some(if report.ready() {
            (ICON_OK, strings.tr("game-ready"))
        } else {
            (ICON_REPAIR, strings.tr("state-needs-repair"))
        });
        let last = self.facts.last().map(|f| f.2.clone()).unwrap_or_default();
        self.report = Some(report);
        self.set_facts(strings, last);
    }

    /// Repair runs (`on`) or ended: the tile is unavailable meanwhile (it is drawn dimmed from the next frame: XB360_DASH has no motion
    /// for an item becoming disabled).
    pub fn set_repairing(&mut self, on: bool) {
        self.repairing = on;
    }

    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("Legend_A.png", "button-select"),
            ("Legend_B.png", "button-back"),
            ("ico_32x_LB.png", ""),
            ("ico_32x_RB.png", "button-switch"),
        ]
    }

    fn enabled(&self, t: Target) -> bool {
        match t {
            Target::Tile(i) => self.tiles.get(i).is_some_and(|x| x.enabled),
            Target::SaveTile(i) => self.save_tiles.get(i).is_some_and(|x| x.enabled),
            Target::Repair => !self.repairing,
            _ => true,
        }
    }

    fn current(&self) -> Target {
        match self.pages[self.page] {
            Page::Overview => Target::Tile(self.tile_f),
            Page::Options => Target::Opt(self.opt_f),
            Page::Saves => match self.save_side {
                Some(i) => Target::SaveTile(i),
                None => Target::Save(self.save_f),
            },
            Page::Setup => Target::Repair,
        }
    }

    fn exists(&self, t: Target) -> bool {
        match t {
            Target::Tile(i) => i < self.tiles.len(),
            Target::Opt(i) => i < self.opts.len(),
            Target::Save(i) => i < self.saves.len(),
            Target::SaveTile(i) => i < self.save_tiles.len(),
            Target::Repair => true,
        }
    }

    fn on_page(&self, t: Target) -> bool {
        let p = self.pages[self.page];
        matches!(
            (p, t),
            (Page::Overview, Target::Tile(_))
                | (Page::Options, Target::Opt(_))
                | (Page::Saves, Target::Save(_) | Target::SaveTile(_))
                | (Page::Setup, Target::Repair)
        )
    }

    /// The sound of `t` taking the focus.
    fn focus_sound(&mut self, t: Target) {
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
            Target::Save(i) => {
                self.save_f = i;
                self.save_side = None;
            }
            Target::SaveTile(i) => self.save_side = Some(i),
            Target::Repair => {}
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
        self.sounds.push(crate::sfx::page(to > self.page).into());
        self.page = to;
        self.weights.snap(self.current());
    }

    pub fn pad(&mut self, e: PadEvent) {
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
            PadEvent::Up | PadEvent::Down => {
                let down = e == PadEvent::Down;
                let to = match cur {
                    Target::Tile(i) => Target::Tile(step(i, self.tiles.len(), down, false)),
                    // lists wrap (List_1line_icon_1text Wrap); tile columns do not
                    Target::Opt(i) => Target::Opt(step(i, self.opts.len(), down, true)),
                    Target::Save(i) => Target::Save(step(i, self.saves.len(), down, true)),
                    Target::SaveTile(i) => Target::SaveTile(step(i, self.save_tiles.len(), down, false)),
                    Target::Repair => Target::Repair,
                };
                self.move_to(to);
            }
            PadEvent::Right => {
                if let Target::Save(i) = cur {
                    self.move_to(Target::SaveTile(i.min(self.save_tiles.len() - 1)));
                }
            }
            PadEvent::Left => {
                if let Target::SaveTile(_) = cur
                    && !self.saves.is_empty()
                {
                    self.move_to(Target::Save(self.save_f));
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
        if !self.exists(t) {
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
            if let Some(s) = lr::sound(lr::PRESS) {
                self.sounds.push(s.into());
            }
            self.act(t);
        }
    }

    fn act(&mut self, t: Target) {
        match t {
            Target::Tile(i) => self.activated = self.tiles[i].act,
            Target::Opt(i) => self.toggle(i),
            Target::Repair => self.activated = Some(Act::Repair),
            Target::Save(_) | Target::SaveTile(_) => {}
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let k = |t: Target| if t.is_tile() { FOCUS_K } else { LIST_FOCUS_K };
        let (moving, done) = self.weights.tick(self.current(), dt, k);
        if let Some(t) = done {
            self.act(t);
        }
        moving
    }

    /// Ticks an option and writes it to the game's settings (Play reads them).
    fn toggle(&mut self, i: usize) {
        let Some(o) = self.opts.get_mut(i) else { return };
        if let Some(url) = &o.link {
            crate::notices::open_link(url);
            return;
        }
        o.on = !o.on;
        let (key, on) = (o.key, o.on);
        let config = encore_core::paths::config_dir(self.dev);
        let mut s = load_settings(self.dev);
        let mut fh2: encore_fh2::play::Fh2Settings = serde_json::from_value(s.game("fh2")).unwrap_or_default();
        match key {
            OptKey::ExtraOptions => fh2.extra_options = on,
            OptKey::Achievements => fh2.achievements = on,
            OptKey::NitroSystem => fh2.nitro_system = on,
            OptKey::Underglow => fh2.underglow = on,
            OptKey::Tcp => s.tcp_fallback = on,
            OptKey::CrashReports => s.crash_report_ask = on,
            OptKey::Link => {}
        }
        match serde_json::to_value(&fh2) {
            Ok(v) => s.set_game("fh2", v),
            Err(e) => {
                tracing::warn!(target: "settings", option = ?key, error = %e, "settings.not_saved");
                return;
            }
        }
        match s.save(&config) {
            Ok(()) => tracing::info!(target: "details", option = ?key, on, "details.option_set"),
            Err(e) => tracing::warn!(target: "settings", option = ?key, error = %e, "settings.not_saved"),
        }
    }

    /// What is under (x, y): an item of the page, or a page name (1000 + page).
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(i) = self.tabs.borrow().iter().position(|t| t.contains(x, y)) {
            return Some(1000 + i);
        }
        let found = match self.pages[self.page] {
            Page::Overview => (0..self.tiles.len()).find(|&i| tile_rect(i).contains(x, y)).map(Target::Tile),
            Page::Options => (0..self.opts.len()).find(|&i| opt_rect(i).contains(x, y)).map(Target::Opt),
            Page::Saves => (0..self.saves.len())
                .find(|&i| save_rect(i).contains(x, y))
                .map(Target::Save)
                .or_else(|| {
                    (0..self.save_tiles.len())
                        .find(|&i| save_tile_rect(i).contains(x, y))
                        .map(Target::SaveTile)
                }),
            Page::Setup => REPAIR.contains(x, y).then_some(Target::Repair),
        };
        found.map(Target::id)
    }

    pub fn hover(&mut self, id: usize) {
        if let Some(t) = Target::from_id(id) {
            self.move_to(t);
        }
    }

    pub fn click(&mut self, id: usize) {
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
        chrome::gamer(s, &self.gamertag, self.gamerpic, alpha);
        *self.tabs.borrow_mut() = chrome::twist(s, &self.names, self.page, alpha);
        self.draw_cover(s, alpha);
        match self.pages[self.page] {
            Page::Overview => self.draw_overview(s, th, alpha),
            Page::Options => self.draw_options(s, alpha),
            Page::Saves => self.draw_saves(s, th, alpha),
            Page::Setup => self.draw_setup(s, th, alpha),
        }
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

    fn draw_options(&self, s: &Surface, alpha: f32) {
        for (i, o) in self.opts.iter().enumerate() {
            let a = opt_rect(i);
            s.fill(a, WHITE, self.wash(Target::Opt(i)) * alpha);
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
            let bx = a.x + a.w - 14.0 - 26.0;
            let by = a.y + (a.h - 26.0) / 2.0;
            if o.link.is_some() {
                // a link has no box: where it goes, at the row's right
                s.text(
                    &o.by,
                    r(a.x, a.y, a.w - 14.0, a.h),
                    11.25,
                    Face::Regular,
                    SUB_INK,
                    [0; 4],
                    Al::End,
                    Al::Center,
                    alpha,
                );
                continue;
            }
            s.text(
                &o.by,
                r(a.x, a.y, bx - 12.0 - a.x, a.h),
                11.25,
                Face::Regular,
                SUB_INK,
                [0; 4],
                Al::End,
                Al::Center,
                alpha,
            );
            if o.on {
                s.fill(r(bx, by, 26.0, 26.0), rgb(0x1a, 0x8a, 0x1a), alpha);
            } else {
                s.fill(r(bx + 2.0, by + 2.0, 22.0, 22.0), [0, 0, 0, 64], alpha);
            }
            for e in [
                r(bx, by, 26.0, 2.0),
                r(bx, by + 24.0, 26.0, 2.0),
                r(bx, by + 2.0, 2.0, 22.0),
                r(bx + 24.0, by + 2.0, 2.0, 22.0),
            ] {
                s.fill(e, INK, alpha);
            }
            if o.on {
                s.image(ICON_OK, r(bx + 2.0, by + 2.0, 22.0, 22.0), WHITE, alpha);
            }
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
                s.image(&chrome::gamer_picture(self.gamerpic), pic, WHITE, alpha);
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
    let mut found: Vec<(PathBuf, std::time::SystemTime, bool)> = saves::save_profiles(folder, title_dir)
        .inspect_err(|e| tracing::warn!(target: "details", error = %e, "details.saves_unreadable"))
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            !p.ancestors()
                .nth(2)
                .and_then(|b| b.file_name())
                .is_some_and(|n| n.to_string_lossy().starts_with("saves-backup-"))
        })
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
            let dir = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let name = if m && !gamertag.is_empty() {
                gamertag.to_string()
            } else if dir == saves::LEGACY_SAVE_DIR {
                "Azimuth".to_string()
            } else {
                dir
            };
            let date = [("date", FluentValue::from(chrome::day(at)))];
            Save {
                name,
                sub: strings.tr_args(if m { "saved-on-mine" } else { "saved-on" }, &date),
                mine: m,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for t in [Target::Tile(3), Target::Opt(4), Target::Save(1), Target::SaveTile(2), Target::Repair] {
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
    fn the_shoulders_switch_pages_without_wrapping_and_play_the_pivot_sounds() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::Overview);
        d.pad(PadEvent::Lb);
        assert_eq!(d.page, 0);
        d.pad(PadEvent::Rb);
        assert_eq!((d.pages[d.page], d.current()), (Page::Options, Target::Opt(0)));
        assert_eq!(d.sounds.last().map(String::as_str), Some("cue/snd_channelup"));
        d.pad(PadEvent::Up);
        assert_eq!(d.current(), Target::Opt(d.opts.len() - 1), "the list wraps");
        assert_eq!(d.sounds.last().map(String::as_str), Some("xam/btn_Focus"));
        for _ in 0..3 {
            d.pad(PadEvent::Rb);
        }
        assert_eq!((d.pages[d.page], d.current()), (Page::Setup, Target::Repair));
        d.pad(PadEvent::Lb);
        assert_eq!(d.sounds.last().map(String::as_str), Some("cue/snd_channeldown"));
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
        assert_eq!(d.activated, Some(Act::AzimuthWindow), "Forza Horizon 3 has no Play Offline");
    }

    #[test]
    fn mods_is_a_disabled_tile_that_answers_with_the_inactive_sounds_and_options_have_no_car_packs() {
        let strings = Strings::new("en-US");
        let mut d = Details::new(Game::Fh2, &strings, true, "", 0, Page::Overview);
        for _ in 0..3 {
            d.pad(PadEvent::Down);
        }
        assert_eq!(d.sounds.last().map(String::as_str), Some("cue/btn_InactiveFocus"));
        d.pad(PadEvent::A);
        assert_eq!(d.sounds.last().map(String::as_str), Some("cue/btn_InactiveSelect"));
        for _ in 0..30 {
            d.tick(1.0 / 60.0);
        }
        assert_eq!(d.activated, None);
        // the FH2MP launcher's Settings dialog: the four add-ons, TCP and the crash report offer, then its header's links
        let opts: Vec<OptKey> = d.opts.iter().map(|o| o.key).collect();
        assert_eq!(
            opts[..6],
            [
                OptKey::ExtraOptions,
                OptKey::Achievements,
                OptKey::NitroSystem,
                OptKey::Underglow,
                OptKey::Tcp,
                OptKey::CrashReports
            ]
        );
        assert!(
            opts.len() > 6 && opts[6..].iter().all(|k| *k == OptKey::Link),
            "Website, and Patreon when named: {opts:?}"
        );
        assert!(d.opts[6].link.as_deref().is_some_and(|u| u.starts_with("https://")));
    }
}

//! Forza Horizon 2's Mods page (Game Details > mods), drawn as Encore's canvas board "A1-3. Mods": its pivot "installed" / "browse" (LB /
//! RB) where Game Details' pivot stands, the game's name and the count at the top right as My Games has them, the list from (155, 178)
//! in rows 500 x 54, 4 apart (the mod's kind on a dark square, its name, its state on the right; the focused row is the theme's bar
//! with its ink, a row whose tile has the focus 20 % white), and the focused mod from (690, 178), 440 wide: its first screenshot from the
//! registry (440 x 248), its name, version and size, "by" its author, and the tile that acts on it (216 x 72, 350 under the pane's top).
//! LB before "installed" and RB after "browse" go on to Game Details' pages beside this one.
//!
//! installed: the add-ons FH2MP pins (encore-fh2 pins.rs; their authors and licences there): the four online play needs, locked at their
//! pins, and the three a player turns on or off (Play installs or leaves them, as the FH2MP launcher's Settings did); then the registry
//! mods Encore installed (encore_core::mods::Record). browse: every mod of fh2mods.com's registry (schema 1), in its order. One press
//! installs only a mod whose download metadata is direct with a sha256 digest, and the download is checked against it again before a
//! file is written (`install_mod`); a program (.exe) or a mod without a direct file gets its page; what FH2MP pins stays at its pin.
//!
//! What takes the network or the disk runs on threads: the registry and each mod's download metadata (for the rows on screen and the
//! focused one), the focused mod's screenshot (kept in the cache, cut to twice the pane's size), and an install or a removal, which
//! reports its progress here and its outcome as a notification or, when it failed, a message box (`Said`, which the dash raises).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use encore_core::download::{Entry, sha256_file};
use encore_core::i18n::{FluentValue, Strings};
use encore_core::mods::{self as registry, DownloadMeta, NotInstallable, Record, RegistryMod};
use encore_core::settings::Settings;
use encore_fh2::modlayout::{self, Fh2Layout};
use encore_fh2::pins::{self, Upstream};
use encore_fh2::play::Fh2Settings;

use crate::art::{Al, Face, R, Rgba, Surface, colour, r, rgb};
use crate::chrome::{self, INK, SHADOW, WHITE};
use crate::livetile;
use crate::pad::PadEvent;
use crate::theme::Theme;
use crate::timeline::{CAMERA_K, FOCUS_K, Focus, LIST_FOCUS_K, chase, list_row as lr, live_tile as lt};

/// The install record's name: `<config>/mods/fh2.json`.
const RECORD: &str = "fh2";

// --- the board's layout (Mods.dc.html) -------------------------------------------------------------------------------------------------

/// The list: left 155, from 178, 500 wide; rows 54 high, 4 apart; seven on screen above the legend.
const LIST: (f32, f32, f32) = (155.0, 178.0, 500.0);
const ROW_H: f32 = 54.0;
const PITCH: f32 = 58.0;
const VISIBLE: usize = 7;
const WINDOW: f32 = VISIBLE as f32 * PITCH - 4.0;
/// A row: the kind's square 54 across, then 12 to the name; the state 12 from the right, its icon 20 and 6 before its words.
const THUMB: f32 = 54.0;
const ROW_GAP: f32 = 12.0;
/// The pane: left 690, from 178, 440 wide; the screenshot 248 high, its text 10 under it.
const PANE: (f32, f32, f32) = (690.0, 178.0, 440.0);
const SHOT_H: f32 = 248.0;
/// The tile: 350 under the pane's top, 216 x 72, its icon 32 square 12 from the right and 10 from the top.
const TILE: R = r(690.0, 178.0 + 350.0, 216.0, 72.0);
const TILE_ICON: livetile::Place = (216.0 - 12.0 - 32.0, 10.0, 32.0);
/// The game and the count (as My Games: right-aligned at 684, 500 wide; 24 pt light on a 40 line, then 14 pt on a 22 line).
const TITLE: R = r(684.0, 87.0, 500.0, 40.0);
const COUNT: R = r(684.0, 127.0, 500.0, 22.0);
/// The squares where a picture goes (the board's #202020), and the kind's icon on them (#bdbdbd).
const DARK: Rgba = rgb(0x20, 0x20, 0x20);
const KIND_INK: Rgba = rgb(0xbd, 0xbd, 0xbd);
/// A row's wash at rest, and a row whose tile has the focus.
const WASH: f32 = 0.12;
const WASH_SELECTED: f32 = 0.2;
/// The pointer's ids: rows by their place, the tile, the pivot's names.
const TILE_ID: usize = 900;
const TAB_ID: usize = 1000;

/// Material Icons (filled), the board's: the kinds and the states.
mod icon {
    pub const EXTENSION: u32 = 0xe87b;
    pub const TUNE: u32 = 0xe429;
    pub const CAMPAIGN: u32 = 0xef49;
    pub const VOICE: u32 = 0xe91f;
    pub const TROPHY: u32 = 0xea23;
    pub const SPEED: u32 = 0xe9e4;
    pub const PALETTE: u32 = 0xe40a;
    pub const CAR: u32 = 0xe531;
    pub const EQ: u32 = 0xe1b8;
    pub const EYE: u32 = 0xe8f4;
    pub const BUILD: u32 = 0xe869;
    pub const BRUSH: u32 = 0xe3ae;
    pub const WIFI: u32 = 0xe63e;
    pub const PAD: u32 = 0xea28;
    pub const TERMINAL: u32 = 0xeb8e;
    pub const LOCK: u32 = 0xe897;
    pub const CHECK: u32 = 0xe5ca;
    pub const UNCHECKED: u32 = 0xe836;
    pub const CHECK_CIRCLE: u32 = 0xe86c;
    pub const DOWNLOAD: u32 = 0xe2c4;
    pub const OPEN: u32 = 0xe89e;
    pub const DOWNLOADING: u32 = 0xf001;
    pub const MORE: u32 = 0xe5cf;
    pub const LESS: u32 = 0xe5ce;
}

/// The tile's pictures (the pack's, as Game Details' tiles have them): the board's lock, delete_outline, file_download, open_in_new; the
/// 360's power symbol for turning an add-on on or off.
const PIC_LOCK: &str = "ico_32x_lock.png";
const PIC_REMOVE: &str = "ico_64x_delete.png";
const PIC_INSTALL: &str = "ico_32x_Download.png";
const PIC_OPEN: &str = "ico_64x_internet.png";
const PIC_SWITCH: &str = "ico_64x_TurnOff.png";

// --- the registry, behind a seam so the tests read their own --------------------------------------------------------------------------

/// Where the page's mods come from: fh2mods.com (`Live`), or a test's own.
pub trait Source: Send + Sync {
    fn list(&self) -> Result<Vec<RegistryMod>, String>;
    fn meta(&self, m: &RegistryMod) -> Result<DownloadMeta, String>;
    /// The address of the mod's first screenshot; None when it has none.
    fn screenshot_url(&self, m: &RegistryMod) -> Result<Option<String>, String>;
    fn bytes(&self, url: &str, limit: u64) -> Result<Vec<u8>, String>;
    /// `url` into `dir/<e.name>`. -> its path.
    fn download(&self, url: &str, e: &Entry, dir: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf, String>;
}

/// fh2mods.com's registry (encore_core::mods), downloads checked by encore_core::download.
#[cfg_attr(test, allow(dead_code))]
pub struct Live;

impl Source for Live {
    fn list(&self) -> Result<Vec<RegistryMod>, String> {
        registry::fetch_registry(modlayout::REGISTRY_URL, modlayout::REGISTRY_GAME).map_err(|e| e.0)
    }
    fn meta(&self, m: &RegistryMod) -> Result<DownloadMeta, String> {
        registry::fetch_download_meta(m).map_err(|e| e.0)
    }
    fn screenshot_url(&self, m: &RegistryMod) -> Result<Option<String>, String> {
        registry::fetch_screenshot_url(m).map_err(|e| e.0)
    }
    fn bytes(&self, url: &str, limit: u64) -> Result<Vec<u8>, String> {
        registry::get_bytes(url, limit).map_err(|e| e.0)
    }
    fn download(&self, url: &str, e: &Entry, dir: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf, String> {
        encore_core::download::fetch(url, e, dir, progress, &|| false).map_err(|e| e.to_string())
    }
}

/// Where an install goes: the game's Azimuth folder, Encore's config folder (the record), its cache (downloads, screenshots).
#[derive(Clone, Debug)]
pub struct Paths {
    pub folder: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
}

/// Installs `m` from the registry: only what FH2MP does not pin, only a direct download with a sha256 digest, and only once the file
/// downloaded has that digest and size (checked here again, whoever fetched it). -> the registry's warnings for it (a conflict with an
/// installed mod, a dependency missing), or why nothing was installed.
pub fn install_mod(src: &dyn Source, m: &RegistryMod, p: &Paths, progress: &mut dyn FnMut(u64, u64)) -> Result<Vec<String>, String> {
    if modlayout::locked(&m.id) {
        return Err(format!("FH2MP keeps {} at its own version for online play", m.name));
    }
    if p.folder.as_os_str().is_empty() || !p.folder.is_dir() {
        return Err("Forza Horizon 2's Azimuth folder is not set".into());
    }
    let mut rec = Record::load(&p.config, RECORD);
    if !rec.mods.is_empty() && !rec.folder.is_empty() && Path::new(&rec.folder) != p.folder {
        return Err(format!("the mods Encore installed are in {}; remove them first", rec.folder));
    }
    let meta = src.meta(m)?;
    let entry = registry::installable(&meta).map_err(|n| match n {
        NotInstallable::NoDirectFile(why) => format!("the registry has no direct download with a checksum for it ({why}); open its page"),
        NotInstallable::Program => "it is a program, not a mod: open its page".to_string(),
        NotInstallable::Locked => format!("FH2MP keeps {} at its own version for online play", m.name),
    })?;
    let file = src.download(&meta.url, &entry, &p.cache.join("mods"), progress)?;
    let size = std::fs::metadata(&file).map(|f| f.len()).ok();
    if sha256_file(&file).ok().as_deref() != Some(entry.sha256.as_str()) || size != Some(entry.size) {
        let _ = std::fs::remove_file(&file);
        return Err("the download does not match the registry's checksum; nothing was installed".into());
    }
    let mut have: Vec<String> = rec.mods.keys().cloned().collect();
    have.extend(modlayout::always_present());
    let warnings = registry::checks(m, &have);
    registry::install(&p.folder, &mut rec, &m.id, &m.version, &file, &Fh2Layout).map_err(|e| e.0)?;
    if let Some(i) = rec.mods.get_mut(&m.id) {
        (i.name, i.author) = (m.name.clone(), m.author.clone());
    }
    rec.save(&p.config, RECORD)
        .map_err(|e| format!("installed, but the record of its files could not be written: {e}"))?;
    Ok(warnings)
}

/// Removes what Encore installed for `slug`; never a mod FH2MP pins. -> the files kept because the player changed them.
pub fn remove_mod(slug: &str, p: &Paths) -> Result<Vec<String>, String> {
    if modlayout::locked(slug) {
        return Err("FH2MP keeps it at its own version for online play".into());
    }
    let mut rec = Record::load(&p.config, RECORD);
    if !rec.mods.contains_key(slug) {
        return Err("Encore did not install it".into());
    }
    let folder = if rec.folder.is_empty() {
        p.folder.clone()
    } else {
        PathBuf::from(&rec.folder)
    };
    let kept = registry::uninstall(&folder, &mut rec, slug);
    rec.save(&p.config, RECORD)
        .map_err(|e| format!("the record of its files could not be written: {e}"))?;
    Ok(kept)
}

// --- the page --------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug, Hash)]
pub enum Tab {
    Installed = 0,
    Browse = 1,
}

/// The add-ons a player turns on or off (Play installs the ones that are on).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Optional {
    Achievements,
    NitroSystem,
    Underglow,
}

impl Optional {
    const ALL: [Optional; 3] = [Optional::Achievements, Optional::NitroSystem, Optional::Underglow];

    fn pin(self) -> &'static Upstream {
        match self {
            Optional::Achievements => &pins::ACHIEVEMENTS,
            Optional::NitroSystem => &pins::NITRO_SYSTEM,
            Optional::Underglow => &pins::UNDERGLOW,
        }
    }

    fn of_slug(slug: &str) -> Option<Optional> {
        Optional::ALL.into_iter().find(|o| o.pin().registry == slug)
    }

    fn get(self, f: &Fh2Settings) -> bool {
        match self {
            Optional::Achievements => f.achievements,
            Optional::NitroSystem => f.nitro_system,
            Optional::Underglow => f.underglow,
        }
    }

    fn set(self, f: &mut Fh2Settings, on: bool) {
        match self {
            Optional::Achievements => f.achievements = on,
            Optional::NitroSystem => f.nitro_system = on,
            Optional::Underglow => f.underglow = on,
        }
    }
}

/// The add-ons FH2MP needs for online play: shown, kept at their pins.
const REQUIRED: [&Upstream; 5] = [
    &pins::PLATFORM,
    &pins::EXTRA_OPTIONS,
    &pins::HONK_HONK,
    &pins::ANNA,
    &pins::LICENCE_PLATES,
];

#[derive(Clone, Debug)]
enum Of {
    /// One of FH2MP's pinned add-ons; with the switch a player has for it, or none when online play needs it.
    Pin(Option<Optional>),
    Registry(Box<RegistryMod>),
    /// Installed by Encore and not in the registry's list (or the list is not read yet): what the record says.
    Record,
}

/// One row.
#[derive(Clone, Debug)]
struct Item {
    of: Of,
    slug: String,
    name: String,
    author: String,
    version: String,
    licence: String,
    icon: u32,
    page: String,
}

/// What a row's mod is to this page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Kept at FH2MP's pin; online play needs it.
    Pinned,
    /// An add-on Play installs while it is on.
    Optional(Optional, bool),
    /// Installed by Encore from the registry.
    Installed,
    /// One press: a direct download with a sha256 digest.
    Get,
    /// Only its page: no direct, checked file, or a program.
    Page,
    /// Its download metadata is still being read.
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Target {
    Row(Tab, usize),
    /// The tile beside the list, acting on the focused row's mod.
    Tile,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum JobKind {
    Install,
    Remove,
}

struct Job {
    slug: String,
    kind: JobKind,
    done: u64,
    total: u64,
}

/// What the page tells the player outside itself: a notification, or a message box (title, text) when what they asked for failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Toast(String, String),
    Box(String, String),
}

enum Req {
    List,
    Meta(Box<RegistryMod>),
    Shot(Box<RegistryMod>),
}

enum Got {
    List(Result<Vec<RegistryMod>, String>),
    Meta(String, Result<DownloadMeta, String>),
    Shot(String, Option<PathBuf>),
    Progress(u64, u64),
    Installed(String, String, Result<Vec<String>, String>),
    Removed(String, String, Result<Vec<String>, String>),
}

/// The window's context, once the page has been drawn: the threads ask for a frame when they report.
type Wake = Arc<Mutex<Option<egui::Context>>>;

fn ping(w: &Wake) {
    if let Some(c) = w.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        c.request_repaint();
    }
}

/// A thread answering `rx`'s requests in turn, until the page is gone.
fn worker(src: Arc<dyn Source>, rx: Receiver<Req>, out: Sender<Got>, wake: Wake, shots: PathBuf) {
    std::thread::spawn(move || {
        while let Ok(req) = rx.recv() {
            let got = match req {
                Req::List => Got::List(
                    src.list()
                        .inspect_err(|e| tracing::warn!(target: "mods", error = %e, "mods.registry_unreadable")),
                ),
                Req::Meta(m) => Got::Meta(m.id.clone(), src.meta(&m)),
                Req::Shot(m) => Got::Shot(m.id.clone(), screenshot(&*src, &m, &shots)),
            };
            if out.send(got).is_err() {
                break;
            }
            ping(&wake);
        }
    });
}

/// `m`'s first screenshot in the cache (`dir`), cut to twice the pane's picture (880 x 496, its middle), named by its address.
fn screenshot(src: &dyn Source, m: &RegistryMod, dir: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let warn = |e: &dyn std::fmt::Display| tracing::warn!(target: "mods", m = %m.id, error = %e, effect = "no screenshot", "mods.screenshot_unread");
    let url = src.screenshot_url(m).inspect_err(|e| warn(e)).ok()??;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    let file = dir.join(format!("{:016x}.png", h.finish()));
    if file.is_file() {
        return Some(file);
    }
    let bytes = src.bytes(&url, 16 << 20).inspect_err(|e| warn(e)).ok()?;
    let img = image::load_from_memory(&bytes).inspect_err(|e| warn(e)).ok()?;
    let img = img.resize_to_fill(880, 496, image::imageops::FilterType::Triangle).to_rgba8();
    let part = file.with_extension("part");
    std::fs::create_dir_all(dir)
        .map_err(|e| e.to_string())
        .and_then(|_| img.save_with_format(&part, image::ImageFormat::Png).map_err(|e| e.to_string()))
        .and_then(|_| std::fs::rename(&part, &file).map_err(|e| e.to_string()))
        .inspect_err(|e| warn(e))
        .ok()?;
    Some(file)
}

/// A pinned add-on's kind (the board's: tune for Extra Options, campaign for HonkHonk, record_voice_over for ANNA, emoji_events for
/// Achievements; mine for the others: extension for the Mod Platform, speed for NitroSystem, palette for Underglow).
fn pin_icon(p: &Upstream) -> u32 {
    match p.key {
        "extraOptions" => icon::TUNE,
        "honkHonk" => icon::CAMPAIGN,
        "anna" => icon::VOICE,
        "achievements" => icon::TROPHY,
        "nitroSystem" => icon::SPEED,
        "underglow" => icon::PALETTE,
        _ => icon::EXTENSION,
    }
}

/// A registry mod's kind by its category, as the board draws its examples (directions_car for cars and car tools, graphic_eq for audio,
/// visibility for cameras and visuals, build for gameplay and tuning, speed for performance, brush for liveries, terminal for tools).
fn kind_icon(m: &RegistryMod) -> u32 {
    let cat = m.category.to_ascii_lowercase();
    let cars = m.tags.iter().any(|t| t.eq_ignore_ascii_case("cars"));
    match cat.as_str() {
        "cars" | "addons" | "tracks" => icon::CAR,
        "tools" if cars => icon::CAR,
        "audio" | "radio" => icon::EQ,
        "cameras" | "camera" | "visuals" | "graphics" | "reshade" | "immersion" => icon::EYE,
        "gameplay" | "tuning" => icon::BUILD,
        "performance" => icon::SPEED,
        "liveries" => icon::BRUSH,
        "hud" | "menu" | "qol" => icon::TUNE,
        "online" => icon::WIFI,
        "input" => icon::PAD,
        _ => icon::TERMINAL,
    }
}

/// A download's size as the board writes it: "27 KB", "16.7 MB".
pub fn size_words(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", (n as f64 / 1024.0).round().max(1.0) as u64)
    }
}

fn pin_item(p: &'static Upstream, o: Option<Optional>) -> Item {
    Item {
        of: Of::Pin(o),
        slug: p.registry.to_string(),
        name: p.name.to_string(),
        author: p.author.to_string(),
        version: p.version.to_string(),
        licence: p.license.to_string(),
        icon: pin_icon(p),
        page: p.page(),
    }
}

/// A registry mod's row. One FH2MP keeps at its pin shows the version it is kept at (the registry lists its newest), with the pin's
/// licence and kind; Azimuth the version Encore installs.
fn registry_item(m: &RegistryMod) -> Item {
    let mut it = Item {
        of: Of::Registry(Box::new(m.clone())),
        slug: m.id.clone(),
        name: m.name.clone(),
        author: m.author.clone(),
        version: m.version.clone(),
        licence: String::new(),
        icon: kind_icon(m),
        page: m.links.page.clone(),
    };
    if let Some(p) = pins::ALL.iter().find(|p| p.registry == m.id) {
        (it.version, it.licence, it.icon) = (p.version.to_string(), p.license.to_string(), pin_icon(p));
    } else if m.id == "azimuth" {
        it.version = encore_core::azimuth::VERSION.to_string();
    }
    it
}

pub struct Mods {
    strings: Strings,
    dev: bool,
    paths: Paths,
    src: Arc<dyn Source>,
    started: bool,
    tab: Tab,
    focus: [usize; 2],
    /// The tile has the focus (the focused row stays selected under it).
    act: bool,
    weights: Focus<Target>,
    scroll: [f32; 2],
    target: [f32; 2],
    registry: Option<Result<Vec<RegistryMod>, String>>,
    metas: HashMap<String, Result<DownloadMeta, String>>,
    asked: HashSet<String>,
    shots: HashMap<String, Option<PathBuf>>,
    shots_asked: HashSet<String>,
    record: Record,
    fh2: Fh2Settings,
    installed: Vec<Item>,
    browse: Vec<Item>,
    job: Option<Job>,
    net: Option<Sender<Req>>,
    pics: Option<Sender<Req>>,
    got_tx: Sender<Got>,
    got_rx: Receiver<Got>,
    wake: Wake,
    names: [String; 2],
    title: String,
    tabs: RefCell<Vec<R>>,
    pub sounds: Vec<String>,
    /// A mod's page Y or Open Website asked for (the dash opens it).
    pub open_link: Option<String>,
    pub said: Vec<Said>,
}

impl Mods {
    /// The page for Forza Horizon 2 in `paths.folder`; nothing is read from `src` until it is first shown (`start`).
    pub fn new(paths: Paths, dev: bool, strings: &Strings, src: Arc<dyn Source>) -> Mods {
        let strings = Strings::new(strings.locale);
        let settings = Settings::load(&paths.config, None, dev);
        let (got_tx, got_rx) = channel();
        let mut m = Mods {
            names: [strings.tr("mods-installed"), strings.tr("mods-browse")],
            title: encore_fh2::NAME.to_lowercase(),
            strings,
            dev,
            record: Record::load(&paths.config, RECORD),
            fh2: serde_json::from_value(settings.game("fh2")).unwrap_or_default(),
            paths,
            src,
            started: false,
            tab: Tab::Installed,
            focus: [0, 0],
            act: false,
            weights: Focus::new(Target::Row(Tab::Installed, 0)),
            scroll: [0.0; 2],
            target: [0.0; 2],
            registry: None,
            metas: HashMap::new(),
            asked: HashSet::new(),
            shots: HashMap::new(),
            shots_asked: HashSet::new(),
            installed: Vec::new(),
            browse: Vec::new(),
            job: None,
            net: None,
            pics: None,
            got_tx,
            got_rx,
            wake: Arc::new(Mutex::new(None)),
            tabs: RefCell::new(Vec::new()),
            sounds: Vec::new(),
            open_link: None,
            said: Vec::new(),
        };
        m.rebuild();
        m
    }

    /// The registry is read from now on (the page is shown).
    pub fn start(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        let shots = self.paths.cache.join("mods").join("screenshots");
        let (ntx, nrx) = channel();
        worker(self.src.clone(), nrx, self.got_tx.clone(), self.wake.clone(), shots.clone());
        let (ptx, prx) = channel();
        worker(self.src.clone(), prx, self.got_tx.clone(), self.wake.clone(), shots);
        let _ = ntx.send(Req::List);
        self.net = Some(ntx);
        self.pics = Some(ptx);
    }

    /// Game Details' pivot arrived here: from the page before it on "installed", from the page after it (`from_right`) on "browse".
    pub fn enter(&mut self, from_right: bool) {
        self.tab = if from_right { Tab::Browse } else { Tab::Installed };
        self.act = false;
        self.weights.snap(self.current());
        self.start();
    }

    /// `--screen details:mods[:installed|browse[:<row>[:act]]]`: that half, that row focused, or its tile (screenshots).
    pub fn screen(&mut self, id: &str) {
        let mut parts = id.split(':').skip(1);
        self.tab = if parts.next() == Some("browse") { Tab::Browse } else { Tab::Installed };
        if let Some(n) = parts.next().and_then(|n| n.parse().ok()) {
            self.focus[self.tab as usize] = n;
        }
        self.act = parts.next() == Some("act");
        self.follow();
        let t = self.tab as usize;
        self.scroll[t] = self.target[t];
        self.weights.snap(self.current());
        self.start();
    }

    fn items(&self, t: Tab) -> &[Item] {
        match t {
            Tab::Installed => &self.installed,
            Tab::Browse => &self.browse,
        }
    }

    fn focused(&self) -> Option<&Item> {
        self.items(self.tab).get(self.focus[self.tab as usize])
    }

    fn current(&self) -> Target {
        if self.act {
            Target::Tile
        } else {
            Target::Row(self.tab, self.focus[self.tab as usize])
        }
    }

    /// The lists again from the pins, the record, the settings and the registry; the focus kept where it can be.
    fn rebuild(&mut self) {
        let list: &[RegistryMod] = match &self.registry {
            Some(Ok(l)) => l,
            _ => &[],
        };
        let mut installed: Vec<Item> = REQUIRED.iter().map(|p| pin_item(p, None)).collect();
        installed.extend(Optional::ALL.iter().map(|o| pin_item(o.pin(), Some(*o))));
        let mut extra: Vec<Item> = self
            .record
            .mods
            .iter()
            .map(|(slug, i)| match list.iter().find(|m| m.id == *slug) {
                Some(m) => Item {
                    version: i.version.clone(),
                    ..registry_item(m)
                },
                None => Item {
                    of: Of::Record,
                    slug: slug.clone(),
                    name: if i.name.is_empty() { slug.clone() } else { i.name.clone() },
                    author: i.author.clone(),
                    version: i.version.clone(),
                    licence: String::new(),
                    icon: icon::EXTENSION,
                    page: String::new(),
                },
            })
            .collect();
        extra.sort_by_key(|i| i.name.to_lowercase());
        installed.extend(extra);
        self.browse = list.iter().map(registry_item).collect();
        self.installed = installed;
        for t in [Tab::Installed, Tab::Browse] {
            let n = self.items(t).len();
            if n > 0 {
                self.focus[t as usize] = self.focus[t as usize].min(n - 1);
            }
        }
        self.follow();
    }

    /// What `it` is to the page now.
    fn state(&self, it: &Item) -> State {
        let opt = match &it.of {
            Of::Pin(None) => return State::Pinned,
            Of::Pin(Some(o)) => Some(*o),
            _ => Optional::of_slug(&it.slug),
        };
        if let Some(o) = opt {
            return State::Optional(o, o.get(&self.fh2));
        }
        if modlayout::locked(&it.slug) {
            return State::Pinned;
        }
        if self.record.mods.contains_key(&it.slug) {
            return State::Installed;
        }
        match self.metas.get(&it.slug) {
            None => State::Unknown,
            Some(Ok(meta)) if registry::installable(meta).is_ok() => State::Get,
            Some(_) => State::Page,
        }
    }

    /// The job running on `it`, if one is.
    fn job_on(&self, it: &Item) -> Option<&Job> {
        self.job.as_ref().filter(|j| j.slug == it.slug)
    }

    fn progress(&self, j: &Job) -> String {
        let pct = (j.done * 100).checked_div(j.total).unwrap_or(0) as i64;
        self.strings.tr_args("install-progress", &[("percent", FluentValue::from(pct))])
    }

    /// The row's state on its right: (words, icon).
    fn state_words(&self, it: &Item) -> (String, Option<u32>) {
        if let Some(j) = self.job_on(it) {
            return match j.kind {
                JobKind::Install => (self.progress(j), Some(icon::DOWNLOADING)),
                JobKind::Remove => (String::new(), None),
            };
        }
        let tr = |id: &str| self.strings.tr(id);
        match self.state(it) {
            State::Pinned => (tr("mod-locked"), Some(icon::LOCK)),
            State::Optional(_, true) => (tr("value-on"), Some(icon::CHECK)),
            State::Optional(_, false) => (tr("value-off"), Some(icon::UNCHECKED)),
            State::Installed => (tr("mod-installed"), Some(icon::CHECK_CIRCLE)),
            State::Get => (tr("mod-install"), Some(icon::DOWNLOAD)),
            State::Page => (tr("mod-website"), Some(icon::OPEN)),
            State::Unknown => (String::new(), None),
        }
    }

    /// The tile for `it`: (words, picture, whether it acts, its opacity). A locked one is drawn at half, as the board draws it.
    fn tile_look(&self, it: &Item) -> (String, &'static str, bool, f32) {
        if let Some(j) = self.job_on(it) {
            let pic = if j.kind == JobKind::Install { PIC_INSTALL } else { PIC_REMOVE };
            return (self.progress(j), pic, false, 1.0);
        }
        let tr = |id: &str| self.strings.tr(id);
        let free = self.job.is_none();
        match self.state(it) {
            State::Pinned => (tr("tile-locked"), PIC_LOCK, false, 0.5),
            State::Optional(_, on) => (tr(if on { "tile-turn-off" } else { "tile-turn-on" }), PIC_SWITCH, true, 1.0),
            State::Installed => (tr("tile-remove"), PIC_REMOVE, free, 1.0),
            State::Get => (tr("tile-install"), PIC_INSTALL, free, 1.0),
            State::Page => (tr("tile-open-website"), PIC_OPEN, it.page.starts_with("https://"), 1.0),
            State::Unknown => (String::new(), "", false, 0.5),
        }
    }

    fn tile_enabled(&self) -> bool {
        self.focused().is_some_and(|it| self.tile_look(it).2)
    }

    /// The count under the game's name.
    fn count(&self) -> String {
        match self.tab {
            Tab::Installed => {
                let on = Optional::ALL.iter().filter(|o| o.get(&self.fh2)).count();
                let n = REQUIRED.len() + on + self.record.mods.len();
                self.strings.tr_args("mods-count-installed", &[("count", FluentValue::from(n as i64))])
            }
            Tab::Browse => match &self.registry {
                Some(Ok(l)) => self
                    .strings
                    .tr_args("mods-count-registry", &[("count", FluentValue::from(l.len() as i64))]),
                _ => String::new(),
            },
        }
    }

    /// The pane's second line: the version (the registry's words for one in progress), the download's size or the add-on's licence.
    fn meta_line(&self, it: &Item) -> String {
        let v = it.version.trim();
        let version = if v.eq_ignore_ascii_case("wip") {
            Some(self.strings.tr("mod-wip"))
        } else {
            let n = v.trim_start_matches(['v', 'V']);
            n.starts_with(|c: char| c.is_ascii_digit())
                .then(|| self.strings.tr_args("mod-version", &[("version", FluentValue::from(n))]))
        };
        let size = match self.state(it) {
            State::Get | State::Installed => self
                .metas
                .get(&it.slug)
                .and_then(|m| m.as_ref().ok())
                .filter(|m| m.size > 0)
                .map(|m| size_words(m.size)),
            _ => None,
        };
        let licence = (!it.licence.is_empty()).then(|| it.licence.clone());
        version.into_iter().chain(size).chain(licence).collect::<Vec<_>>().join(" · ")
    }

    /// The registry's entry whose screenshot `it` shows.
    fn shot_of<'a>(&'a self, it: &'a Item) -> Option<&'a RegistryMod> {
        match &it.of {
            Of::Registry(m) => Some(m.as_ref()),
            _ => match &self.registry {
                Some(Ok(l)) => l.iter().find(|m| m.id == it.slug),
                _ => None,
            },
        }
    }

    /// The scroll target keeps the focused row inside the window, moving no further than it must.
    fn follow(&mut self) {
        let t = self.tab as usize;
        let y = self.focus[t] as f32 * PITCH;
        if y < self.target[t] {
            self.target[t] = y;
        } else if y + ROW_H > self.target[t] + WINDOW {
            self.target[t] = y + ROW_H - WINDOW;
        }
    }

    /// The rows the window shows now, part-shown ones included.
    fn shown(&self) -> std::ops::Range<usize> {
        let (t, n) = (self.tab as usize, self.items(self.tab).len());
        let first = (self.scroll[t] / PITCH).floor().max(0.0) as usize;
        let last = ((self.scroll[t] + WINDOW) / PITCH).ceil() as usize;
        first.min(n)..last.min(n)
    }

    /// What the threads reported.
    fn take_results(&mut self) {
        while let Ok(g) = self.got_rx.try_recv() {
            match g {
                Got::List(r) => {
                    self.registry = Some(r);
                    self.rebuild();
                }
                Got::Meta(slug, r) => {
                    self.metas.insert(slug, r);
                }
                Got::Shot(slug, p) => {
                    self.shots.insert(slug, p);
                }
                Got::Progress(done, total) => {
                    if let Some(j) = &mut self.job {
                        (j.done, j.total) = (done, total);
                    }
                }
                Got::Installed(slug, name, r) => {
                    self.job = None;
                    let game = encore_fh2::NAME.to_string();
                    let words = [("name", FluentValue::from(name.as_str()))];
                    match r {
                        Ok(warnings) => {
                            tracing::info!(target: "mods", m = %slug, warnings = warnings.len(), "mods.page_installed");
                            self.said.push(Said::Toast(game, self.strings.tr_args("mod-installed-note", &words)));
                            if !warnings.is_empty() {
                                self.said
                                    .push(Said::Box(self.strings.tr_args("mod-installed-note", &words), warnings.join("\n")));
                            }
                        }
                        Err(e) => {
                            tracing::warn!(target: "mods", m = %slug, error = %e, "mods.install_failed");
                            self.said.push(Said::Box(self.strings.tr("mod-not-installed"), e));
                        }
                    }
                    self.reload();
                }
                Got::Removed(slug, name, r) => {
                    self.job = None;
                    let game = encore_fh2::NAME.to_string();
                    match r {
                        Ok(kept) => {
                            tracing::info!(target: "mods", m = %slug, kept = kept.len(), "mods.page_removed");
                            let note = if kept.is_empty() {
                                self.strings.tr_args("mod-removed-note", &[("name", FluentValue::from(name.as_str()))])
                            } else {
                                self.strings.tr_args(
                                    "mod-removed-kept",
                                    &[
                                        ("name", FluentValue::from(name.as_str())),
                                        ("count", FluentValue::from(kept.len() as i64)),
                                    ],
                                )
                            };
                            self.said.push(Said::Toast(game, note));
                        }
                        Err(e) => {
                            tracing::warn!(target: "mods", m = %slug, error = %e, "mods.remove_failed");
                            self.said.push(Said::Box(self.strings.tr("mod-not-removed"), e));
                        }
                    }
                    self.reload();
                }
            }
        }
    }

    /// The record read again (an install or a removal wrote it).
    fn reload(&mut self) {
        self.record = Record::load(&self.paths.config, RECORD);
        self.rebuild();
    }

    /// The download metadata of the focused row and the rows on screen, and the focused mod's screenshot, asked for once each.
    fn ask(&mut self) {
        if !matches!(self.registry, Some(Ok(_))) {
            return;
        }
        let mut metas = Vec::new();
        let focused = self.focus[self.tab as usize];
        let rows = std::iter::once(focused).chain(self.shown());
        for i in rows {
            let Some(it) = self.items(self.tab).get(i) else { continue };
            if let Of::Registry(m) = &it.of
                && self.state(it) == State::Unknown
                && !self.asked.contains(&it.slug)
            {
                metas.push(m.clone());
            }
        }
        // an installed mod's size too
        if let Some(it) = self.focused()
            && let Of::Registry(m) = &it.of
            && self.state(it) == State::Installed
            && !self.asked.contains(&it.slug)
        {
            metas.push(m.clone());
        }
        let shot = self
            .focused()
            .and_then(|it| self.shot_of(it))
            .filter(|m| !self.shots_asked.contains(&m.id))
            .cloned();
        for m in metas {
            if self.asked.insert(m.id.clone())
                && let Some(tx) = &self.net
            {
                let _ = tx.send(Req::Meta(m));
            }
        }
        if let Some(m) = shot {
            self.shots_asked.insert(m.id.clone());
            if let Some(tx) = &self.pics {
                let _ = tx.send(Req::Shot(Box::new(m)));
            }
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.take_results();
        if self.started {
            self.ask();
        }
        let k = |t: Target| if t == Target::Tile { FOCUS_K } else { LIST_FOCUS_K };
        let (moving, done) = self.weights.tick(self.current(), dt, k);
        if done == Some(Target::Tile) {
            self.act();
        }
        let t = self.tab as usize;
        chase(&mut self.scroll[t], self.target[t], CAMERA_K, dt) || moving
    }

    /// The sound of `t` taking the focus.
    fn focus_sound(&mut self, t: Target) {
        let s = match t {
            Target::Tile => lt::cue(if self.tile_enabled() { lt::FOCUS } else { lt::FOCUS_DISABLE }).map(|c| format!("cue/{c}")),
            Target::Row(..) => lr::sound(lr::FOCUS).map(String::from),
        };
        self.sounds.extend(s);
    }

    fn move_to(&mut self, t: Target) {
        if t == self.current() || self.weights.pressing().is_some() {
            return;
        }
        match t {
            Target::Row(tab, i) => {
                if tab != self.tab || i >= self.items(tab).len() {
                    return;
                }
                self.focus[tab as usize] = i;
                self.act = false;
                self.follow();
            }
            Target::Tile => {
                if self.focused().is_none() {
                    return;
                }
                self.act = true;
            }
        }
        self.focus_sound(t);
    }

    fn set_tab(&mut self, t: Tab) {
        if t == self.tab {
            return;
        }
        self.sounds.push(crate::sfx::page(t > self.tab).into());
        self.tab = t;
        self.act = false;
        self.weights.snap(self.current());
    }

    /// LB / RB: the other half, or -> Some(rightwards) past this page's own (Game Details goes on to its page beside this one).
    fn shoulder(&mut self, right: bool) -> Option<bool> {
        if self.weights.pressing().is_some() {
            return None;
        }
        match (self.tab, right) {
            (Tab::Installed, true) => self.set_tab(Tab::Browse),
            (Tab::Browse, false) => self.set_tab(Tab::Installed),
            _ => return Some(right),
        }
        None
    }

    /// A button other than B and Start. -> Some(rightwards) when LB or RB leaves the page.
    pub fn pad(&mut self, e: PadEvent) -> Option<bool> {
        let n = self.items(self.tab).len();
        match e {
            PadEvent::Lb => return self.shoulder(false),
            PadEvent::Rb => return self.shoulder(true),
            // the list wraps (List_1line_icon_1text Wrap); the tile is a column of one
            PadEvent::Up | PadEvent::Down if !self.act && n > 0 => {
                let i = self.focus[self.tab as usize];
                let to = if e == PadEvent::Down { (i + 1) % n } else { (i + n - 1) % n };
                self.move_to(Target::Row(self.tab, to));
            }
            PadEvent::Right if !self.act => self.move_to(Target::Tile),
            PadEvent::Left if self.act => self.move_to(Target::Row(self.tab, self.focus[self.tab as usize])),
            PadEvent::A => self.press(),
            PadEvent::Y => {
                if let Some(page) = self.focused().map(|it| it.page.clone()).filter(|p| p.starts_with("https://")) {
                    self.sounds.push("cue/snd_buttonselect".into());
                    self.open_link = Some(page);
                }
            }
            _ => {}
        }
        None
    }

    /// A: on a row its tile takes the focus (A Select), as a list row acts at once; on the tile, an enabled one presses as the hub's tiles
    /// do and acts when the press has played, a disabled one only answers with its sound.
    pub fn press(&mut self) {
        if self.weights.pressing().is_some() || self.focused().is_none() {
            return;
        }
        match self.current() {
            Target::Row(..) => {
                self.sounds.extend(lr::sound(lr::PRESS).map(String::from));
                self.act = true;
            }
            Target::Tile => {
                let on = self.tile_enabled();
                if let Some(c) = lt::cue(if on { lt::PRESS } else { lt::PRESS_DISABLE }) {
                    self.sounds.push(format!("cue/{c}"));
                }
                if on {
                    self.weights.press(Target::Tile);
                }
            }
        }
    }

    /// The tile's press played: what it says.
    fn act(&mut self) {
        let Some(it) = self.focused().cloned() else { return };
        if !self.tile_look(&it).2 {
            return;
        }
        match self.state(&it) {
            State::Optional(o, on) => self.switch(o, !on),
            State::Installed => self.start_job(&it, JobKind::Remove),
            State::Get => self.start_job(&it, JobKind::Install),
            State::Page => self.open_link = Some(it.page.clone()),
            State::Pinned | State::Unknown => {}
        }
    }

    /// An add-on turned on or off in the game's settings (Play installs or leaves it).
    fn switch(&mut self, o: Optional, on: bool) {
        let r = Settings::edit(&self.paths.config, self.dev, |s| {
            let mut f: Fh2Settings = serde_json::from_value(s.game("fh2")).unwrap_or_default();
            o.set(&mut f, on);
            if let Ok(v) = serde_json::to_value(&f) {
                s.set_game("fh2", v);
            }
        });
        match r {
            Ok(s) => {
                self.fh2 = serde_json::from_value(s.game("fh2")).unwrap_or_default();
                tracing::info!(target: "details", option = ?o, on, "details.option_set");
            }
            Err(e) => tracing::warn!(target: "settings", option = ?o, error = %e, "settings.not_saved"),
        }
    }

    /// An install or a removal of `it` on its own thread.
    fn start_job(&mut self, it: &Item, kind: JobKind) {
        if self.job.is_some() {
            return;
        }
        self.job = Some(Job {
            slug: it.slug.clone(),
            kind,
            done: 0,
            total: 0,
        });
        let (src, paths, tx, wake) = (self.src.clone(), self.paths.clone(), self.got_tx.clone(), self.wake.clone());
        let (slug, name, m) = (it.slug.clone(), it.name.clone(), self.shot_of(it).cloned());
        tracing::info!(target: "mods", m = %slug, job = ?kind, "mods.job_started");
        std::thread::spawn(move || {
            let got = match kind {
                JobKind::Install => {
                    let (ptx, w) = (tx.clone(), wake.clone());
                    let mut progress = move |done: u64, total: u64| {
                        let _ = ptx.send(Got::Progress(done, total));
                        ping(&w);
                    };
                    let r = match &m {
                        Some(m) => install_mod(&*src, m, &paths, &mut progress),
                        None => Err("the registry does not list it".into()),
                    };
                    Got::Installed(slug, name, r)
                }
                JobKind::Remove => Got::Removed(slug.clone(), name, remove_mod(&slug, &paths)),
            };
            let _ = tx.send(got);
            ping(&wake);
        });
    }

    pub fn legend(&self) -> Vec<(&'static str, &'static str)> {
        let mut v = vec![("Legend_B.png", "button-back")];
        if let Some(it) = self.focused() {
            v.insert(0, ("Legend_A.png", "button-select"));
            if it.page.starts_with("https://") {
                v.push(("Legend_Y.png", "button-website"));
            }
        }
        v.extend([("ico_32x_LB.png", ""), ("ico_32x_RB.png", "button-switch")]);
        v
    }

    /// What is under (x, y): a row, the tile, or a name of the pivot.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(i) = self.tabs.borrow().iter().position(|t| t.contains(x, y)) {
            return Some(TAB_ID + i);
        }
        if self.focused().is_some() && TILE.contains(x, y) {
            return Some(TILE_ID);
        }
        let (lx, ly, lw) = LIST;
        if !r(lx, ly, lw, WINDOW).contains(x, y) {
            return None;
        }
        let along = y - ly + self.scroll[self.tab as usize];
        let i = (along / PITCH).floor() as usize;
        (along - i as f32 * PITCH < ROW_H && i < self.items(self.tab).len()).then_some(i)
    }

    pub fn hover(&mut self, id: usize) {
        match id {
            TILE_ID => self.move_to(Target::Tile),
            i if i < TILE_ID => self.move_to(Target::Row(self.tab, i)),
            _ => {}
        }
    }

    pub fn click(&mut self, id: usize) {
        if id >= TAB_ID {
            self.set_tab(if id == TAB_ID { Tab::Installed } else { Tab::Browse });
            return;
        }
        let t = if id == TILE_ID { Target::Tile } else { Target::Row(self.tab, id) };
        if t == self.current() {
            self.press();
        }
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        self.wake.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| s.ctx.clone());
        *self.tabs.borrow_mut() = chrome::twist(s, &self.names, self.tab as usize, alpha);
        s.text(&self.title, TITLE, 24.0, Face::Light, th.text, [0; 4], Al::End, Al::Center, alpha);
        s.text(&self.count(), COUNT, 14.0, Face::Regular, th.text, [0; 4], Al::End, Al::Center, alpha);
        self.draw_list(s, th, alpha);
        self.draw_pane(s, th, alpha);
    }

    fn draw_list(&self, s: &Surface, th: &Theme, alpha: f32) {
        let (x, y0, w) = LIST;
        let items = self.items(self.tab);
        if items.is_empty() {
            // the registry could not be read: said where the rows would be
            if self.tab == Tab::Browse
                && let Some(Err(_)) = &self.registry
            {
                let words = self.strings.tr("mods-registry-unreachable");
                s.text(&words, r(x, y0, w, ROW_H), 14.0, Face::Regular, INK, SHADOW, Al::Start, Al::Center, alpha);
            }
            return;
        }
        let t = self.tab as usize;
        let clip = s.clipped(r(x, y0, w, WINDOW));
        for i in self.shown() {
            let it = &items[i];
            let a = r(x, y0 + i as f32 * PITCH - self.scroll[t], w, ROW_H);
            let lit = self.weights.top() == Some(Target::Row(self.tab, i));
            let selected = self.act && i == self.focus[t];
            if lit {
                clip.fill(a, th.form_bar, alpha);
            } else {
                clip.fill(a, WHITE, (if selected { WASH_SELECTED } else { WASH }) * alpha);
            }
            let fg = if lit { th.form_ink_focus } else { INK };
            let cy = a.y + a.h / 2.0;
            // the kind, on the dark square a picture would have
            clip.fill(r(a.x, a.y, THUMB, THUMB), DARK, alpha);
            crate::guideui::icon_mid(&clip, 26.0, a.x + THUMB / 2.0, cy, colour(KIND_INK, alpha), it.icon);
            // the state, 12 from the right: its icon 6 before its words
            let right = a.x + a.w - ROW_GAP;
            let (words, ic) = self.state_words(it);
            let tw = clip.text(
                &words,
                r(a.x, a.y, right - a.x, a.h),
                11.25,
                Face::Regular,
                fg,
                [0; 4],
                Al::End,
                Al::Center,
                alpha,
            );
            let mut left = right - tw;
            if let Some(ic) = ic {
                left -= (if tw > 0.0 { 6.0 } else { 0.0 }) + 20.0;
                crate::guideui::icon_mid(&clip, 20.0, left + 10.0, cy, colour(fg, alpha), ic);
            }
            // the name, cut to what is left
            let nx = a.x + THUMB + ROW_GAP;
            let name = chrome::fit(&clip, &it.name, left - ROW_GAP - nx, 14.0, Face::Regular);
            clip.text(
                &name,
                r(nx, a.y, left - nx, a.h),
                14.0,
                Face::Regular,
                fg,
                [0; 4],
                Al::Start,
                Al::Center,
                alpha,
            );
        }
        // the Guide's scroll marks (form.rs): up while rows are above the window, down while rows are below it, under the list's right end
        let (up, down) = (self.target[t] > 0.5, self.target[t] + WINDOW < items.len() as f32 * PITCH - 4.0 - 0.5);
        let (mr, my) = (x + w - 14.0, y0 + WINDOW + 4.0 + 14.0);
        if down {
            crate::guideui::icon_mid(s, 28.0, mr - 14.0, my, colour(INK, alpha), icon::MORE);
        }
        if up {
            crate::guideui::icon_mid(s, 28.0, mr - 42.0, my, colour(INK, alpha), icon::LESS);
        }
    }

    fn draw_pane(&self, s: &Surface, th: &Theme, alpha: f32) {
        let Some(it) = self.focused() else { return };
        let (x, y, w) = PANE;
        // the screenshot, where the registry has one; the dark square until then
        let shot = r(x, y, w, SHOT_H);
        s.fill(shot, DARK, alpha);
        if let Some(Some(p)) = self.shot_of(it).and_then(|m| self.shots.get(&m.id)) {
            s.photo(&format!("file:{}", p.display()), shot, alpha);
        }
        // its name, version and size, and who made it: 10 under the picture, lines of 30, 22 and 22, 2 apart
        let ty = y + SHOT_H + 10.0;
        let name = chrome::fit(s, &it.name, w, 18.0, Face::Light);
        s.text(&name, r(x, ty, w, 30.0), 18.0, Face::Light, INK, SHADOW, Al::Start, Al::Center, alpha);
        let meta = self.meta_line(it);
        s.text(
            &meta,
            r(x, ty + 32.0, w, 22.0),
            12.0,
            Face::Regular,
            WHITE,
            SHADOW,
            Al::Start,
            Al::Center,
            alpha,
        );
        if !it.author.is_empty() {
            let by = self.strings.tr_args("mod-by", &[("author", FluentValue::from(it.author.as_str()))]);
            let by = chrome::fit(s, &by, w, 12.0, Face::Regular);
            s.text(
                &by,
                r(x, ty + 56.0, w, 22.0),
                12.0,
                Face::Regular,
                WHITE,
                SHADOW,
                Al::Start,
                Al::Center,
                alpha * 0.8,
            );
        }
        // the tile: its focus weight as the hub's tiles move; bare while the mod's metadata is read
        let (label, pic, _, dim) = self.tile_look(it);
        let v = lt::look(self.weights.weight(Target::Tile), true);
        if pic.is_empty() {
            let k = v[lt::I_SCALE];
            livetile::fill(s, th, TILE.scaled(k, k), v, true, alpha * dim);
        } else {
            livetile::draw(s, th, TILE, pic, TILE_ICON, &label, v, true, &[], alpha * dim);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// A registry of the shapes fh2mods.com sends (2026-11-16, trimmed): a pinned add-on, Azimuth itself, an optional add-on, two
    /// one-press mods, a mod on an external host, and a program.
    pub(crate) const REGISTRY: &str = r#"[
        {"id": "honkhonk", "name": "HonkHonk", "author": "suderek", "category": "Audio", "version": "1.0.0",
         "links": {"page": "https://fh2mods.com/mods/honkhonk", "api": "https://fh2mods.com/api/mods/honkhonk",
                   "downloadMetadata": "https://fh2mods.com/api/mods/honkhonk/download?format=json"}},
        {"id": "azimuth", "name": "Azimuth", "author": "Almost There Games", "category": "Framework", "version": "1.0.4",
         "links": {"page": "https://fh2mods.com/mods/azimuth"}},
        {"id": "fh2underglow", "name": "Underglow", "author": "I'm Not MentaL", "category": "Gameplay", "version": "1.1.1",
         "links": {"page": "https://fh2mods.com/mods/fh2underglow"}},
        {"id": "fh2-car-sound-tuner", "name": "FH2 Car Sound Tuner", "author": "conner-mcvay", "category": "Audio", "version": "1.0.1",
         "links": {"page": "https://fh2mods.com/mods/fh2-car-sound-tuner", "api": "https://fh2mods.com/api/mods/fh2-car-sound-tuner"}},
        {"id": "fh2-drift-parts", "name": "FH2 Drift Parts", "author": "pavankumar-dss", "category": "Gameplay", "version": "WIP",
         "links": {"page": "https://fh2mods.com/mods/fh2-drift-parts"}},
        {"id": "fh2-vinyl-studio", "name": "FH2 Vinyl Studio", "author": "Alexander", "category": "Liveries", "version": "0.42",
         "links": {"page": "https://fh2mods.com/mods/fh2-vinyl-studio"}},
        {"id": "azimuth-rpc", "name": "AzimuthRPC", "author": "Refilewski", "category": "Utility", "version": "0.9.9",
         "links": {"page": "https://fh2mods.com/mods/azimuth-rpc"}}
    ]"#;

    pub(crate) fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-modpage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, d) in entries {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap();
    }

    /// The test's registry: the list above, metadata by slug, and downloads copied from local files (`served`, by URL). It counts the
    /// downloads it was asked for.
    #[derive(Default)]
    pub(crate) struct Fixture {
        metas: HashMap<String, DownloadMeta>,
        served: HashMap<String, PathBuf>,
        pub downloads: Mutex<Vec<String>>,
    }

    impl Fixture {
        /// Car Sound Tuner and Drift Parts one press (their zips in `dir`, the Drift Parts digest wrong), Vinyl Studio on an external host,
        /// AzimuthRPC a program.
        pub(crate) fn new(dir: &Path) -> Fixture {
            let tuner = dir.join("FH2CarSoundTuner.zip");
            zip_of(&tuner, &[("CarSoundTuner/fh2-mods/CarSoundTuner.dll", b"MZ tuner"), ("README.md", b"r")]);
            let drift = dir.join("DriftParts.zip");
            zip_of(&drift, &[("fh2-mods/DriftParts.dll", b"MZ drift")]);
            let meta = |url: &str, file: &Path, digest: Option<&str>| DownloadMeta {
                url: url.into(),
                filename: file.file_name().unwrap().to_string_lossy().into(),
                size: std::fs::metadata(file).unwrap().len(),
                digest: format!("sha256:{}", digest.map(str::to_string).unwrap_or_else(|| sha256_file(file).unwrap())),
                direct: true,
                ..Default::default()
            };
            let mut f = Fixture::default();
            f.metas
                .insert("fh2-car-sound-tuner".into(), meta("https://example.invalid/tuner.zip", &tuner, None));
            f.metas.insert(
                "fh2-drift-parts".into(),
                meta("https://example.invalid/drift.zip", &drift, Some(&"0".repeat(64))),
            );
            f.metas.insert(
                "fh2-vinyl-studio".into(),
                DownloadMeta {
                    url: "https://gofile.io/d/x".into(),
                    reason: "External source has no resolver".into(),
                    ..Default::default()
                },
            );
            let mut exe = meta("https://example.invalid/AzimuthRPC.exe", &tuner, None);
            exe.filename = "AzimuthRPC.exe".into();
            f.metas.insert("azimuth-rpc".into(), exe);
            f.served.insert("https://example.invalid/tuner.zip".into(), tuner);
            f.served.insert("https://example.invalid/drift.zip".into(), drift);
            f
        }
    }

    impl Source for Fixture {
        fn list(&self) -> Result<Vec<RegistryMod>, String> {
            serde_json::from_str(REGISTRY).map_err(|e| e.to_string())
        }
        fn meta(&self, m: &RegistryMod) -> Result<DownloadMeta, String> {
            self.metas.get(&m.id).cloned().ok_or_else(|| "no metadata".to_string())
        }
        fn screenshot_url(&self, _: &RegistryMod) -> Result<Option<String>, String> {
            Ok(None)
        }
        fn bytes(&self, _: &str, _: u64) -> Result<Vec<u8>, String> {
            Err("offline".into())
        }
        fn download(&self, url: &str, e: &Entry, dir: &Path, _: &mut dyn FnMut(u64, u64)) -> Result<PathBuf, String> {
            self.downloads.lock().unwrap().push(url.to_string());
            let from = self.served.get(url).ok_or("not served")?;
            std::fs::create_dir_all(dir).map_err(|x| x.to_string())?;
            let to = dir.join(&e.name);
            std::fs::copy(from, &to).map_err(|x| x.to_string())?;
            Ok(to)
        }
    }

    /// The page over a temporary game folder and config, with the fixture's registry read (its threads waited for).
    fn page(name: &str) -> (Mods, Arc<Fixture>, PathBuf) {
        let dir = tmp(name);
        let folder = dir.join("azimuth");
        std::fs::create_dir_all(folder.join("fh2-mods")).unwrap();
        let src = Arc::new(Fixture::new(&dir));
        let paths = Paths {
            folder,
            config: dir.join("config"),
            cache: dir.join("cache"),
        };
        let mut m = Mods::new(paths, true, &Strings::new("en-US"), src.clone());
        m.start();
        settle(&mut m, |m| matches!(m.registry, Some(Ok(_))));
        (m, src, dir)
    }

    /// Ticks until `done` holds (the threads report), at most 5 s.
    fn settle(m: &mut Mods, done: impl Fn(&Mods) -> bool) {
        let t = std::time::Instant::now();
        while !done(m) {
            assert!(t.elapsed() < std::time::Duration::from_secs(5), "the page's threads did not report");
            m.tick(1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for _ in 0..30 {
            m.tick(1.0 / 60.0);
        }
    }

    fn names(m: &Mods, t: Tab) -> Vec<&str> {
        m.items(t).iter().map(|i| i.name.as_str()).collect()
    }

    fn focus_row(m: &mut Mods, t: Tab, name: &str) {
        let i = m.items(t).iter().position(|i| i.name == name).unwrap();
        if m.tab != t {
            m.set_tab(t);
        }
        m.move_to(Target::Row(t, i));
        settle(m, |m| m.state(m.focused().unwrap()) != State::Unknown);
    }

    /// A on the focused row, then A on its tile, its press played out.
    fn press_tile(m: &mut Mods) {
        m.pad(PadEvent::A);
        assert_eq!(m.current(), Target::Tile, "A on a row gives its tile the focus");
        m.pad(PadEvent::A);
        for _ in 0..40 {
            m.tick(1.0 / 60.0);
        }
    }

    /// installed: the four add-ons online play needs, locked, then the three a player turns on or off, each naming its author, version
    /// and licence; browse: the registry's mods in its order, each naming its author.
    #[test]
    fn installed_lists_the_pinned_add_ons_and_browse_the_registry() {
        let (m, _, dir) = page("lists");
        assert_eq!(
            names(&m, Tab::Installed),
            [
                "FH2 Mod Platform",
                "FH2 Extra Options",
                "HonkHonk",
                "FH2 ANNA",
                "Achievements",
                "NitroSystem",
                "Underglow"
            ]
        );
        for it in &m.installed[..4] {
            assert_eq!(m.state(it), State::Pinned, "{}", it.name);
        }
        assert!(matches!(m.state(&m.installed[4]), State::Optional(Optional::Achievements, _)));
        let platform = &m.installed[0];
        assert_eq!(m.meta_line(platform), format!("Version {} · MIT", pins::PLATFORM.version));
        assert_eq!(
            (platform.author.as_str(), platform.page.as_str()),
            ("Trinculo54", "https://github.com/Trinculo54/fh2-mod-platform")
        );
        assert_eq!(names(&m, Tab::Browse).len(), 7);
        assert!(
            m.installed.iter().chain(&m.browse).all(|i| !i.author.is_empty()),
            "every mod names its author"
        );
        // what is in the game: the four online play needs and the add-ons that are on (Achievements by default)
        assert_eq!(m.count(), "5 installed");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// What each registry mod is: FH2MP's pins and Azimuth locked, the optional add-on its switch, one press only with a direct download
    /// and a digest, a mod on an external host and a program their page.
    #[test]
    fn the_registrys_mods_are_locked_switched_installed_or_opened() {
        let (mut m, _, dir) = page("states");
        m.set_tab(Tab::Browse);
        for i in 0..m.browse.len() {
            m.move_to(Target::Row(Tab::Browse, i));
            settle(&mut m, |m| m.state(m.focused().unwrap()) != State::Unknown);
        }
        let state = |m: &Mods, slug: &str| m.state(m.browse.iter().find(|i| i.slug == slug).unwrap());
        assert_eq!(state(&m, "honkhonk"), State::Pinned);
        // the registry lists HonkHonk 1.0.0; FH2MP keeps it at its pin, and that is the version shown
        assert_eq!(m.meta_line(&m.browse[0]), format!("Version {} · GPL-3.0", pins::HONK_HONK.version));
        assert_eq!(state(&m, "azimuth"), State::Pinned);
        assert!(matches!(state(&m, "fh2underglow"), State::Optional(Optional::Underglow, _)));
        assert_eq!(state(&m, "fh2-car-sound-tuner"), State::Get);
        assert_eq!(state(&m, "fh2-vinyl-studio"), State::Page);
        assert_eq!(state(&m, "azimuth-rpc"), State::Page, "a program only opens its page");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The dead-row check: on every row of both halves, A gives the tile the focus, and every tile that is enabled does something when
    /// pressed (an install or a removal starts, the page opens, a switch changes); a locked one is the only one that does nothing.
    #[test]
    fn every_enabled_row_does_something() {
        let (m, _, dir) = page("deadrows");
        let rows = [m.installed.len(), m.browse.len()];
        drop(m);
        for t in [Tab::Installed, Tab::Browse] {
            for i in 0..rows[t as usize] {
                // each tile on a fresh page: one row's install does not stand in another's way
                let (mut p, _, d) = page(&format!("deadrow-{}-{i}", t as usize));
                p.set_tab(t);
                p.move_to(Target::Row(t, i));
                settle(&mut p, |p| p.state(p.focused().unwrap()) != State::Unknown);
                let it = p.focused().unwrap().clone();
                let (fh2, state, enabled) = (p.fh2.clone(), p.state(&it), p.tile_enabled());
                press_tile(&mut p);
                // a switch changed, the page opened, or an install or a removal started (running, or done and said so)
                let did = p.fh2 != fh2 || p.open_link.is_some() || p.job.is_some() || !p.said.is_empty();
                assert_eq!(did, enabled, "{} ({state:?}): its tile acts exactly when it is enabled", it.name);
                assert_eq!(enabled, state != State::Pinned, "{}: only a locked one does nothing", it.name);
                settle(&mut p, |p| p.job.is_none());
                std::fs::remove_dir_all(&d).ok();
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A locked add-on cannot be removed: its tile is disabled and answers with the inactive sound, and the removal itself refuses it
    /// even when a record names it.
    #[test]
    fn a_locked_mod_cannot_be_removed() {
        let (mut m, _, dir) = page("locked");
        focus_row(&mut m, Tab::Installed, "HonkHonk");
        m.pad(PadEvent::A);
        m.sounds.clear();
        m.pad(PadEvent::A);
        assert_eq!(m.sounds, ["cue/btn_InactiveSelect"]);
        assert!(m.job.is_none());
        let mut rec = Record::default();
        rec.mods.insert("honkhonk".into(), Default::default());
        rec.save(&m.paths.config, RECORD).unwrap();
        assert!(remove_mod("honkhonk", &m.paths).unwrap_err().contains("FH2MP keeps it"));
        let Of::Registry(honk) = &m.browse[0].of else { unreachable!() };
        assert!(
            install_mod(&*m.src, honk, &m.paths, &mut |_, _| {}).is_err(),
            "nor installed over its pin"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A program (.exe) and a mod without a direct download only open their page: nothing is downloaded or installed.
    #[test]
    fn a_program_or_an_external_mod_only_opens_its_page() {
        let (mut m, src, dir) = page("program");
        for (name, page) in [
            ("AzimuthRPC", "https://fh2mods.com/mods/azimuth-rpc"),
            ("FH2 Vinyl Studio", "https://fh2mods.com/mods/fh2-vinyl-studio"),
        ] {
            focus_row(&mut m, Tab::Browse, name);
            press_tile(&mut m);
            assert_eq!(m.open_link.take().as_deref(), Some(page));
            assert!(m.job.is_none(), "{name}: nothing started");
            let it = m.browse.iter().find(|i| i.name == name).unwrap();
            let Of::Registry(reg) = &it.of else { unreachable!() };
            assert!(
                install_mod(&*src, reg, &m.paths, &mut |_, _| {}).is_err(),
                "{name}: refused by the install itself"
            );
        }
        assert!(src.downloads.lock().unwrap().is_empty(), "nothing was downloaded");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Nothing is installed without a direct download and a matching digest: a download whose sha256 is not the registry's is refused and
    /// deleted, and no file reaches the game folder.
    #[test]
    fn nothing_is_installed_without_a_matching_digest() {
        let (mut m, src, dir) = page("digest");
        focus_row(&mut m, Tab::Browse, "FH2 Drift Parts");
        assert_eq!(m.state(m.focused().unwrap()), State::Get, "the metadata says direct, with a digest");
        press_tile(&mut m);
        settle(&mut m, |m| m.job.is_none());
        assert_eq!(src.downloads.lock().unwrap().as_slice(), ["https://example.invalid/drift.zip"]);
        assert!(matches!(&m.said[..], [Said::Box(t, e)] if t == "Mod Not Installed" && e.contains("checksum")));
        assert!(!m.paths.folder.join("fh2-mods/DriftParts.dll").exists());
        assert!(!m.paths.cache.join("mods/DriftParts.zip").exists(), "the bad download is deleted");
        assert!(Record::load(&m.paths.config, RECORD).mods.is_empty());
        // and a direct download without a digest is not downloaded at all
        let mut no_digest = src.metas["fh2-car-sound-tuner"].clone();
        no_digest.digest.clear();
        assert!(registry::installable(&no_digest).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Install shows its progress on the row and the tile, says it is done in a notification, lists the mod on "installed" with its
    /// author, and Remove takes exactly its files away again.
    #[test]
    fn install_then_remove_from_the_page() {
        let (mut m, _, dir) = page("install");
        focus_row(&mut m, Tab::Browse, "FH2 Car Sound Tuner");
        assert_eq!(
            m.meta_line(m.focused().unwrap()),
            format!("Version 1.0.1 · {}", size_words(m.metas["fh2-car-sound-tuner"].as_ref().unwrap().size))
        );
        press_tile(&mut m);
        assert!(m.job.is_some());
        settle(&mut m, |m| m.job.is_none());
        let dll = m.paths.folder.join("fh2-mods/CarSoundTuner.dll");
        assert_eq!(std::fs::read(&dll).unwrap(), b"MZ tuner");
        assert_eq!(m.said, [Said::Toast("Forza Horizon 2".into(), "FH2 Car Sound Tuner installed".into())]);
        assert_eq!(m.state(m.focused().unwrap()), State::Installed);
        let rec = Record::load(&m.paths.config, RECORD);
        assert_eq!(rec.mods["fh2-car-sound-tuner"].author, "conner-mcvay");
        assert!(names(&m, Tab::Installed).contains(&"FH2 Car Sound Tuner"));
        // the tile on "installed" removes it
        m.said.clear();
        focus_row(&mut m, Tab::Installed, "FH2 Car Sound Tuner");
        assert_eq!(m.tile_look(m.focused().unwrap()).0, "Remove");
        press_tile(&mut m);
        settle(&mut m, |m| m.job.is_none());
        assert!(!dll.exists());
        assert_eq!(m.said, [Said::Toast("Forza Horizon 2".into(), "FH2 Car Sound Tuner removed".into())]);
        assert!(!names(&m, Tab::Installed).contains(&"FH2 Car Sound Tuner"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An optional add-on is turned on and off in the game's settings, which Play reads; a required one is never switched.
    #[test]
    fn an_optional_add_on_switches_and_a_required_one_does_not() {
        let (mut m, _, dir) = page("switch");
        focus_row(&mut m, Tab::Installed, "NitroSystem");
        let was = m.fh2.nitro_system;
        press_tile(&mut m);
        let saved: Fh2Settings = serde_json::from_value(Settings::load(&m.paths.config, None, true).game("fh2")).unwrap();
        assert_eq!((m.fh2.nitro_system, saved.nitro_system), (!was, !was));
        assert_eq!(m.state_words(m.focused().unwrap()).0, if was { "Off" } else { "On" });
        std::fs::remove_dir_all(&dir).ok();
    }

    /// LB / RB switch the halves with the page sound, and go on past them; Y opens the focused mod's page; the pointer finds the rows,
    /// the tile and the pivot's names.
    #[test]
    fn the_shoulders_y_and_the_pointer() {
        let (mut m, _, dir) = page("keys");
        assert_eq!(m.pad(PadEvent::Lb), Some(false), "LB before installed leaves the page");
        assert_eq!(m.pad(PadEvent::Rb), None);
        assert_eq!((m.tab, m.sounds.last().map(String::as_str)), (Tab::Browse, Some("cue/snd_channelup")));
        assert_eq!(m.pad(PadEvent::Rb), Some(true), "RB after browse leaves it");
        m.pad(PadEvent::Y);
        assert_eq!(m.open_link.take().as_deref(), Some("https://fh2mods.com/mods/honkhonk"));
        assert!(m.legend().contains(&("Legend_Y.png", "button-website")));
        m.pad(PadEvent::Up);
        assert_eq!(m.current(), Target::Row(Tab::Browse, m.browse.len() - 1), "the list wraps");
        let row = r(LIST.0 + 1.0, LIST.1 + PITCH + 1.0, 1.0, 1.0);
        assert_eq!(m.hit(row.x, row.y), Some(1));
        assert_eq!(m.hit(row.x, LIST.1 + ROW_H + 1.0), None, "the gap between rows is nothing");
        assert_eq!(m.hit(TILE.x + 1.0, TILE.y + 1.0), Some(TILE_ID));
        m.hover(1);
        m.click(1);
        assert_eq!(m.current(), Target::Tile, "a click on the focused row is A");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sizes_read_as_the_board_writes_them() {
        assert_eq!(size_words(27 * 1024 + 100), "27 KB");
        assert_eq!(size_words(17_500_000), "16.7 MB");
        assert_eq!(size_words(10), "1 KB");
    }

    #[test]
    fn every_word_of_the_mods_page_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        for id in [
            "mods-installed",
            "mods-browse",
            "mods-count-installed",
            "mods-count-registry",
            "mods-registry-unreachable",
            "mod-locked",
            "mod-installed",
            "mod-install",
            "mod-website",
            "mod-version",
            "mod-wip",
            "mod-by",
            "tile-locked",
            "tile-remove",
            "tile-install",
            "tile-open-website",
            "tile-turn-on",
            "tile-turn-off",
            "button-website",
            "mod-installed-note",
            "mod-removed-note",
            "mod-removed-kept",
            "mod-not-installed",
            "mod-not-removed",
            "value-on",
            "value-off",
            "install-progress",
        ] {
            assert!(english.contains_key(id), "{id} is not in locales/en-US");
        }
    }
}

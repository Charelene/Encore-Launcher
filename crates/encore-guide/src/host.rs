//! The Guide's host in the dash (guide/src/dash_host.h, its C interface) and the painting of its Dear ImGui lists as egui meshes.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, ColorImage, Context, Painter, Pos2, Rect, Shape, TextureHandle, TextureOptions, pos2, vec2};

/// A path as the system names files (dash_host.h GhPathChar): UTF-16 on Windows, bytes elsewhere.
#[cfg(windows)]
type PathChar = u16;
#[cfg(not(windows))]
type PathChar = c_char;

/// `dir` as the host takes it, NUL-terminated.
#[cfg(windows)]
fn path_chars(dir: &Path) -> Vec<PathChar> {
    use std::os::windows::ffi::OsStrExt;
    dir.as_os_str().encode_wide().chain(Some(0)).collect()
}
#[cfg(not(windows))]
fn path_chars(dir: &Path) -> Vec<PathChar> {
    use std::os::unix::ffi::OsStrExt;
    dir.as_os_str().as_bytes().iter().map(|&b| b as c_char).chain(Some(0)).collect()
}

/// dash_host.h GhHttp
type GhHttp = extern "C" fn(
    method: *const c_char,
    base: *const c_char,
    path: *const c_char,
    token: *const c_char,
    body: *const u8,
    body_len: usize,
    out: *mut c_void,
    put: extern "C" fn(*mut c_void, *const u8, usize),
    err: *mut c_char,
    err_cap: usize,
) -> c_int;

#[repr(C)]
struct GhFont {
    data: *const u8,
    len: usize,
}

impl GhFont {
    fn of(f: &Option<Vec<u8>>) -> GhFont {
        match f {
            Some(b) if !b.is_empty() => GhFont {
                data: b.as_ptr(),
                len: b.len(),
            },
            _ => GhFont {
                data: std::ptr::null(),
                len: 0,
            },
        }
    }
}

#[repr(C)]
struct GhConfig {
    dir: *const PathChar,
    gamertag: *const c_char,
    log: Option<extern "C" fn(*const c_char)>,
    http: Option<GhHttp>,
    text: GhFont,
    bold: GhFont,
    one: GhFont,
    one_bold: GhFont,
    one_icons: GhFont,
}

#[repr(C)]
struct GhTextures {
    user: *mut c_void,
    create: extern "C" fn(*mut c_void, c_int, c_int, *const u8) -> u64,
    update: extern "C" fn(*mut c_void, u64, c_int, c_int, c_int, c_int, *const u8),
    destroy: extern "C" fn(*mut c_void, u64),
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GhVert {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    col: u32,
}

#[repr(C)]
struct GhCmd {
    tex: u64,
    clip: [f32; 4],
    first: u32,
    count: u32,
}

#[repr(C)]
struct GhFrame {
    verts: *const GhVert,
    nverts: u32,
    idx: *const u32,
    nidx: u32,
    cmds: *const GhCmd,
    ncmds: u32,
}

#[repr(C)]
struct GhGame {
    id: [c_char; 16],
    name: [c_char; 64],
    installed: c_int,
}

#[repr(C)]
struct GhCommand {
    kind: c_int,
    tier: c_int,
    xuid: u64,
    name: [c_char; 64],
    kind_of: [c_char; 64],
    session: [c_char; 256],
    scid: [c_char; 128],
}

const GH_RESUME: c_int = 1;
const GH_JOIN_GAME: c_int = 2;
const GH_SOUND: c_int = 3;
const GH_THEME: c_int = 4;
const GH_LOBBY: c_int = 5;
const GH_LAYOUT: c_int = 6;

unsafe extern "C" {
    fn guide_host_start(cfg: *const GhConfig) -> c_int;
    fn guide_host_set_session(on: c_int, server: *const c_char, xuid: u64, token: *const c_char, gamertag: *const c_char);
    fn guide_host_set_chat_link(on: c_int, port: u32, secret: *const u8);
    fn guide_host_set_theme(key: *const c_char);
    fn guide_host_set_layout(layout: c_int);
    fn guide_host_set_gamerpic(png: *const u8, len: usize);
    fn guide_host_pad(event: c_int);
    fn guide_host_char(codepoint: u32);
    fn guide_host_toggle();
    fn guide_host_open_community(tab: c_int);
    fn guide_host_open_lobbies(game: c_int);
    fn guide_host_set_fh3_lobbies(json: *const c_char, error: *const c_char);
    fn guide_host_wants_fh3_lobbies() -> c_int;
    fn guide_host_set_online(fh2: i64, fh3: i64);
    fn guide_host_fh3_lobby_done(ok: c_int, message: *const c_char, cancel: c_int, new_lobby: c_int);
    fn guide_host_set_games(games: *const GhGame, n: c_int);
    fn guide_host_set_game_logo(id: *const c_char, png: *const u8, len: usize);
    fn guide_host_open_profile(xuid: u64);
    fn guide_host_pointer(x: f32, y: f32, moved: c_int, click: c_int, wheel: c_int);
    fn guide_host_is_open() -> c_int;
    fn guide_host_typing() -> c_int;
    fn guide_host_busy() -> c_int;
    fn guide_host_frame(w: f32, h: f32, tex: *const GhTextures, out: *mut GhFrame) -> c_int;
    fn guide_host_take_command(out: *mut GhCommand) -> c_int;
    fn guide_host_set_hold(held: f32, top: f32);
    fn guide_host_hold_busy() -> c_int;
}

/// A pad event, as the Guide's PadEvent (guide.h) has them. While the Guide is closed only `Toggle` (Start held) opens it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Pad {
    Toggle = 0,
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Lt,
    Rt,
    L3,
    Start,
}

/// Where the Guide keeps its files and what it is called before the server says.
pub struct Config {
    /// The folder whose `data\bin` keeps the Guide's own files (theme, layout, notifications, voice, deleted messages): Azimuth's, so a
    /// choice made in the game's Guide is the dash's too. `data\bin` is made when it is not there.
    pub dir: PathBuf,
    /// The player's name until the server's profile says it.
    pub gamertag: String,
    /// One line of the Guide's log at a time; called from the Guide's network threads too.
    pub log: fn(&str),
}

/// The faces the Guide's words are drawn in, as TrueType (or OpenType) files' bytes: the dash's own. The Guide's icons (Material
/// Icons) are built in. A face not given falls back as the game's Guide falls back: `bold` to `text`, `one` to `text`, `one_bold` to
/// `bold`, `one_icons` to the Material icons. With no `text` at all: on Windows the game's Guide's own faces (Segoe UI from Windows' Fonts,
/// Game Bar's Segoe Sans Text and Xbox Fluent icons for the Xbox One look), elsewhere egui's own (Ubuntu Light).
#[derive(Clone, Debug, Default)]
pub struct Fonts {
    /// The words (Segoe UI, `segoeui.ttf`, in the game).
    pub text: Option<Vec<u8>>,
    /// Titles, the toasts' and the keyboard's keys (Segoe UI Bold, `segoeuib.ttf`).
    pub bold: Option<Vec<u8>>,
    /// The Xbox One toast's words (Game Bar's Segoe Sans Text, else Segoe UI Semibold, `seguisb.ttf`).
    pub one: Option<Vec<u8>>,
    /// The Xbox One guide's names (Game Bar's Segoe Sans Text Bold).
    pub one_bold: Option<Vec<u8>>,
    /// The Xbox One guide's icons (Game Bar's `XboxFluentGB2.ttf`).
    pub one_icons: Option<Vec<u8>>,
}

impl Fonts {
    /// What the Guide draws in when the dash gives nothing: on Windows nothing (the game's Guide's faces, from Windows), elsewhere egui's
    /// proportional face.
    fn or_default(mut self) -> Fonts {
        if !cfg!(windows) && self.text.is_none() {
            let defs = egui::FontDefinitions::default();
            let name = defs.families.get(&egui::FontFamily::Proportional).and_then(|f| f.first());
            self.text = name.and_then(|n| defs.font_data.get(n)).map(|d| (**d).as_ref().to_vec());
        }
        self
    }
}

/// The session Encore is signed in with (encore_core::session): the Guide's friends, invites and messages are asked with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// The server's base URL (http or https).
    pub server: String,
    pub xuid: u64,
    pub token: String,
    pub gamertag: String,
}

/// A toast's sound, as the game's Guide plays it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// A toast (a message, an invite, a friend online) or an achievement.
    Toast,
    Rare,
    Mythic,
}

/// The dash's file (its sound pack's, as the dash's own HUD and Guide screens play them) for the Guide's sound `sfx` (sfx.h's Sfx: HudOpen,
/// HudClose, BladeOpen, BladeSwitch1..4, Focus, InactiveFocus, Select, InactiveSelect, Back, TabSwitch, KeyFocus, KeySelect, Notify).
/// BladeOpen goes with HudOpen and Notify with a toast's own sound, so neither has one here.
fn guide_sound(sfx: c_int) -> Option<&'static str> {
    Some(match sfx {
        0 => "xam/HUD_open",
        1 => "xam/HUD_close",
        3..=6 | 12 => "xam/tab_Switch",
        7 => "xam/btn_focusG",
        8 => "xam/btn_InactiveFocus",
        9 => "xam/btn_selectG",
        10 => "xam/btn_InactiveSelect",
        11 => "xam/btn_backG",
        13 => "xam/vk_Focus",
        14 => "xam/vk_Select",
        _ => return None,
    })
}

/// What the Guide asks of the dash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DashCommand {
    /// The game's row on the Guide's first blade ("Forza Horizon 2", Now playing) was chosen; the Guide has closed.
    Resume,
    /// A place is held for the player in someone's game (an accepted game invite, or Join Session In Progress on their card): the dash
    /// starts Play. `kind`: the lobby's kind (the session's template), `session` and `scid` the session's name and service
    /// configuration where the server gave them. `fh3`: the seat is in a Forza Horizon 3 lobby (the Guide's Lobbies), which Forza
    /// Horizon 3's Play takes.
    JoinGame {
        fh3: bool,
        xuid: u64,
        gamertag: String,
        kind: String,
        session: String,
        scid: String,
    },
    /// A toast started: its sound.
    Sound(Tone),
    /// The Guide's own sound (opening, closing, a blade, a row's focus, a choice, back): the dash's pack's file of it (`xam/HUD_open`,
    /// as the dash's own HUD plays them), in the Xbox 360 theme and the Encore look.
    GuideSound(&'static str),
    /// A theme was chosen on the Guide's Theme page (its key, theme.cpp): the dash's colour.
    Theme(String),
    /// A seat in Forza Horizon 3's lobbies, which the dash asks of the FH3MP server and answers with `fh3_lobby_done`.
    Fh3Lobby(Fh3LobbyAsk),
    /// A layout was chosen on the Guide's Settings > System: the dash's Theme.
    Layout(Layout),
}

/// A game the launcher knows, for the Guide's Games page (Achievements, over the dash).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameEntry {
    /// The launcher's game ids: "fh2", "fh3", "fh", "fm4", "fm5", "fm6".
    pub id: String,
    pub name: String,
    /// The package is on this PC.
    pub installed: bool,
    /// The package's logo, `<game folder>\Mount\Logo.png`, as the PNG's bytes: None when the package has none (the Guide draws the game's
    /// initials in a tile instead).
    pub logo: Option<Vec<u8>>,
}

/// What the Guide's Lobbies asks of Forza Horizon 3's lobby server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fh3LobbyAsk {
    /// A seat in the lobby with this id.
    Hold(String),
    /// A seat in a new lobby of this kind ("freeroam", or "roadtrip": Online Adventure).
    HoldNew(String),
    /// Let the seat go.
    Cancel,
}

/// How the Guide is laid out (theme.h theme_layout), the same three as the dash's Theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// The Xbox 360's blades (the dash's `360`).
    X360 = 0,
    /// The Xbox One's panel (`xb1`).
    XboxOne = 1,
    /// The Encore look, the design canvas' own (`encore`).
    Encore = 2,
}

static STARTED: AtomicBool = AtomicBool::new(false);
static LOG: OnceLock<fn(&str)> = OnceLock::new();

extern "C" fn log_line(line: *const c_char) {
    if line.is_null() {
        return;
    }
    if let Some(f) = LOG.get() {
        // SAFETY: the Guide passes a NUL-terminated line that lives for the call
        f(&unsafe { CStr::from_ptr(line) }.to_string_lossy());
    }
}

/// The Guide. One per process (its C++ side is one Guide with one network worker); every call from the dash's UI thread.
pub struct Guide {
    textures: HashMap<u64, TextureHandle>,
    next_texture: u64,
}

/// What a frame's texture calls reach: the dash's egui and the Guide's textures.
struct TexUser<'a> {
    ctx: &'a Context,
    map: &'a mut HashMap<u64, TextureHandle>,
    next: &'a mut u64,
}

fn image(w: c_int, h: c_int, rgba: *const u8) -> ColorImage {
    let (w, h) = (w.max(0) as usize, h.max(0) as usize);
    // SAFETY: the Guide hands w * h RGBA pixels that live for the call
    let px = unsafe { std::slice::from_raw_parts(rgba, w * h * 4) };
    ColorImage::from_rgba_unmultiplied([w, h], px)
}

extern "C" fn tex_create(user: *mut c_void, w: c_int, h: c_int, rgba: *const u8) -> u64 {
    // SAFETY: user is the TexUser of the guide_host_frame call this runs inside
    let u = unsafe { &mut *(user as *mut TexUser) };
    *u.next += 1;
    let id = *u.next;
    let handle = u
        .ctx
        .load_texture(format!("encore-guide-{id}"), image(w, h, rgba), TextureOptions::LINEAR);
    u.map.insert(id, handle);
    id
}

extern "C" fn tex_update(user: *mut c_void, id: u64, x: c_int, y: c_int, w: c_int, h: c_int, rgba: *const u8) {
    // SAFETY: as tex_create
    let u = unsafe { &mut *(user as *mut TexUser) };
    if let Some(t) = u.map.get_mut(&id) {
        t.set_partial([x.max(0) as usize, y.max(0) as usize], image(w, h, rgba), TextureOptions::LINEAR);
    }
}

extern "C" fn tex_destroy(user: *mut c_void, id: u64) {
    // SAFETY: as tex_create
    let u = unsafe { &mut *(user as *mut TexUser) };
    u.map.remove(&id);
}

fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

fn text(chars: &[c_char]) -> String {
    let bytes: Vec<u8> = chars.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The longest answer the Guide takes (WinHTTP's Guide stops reading at 4 MB), and how long a request may take (WinHTTP's: 5 s to
/// connect, 8 s to answer).
#[cfg(feature = "core-http")]
const HTTP_LIMIT: u64 = 8 << 20;
#[cfg(feature = "core-http")]
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

/// net.cpp's requests (dash_host.h GhHttp) through the launcher's own HTTP client (encore_core::api: its proxy and certificate
/// handling, IPv4, its User-Agent), on the Guide's network thread. A refusal comes back with its status and body, as WinHTTP hands them
/// to the game's Guide.
#[cfg(feature = "core-http")]
#[allow(clippy::too_many_arguments)]
extern "C" fn http_request(
    method: *const c_char,
    base: *const c_char,
    path: *const c_char,
    token: *const c_char,
    body: *const u8,
    body_len: usize,
    out: *mut c_void,
    put: extern "C" fn(*mut c_void, *const u8, usize),
    err: *mut c_char,
    err_cap: usize,
) -> c_int {
    let said = |why: &str| {
        if !err.is_null() && err_cap > 0 {
            let n = why.len().min(err_cap - 1);
            // SAFETY: err has err_cap bytes (dash_host.cpp)
            unsafe {
                std::ptr::copy_nonoverlapping(why.as_ptr(), err as *mut u8, n);
                *err.add(n) = 0;
            }
        }
        0
    };
    let answer = std::panic::catch_unwind(|| {
        // SAFETY: NUL-terminated strings and body_len bytes from net.cpp that live for the call
        let s = |p: *const c_char| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        let (method, base, path, token) = (s(method), s(base), s(path), s(token));
        let body = (body_len > 0).then(|| unsafe { std::slice::from_raw_parts(body, body_len) });
        let api = encore_core::api::Api::new(&base, true).map_err(|e| e.to_string())?;
        api.call_status(
            &method,
            &path,
            body.map(|b| (b, "application/json")),
            (!token.is_empty()).then_some(token.as_str()),
            HTTP_LIMIT,
            HTTP_TIMEOUT,
        )
        .map_err(|e| e.to_string())
    });
    match answer {
        Ok(Ok((status, payload))) => {
            put(out, payload.as_ptr(), payload.len());
            c_int::from(status.max(1))
        }
        Ok(Err(why)) => said(&why),
        Err(_) => said("the request failed inside Encore"),
    }
}

impl Guide {
    /// Starts the Guide with the faces it draws its words in by default (`Fonts::default()`): its fonts, theme and settings from
    /// `cfg.dir`, its network worker and its chat link's thread, with no session and no link until given. None when this process already
    /// started it.
    pub fn start(cfg: Config) -> Option<Guide> {
        Guide::start_with_fonts(cfg, Fonts::default())
    }

    /// `start` with the dash's own faces (see `Fonts`).
    pub fn start_with_fonts(cfg: Config, fonts: Fonts) -> Option<Guide> {
        if STARTED.swap(true, Ordering::SeqCst) {
            return None;
        }
        let _ = LOG.set(cfg.log);
        let _ = std::fs::create_dir_all(cfg.dir.join("data").join("bin"));
        let dir = path_chars(&cfg.dir);
        let tag = cstring(&cfg.gamertag);
        let fonts = fonts.or_default();
        #[cfg(feature = "core-http")]
        let http: Option<GhHttp> = Some(http_request);
        #[cfg(not(feature = "core-http"))]
        let http: Option<GhHttp> = None;
        let c = GhConfig {
            dir: dir.as_ptr(),
            gamertag: tag.as_ptr(),
            log: Some(log_line),
            http,
            text: GhFont::of(&fonts.text),
            bold: GhFont::of(&fonts.bold),
            one: GhFont::of(&fonts.one),
            one_bold: GhFont::of(&fonts.one_bold),
            one_icons: GhFont::of(&fonts.one_icons),
        };
        // SAFETY: c and the strings and faces it points at live for the call; the host copies them
        unsafe { guide_host_start(&c) };
        Some(Guide {
            textures: HashMap::new(),
            next_texture: 0,
        })
    }

    /// The session Encore is signed in with, or None (signed out: the Guide asks the server nothing). Any time after start; a new one
    /// replaces the old at once (Play signs in afresh and the old token stops working).
    pub fn set_session(&mut self, s: Option<&Session>) {
        match s {
            Some(s) => {
                let (server, token, tag) = (cstring(&s.server), cstring(&s.token), cstring(&s.gamertag));
                // SAFETY: the strings live for the call; the host copies them
                unsafe { guide_host_set_session(1, server.as_ptr(), s.xuid, token.as_ptr(), tag.as_ptr()) };
            }
            // SAFETY: no pointers are read when off
            None => unsafe { guide_host_set_session(0, std::ptr::null(), 0, std::ptr::null(), std::ptr::null()) },
        }
    }

    /// The chat link Encore serves (its port and this run's secret), or None while a game Encore started holds it: the dash's Guide
    /// then lets go of the link (BYE) and does not try again until it is given back.
    pub fn set_chat_link(&mut self, link: Option<(u16, [u8; 32])>) {
        match link {
            // SAFETY: the secret is 32 bytes that live for the call
            Some((port, secret)) => unsafe { guide_host_set_chat_link(1, u32::from(port), secret.as_ptr()) },
            // SAFETY: no pointer is read when off
            None => unsafe { guide_host_set_chat_link(0, 0, std::ptr::null()) },
        }
    }

    /// The player's own picture as a PNG, or None.
    pub fn set_gamerpic(&mut self, png: Option<&[u8]>) {
        let png = png.unwrap_or(&[]);
        // SAFETY: the bytes live for the call; the host decodes them at once
        unsafe { guide_host_set_gamerpic(png.as_ptr(), png.len()) };
    }

    /// The Guide's theme (a theme.cpp key: the dash's colour, `encore` being the Guide's `fh2mp`): the Guide over the dash wears the
    /// dash's colour, whatever the game's Guide has chosen.
    pub fn set_theme(&mut self, key: &str) {
        let Ok(k) = CString::new(key) else { return };
        // SAFETY: k is a NUL-terminated string that lives for the call
        unsafe { guide_host_set_theme(k.as_ptr()) };
    }

    /// How the Guide is laid out: the dash's Theme, which the Guide over the dash follows whatever the game's Guide has chosen.
    pub fn set_layout(&mut self, layout: Layout) {
        // SAFETY: plain call
        unsafe { guide_host_set_layout(layout as c_int) };
    }

    pub fn pad(&mut self, e: Pad) {
        // SAFETY: plain call
        unsafe { guide_host_pad(e as c_int) };
    }

    /// A typed character while the Guide's keyboard is up (`typing`): '\u{8}' backspace, '\r' done.
    pub fn type_char(&mut self, c: char) {
        // SAFETY: plain call
        unsafe { guide_host_char(c as u32) };
    }

    /// Start held (or Home): opens the Guide on its blades, or closes it.
    pub fn toggle(&mut self) {
        // SAFETY: plain call
        unsafe { guide_host_toggle() };
    }

    /// Opens the Guide on Community's Friends tab, which is then the Guide's only page: B closes the Guide, back to the dash (a screen
    /// opened from it goes back to it first).
    pub fn open_friends(&mut self) {
        // SAFETY: plain call
        unsafe { guide_host_open_community(1) };
    }

    /// Opens the Guide on Messages, its only page: B closes the Guide, back to the dash.
    pub fn open_messages(&mut self) {
        // SAFETY: plain call
        unsafe { guide_host_open_community(2) };
    }

    /// Opens the Guide on Lobbies (the dash's Lobbies tiles), on Forza Horizon 3's tab (`fh3`, once its lobbies were given) or Forza
    /// Horizon 2's; its only page: B closes the Guide, back to the dash.
    pub fn open_lobbies(&mut self, fh3: bool) {
        // SAFETY: plain call
        unsafe { guide_host_open_lobbies(fh3 as c_int) };
    }

    /// Forza Horizon 3's lobbies as the FH3MP server listed them (its `/fh3mp/v1/lobbies` JSON), or why they could not be read: the
    /// Guide's Lobbies then has a tab per game.
    pub fn set_fh3_lobbies(&mut self, lobbies: Result<&str, &str>) {
        let (json, error) = match lobbies {
            Ok(j) => (CString::new(j).ok(), None),
            Err(e) => (None, CString::new(e).ok()),
        };
        let ptr = |c: &Option<CString>| c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        // SAFETY: NUL-terminated strings or null, read during the call
        unsafe { guide_host_set_fh3_lobbies(ptr(&json), ptr(&error)) };
    }

    /// Players online by game (Forza Horizon 2, Forza Horizon 3) as the servers last said, None unknown: the Lobbies page's tabs say them.
    pub fn set_online(&mut self, online: [Option<i64>; 2]) {
        // SAFETY: plain call
        unsafe { guide_host_set_online(online[0].unwrap_or(-1), online[1].unwrap_or(-1)) };
    }

    /// Forza Horizon 3's tab of the Guide's Lobbies is on screen: its lobbies are to be read while it is.
    pub fn wants_fh3_lobbies(&self) -> bool {
        // SAFETY: plain call
        unsafe { guide_host_wants_fh3_lobbies() != 0 }
    }

    /// The end of a `Fh3Lobby` ask: Ok, or the server's words. `cancel`: it was a seat let go; `new_lobby`: the seat held is in a new
    /// lobby.
    pub fn fh3_lobby_done(&mut self, r: Result<(), &str>, cancel: bool, new_lobby: bool) {
        let msg = CString::new(r.err().unwrap_or("")).unwrap_or_default();
        // SAFETY: a NUL-terminated string, read during the call
        unsafe { guide_host_fh3_lobby_done(r.is_ok() as c_int, msg.as_ptr(), cancel as c_int, new_lobby as c_int) };
    }

    /// The games the launcher knows (give them again when they change): the Guide's Games blade then has Achievements lead to the Games
    /// page, which lists them with their logos (drawn at the next frame); without any that row is greyed.
    pub fn set_games(&mut self, games: &[GameEntry]) {
        /// `text` into `out`, cut to leave a NUL at its end.
        fn fill<T: Copy>(out: &mut [T], text: impl IntoIterator<Item = T>) {
            let room = out.len() - 1;
            for (slot, c) in out.iter_mut().take(room).zip(text) {
                *slot = c;
            }
        }
        let list: Vec<GhGame> = games
            .iter()
            .map(|g| {
                // SAFETY: GhGame is plain data (integers and arrays of them): all zero is valid, and empty
                let mut e: GhGame = unsafe { std::mem::zeroed() };
                fill(&mut e.id, g.id.bytes().map(|b| b as c_char));
                fill(&mut e.name, g.name.bytes().map(|b| b as c_char));
                e.installed = c_int::from(g.installed);
                e
            })
            .collect();
        // SAFETY: the array lives for the call; the host copies what it keeps
        unsafe { guide_host_set_games(list.as_ptr(), list.len() as c_int) };
        for g in games {
            let Ok(id) = CString::new(g.id.as_str()) else { continue };
            let png = g.logo.as_deref().unwrap_or_default();
            // SAFETY: a NUL-terminated id and the bytes, both read during the call (the host decodes the PNG at once)
            unsafe { guide_host_set_game_logo(id.as_ptr(), png.as_ptr(), png.len()) };
        }
    }

    /// Opens the Guide on a player's card alone (B closes the Guide), as the 360's gamercard was the Guide's; a player the friend list
    /// does not have is asked of the server.
    pub fn open_profile(&mut self, xuid: u64) {
        // SAFETY: plain call
        unsafe { guide_host_open_profile(xuid) };
    }

    /// The mouse over the Guide, at `pos` in the dash's points (the window's, as `paint`'s `rect` has them): `moved` focuses the row
    /// under it, `click` (the left button) presses what is under it, `wheel` notches (up > 0) move the focus. Only while it is open.
    pub fn pointer(&mut self, ctx: &Context, rect: Rect, pos: Pos2, moved: bool, click: bool, wheel: i32) {
        let ppp = ctx.pixels_per_point();
        let p = (pos - rect.min) * ppp;
        // SAFETY: plain call
        unsafe { guide_host_pointer(p.x, p.y, c_int::from(moved), c_int::from(click), wheel) };
    }

    pub fn is_open(&self) -> bool {
        // SAFETY: plain call
        unsafe { guide_host_is_open() != 0 }
    }

    /// The Guide's keyboard is up: typed characters go to `type_char`.
    pub fn typing(&self) -> bool {
        // SAFETY: plain call
        unsafe { guide_host_typing() != 0 }
    }

    /// How long Start has been held toward the Guide's hold, in seconds (None: it is not): the hold ring fills in the window's top
    /// right corner while it is, at the next `paint`, under the top `clear` points (the window's buttons). Call it every frame.
    pub fn set_hold(&mut self, ctx: &Context, held: Option<f32>, clear: f32) {
        // SAFETY: plain call
        unsafe { guide_host_set_hold(held.unwrap_or(-1.0), clear * ctx.pixels_per_point()) };
    }

    /// Something of the Guide is on screen (the Guide, a toast, the hold ring) or still moving.
    pub fn busy(&self) -> bool {
        // SAFETY: plain call
        unsafe { guide_host_busy() != 0 || guide_host_hold_busy() != 0 }
    }

    /// What the Guide asked of the dash since the last call.
    pub fn take_commands(&mut self) -> Vec<DashCommand> {
        let mut out = Vec::new();
        loop {
            // SAFETY: GhCommand is plain data the host fills
            let mut c: GhCommand = unsafe { std::mem::zeroed() };
            // SAFETY: c is a GhCommand to fill
            if unsafe { guide_host_take_command(&mut c) } == 0 {
                break;
            }
            out.push(match c.kind {
                GH_RESUME => DashCommand::Resume,
                GH_JOIN_GAME => DashCommand::JoinGame {
                    fh3: c.tier == 1,
                    xuid: c.xuid,
                    gamertag: text(&c.name),
                    kind: text(&c.kind_of),
                    session: text(&c.session),
                    scid: text(&c.scid),
                },
                GH_SOUND if c.tier >= 10 => match guide_sound(c.tier - 10) {
                    Some(name) => DashCommand::GuideSound(name),
                    None => continue,
                },
                GH_SOUND => DashCommand::Sound(match c.tier {
                    1 => Tone::Rare,
                    2 => Tone::Mythic,
                    _ => Tone::Toast,
                }),
                GH_THEME => DashCommand::Theme(text(&c.name)),
                GH_LOBBY => DashCommand::Fh3Lobby(match (c.tier, text(&c.session)) {
                    (1, _) => Fh3LobbyAsk::Cancel,
                    (_, id) if id.is_empty() => Fh3LobbyAsk::HoldNew(text(&c.kind_of)),
                    (_, id) => Fh3LobbyAsk::Hold(id),
                }),
                GH_LAYOUT => DashCommand::Layout(match c.tier {
                    1 => Layout::XboxOne,
                    2 => Layout::Encore,
                    _ => Layout::X360,
                }),
                _ => continue,
            });
        }
        out
    }

    /// One frame of the Guide over `rect` (the dash's whole window, as the game's Guide has the game's): takes what the server sent,
    /// answers what the Guide asked, and when the Guide or a toast is on screen paints it with `painter`, at the window's own pixels
    /// (the Guide's text is rasterised at the size it is shown). Call it every frame of the dash, open or not: toasts come while it is
    /// closed. It asks egui for the next frame (at once while something moves, else in half a second, to look for what arrived).
    pub fn paint(&mut self, ctx: &Context, painter: &Painter, rect: Rect) {
        let ppp = ctx.pixels_per_point();
        let mut frame = GhFrame {
            verts: std::ptr::null(),
            nverts: 0,
            idx: std::ptr::null(),
            nidx: 0,
            cmds: std::ptr::null(),
            ncmds: 0,
        };
        let drew = {
            let mut user = TexUser {
                ctx,
                map: &mut self.textures,
                next: &mut self.next_texture,
            };
            let tex = GhTextures {
                user: &mut user as *mut TexUser as *mut c_void,
                create: tex_create,
                update: tex_update,
                destroy: tex_destroy,
            };
            // SAFETY: tex and its user live for the call; the frame's lists stay valid until the next guide_host_frame
            unsafe { guide_host_frame(rect.width() * ppp, rect.height() * ppp, &tex, &mut frame) != 0 }
        };
        if drew {
            self.paint_frame(&frame, painter, rect, ppp);
        }
        if self.busy() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    /// Dear ImGui's lists as egui meshes: one per command (its texture, its clip rectangle), with the vertices it uses.
    fn paint_frame(&self, f: &GhFrame, painter: &Painter, rect: Rect, ppp: f32) {
        // SAFETY: the host's arrays of the lengths it gave, valid until its next frame
        let (verts, idx, cmds) = unsafe {
            (
                std::slice::from_raw_parts(f.verts, f.nverts as usize),
                std::slice::from_raw_parts(f.idx, f.nidx as usize),
                std::slice::from_raw_parts(f.cmds, f.ncmds as usize),
            )
        };
        let at = |x: f32, y: f32| -> Pos2 { rect.min + vec2(x, y) / ppp };
        // the vertex's place in the mesh being made, and which command made it
        let (mut local, mut made_by) = (vec![0u32; verts.len()], vec![u32::MAX; verts.len()]);
        for (n, c) in cmds.iter().enumerate() {
            let Some(texture) = self.textures.get(&c.tex).map(TextureHandle::id) else {
                continue;
            };
            let (first, end) = (c.first as usize, (c.first as usize + c.count as usize).min(idx.len()));
            if first >= end {
                continue;
            }
            let mut mesh = Mesh::with_texture(texture);
            for &i in &idx[first..end] {
                let i = i as usize;
                let Some(v) = verts.get(i) else { continue };
                if made_by[i] != n as u32 {
                    made_by[i] = n as u32;
                    local[i] = mesh.vertices.len() as u32;
                    let [r, g, b, a] = v.col.to_le_bytes();
                    mesh.vertices.push(Vertex {
                        pos: at(v.x, v.y),
                        uv: pos2(v.u, v.v),
                        color: Color32::from_rgba_unmultiplied(r, g, b, a),
                    });
                }
                mesh.indices.push(local[i]);
            }
            let clip = Rect::from_min_max(at(c.clip[0], c.clip[1]), at(c.clip[2], c.clip[3])).intersect(painter.clip_rect());
            if clip.is_positive() && mesh.indices.len() >= 3 {
                painter.with_clip_rect(clip).add(Shape::mesh(mesh));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Mutex;
    use std::time::Instant;

    /// The one Guide of the test process, started once; the tests take turns with it.
    fn guide() -> std::sync::MutexGuard<'static, Guide> {
        static G: OnceLock<Mutex<Guide>> = OnceLock::new();
        let g = G.get_or_init(|| {
            let dir = std::env::temp_dir().join(format!("encore-guide-test-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let g = Guide::start(Config {
                dir: dir.clone(),
                gamertag: "Tester".into(),
                log: |_| {},
            })
            .expect("the first start");
            assert!(dir.join("data").join("bin").is_dir());
            Mutex::new(g)
        });
        g.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The next connection to `l` within `secs`, or None.
    fn accept(l: &TcpListener, secs: f32) -> Option<TcpStream> {
        l.set_nonblocking(true).unwrap();
        let until = Instant::now() + Duration::from_secs_f32(secs);
        while Instant::now() < until {
            if let Ok((s, _)) = l.accept() {
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                return Some(s);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    /// One chat link frame (u32 LE length of type and payload, u16 LE type, payload), or None at the stream's end.
    fn frame(s: &mut TcpStream) -> Option<(u16, Vec<u8>)> {
        let mut len = [0u8; 4];
        s.read_exact(&mut len).ok()?;
        let mut body = vec![0u8; u32::from_le_bytes(len) as usize];
        s.read_exact(&mut body).ok()?;
        Some((u16::from_le_bytes([body[0], body[1]]), body[2..].to_vec()))
    }

    /// HELLO (1): version 2, the secret, the pid, the player. -> the player.
    fn hello(s: &mut TcpStream, secret: &[u8; 32]) -> u64 {
        let (t, p) = frame(s).expect("HELLO");
        assert_eq!(t, 1);
        assert_eq!(&p[0..2], &2u16.to_le_bytes());
        assert_eq!(&p[2..34], secret);
        assert_eq!(u32::from_le_bytes(p[34..38].try_into().unwrap()), std::process::id());
        u64::from_le_bytes(p[38..46].try_into().unwrap())
    }

    /// The dash's chat link: the Guide connects to the port it is given with the secret and the session's player; None says BYE 1 and
    /// it does not come back until given again; another player signed in connects anew with that player.
    #[test]
    fn the_dash_gives_the_chat_link_and_takes_it_back() {
        let mut g = guide();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let secret: [u8; 32] = std::array::from_fn(|i| i as u8 + 1);
        let me = 0x0009_0000_0000_0d01u64;
        let session = |xuid| Session {
            server: "http://127.0.0.1:9".into(),
            xuid,
            token: "test-token".into(),
            gamertag: "Tester".into(),
        };
        g.set_session(Some(&session(me)));
        g.set_chat_link(Some((port, secret)));
        let mut s = accept(&l, 5.0).expect("the Guide connects");
        assert_eq!(hello(&mut s, &secret), me);
        // WELCOME (2): version 2, DMs end to end, the player
        let mut w = vec![13, 0, 0, 0, 2, 0, 2, 0, 1];
        w.extend_from_slice(&me.to_le_bytes());
        s.write_all(&w).unwrap();

        g.set_chat_link(None);
        let mut bye = None;
        while let Some((t, p)) = frame(&mut s) {
            if t == 9 {
                bye = Some(p[0]);
            }
        }
        assert_eq!(bye, Some(1), "BYE 1 when the dash takes the link back");
        assert!(accept(&l, 1.5).is_none(), "not tried again while there is no link");

        g.set_chat_link(Some((port, secret)));
        let mut s = accept(&l, 5.0).expect("back when given again");
        assert_eq!(hello(&mut s, &secret), me);

        let other = 0x0009_0000_0000_0d03u64;
        g.set_session(Some(&session(other)));
        let mut s2 = accept(&l, 5.0).expect("another player: connected anew");
        assert_eq!(hello(&mut s2, &secret), other);
        drop(s);
        g.set_chat_link(None);
        g.set_session(None);
    }

    /// One HTTP request as it reached `s`: its request line and headers, lowercase.
    #[cfg(feature = "core-http")]
    fn http_head(s: &mut TcpStream) -> String {
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") && s.read_exact(&mut b).is_ok() {
            head.push(b[0]);
        }
        String::from_utf8_lossy(&head).to_lowercase()
    }

    /// The Guide's network worker asks the server the dash's session names through the launcher's HTTP client (net.cpp's requests in
    /// Rust, encore_core::api): GET /v1/community with the session's token, then the invites.
    #[cfg(feature = "core-http")]
    #[test]
    fn the_guide_asks_the_server_through_encores_http_client() {
        let mut g = guide();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        g.set_session(Some(&Session {
            server: format!("http://127.0.0.1:{port}"),
            xuid: 0x0009_0000_0000_0d01,
            token: "http-token".into(),
            gamertag: "Tester".into(),
        }));
        let mut seen = Vec::new();
        while seen.len() < 2 {
            let Some(mut s) = accept(&l, 8.0) else { break };
            let head = http_head(&mut s);
            assert!(head.contains("authorization: bearer http-token\r\n"), "the session's token: {head}");
            let line = head.lines().next().unwrap_or("").to_string();
            let body = if line.starts_with("get /v1/community ") {
                r#"{"me":{"xuid":"2533274790399233","gamertag":"Tester"},"friends":[],"chats":[]}"#
            } else {
                r#"{"invites":[]}"#
            };
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(answer.as_bytes()).unwrap();
            seen.push(line);
        }
        g.set_session(None);
        assert!(seen.first().is_some_and(|l| l.starts_with("get /v1/community http/1.1")), "{seen:?}");
        assert!(
            seen.get(1).is_some_and(|l| l.starts_with("get /v1/community/invites http/1.1")),
            "{seen:?}"
        );
    }

    /// The launcher gives the Guide its games with their logos (the PNG's bytes, none for a game without a package, and one that is not a
    /// PNG is none, not a crash), and the Games blade's Achievements row, over the dash, opens the page that lists them: B on that page
    /// goes back to the blade (the Guide stays open), where B closes it, as it closes the Guide on any page the dash opened it on. (What
    /// the page lists and how it draws is the C++ ui test's; here it is the C interface: the games, the logos, the page reached.)
    #[test]
    fn achievements_over_the_dash_opens_the_page_of_the_games_given() {
        let mut g = guide();
        if g.is_open() {
            g.toggle();
        }
        let game = |id: &str, name: &str, installed: bool, logo: Option<&[u8]>| GameEntry {
            id: id.into(),
            name: name.into(),
            installed,
            logo: logo.map(<[u8]>::to_vec),
        };
        let long = "Forza Motorsport 6 Apex with a name that is far longer than the 63 bytes the Guide keeps of one";
        g.set_games(&[
            game("fh2", "Forza Horizon 2", true, Some(b"\x89PNG not really a PNG")),
            game("fh3", "Forza Horizon 3", true, None),
            game("fh", "Forza Horizon", false, None),
            game("fm4", "Forza Motorsport 4", false, None),
            game("fm5", "Forza Motorsport 5", false, None),
            game("fm6", long, false, None),
        ]);
        let _ = g.take_commands();
        g.pad(Pad::Toggle);
        // the Games blade (a Guide another test left on a blade further right is taken left by the extra presses), then Achievements
        for p in [Pad::Lb, Pad::Lb, Pad::Lb, Pad::Up, Pad::Up, Pad::Down, Pad::A, Pad::B] {
            g.pad(p);
        }
        assert!(
            g.is_open(),
            "A on Achievements opens the page of games, and B on it goes back to the blade, not out of the Guide"
        );
        g.pad(Pad::B);
        assert!(!g.is_open(), "B on the blade closes the Guide the dash opened");
        let asked = g.take_commands();
        assert!(
            !asked.iter().any(|c| matches!(c, DashCommand::Resume | DashCommand::JoinGame { .. })),
            "{asked:?}"
        );
    }

    /// On a PC the game has not run on there is no Achievements unlock file (the test's folder has none), and the dash's Guide asks the
    /// server for the signed-in player's own list (GET /v1/community/player/<xuid>/achievements), which its Achievements page then lists;
    /// a dash used before its first Play showed that row greyed. (The Guide's requests go through the launcher's HTTP client, the crate's
    /// default feature, or WinHTTP on Windows.)
    #[test]
    fn the_guide_asks_for_the_players_own_achievements_when_the_game_has_not_run_here() {
        let mut g = guide();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let xuid = 0x0009_0000_0000_0d05u64;
        g.set_session(Some(&Session {
            server: format!("http://127.0.0.1:{port}"),
            xuid,
            token: "ach-token".into(),
            gamertag: "Tester".into(),
        }));
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let want = format!("get /v1/community/player/{xuid}/achievements http/1.1");
        let mut seen: Vec<String> = Vec::new();
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until && !seen.iter().any(|l| l.starts_with(&want)) {
            // a frame: the host asks what it wants of the server as it draws
            let mut out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let painter = ctx.layer_painter(egui::LayerId::background());
                    g.paint(ctx, &painter, screen);
                },
            );
            out.textures_delta.clear();
            let Some(mut s) = accept(&l, 0.3) else { continue };
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && s.read_exact(&mut b).is_ok() {
                head.push(b[0]);
            }
            let head = String::from_utf8_lossy(&head).to_lowercase();
            let line = head.lines().next().unwrap_or("").to_string();
            let body = if line.starts_with("get /v1/community ") {
                r#"{"me":{"xuid":"2533274790399237","gamertag":"Tester"},"friends":[],"chats":[]}"#.to_string()
            } else if line.contains("/achievements ") {
                format!(r#"{{"xuid":{xuid},"unlocked":{{"welcome_festival":"2026-09-01 10:00:00 UTC"}},"count":1,"gamerscore":10}}"#)
            } else {
                r#"{"invites":[]}"#.to_string()
            };
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(answer.as_bytes()).unwrap();
            seen.push(line);
        }
        g.set_session(None);
        assert!(seen.iter().any(|l| l.starts_with(&want)), "the player's own list was asked for: {seen:?}");
    }

    /// The Guide starts once per process with no session, opens on Friends, and a frame of it through egui is meshes on the Guide's own
    /// textures (Dear ImGui's font atlas, made through the texture calls), clipped to the window; it closes again with Start held.
    #[test]
    fn the_guide_draws_its_friends_page_through_egui() {
        let mut g = guide();
        assert!(
            Guide::start(Config {
                dir: std::env::temp_dir(),
                gamertag: "Again".into(),
                log: |_| {},
            })
            .is_none(),
            "one Guide per process"
        );
        assert!(!g.is_open());
        g.open_friends();
        assert!(g.is_open() && !g.typing());

        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let mut made = 0;
        let mut last = None;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_pass(input, |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                g.paint(ctx, &painter, screen);
            });
            made += out.textures_delta.set.len();
            // no renderer here to apply them
            out.textures_delta.clear();
            last = Some(out);
        }
        assert!(made >= 1, "the atlas was made through the texture calls");
        assert!(!g.textures.is_empty());
        let out = last.unwrap();
        let ours: Vec<egui::TextureId> = g.textures.values().map(TextureHandle::id).collect();
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let meshes: Vec<&Mesh> = prims
            .iter()
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => Some(m),
                _ => None,
            })
            .collect();
        let drawn: usize = meshes.iter().filter(|m| ours.contains(&m.texture_id)).map(|m| m.indices.len()).sum();
        assert!(drawn > 300, "the Guide's page in triangles on its own textures ({drawn} indices)");
        assert!(
            meshes
                .iter()
                .flat_map(|m| m.vertices.iter())
                .all(|v| v.pos.x >= -1.0 && v.pos.y >= -1.0 && v.pos.x <= 1281.0 && v.pos.y <= 721.0)
        );

        g.pad(Pad::Toggle);
        assert!(!g.is_open(), "Start held closes it");
        g.pad(Pad::A);
        assert!(!g.is_open(), "closed, only Start held opens it");
        g.pad(Pad::Toggle);
        assert!(g.is_open());
        g.toggle();
        assert!(!g.is_open());
        // only sounds: the toasts' and the Guide's own (open, close, the buttons pressed)
        assert!(
            g.take_commands()
                .iter()
                .all(|c| matches!(c, DashCommand::Sound(_) | DashCommand::GuideSound(_)))
        );
    }

    /// The dash opens the Guide on a page (Friends, Messages, Lobbies), and that page is the Guide's only one: B closes the Guide, back to
    /// the dash, as it does on a gamercard the game asked for. (B used to go to the Guide's menu over the dash, laid out wrong.) The
    /// Guide's menu is still what Start held opens, and B closes that too. (Not a player's card here: opening one asks the server about
    /// the player, and with no session yet that request waits for the next test's; the card's B is in guide/tests/ui_test.cpp.)
    #[test]
    fn b_on_a_page_the_dash_opened_closes_the_guide() {
        let mut g = guide();
        if g.is_open() {
            g.toggle();
        }
        type OpenOn = fn(&mut Guide);
        let pages: [(&str, OpenOn); 4] = [
            ("Friends", Guide::open_friends),
            ("Messages", Guide::open_messages),
            ("Lobbies", |g| g.open_lobbies(false)),
            ("Forza Horizon 3's Lobbies", |g| g.open_lobbies(true)),
        ];
        for (name, open) in pages {
            open(&mut g);
            assert!(g.is_open(), "{name}: the dash opened the Guide");
            g.pad(Pad::B);
            assert!(!g.is_open(), "{name}: B closes the Guide, back to the dash");
        }
        g.pad(Pad::Toggle);
        assert!(g.is_open(), "Start held opens the Guide's menu");
        g.pad(Pad::B);
        assert!(!g.is_open(), "B on the menu closes it");
    }

    /// Start held toward the hold with the Guide closed: the hold ring is drawn in the window's top right corner, on its own (a press too
    /// short to count draws nothing); let go, it fades and the Guide has nothing to draw again.
    #[test]
    fn start_held_draws_the_hold_ring_in_the_top_left_corner() {
        let mut g = guide();
        if g.is_open() {
            g.toggle();
        }
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let frame = |g: &mut Guide| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_pass(input, |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                g.paint(ctx, &painter, screen);
            });
            out.textures_delta.clear();
            let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
            prims
                .into_iter()
                .filter_map(|p| match p.primitive {
                    egui::epaint::Primitive::Mesh(m) => Some(m),
                    _ => None,
                })
                .flat_map(|m| m.vertices)
                .collect::<Vec<_>>()
        };
        // wait out whatever the other tests left on screen (a closing Guide, a toast)
        let until = Instant::now() + Duration::from_secs(8);
        while g.busy() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        g.set_hold(&ctx, Some(0.05), 0.0);
        assert!(!g.busy(), "a tap of Start shows nothing");
        g.set_hold(&ctx, Some(1.2), 0.0);
        assert!(g.busy());
        let verts = frame(&mut g);
        assert!(verts.len() > 100, "the ring in triangles ({})", verts.len());
        assert!(
            verts.iter().all(|v| v.pos.x > 1160.0 && v.pos.y < 120.0),
            "all of it in the top right corner"
        );
        g.set_hold(&ctx, None, 0.0);
        assert!(g.busy(), "let go: it fades");
        std::thread::sleep(Duration::from_millis(400));
        frame(&mut g);
        assert!(!g.busy(), "and is gone");
    }
}

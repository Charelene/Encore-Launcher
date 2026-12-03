//! Azimuth, the compatibility layer every game runs on: finding it, recognising the build, and reading and editing the little of its
//! configuration that matters (launcher/fh2mp_launcher/azimuth.py). What is one game's (its title id in `azimuth.ini`, its package, its
//! save folder) comes in as a `Title` from the game pack; the supported Azimuth build is shared by all of them.

use std::path::{Path, PathBuf};

use regex::bytes::Regex;

use crate::download::sha256_file;
use crate::paths::atomic_write;

pub const EXE: &str = "azimuth.exe";

/// The one Azimuth build this launcher supports (FH2MP's pinned combination, 2026-11-15).
pub const VERSION: &str = "1.0.4";
pub const EXE_SHA256: &str = "56d2c9cb6ccf3ae1836dee9676b64285f3a247efa2d12cf02c6c742696b3b092";
/// Azimuth 1.0.4's FFmpeg DLLs: it checks avcodec by hash at start and stops when an older install's data\bin is left under a newer exe
/// ("STOPPED SHAPE graph", #450); avutil is the same FFmpeg build.
pub const RUNTIME_FILES: &[(&str, &str)] = &[
    (
        "data/bin/avcodec-62.dll",
        "c439b47af4780a800ff20379bb313d0fd2902e8cadacaafacdb81813311394c7",
    ),
    (
        "data/bin/avutil-60.dll",
        "22a5a7c70ec3541ad5e50aa973c438b66de4516002c90e1caa396ef29e4153af",
    ),
];
/// The per-title helpers from the same installation.
pub const TLS_HELPERS: &[(&str, &str)] = &[
    ("azimuth-tls-1.dll", "c672413a9b068bbe789ecd6a5bd86c0548719e7e4bec72948fad9021f205107c"),
    ("azimuth-tls-2.dll", "dac7202cdf9643172b5100ab7ee83b126b24ceab58c7208501b22dd86732c547"),
];

/// One game as Azimuth knows it.
#[derive(Clone, Copy, Debug)]
pub struct Title {
    /// The id in `azimuth.ini` (`[title-<id>]`), lower case.
    pub id: &'static str,
    pub name: &'static str,
    /// `<Identity Name=...>` in the package's Mount/AppxManifest.xml.
    pub package: &'static str,
    /// The game exe inside the package.
    pub exe: &'static str,
}

/// Package names of the games we know, for saying which game a wrong folder holds.
pub const KNOWN_PACKAGES: &[(&str, &str)] = &[("Anthem", "Forza Horizon 2"), ("Opus", "Forza Horizon 3")];

// ---------------------------------------------------------------- azimuth.ini, edited without changing anything else

#[derive(Clone, Copy, Debug, PartialEq)]
enum Enc {
    Utf16,
    Utf8Bom,
    Utf8,
}

/// `data/azimuth.ini` as lines, written back in its own encoding (UTF-16 with a BOM as Azimuth writes it) and line endings.
#[derive(Clone, Debug)]
pub struct Ini {
    enc: Enc,
    nl: &'static str,
    lines: Vec<String>,
}

pub fn ini_path(folder: &Path) -> PathBuf {
    folder.join("data").join("azimuth.ini")
}

fn decode(raw: &[u8]) -> (Enc, String) {
    if raw.len() >= 2 && raw[..2] == [0xff, 0xfe] {
        let u: Vec<u16> = raw[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        (Enc::Utf16, String::from_utf16_lossy(&u))
    } else if raw.len() >= 2 && raw[..2] == [0xfe, 0xff] {
        let u: Vec<u16> = raw[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        (Enc::Utf16, String::from_utf16_lossy(&u))
    } else if raw.starts_with(&[0xef, 0xbb, 0xbf]) {
        (Enc::Utf8Bom, String::from_utf8_lossy(&raw[3..]).into_owned())
    } else {
        (Enc::Utf8, String::from_utf8_lossy(raw).into_owned())
    }
}

impl Ini {
    pub fn parse(raw: &[u8]) -> Ini {
        let (enc, text) = decode(raw);
        let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
        Ini {
            enc,
            nl,
            lines: text.split(nl).map(str::to_string).collect(),
        }
    }

    /// A new file as Azimuth would start one: UTF-16, CRLF, `[launcher]`.
    pub fn new_file() -> Ini {
        Ini {
            enc: Enc::Utf16,
            nl: "\r\n",
            lines: vec!["[launcher]".into(), String::new()],
        }
    }

    pub fn read(folder: &Path) -> std::io::Result<Ini> {
        Ok(Ini::parse(&std::fs::read(ini_path(folder))?))
    }

    pub fn bytes(&self) -> Vec<u8> {
        let text = self.lines.join(self.nl);
        match self.enc {
            Enc::Utf16 => [0xff, 0xfe].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
            Enc::Utf8Bom => [0xef, 0xbb, 0xbf].iter().copied().chain(text.bytes()).collect(),
            Enc::Utf8 => text.into_bytes(),
        }
    }

    pub fn write(&self, folder: &Path) -> std::io::Result<()> {
        let p = ini_path(folder);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        atomic_write(&p, &self.bytes(), 0o644, false)
    }

    pub fn has_section(&self, name: &str) -> bool {
        self.section(name).is_some()
    }

    fn section(&self, name: &str) -> Option<(usize, usize)> {
        let head = format!("[{}]", name.to_lowercase());
        let start = self.lines.iter().position(|l| l.trim().to_lowercase() == head)?;
        let end = (start + 1..self.lines.len())
            .find(|&i| self.lines[i].trim().starts_with('['))
            .unwrap_or(self.lines.len());
        Some((start, end))
    }

    /// The value of `key` in `[section]` (section name in any case).
    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        let (s, e) = self.section(section)?;
        self.lines[s + 1..e].iter().find_map(|l| {
            let t = l.trim();
            if t.starts_with(';') {
                return None;
            }
            let (k, v) = t.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
    }

    /// Sets `key` in `[section]`: in place when it is there, at the end of the section when not, a new section at the end of the file
    /// when the section is missing. -> whether anything changed.
    pub fn set(&mut self, section: &str, key: &str, value: &str) -> bool {
        let line = format!("{key}={value}");
        let Some((s, e)) = self.section(section) else {
            while self.lines.last().is_some_and(|l| l.is_empty()) {
                self.lines.pop();
            }
            self.lines.push(format!("[{section}]"));
            self.lines.push(line);
            self.lines.push(String::new());
            return true;
        };
        for l in &mut self.lines[s + 1..e] {
            if l.split('=').next().is_some_and(|k| k.trim() == key) && l.contains('=') {
                if *l == line {
                    return false;
                }
                *l = line;
                return true;
            }
        }
        // before the blank lines that end the section
        let mut at = e;
        while at > s + 1 && self.lines[at - 1].trim().is_empty() {
            at -= 1;
        }
        self.lines.insert(at, line);
        true
    }
}

// ---------------------------------------------------------------- the build

/// What an Azimuth folder holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub folder: PathBuf,
    pub found: bool,
    pub sha256: String,
    /// Read from the exe, for display; support is decided by the hash.
    pub version: String,
    pub supported: bool,
    /// azimuth.exe is the supported version with FH3MP's expansions list added (expansions_patched): its hash is not the released one,
    /// but its code and the other games' records are, so every game plays on it as on the released build.
    pub expansions: bool,
    /// Azimuth's own DLLs that are not the supported build's (relative paths): Azimuth would stop at start.
    pub runtime_bad: Vec<String>,
}

impl Info {
    /// The games play on this Azimuth: the supported build, as released or with the FH3 expansions list, and its own DLLs.
    pub fn playable(&self) -> bool {
        self.supported || (self.expansions && self.runtime_bad.is_empty())
    }
}

/// The section FH3MP's expansions installer (FH3MP tools/azimuth-dlc) appends to azimuth.exe 1.0.4: data only, Forza Horizon 3's
/// content-package list pointed at it (the code, and the other titles' records, stay as released).
pub const EXPANSIONS_SECTION: &[u8] = b".fh3dlc\0";

/// azimuth.exe in `folder` carries the FH3 expansions installer's section (its hash is then not the released one).
pub fn expansions_patched(folder: &Path) -> bool {
    use std::io::Read;
    let mut head = vec![0u8; 4096];
    std::fs::File::open(folder.join(EXE))
        .and_then(|mut f| f.read(&mut head))
        .is_ok_and(|n| head[..n].windows(EXPANSIONS_SECTION.len()).any(|w| w == EXPANSIONS_SECTION))
}

/// Looks at an Azimuth folder: is azimuth.exe there, is it the supported build, are its own DLLs that build's.
pub fn inspect(folder: &Path) -> Info {
    let mut info = Info {
        folder: folder.to_path_buf(),
        ..Default::default()
    };
    let exe = folder.join(EXE);
    if !exe.is_file() {
        return info;
    }
    info.found = true;
    info.sha256 = sha256_file(&exe).unwrap_or_default();
    info.version = exe_version(&exe);
    info.expansions = info.sha256 != EXE_SHA256 && info.version == VERSION && expansions_patched(folder);
    if info.sha256 == EXE_SHA256 || info.expansions {
        info.runtime_bad = runtime_mismatches(folder);
        info.supported = info.sha256 == EXE_SHA256 && info.runtime_bad.is_empty();
    }
    info
}

/// Azimuth's DLLs that are missing or not the supported build's.
pub fn runtime_mismatches(folder: &Path) -> Vec<String> {
    RUNTIME_FILES
        .iter()
        .filter(|(rel, want)| sha256_file(&folder.join(rel)).ok().as_deref() != Some(*want))
        .map(|(rel, _)| rel.to_string())
        .collect()
}

/// The version string Azimuth carries (its FileVersion resource first; older builds name it next to "...: Azimuth "), "" if none.
pub fn exe_version(path: &Path) -> String {
    let Ok(data) = std::fs::read(path) else { return String::new() };
    version_in_exe(&data)
}

pub fn version_in_exe(data: &[u8]) -> String {
    let fv: Vec<u8> = "FileVersion".encode_utf16().flat_map(u16::to_le_bytes).collect();
    if let Some(i) = find(data, &fv) {
        let mut j = i + fv.len();
        while j + 1 < data.len() && data[j] == 0 && data[j + 1] == 0 {
            j += 2;
        }
        let mut v = String::new();
        while j + 1 < data.len() && data[j + 1] == 0 && (data[j].is_ascii_digit() || data[j] == b'.') && v.len() < 32 {
            v.push(data[j] as char);
            j += 2;
        }
        let parts: Vec<&str> = v.split('.').collect();
        if (3..=4).contains(&parts.len()) && parts.iter().all(|p| (1..=3).contains(&p.len())) {
            return v;
        }
    }
    for re in [
        r"\x00(\d{1,3}\.\d{1,3}\.\d{1,3})\x00+: Azimuth ",
        r"\bby (\d{1,3}\.\d{1,3}\.\d{1,3})\x00",
        r"\bv(\d{1,3}\.\d{1,3}\.\d{1,3})\b",
    ] {
        if let Some(c) = Regex::new(&format!("(?-u){re}")).expect("pattern").captures(data) {
            return String::from_utf8_lossy(&c[1]).into_owned();
        }
    }
    String::new()
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Azimuth 1.0 keeps the player's picture in data/player.png (256 square RGBA); older builds used Gamerpic.png next to the exe.
pub fn uses_native_gamerpic(folder: &Path) -> bool {
    crate::version::vkey(&exe_version(&folder.join(EXE))).0 >= 1
}

// ---------------------------------------------------------------- finding things

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn subdirs(d: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(d) else { return vec![] };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .take(200)
        .collect();
    v.sort();
    v
}

pub fn steam_roots() -> Vec<PathBuf> {
    let h = home();
    [
        ".local/share/Steam",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ]
    .iter()
    .map(|r| h.join(r))
    .filter(|p| p.is_dir())
    .collect()
}

/// Folders of azimuth.exe entries in the player's Steam non-Steam shortcuts (shortcuts.vdf is binary; the exe path is a plain string).
pub fn steam_shortcut_folders() -> Vec<PathBuf> {
    let re = Regex::new(r#"(?i-u)([A-Za-z]:[\\/][^\x00"]*?|/[^\x00"]*?)azimuth\.exe"#).expect("pattern");
    let mut found = Vec::new();
    for root in steam_roots() {
        for user in subdirs(&root.join("userdata")) {
            let Ok(data) = std::fs::read(user.join("config").join("shortcuts.vdf")) else {
                continue;
            };
            for m in re.find_iter(&data) {
                let p = PathBuf::from(String::from_utf8_lossy(m.as_bytes()).into_owned());
                if let Some(d) = p.parent()
                    && d.join(EXE).is_file()
                    && !found.iter().any(|f| f == d)
                {
                    found.push(d.to_path_buf());
                }
            }
        }
    }
    found
}

/// Folders that contain azimuth.exe in the places people unpack it (one or two levels deep), Steam shortcuts first.
pub fn find_candidates(extra: &[PathBuf]) -> Vec<PathBuf> {
    let h = home();
    let mut roots: Vec<PathBuf> = extra.to_vec();
    roots.extend(["Downloads", "Desktop", "Documents", "Games"].iter().map(|d| h.join(d)));
    if cfg!(windows) {
        roots.extend([PathBuf::from("C:\\Games"), PathBuf::from("C:\\Azimuth")]);
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf, out: &mut Vec<PathBuf>| {
        let real = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if !seen.contains(&real) {
            seen.push(real);
            out.push(p);
        }
    };
    for d in steam_shortcut_folders() {
        add(d, &mut out);
    }
    for root in roots.iter().filter(|r| r.is_dir()) {
        if root.join(EXE).is_file() {
            add(root.clone(), &mut out);
        }
        for d in subdirs(root) {
            if d.join(EXE).is_file() {
                add(d.clone(), &mut out);
            }
            for dd in subdirs(&d) {
                if dd.join(EXE).is_file() {
                    add(dd, &mut out);
                }
            }
        }
    }
    out
}

/// -> (Name, Version) of the package in `game_dir` (Mount/AppxManifest.xml), empty when there is no readable manifest.
pub fn package_identity(game_dir: &Path) -> (String, String) {
    let Some(text) = manifest_text(game_dir) else {
        return Default::default();
    };
    let Some(tag) = regex::Regex::new(r"(?s)<Identity\b[^>]*>").expect("pattern").find(&text) else {
        return Default::default();
    };
    let attr = |name: &str| {
        regex::Regex::new(&format!(r#"\s{name}\s*=\s*"([^"]*)""#))
            .expect("pattern")
            .captures(tag.as_str())
            .map(|c| c[1].to_string())
            .unwrap_or_default()
    };
    let (name, version) = (attr("Name"), attr("Version"));
    if name.is_empty() || version.is_empty() {
        Default::default()
    } else {
        (name, version)
    }
}

/// The package's AppxManifest.xml as text: in Mount, where an extracted Xbox package keeps it, or beside Mount; under any case of its
/// name (Linux file systems tell AppxManifest.xml and appxmanifest.xml apart); UTF-8 or UTF-16, as extraction tools write either.
fn manifest_text(game_dir: &Path) -> Option<String> {
    for dir in [game_dir.join("Mount"), game_dir.to_path_buf()] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().eq_ignore_ascii_case("AppxManifest.xml")
                && let Ok(data) = std::fs::read(e.path())
            {
                return Some(decode_text(&data[..data.len().min(128 * 1024)]));
            }
        }
    }
    None
}

/// UTF-16 (with a byte-order mark, or little-endian without one) or UTF-8 bytes as a string.
fn decode_text(b: &[u8]) -> String {
    let utf16 =
        |rest: &[u8], word: fn([u8; 2]) -> u16| String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|c| word(*c)).collect::<Vec<_>>());
    match b {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [c, 0, ..] if *c != 0 => utf16(b, u16::from_le_bytes),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}

/// The game `game_dir` holds when its manifest names another package than `title`'s, e.g. "Forza Horizon 3 (Opus 1.0.125.0)"; "" for the
/// title's own package and for a folder without a readable manifest (nothing to go by).
pub fn other_game_name(title: &Title, game_dir: &Path) -> String {
    let (name, version) = package_identity(game_dir);
    if name.is_empty() || name == title.package {
        return String::new();
    }
    let game = KNOWN_PACKAGES.iter().find(|(p, _)| *p == name).map_or("another game", |(_, g)| g);
    format!("{game} ({name} {version})").replace(" )", ")")
}

/// The extracted Xbox One package of `title`: a Mount folder with its exe, or at least Mount + EmbeddedXvd; not another game's package.
pub fn is_game_dir(title: &Title, p: &Path) -> bool {
    (p.join("Mount").join(title.exe).is_file() || (p.join("Mount").is_dir() && p.join("EmbeddedXvd").is_dir()))
        && other_game_name(title, p).is_empty()
}

/// -> [(host path, the path as Azimuth sees it)]: Proton prefixes first, then plain folders. Off Windows the path is the folder's Z:\
/// path ([`wine_path`]), also for a game inside a Steam prefix: Encore's own prefix sees it there, not as that prefix's C:\.
pub fn find_game_installs(title: &Title) -> Vec<(PathBuf, String)> {
    let mut out: Vec<(PathBuf, String)> = Vec::new();
    let add = |host: PathBuf, win: String, out: &mut Vec<(PathBuf, String)>| {
        if is_game_dir(title, &host) && !out.iter().any(|(h, _)| h == &host) {
            out.push((host, win));
        }
    };
    for root in steam_roots() {
        for pre in subdirs(&root.join("steamapps").join("compatdata")) {
            for top in subdirs(&pre.join("pfx").join("drive_c")) {
                for d in std::iter::once(top.clone()).chain(subdirs(&top)) {
                    let w = wine_path(&d);
                    add(d, w, &mut out);
                }
            }
        }
    }
    if cfg!(windows) {
        for drive in "CDEFGS".chars() {
            for top in [format!("{drive}:\\"), format!("{drive}:\\Games"), format!("{drive}:\\XboxGames")] {
                let top = PathBuf::from(top);
                for d in std::iter::once(top.clone()).chain(subdirs(&top)) {
                    let w = d.to_string_lossy().into_owned();
                    add(d, w, &mut out);
                }
            }
        }
    } else {
        let h = home();
        for top in [h.clone(), h.join("Games"), h.join("Downloads"), h.join("Documents"), h.join("Desktop")] {
            for d in std::iter::once(top.clone()).chain(subdirs(&top)) {
                for dd in std::iter::once(d.clone()).chain(subdirs(&d)) {
                    let w = wine_path(&dd);
                    add(dd, w, &mut out);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the title's settings in azimuth.ini

/// `[title-<id>]` folder=, or "".
pub fn title_folder(ini: &Ini, title: &Title) -> String {
    ini.get(&format!("title-{}", title.id), "folder").unwrap_or_default()
}

/// The game folder azimuth.ini names is there. Off Windows it is a Windows path: a Z:\ one is checked on this PC, another drive's in
/// Steam's prefixes ([`host_path`]); one no prefix has cannot be checked from here and counts as there.
pub fn game_folder_exists(path: &str) -> bool {
    if !cfg!(windows) && drive_of(path).is_some() {
        return host_path(path).is_none_or(|p| p.is_dir());
    }
    Path::new(path).is_dir()
}

/// Azimuth starts `title`, from a folder that holds it (or one that cannot be checked from here).
pub fn has_game_configured(folder: &Path, title: &Title) -> bool {
    let Ok(ini) = Ini::read(folder) else { return false };
    let game = title_folder(&ini, title);
    ini.get("launcher", "game").is_some_and(|g| g.eq_ignore_ascii_case(title.id))
        && !game.is_empty()
        && other_game_name(title, &game_dir(&game)).is_empty()
}

/// The folder on this PC that a game folder from azimuth.ini names ([`host_path`]), else the path as it is.
pub fn game_dir(win: &str) -> PathBuf {
    host_path(win).unwrap_or_else(|| PathBuf::from(win))
}

/// Writes the game folder into azimuth.ini ([launcher] game=<id>, [title-<id>] folder=, name=; content= emptied unless kept).
pub fn configure_game(folder: &Path, title: &Title, win_path: &str, preserve_content: bool) -> std::io::Result<()> {
    let mut ini = Ini::read(folder).unwrap_or_else(|_| Ini::new_file());
    let sec = format!("title-{}", title.id);
    ini.set("launcher", "game", title.id);
    ini.set(&sec, "folder", win_path);
    if !preserve_content {
        ini.set(&sec, "content", "");
    }
    ini.set(&sec, "name", title.name);
    ini.write(folder)
}

// ---------------------------------------------------------------- Windows paths under Wine (Linux, macOS)

/// The Windows path Azimuth is given for a folder on this PC: the path itself on Windows; under Wine Z: and the Unix path. Z: is the
/// whole file system in every prefix, so any prefix sees the folder there, Encore's own included.
pub fn wine_path(host: &Path) -> String {
    if cfg!(windows) {
        return host.display().to_string();
    }
    format!("Z:{}", host.to_string_lossy().replace('/', "\\"))
}

/// A Windows path's drive letter (lowercase) and the rest: ('c', "Games\FH2") for C:\Games\FH2 or C:/Games/FH2.
fn drive_of(win: &str) -> Option<(char, &str)> {
    let b = win.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        .then(|| ((b[0] as char).to_ascii_lowercase(), &win[3..]))
}

/// `rest` (a Windows path without its drive) under `root`.
fn join_win(root: &Path, rest: &str) -> PathBuf {
    rest.split(['\\', '/'])
        .filter(|s| !s.is_empty())
        .fold(root.to_path_buf(), |p, s| p.join(s))
}

/// The folder a drive of a Proton prefix (compatdata/<id>) stands for: C: its drive_c, another drive its dosdevices link.
fn drive_root(prefix: &Path, drive: char) -> Option<PathBuf> {
    let pfx = prefix.join("pfx");
    if drive == 'c' {
        return Some(pfx.join("drive_c")).filter(|p| p.is_dir());
    }
    std::fs::canonicalize(pfx.join("dosdevices").join(format!("{drive}:"))).ok()
}

/// Steam's Proton prefixes (compatdata/<id>), in every Steam folder.
fn steam_prefixes() -> Vec<PathBuf> {
    steam_roots()
        .iter()
        .flat_map(|r| subdirs(&r.join("steamapps").join("compatdata")))
        .collect()
}

/// The folder on this PC a Windows path from azimuth.ini names (Linux, macOS): Z: is the file system itself; another drive is looked
/// for in Steam's Proton prefixes, where the FH2MP launcher found games and wrote them as C:\ paths. None when no prefix has it. On
/// Windows the path itself.
pub fn host_path(win: &str) -> Option<PathBuf> {
    host_path_in(win, &steam_prefixes())
}

fn host_path_in(win: &str, prefixes: &[PathBuf]) -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(PathBuf::from(win));
    }
    let (drive, rest) = drive_of(win)?;
    if drive == 'z' {
        return Some(join_win(Path::new("/"), rest));
    }
    prefixes
        .iter()
        .find_map(|pre| drive_root(pre, drive).map(|r| join_win(&r, rest)).filter(|d| d.exists()))
}

/// Off Windows: the game folder in azimuth.ini (`[title-<id>] folder=`) and the content Azimuth added to it (`content=`, Storm Island) as
/// Z:\ paths. The FH2MP launcher wrote C:\ paths for games inside a Steam prefix (compatdata/<id>/pfx/drive_c), which only that prefix
/// sees; Encore starts the game in its own prefix (launch.rs proton_target), where they become the same folders' Z:\ paths. Nothing
/// moves. Only drive letters change in `content=`: its separators and checksums stay as Azimuth wrote them. -> the new folder= when it
/// was rewritten.
pub fn paths_to_z(folder: &Path, title: &Title) -> std::io::Result<Option<String>> {
    paths_to_z_in(folder, title, &steam_prefixes())
}

fn paths_to_z_in(folder: &Path, title: &Title, prefixes: &[PathBuf]) -> std::io::Result<Option<String>> {
    if cfg!(windows) {
        return Ok(None);
    }
    let Ok(mut ini) = Ini::read(folder) else { return Ok(None) };
    let sec = format!("title-{}", title.id);
    let game = ini.get(&sec, "folder").unwrap_or_default();
    let Some((drive, rest)) = drive_of(&game).filter(|(d, _)| *d != 'z') else {
        return Ok(None);
    };
    let Some((prefix, host)) = prefixes
        .iter()
        .find_map(|pre| Some((pre, join_win(&drive_root(pre, drive)?, rest))).filter(|(_, d)| d.is_dir()))
    else {
        return Ok(None);
    };
    let new = wine_path(&host);
    ini.set(&sec, "folder", &new);
    if let Some(content) = ini.get(&sec, "content").filter(|c| !c.is_empty()) {
        // a drive path starts the value or follows a character that is not a letter or digit (a separator); it runs to the checksum's
        // `*` or the next separator
        let path = regex::Regex::new(r"(?i)(^|[^A-Za-z0-9])([a-y]):[\\/]([^*;|,]*)").unwrap();
        let z = path.replace_all(&content, |c: &regex::Captures| {
            let d = c[2].chars().next().unwrap_or('c').to_ascii_lowercase();
            match drive_root(prefix, d) {
                Some(root) => format!("{}{}", &c[1], wine_path(&join_win(&root, &c[3]))),
                None => c[0].to_string(),
            }
        });
        ini.set(&sec, "content", &z);
    }
    ini.write(folder)?;
    Ok(Some(new))
}

/// Play: Azimuth's aspect ratio is the screen's (`display`) when azimuth.ini has none for `title`, or the `16:10` Encore offered before it
/// was known not to be one of Azimuth's ([`SETTING_CHOICES`]). Without one Azimuth draws 16:9, which a Steam Deck's 16:10 screen showed
/// with bars (2026-11-20). An aspect ratio of Azimuth's that is set, the player's, stays. Only a title Azimuth has a section for
/// ([`can_set`]). -> whether it was written.
pub fn aspect_to_display(folder: &Path, title: &Title) -> std::io::Result<bool> {
    let Ok(ini) = Ini::read(folder) else { return Ok(false) };
    let now = get_setting(&ini, title, "aspect").unwrap_or_default();
    if !can_set(&ini, title, "aspect") || !(now.is_empty() || now == "16:10") {
        return Ok(false);
    }
    set_settings(folder, title, &[("aspect", "display")])?;
    Ok(true)
}

pub const INGAME_NAME_MAX: usize = 15;
/// Azimuth's own default, which it also shows for any player_name it does not accept.
pub const INGAME_FALLBACK: &str = "Player 1";

/// The gamertag as Azimuth accepts it for `player_name`: 1 to 15 letters, digits and single spaces, starting with a letter. Separators become
/// spaces, other symbols go, a name that would start with a digit gets an X in front ("4K" -> "X4K").
pub fn ingame_name(gamertag: &str) -> String {
    let sep: String = gamertag.chars().map(|c| if matches!(c, '.' | '_' | '-') { ' ' } else { c }).collect();
    let kept: String = sep.chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ').collect();
    let mut text = kept.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    if text.chars().next().is_some_and(|c| !c.is_ascii_alphabetic()) {
        text.insert(0, 'X');
    }
    let cut: String = text.chars().take(INGAME_NAME_MAX).collect();
    let cut = cut.trim_end().to_string();
    if cut.is_empty() { INGAME_FALLBACK.into() } else { cut }
}

/// Sets player_name in [launcher]. -> whether it changed (false also when there is no file or no [launcher]).
pub fn set_player_name(folder: &Path, name: &str) -> std::io::Result<bool> {
    let Ok(mut ini) = Ini::read(folder) else { return Ok(false) };
    if ini.section("launcher").is_none() || !ini.set("launcher", "player_name", name) {
        return Ok(false);
    }
    ini.write(folder)?;
    Ok(true)
}

/// The keys Azimuth 1.0 keeps in [launcher] (its default azimuth.ini, settings_version=6, plus wheel_*). Every other setting is the game's
/// own, in [title-<id>]: Azimuth 1.0.0 moved them there ("the game settings under [launcher] became each added game's own") and reads
/// them nowhere else, so a resolution or aspect written into [launcher] changes nothing.
const LAUNCHER_KEYS: &[&str] = &[
    "game",
    "display",
    "hdr_peak",
    "hdr_paper_white",
    "hdr_black",
    "player_name",
    "look_in",
    "shown",
    "whats_new",
    "settings_version",
];

/// The section Azimuth reads `key` from for `title`.
pub fn setting_section(title: &Title, key: &str) -> String {
    if LAUNCHER_KEYS.contains(&key) || key.starts_with("wheel_") {
        "launcher".into()
    } else {
        format!("title-{}", title.id)
    }
}

/// One of Azimuth's settings for `title`, from the section Azimuth reads it from.
pub fn get_setting(ini: &Ini, title: &Title, key: &str) -> Option<String> {
    ini.get(&setting_section(title, key), key)
}

/// Whether Azimuth has a place for `key` of `title`: [launcher] always; a game setting only once the game is added ([title-<id>] is
/// there), as a section of a key alone is no game Azimuth knows.
pub fn can_set(ini: &Ini, title: &Title, key: &str) -> bool {
    ini.has_section(&setting_section(title, key))
}

/// Writes Azimuth's settings of `title` (resolution, aspect, display, ...) each into the section Azimuth reads it from, keeping everything
/// else.
pub fn set_settings(folder: &Path, title: &Title, values: &[(&str, &str)]) -> std::io::Result<()> {
    let mut ini = Ini::read(folder)?;
    for (k, v) in values {
        if !can_set(&ini, title, k) {
            return Err(std::io::Error::other(format!(
                "{} is not added in Azimuth yet. Press Play once first.",
                title.name
            )));
        }
        ini.set(&setting_section(title, k), k, v);
    }
    ini.write(folder)
}

/// One of Azimuth's settings a player may change: (key, label, [(shown, value)]); the values are what Azimuth 1.0.4 writes itself. Its
/// aspect ratios are 16:9, 21:9 and `display`, the screen's: a 16:10 screen (a Steam Deck's 1280 x 800) is only had through `display`,
/// which Azimuth then logs as "aspect 16:10 (width 1280)". A `16:10` in azimuth.ini is not one of them: Azimuth draws 16:9 and takes a
/// render height 16:9 has not (800) down to 720 (its log of 2026-11-20). The render height is any number, 800 a Deck's with `display`.
/// frame_pacing is not one: Azimuth 1.0.0 dropped it ("every game runs at real time").
pub type Choice = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

pub const SETTING_CHOICES: &[Choice] = &[
    (
        "resolution",
        "Resolution",
        &[
            ("720p", "720"),
            ("800p", "800"),
            ("900p", "900"),
            ("1080p", "1080"),
            ("1440p", "1440"),
            ("4K", "2160"),
        ],
    ),
    ("aspect", "Aspect ratio", &[("Display", "display"), ("16:9", "16:9"), ("21:9", "21:9")]),
    (
        "frame_rate",
        "Frame rate",
        &[("30", "30"), ("60", "60"), ("90", "90"), ("120", "120"), ("144", "144")],
    ),
    ("vsync", "V-Sync", &[("On", "on"), ("Off", "off")]),
    ("display", "Display", &[("Windowed", "windowed"), ("Fullscreen", "fullscreen")]),
    ("antialiasing", "Anti-aliasing", &[("MSAA 2x", "msaax2"), ("MSAA 4x", "msaax4")]),
];

/// Writes the account picture for this Azimuth version. Azimuth 1.0: data/player.png, a centred 256x256 RGBA PNG (the first replaced file is
/// kept as player.png.before-fh2mp); older: Gamerpic.png next to the exe as it is. -> whether it changed.
pub fn write_gamerpic(folder: &Path, png: &[u8]) -> Result<bool, String> {
    let native = uses_native_gamerpic(folder);
    let (target, data) = if native {
        (
            folder.join("data").join("player.png"),
            crate::images::square_png(png, 256, true).ok_or("The account picture could not be decoded for Azimuth.")?,
        )
    } else {
        (folder.join("Gamerpic.png"), png.to_vec())
    };
    let previous = std::fs::read(&target).ok();
    if previous.as_deref() == Some(data.as_slice()) {
        return Ok(false);
    }
    if let Some(prev) = previous {
        let mut b = target.clone().into_os_string();
        b.push(".before-fh2mp");
        let backup = PathBuf::from(b);
        if native && !backup.exists() {
            atomic_write(&backup, &prev, 0o644, false).map_err(|e| e.to_string())?;
        }
    }
    if let Some(d) = target.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    atomic_write(&target, &data, 0o644, false).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Azimuth's own picture back (the copy `write_gamerpic` kept before it first wrote one), for an account that no longer has a picture.
/// -> whether it was put back.
pub fn restore_gamerpic(folder: &Path) -> Result<bool, String> {
    let target = folder.join("data").join("player.png");
    let backup = folder.join("data").join("player.png.before-fh2mp");
    match std::fs::read(&backup) {
        Ok(prev) if std::fs::read(&target).ok().as_deref() == Some(prev.as_slice()) => Ok(false),
        Ok(prev) => atomic_write(&target, &prev, 0o644, false).map(|_| true).map_err(|e| e.to_string()),
        Err(_) => Ok(false),
    }
}

/// The account's picture as this PC keeps it, for when the server cannot be asked: Encore's copy (`<config>/gamerpic.png`), else the
/// FH2MP launcher's.
pub fn kept_picture(dev: bool) -> Option<Vec<u8>> {
    [crate::paths::config_dir(dev), crate::keystore::config_dir(dev)]
        .iter()
        .find_map(|d| std::fs::read(d.join("gamerpic.png")).ok())
}

/// The account's picture into each Azimuth folder the games use (each once; a folder without azimuth.exe is skipped), so the game and the
/// Guide show the picture the others see: `png`, or with None (the account has none) Azimuth's own put back. -> what changed, for the
/// log.
pub fn give_picture(folders: &[PathBuf], png: Option<&[u8]>) -> Vec<String> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut did = Vec::new();
    for f in folders {
        let key = f.canonicalize().unwrap_or_else(|_| f.clone());
        if seen.contains(&key) || !f.join(EXE).is_file() {
            continue;
        }
        seen.push(key);
        let r = match png {
            Some(p) => write_gamerpic(f, p),
            None => restore_gamerpic(f),
        };
        match r {
            Ok(true) => did.push(format!("picture written in {}", f.display())),
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(target: "azimuth", folder = %f.display(), error = %e, "azimuth.gamerpic_not_written");
                did.push(format!("picture not written in {}: {e}", f.display()));
            }
        }
    }
    did
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_goes_into_each_azimuth_folder_once_and_removing_it_puts_azimuths_back() {
        let root = std::env::temp_dir().join(format!("encore-pic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (a, b, none) = (root.join("a"), root.join("b"), root.join("none"));
        for d in [&a, &b, &none] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(a.join(EXE), b"MZ").unwrap();
        std::fs::write(b.join(EXE), b"MZ").unwrap();
        // an exe that names no version is an Azimuth before 1.0: Gamerpic.png beside it, the picture as it is
        let did = give_picture(&[a.clone(), b.clone(), a.clone(), none.clone()], Some(b"\x89PNG one"));
        assert_eq!(did.len(), 2, "a and b once each, the folder without Azimuth skipped: {did:?}");
        assert_eq!(std::fs::read(a.join("Gamerpic.png")).unwrap(), b"\x89PNG one");
        assert!(!none.join("Gamerpic.png").exists());
        assert!(
            give_picture(std::slice::from_ref(&a), Some(b"\x89PNG one")).is_empty(),
            "the same picture again changes nothing"
        );
        // Azimuth 1.0's file, with the copy of Azimuth's own kept before the first write
        std::fs::create_dir_all(a.join("data")).unwrap();
        std::fs::write(a.join("data").join("player.png"), b"mine").unwrap();
        std::fs::write(a.join("data").join("player.png.before-fh2mp"), b"azimuth's").unwrap();
        assert_eq!(restore_gamerpic(&a), Ok(true));
        assert_eq!(std::fs::read(a.join("data").join("player.png")).unwrap(), b"azimuth's");
        assert_eq!(restore_gamerpic(&a), Ok(false), "already Azimuth's");
        assert_eq!(restore_gamerpic(&b), Ok(false), "nothing kept, nothing put back");
        let _ = std::fs::remove_dir_all(&root);
    }

    const FH2: Title = Title {
        id: "1a96545b",
        name: "Forza Horizon 2",
        package: "Anthem",
        exe: "forza_durango_release_final.exe",
    };

    fn utf16(s: &str) -> Vec<u8> {
        [0xff, 0xfe].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect()
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-az-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("data")).unwrap();
        d
    }

    #[test]
    fn the_ini_keeps_its_encoding_and_everything_it_does_not_change() {
        let src = "[launcher]\r\ngame=4ce1dfab\r\nresolution=1080\r\n\r\n[title-4ce1dfab]\r\nfolder=S:\\FH3\r\n";
        let mut ini = Ini::parse(&utf16(src));
        assert_eq!(ini.bytes(), utf16(src), "read and written unchanged");
        assert_eq!(ini.get("LAUNCHER", "resolution").as_deref(), Some("1080"));
        assert!(ini.set("launcher", "player_name", "DebugFox"));
        assert!(!ini.set("launcher", "player_name", "DebugFox"));
        ini.set("title-1a96545b", "folder", "S:\\FH2");
        let text = String::from_utf16(&ini.bytes()[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap();
        assert_eq!(
            text,
            "[launcher]\r\ngame=4ce1dfab\r\nresolution=1080\r\nplayer_name=DebugFox\r\n\r\n[title-4ce1dfab]\r\nfolder=S:\\FH3\r\n[title-1a96545b]\r\nfolder=S:\\FH2\r\n"
        );
    }

    #[test]
    fn configure_and_recognise_the_game() {
        let az = tmp("cfg");
        let game = az.join("FH2");
        std::fs::create_dir_all(game.join("Mount")).unwrap();
        std::fs::write(game.join("Mount").join(FH2.exe), b"MZ").unwrap();
        std::fs::write(
            game.join("Mount").join("AppxManifest.xml"),
            br#"<Package><Identity Name="Anthem" Publisher="x" Version="1.0.0.64"/>"#,
        )
        .unwrap();
        assert!(is_game_dir(&FH2, &game));
        configure_game(&az, &FH2, &game.to_string_lossy(), false).unwrap();
        assert!(has_game_configured(&az, &FH2));
        let raw = std::fs::read(ini_path(&az)).unwrap();
        assert_eq!(&raw[..2], &[0xff, 0xfe], "a new file is UTF-16 as Azimuth writes it");
        // a folder holding FH3 is not FH2's (#470)
        std::fs::write(
            game.join("Mount").join("AppxManifest.xml"),
            br#"<Identity Name="Opus" Version="1.0.125.0"/>"#,
        )
        .unwrap();
        assert_eq!(other_game_name(&FH2, &game), "Forza Horizon 3 (Opus 1.0.125.0)");
        assert!(!has_game_configured(&az, &FH2) && !is_game_dir(&FH2, &game));
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn game_settings_go_into_the_games_own_section_as_azimuth_1_0_reads_them() {
        let az = tmp("settings");
        // as Azimuth 1.0.4 leaves it: its own keys in [launcher], the game's settings in its section
        std::fs::write(
            ini_path(&az),
            utf16("[launcher]\r\ndisplay=windowed\r\nsettings_version=6\r\ngame=1a96545b\r\n[title-1a96545b]\r\nfolder=S:\\FH2\r\nresolution=720\r\nantialiasing=msaax2\r\n"),
        )
        .unwrap();
        set_settings(&az, &FH2, &[("resolution", "1440"), ("aspect", "21:9"), ("display", "fullscreen")]).unwrap();
        let ini = Ini::read(&az).unwrap();
        assert_eq!(get_setting(&ini, &FH2, "resolution").as_deref(), Some("1440"));
        assert_eq!(ini.get("title-1a96545b", "aspect").as_deref(), Some("21:9"));
        assert_eq!(ini.get("launcher", "display").as_deref(), Some("fullscreen"));
        assert_eq!(ini.get("launcher", "resolution"), None, "nothing Azimuth 1.0 would not read");
        assert_eq!(ini.get("launcher", "aspect"), None);
        // the frame pacing Azimuth 1.0.0 dropped is not offered; the aspect ratios it has are
        assert!(SETTING_CHOICES.iter().all(|c| c.0 != "frame_pacing"));
        assert!(SETTING_CHOICES.iter().any(|c| c.0 == "aspect" && c.2.iter().any(|o| o.1 == "21:9")));
        // the screen's own aspect ratio first, as Azimuth 1.0.4 writes it; no 16:10, which Azimuth does not take
        let aspects: Vec<&str> = SETTING_CHOICES
            .iter()
            .find(|c| c.0 == "aspect")
            .map(|c| c.2.iter().map(|o| o.1).collect())
            .unwrap();
        assert_eq!(aspects, ["display", "16:9", "21:9"]);
        // a game not added in Azimuth gets no section of a key alone
        let fh3 = Title { id: "4ce1dfab", ..FH2 };
        assert!(!can_set(&ini, &fh3, "aspect") && can_set(&ini, &fh3, "display"));
        assert!(set_settings(&az, &fh3, &[("aspect", "21:9")]).is_err());
        assert!(!Ini::read(&az).unwrap().has_section("title-4ce1dfab"));
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn ingame_names_as_azimuth_accepts_them() {
        for (tag, want) in [
            ("DebugFox", "DebugFox"),
            ("Maple_fox.21", "Maple fox 21"),
            ("4K", "X4K"),
            ("ÆØÅ", "Player 1"),
            ("a--b", "a b"),
        ] {
            assert_eq!(ingame_name(tag), want.chars().take(15).collect::<String>(), "{tag}");
        }
        assert_eq!(ingame_name("Averyveryverylongname"), "Averyveryverylo");
        let az = tmp("name");
        std::fs::write(ini_path(&az), utf16("[launcher]\r\nplayer_name=Player 1\r\n")).unwrap();
        assert!(set_player_name(&az, "DebugFox").unwrap());
        assert!(!set_player_name(&az, "DebugFox").unwrap());
        assert_eq!(Ini::read(&az).unwrap().get("launcher", "player_name").as_deref(), Some("DebugFox"));
        std::fs::remove_dir_all(&az).ok();
    }

    #[test]
    fn versions_in_the_exe() {
        let mut fv: Vec<u8> = b"junk".to_vec();
        fv.extend("FileVersion".encode_utf16().flat_map(u16::to_le_bytes));
        fv.extend([0, 0]);
        fv.extend("1.0.4.0".encode_utf16().flat_map(u16::to_le_bytes));
        fv.extend([0, 0]);
        assert_eq!(version_in_exe(&fv), "1.0.4.0");
        assert_eq!(version_in_exe(b"abc\x000.9.10\x00\x00: Azimuth xyz"), "0.9.10");
        assert_eq!(version_in_exe(b"nothing here"), "");
    }

    #[test]
    fn an_exe_that_is_not_the_pinned_build_is_not_supported() {
        let az = tmp("inspect");
        assert!(!inspect(&az).found);
        std::fs::write(az.join(EXE), b"not azimuth").unwrap();
        let i = inspect(&az);
        assert!(i.found && !i.supported && !i.expansions && !i.playable());
        std::fs::remove_dir_all(&az).ok();
    }

    /// the FH3 expansions installer's azimuth.exe (the supported version, the `.fh3dlc` section added) is the one Azimuth folder
    /// both games play from; its own DLLs are still checked, as for the released build.
    #[test]
    fn the_fh3_expansions_exe_is_playable_with_its_own_dlls() {
        let az = tmp("expansions");
        let mut exe: Vec<u8> = b"MZ".to_vec();
        exe.extend_from_slice(EXPANSIONS_SECTION);
        exe.extend("FileVersion".encode_utf16().flat_map(u16::to_le_bytes));
        exe.extend([0, 0]);
        exe.extend(VERSION.encode_utf16().flat_map(u16::to_le_bytes));
        exe.extend([0, 0]);
        std::fs::write(az.join(EXE), &exe).unwrap();
        let i = inspect(&az);
        assert!(i.found && i.expansions && !i.supported, "{i:?}");
        assert!(!i.runtime_bad.is_empty() && !i.playable(), "Azimuth's own DLLs are missing here: {i:?}");
        let with_dlls = Info { runtime_bad: vec![], ..i };
        assert!(with_dlls.playable());
        // another version with the section is not the build the section was made for
        let mut other: Vec<u8> = b"MZ".to_vec();
        other.extend_from_slice(EXPANSIONS_SECTION);
        other.extend("FileVersion".encode_utf16().flat_map(u16::to_le_bytes));
        other.extend([0, 0]);
        other.extend("1.0.3".encode_utf16().flat_map(u16::to_le_bytes));
        other.extend([0, 0]);
        std::fs::write(az.join(EXE), &other).unwrap();
        assert!(!inspect(&az).expansions);
        std::fs::remove_dir_all(&az).ok();
    }

    /// A temporary Proton prefix with a drive_c and a D: drive linked to a folder outside it, as Proton makes them.
    #[cfg(unix)]
    fn fake_prefix(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("encore-z-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let pre = root.join("compatdata").join("2179653057");
        std::fs::create_dir_all(pre.join("pfx/drive_c/Games/ForzaHorizon2/Mount")).unwrap();
        std::fs::create_dir_all(pre.join("pfx/drive_c/Games/StormIsland")).unwrap();
        std::fs::create_dir_all(pre.join("pfx/dosdevices")).unwrap();
        std::fs::create_dir_all(root.join("other-disk/Games")).unwrap();
        std::os::unix::fs::symlink(root.join("other-disk"), pre.join("pfx/dosdevices/d:")).unwrap();
        (root, pre)
    }

    /// Z:\ is this PC's file system; C:\ and another drive are found in the Steam prefixes that have them; nothing else is.
    #[cfg(unix)]
    #[test]
    fn windows_paths_name_folders_on_this_pc() {
        let (root, pre) = fake_prefix("host");
        let pres = [PathBuf::from("/nonexistent"), pre.clone()];
        assert_eq!(wine_path(Path::new("/home/a/Games/FH2")), r"Z:\home\a\Games\FH2");
        assert_eq!(host_path_in(r"Z:\home\a\Games\FH2", &[]), Some(PathBuf::from("/home/a/Games/FH2")));
        assert_eq!(host_path_in("z:/home/a", &[]), Some(PathBuf::from("/home/a")));
        assert_eq!(
            host_path_in(r"C:\Games\ForzaHorizon2", &pres),
            Some(pre.join("pfx/drive_c/Games/ForzaHorizon2"))
        );
        let d = host_path_in(r"D:\Games", &pres).unwrap();
        assert_eq!(d, std::fs::canonicalize(root.join("other-disk/Games")).unwrap());
        assert_eq!(host_path_in(r"C:\Games\Missing", &pres), None);
        assert_eq!(host_path_in("relative", &pres), None);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The FH2MP launcher's C:\ game folder in a Steam prefix becomes that folder's Z:\ path, with the content Azimuth added: only the
    /// drive letters change. A Z:\ folder, or one no prefix has, is left as it is.
    #[cfg(unix)]
    #[test]
    fn a_game_in_a_steam_prefix_becomes_its_z_path() {
        let (root, pre) = fake_prefix("ini");
        let az = root.join("Azimuth");
        let mut ini = Ini::new_file();
        ini.set("launcher", "game", FH2.id);
        ini.set("title-1a96545b", "folder", r"C:\Games\ForzaHorizon2");
        ini.set("title-1a96545b", "content", r"C:\Games\StormIsland*a80f9a42");
        ini.write(&az).unwrap();
        let pres = [pre.clone()];
        let z = |p: &str| wine_path(&pre.join("pfx/drive_c").join(p));
        assert_eq!(paths_to_z_in(&az, &FH2, &pres).unwrap(), Some(z("Games/ForzaHorizon2")));
        let ini = Ini::read(&az).unwrap();
        assert_eq!(title_folder(&ini, &FH2), z("Games/ForzaHorizon2"));
        assert_eq!(
            ini.get("title-1a96545b", "content").unwrap(),
            format!("{}*a80f9a42", z("Games/StormIsland"))
        );
        assert_eq!(paths_to_z_in(&az, &FH2, &pres).unwrap(), None, "already Z:");
        // a folder no prefix has stays (it cannot be found from here)
        let mut ini = Ini::read(&az).unwrap();
        ini.set("title-1a96545b", "folder", r"C:\Games\Elsewhere");
        ini.write(&az).unwrap();
        assert_eq!(paths_to_z_in(&az, &FH2, &pres).unwrap(), None);
        assert_eq!(title_folder(&Ini::read(&az).unwrap(), &FH2), r"C:\Games\Elsewhere");
        std::fs::remove_dir_all(&root).ok();
    }

    /// No aspect ratio is the screen's at Play; one that is set stays; a title without a section is left alone.
    #[test]
    fn an_unset_aspect_ratio_becomes_the_screens() {
        let az = std::env::temp_dir().join(format!("encore-aspect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&az);
        let mut ini = Ini::new_file();
        ini.set("launcher", "game", FH2.id);
        ini.set("title-1a96545b", "folder", r"Z:\home\a\FH2");
        ini.set("title-1a96545b", "resolution", "1440");
        ini.write(&az).unwrap();
        assert!(aspect_to_display(&az, &FH2).unwrap());
        assert_eq!(get_setting(&Ini::read(&az).unwrap(), &FH2, "aspect").as_deref(), Some("display"));
        assert!(!aspect_to_display(&az, &FH2).unwrap(), "set now");
        // the 16:10 Encore once offered is not Azimuth's (it draws 16:9): the screen's instead
        set_settings(&az, &FH2, &[("aspect", "16:10")]).unwrap();
        assert!(aspect_to_display(&az, &FH2).unwrap());
        assert_eq!(get_setting(&Ini::read(&az).unwrap(), &FH2, "aspect").as_deref(), Some("display"));
        set_settings(&az, &FH2, &[("aspect", "21:9")]).unwrap();
        assert!(!aspect_to_display(&az, &FH2).unwrap());
        assert_eq!(
            get_setting(&Ini::read(&az).unwrap(), &FH2, "aspect").as_deref(),
            Some("21:9"),
            "the player's stays"
        );
        let fh3 = Title { id: "4ce1dfab", ..FH2 };
        assert!(!aspect_to_display(&az, &fh3).unwrap());
        assert!(!aspect_to_display(&az.join("none"), &FH2).unwrap(), "no azimuth.ini: nothing to do");
        std::fs::remove_dir_all(&az).ok();
    }

    /// The identity of FH3 1.0.125.0, as our own dump's Mount\AppxManifest.xml has it.
    const OPUS_IDENTITY: &str = r#"<Identity Name="Opus" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" Version="1.0.125.0" ProcessorArchitecture="x64" />"#;

    fn manifest(identity: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<Package xmlns=\"http://schemas.microsoft.com/appx/2010/manifest\">\r\n  {identity}\r\n</Package>\r\n"
        )
    }

    fn game_with(name: &str, rel: &str, bytes: &[u8]) -> PathBuf {
        let g = tmp(name);
        let p = g.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        g
    }

    /// A player's FH3 showed an empty game row and "Needs repair" that Repair never cleared (Discord, 2026-11-20): the identity must be
    /// read from every form an extracted package's manifest comes in, not only ours.
    #[test]
    fn the_package_identity_is_read_however_the_manifest_was_extracted() {
        let want = ("Opus".to_string(), "1.0.125.0".to_string());
        let utf8 = manifest(OPUS_IDENTITY);
        let bom: Vec<u8> = [0xef, 0xbb, 0xbf].into_iter().chain(utf8.bytes()).collect();
        let version_first =
            manifest(r#"<Identity Version="1.0.125.0" ProcessorArchitecture="x64" Publisher="CN=Microsoft Corporation" Name="Opus" />"#);
        for (case, rel, bytes) in [
            ("utf8-bom", "Mount/AppxManifest.xml", bom),
            ("utf16", "Mount/AppxManifest.xml", utf16(&utf8)),
            ("lowercase-name", "Mount/appxmanifest.xml", utf8.clone().into_bytes()),
            ("beside-mount", "AppxManifest.xml", utf8.clone().into_bytes()),
            ("version-first", "Mount/AppxManifest.xml", version_first.into_bytes()),
        ] {
            let g = game_with(&format!("id-{case}"), rel, &bytes);
            assert_eq!(package_identity(&g), want, "{case}");
            std::fs::remove_dir_all(&g).ok();
        }
    }

    #[test]
    fn a_folder_without_a_manifest_has_no_identity() {
        let g = tmp("id-none");
        std::fs::create_dir_all(g.join("Mount")).unwrap();
        assert_eq!(package_identity(&g), (String::new(), String::new()));
        std::fs::remove_dir_all(&g).ok();
    }
}

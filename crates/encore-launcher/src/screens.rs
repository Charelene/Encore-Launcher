//! The settings screens behind the settings page's tiles, as lists (form.rs), and what their rows do. As in the dash's System Settings:
//! a row with a choice opens the list of choices, which marks nothing and opens on the current one, the current value in the right panel
//! under "Current Setting" (dashSysCslSetClockFormat.xur); an On / Off setting opens a pair of radio buttons
//! (dashSysCslSetConsoleDiscoverable.xur); the gamer picture opens the picture grid (809_ChangeGamerTile.xur); a folder row opens a folder
//! list driven like any other list.

use std::path::{Path, PathBuf};

use encore_core::i18n::{FluentValue, Strings};
use encore_core::settings::Settings;

use encore_core::azimuth::{Ini, Title, title_folder};
use encore_fh2::pins;
use encore_fh2::play::Fh2Settings;

use crate::account;
use crate::form::{Form, Kind, Row};

/// An account flow on the HUD (firstrun.rs) a row starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountFlow {
    /// No account: straight to the keyboard for a new gamertag, or for a recovery code.
    Create,
    Restore,
    /// A new gamertag for this PC's account.
    Rename,
    /// The question before the recovery code is shown (the Guide's message box, msgbox.rs).
    AskCode,
    /// The recovery code, after its question was answered Yes.
    ShowCode,
}

/// What a finished row does.
pub enum Outcome {
    Nothing,
    Open(Box<Form>),
    /// An account flow over this screen.
    Account(AccountFlow),
    /// Back one screen (a choice was made); the screen under it is rebuilt from the settings.
    Back,
    /// A setting changed and this screen stays, as this form; the screens under it are rebuilt from the settings.
    Changed(Box<Form>),
    /// This text onto the clipboard.
    Copy(String),
    /// Under the focused row's value: what the row just did.
    Note(String),
    /// Update Encore: download the newer Encore and start its installer.
    SelfUpdate,
    /// Forza Horizon 2's Game Details on its setup page.
    Setup,
    /// This folder in the system's file manager.
    Reveal(PathBuf),
    /// This link in the browser.
    Link(String),
}

/// The games whose folder Azimuth is told: (row key, title).
const GAMES: [(&str, Title); 2] = [("game-fh2", encore_fh2::TITLE), ("game-fh3", encore_fh3::TITLE)];

/// The add-ons Play installs when they are missing, by row key: (pin, whether online Play needs it).
const ADDONS: [(&str, &pins::Upstream); 4] = [
    ("extra-options", &pins::EXTRA_OPTIONS),
    ("achievements", &pins::ACHIEVEMENTS),
    ("nitro-system", &pins::NITRO_SYSTEM),
    ("underglow", &pins::UNDERGLOW),
];

/// The Azimuth folder's ini: the game folder Azimuth has for `t`, or "".
fn game_folder(azimuth_dir: &str, t: &Title) -> String {
    Ini::read(Path::new(azimuth_dir)).map(|i| title_folder(&i, t)).unwrap_or_default()
}

/// The settings of a channel as they are now.
pub fn settings_of(dev: bool) -> Settings {
    Settings::load(&encore_core::paths::config_dir(dev), Some(&encore_core::keystore::config_dir(dev)), dev)
}

fn open(f: Form) -> Outcome {
    Outcome::Open(Box::new(f))
}

pub struct Ctx<'a> {
    pub dev: bool,
    pub strings: &'a Strings,
    /// A newer Encore is there: the Update Encore row's value (its version, or how far its download is).
    pub update: Option<String>,
}

impl Ctx<'_> {
    fn tr(&self, id: &str) -> String {
        self.strings.tr(id)
    }
    fn config(&self) -> PathBuf {
        encore_core::paths::config_dir(self.dev)
    }
    pub fn settings(&self) -> Settings {
        Settings::load(&self.config(), Some(&encore_core::keystore::config_dir(self.dev)), self.dev)
    }
    fn save(&self, s: &Settings) {
        if let Err(e) = s.save(&self.config()) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
    }
    fn form(&self, tag: &str, title: &str, rows: Vec<Row>) -> Form {
        Form::new(tag, title, rows, self.tr("current-setting"), 0)
    }
}

fn on_off(c: &Ctx, on: bool) -> String {
    c.tr(if on { "value-on" } else { "value-off" })
}

/// Every theme in the Guide's order under the Guide's name for it (theme.rs).
fn theme_choices() -> Vec<(String, String)> {
    crate::theme::keys()
        .into_iter()
        .map(|k| {
            let name = crate::theme::name(&k);
            (k, name)
        })
        .collect()
}

fn server_name(c: &Ctx, ch: &str) -> String {
    c.tr(if ch == "dev" { "server-dev" } else { "server-stable" })
}

fn language_name(c: &Ctx, l: &str) -> String {
    if l.is_empty() { c.tr("language-system") } else { l.to_string() }
}

fn folder_value(c: &Ctx, d: &str) -> String {
    if d.is_empty() { c.tr("value-not-set") } else { d.to_string() }
}

/// Language is a choice only when there is more than English to choose (or in the developer build).
fn has_languages(c: &Ctx) -> bool {
    c.dev || encore_core::i18n::available().len() > 1
}

fn fh2_of(s: &Settings) -> Fh2Settings {
    serde_json::from_value(s.game("fh2")).unwrap_or_default()
}

/// An On / Off setting by its row key, as it is in `s`.
fn toggle_value(s: &Settings, key: &str) -> Option<bool> {
    let fh2 = fh2_of(s);
    Some(match key {
        "sounds" => s.sounds,
        "offline" => s.offline_mode,
        "tcp" => s.tcp_fallback,
        "crash-reports" => s.crash_report_ask,
        "extra-options" => fh2.extra_options,
        "achievements" => fh2.achievements,
        "nitro-system" => fh2.nitro_system,
        "underglow" => fh2.underglow,
        _ => return None,
    })
}

/// Sets an On / Off setting in `s`. False when `key` is none.
fn set_toggle(s: &mut Settings, key: &str, on: bool) -> bool {
    let mut fh2 = fh2_of(s);
    match key {
        "sounds" => s.sounds = on,
        "offline" => s.offline_mode = on,
        "tcp" => s.tcp_fallback = on,
        "crash-reports" => s.crash_report_ask = on,
        "extra-options" => fh2.extra_options = on,
        "achievements" => fh2.achievements = on,
        "nitro-system" => fh2.nitro_system = on,
        "underglow" => fh2.underglow = on,
        _ => return false,
    }
    if ADDONS.iter().any(|(k, _)| *k == key) {
        match serde_json::to_value(&fh2) {
            Ok(v) => s.set_game("fh2", v),
            Err(e) => {
                tracing::warn!(target: "settings", setting = key, error = %e, "settings.not_saved");
                return false;
            }
        }
    }
    true
}

/// The right panel's body of an On / Off setting: an add-on's author and licence (the old launcher's "by RokkuDayo, GPL-3.0"), and for
/// Extra Options that online play needs it (Play refuses without it, encore-fh2 ensure_mods); TCP is the old launcher's "experimental".
fn toggle_note(c: &Ctx, key: &str) -> String {
    let mut lines = Vec::new();
    if key == "extra-options" {
        lines.push(c.tr("note-needed-online"));
    }
    if key == "tcp" {
        lines.push(c.tr("note-experimental"));
    }
    if let Some((_, p)) = ADDONS.iter().find(|(k, _)| *k == key) {
        lines.push(format!("{} · {}", p.author, p.license));
    }
    lines.join("\n")
}

/// A row that opens an On / Off setting: its value now, its note.
fn toggle_row(c: &Ctx, s: &Settings, key: &str, label: String, icon: &str) -> Row {
    Row::new(key, label)
        .icon(icon)
        .value(on_off(c, toggle_value(s, key).unwrap_or(false)))
        .note(toggle_note(c, key))
}

/// The row label of an On / Off setting.
fn toggle_label(c: &Ctx, key: &str) -> String {
    if let Some((_, p)) = ADDONS.iter().find(|(k, _)| *k == key) {
        return p.name.to_string();
    }
    c.tr(match key {
        "sounds" => "row-sounds",
        "offline" => "row-offline-mode",
        "tcp" => "row-tcp",
        _ => "row-crash-reports",
    })
}

/// An On / Off setting as the dash's pair of radio buttons (dashSysCslSetConsoleDiscoverable.xur: `XuiRadioGroup` of two 440 x 47
/// `XuiRadioButton`s, "On" then "Off", DefaultFocus the On button), the chosen one dotted, its value under "Current Setting" and its note
/// in `labMetaBody`.
pub fn toggle_form(c: &Ctx, s: &Settings, key: &str) -> Form {
    let on = toggle_value(s, key).unwrap_or(false);
    let rows = vec![
        Row::new("on", c.tr("value-on")).checked(on),
        Row::new("off", c.tr("value-off")).checked(!on),
    ];
    let mut f = Form::new(format!("toggle:{key}"), toggle_label(c, key), rows, c.tr("current-setting"), 0).kind(Kind::Radio);
    f.setting = Some(on_off(c, on));
    let note = toggle_note(c, key);
    f.body = (!note.is_empty()).then_some(note);
    f
}

/// The screen a settings tile opens, built from the settings as they are now.
pub fn for_tile(c: &Ctx, tile: &str) -> Option<Form> {
    build(c, &c.settings(), tile)
}

/// The screen of `tile` for the settings `s`.
pub fn build(c: &Ctx, s: &Settings, tile: &str) -> Option<Form> {
    let title = c.tr(&format!("tile-{}", if tile == "folders" { "game-folders" } else { tile }));
    let rows = match tile {
        "preferences" => {
            let mut rows = vec![
                Row::new("theme", c.tr("row-theme"))
                    .icon("ico_32x_changeTheme.png")
                    .value(crate::theme::name(&s.theme)),
            ];
            if has_languages(c) {
                rows.push(
                    Row::new("language", c.tr("row-language"))
                        .icon("ico_32x_systemSet.png")
                        .value(language_name(c, &s.language)),
                );
            }
            if let Some(v) = &c.update {
                rows.push(
                    Row::new("update", c.tr("row-update-encore"))
                        .icon("ico_32x_Download.png")
                        .value(v.clone()),
                );
            }
            rows
        }
        "profile" => vec![
            Row::new("gamerpic", c.tr("row-gamer-picture"))
                .picture(&gamerpic(s.gamerpic))
                .value(c.strings.tr_args("gamer-picture-n", &[("n", FluentValue::from(s.gamerpic as i64 + 1))])),
        ],
        "account" if account::has_key(c.dev) => {
            let mut rows = vec![
                Row::new("gamertag", c.tr("row-gamertag"))
                    .icon("ico_32x_Friend.png")
                    .value(s.gamertag.clone())
                    .enabled(!s.gamertag.is_empty()),
                Row::new("recovery", c.tr("row-recovery-code")).icon("ico_32x_lock.png"),
            ];
            // the account's id, as the FH2MP launcher's profile menu showed it: A copies it
            if s.xuid != 0 {
                rows.push(
                    Row::new("xuid", c.tr("row-account-id"))
                        .icon("ico_32x_AllItems.png")
                        .value(account::xuid_hex(s.xuid)),
                );
            }
            rows
        }
        "account" => vec![
            Row::new("new-account", c.tr("row-new-account")).icon("ico_32x_addfriend.png"),
            Row::new("restore", c.tr("row-restore-account")).icon("ico_32x_lock.png"),
        ],
        // the test servers are the developer's (the old launcher showed the channel in its dev build only)
        "servers" if c.dev => vec![
            Row::new("channel", c.tr("row-server"))
                .icon("ico_32x_network.png")
                .value(server_name(c, &s.channel)),
        ],
        "fh2" => {
            let mut rows = vec![toggle_row(c, s, "offline", toggle_label(c, "offline"), "ico_32x_SignOut.png")];
            rows.extend(
                ADDONS
                    .iter()
                    .map(|(k, _)| toggle_row(c, s, k, toggle_label(c, k), "ico_32x_gameaddon.png")),
            );
            rows.push(toggle_row(c, s, "tcp", toggle_label(c, "tcp"), "ico_32x_network.png"));
            rows.push(toggle_row(c, s, "crash-reports", toggle_label(c, "crash-reports"), "ico_32x_info.png"));
            rows.push(Row::new("setup", c.tr("row-check-setup")).icon("ico_32x_systemSet.png"));
            // the save manager is Game Details > saves, which only shows the saves so far (wave 2)
            rows.push(Row::new("saves", c.tr("row-save-manager")).icon("ico_32x_MU.png").enabled(false));
            // the Website and Patreon links the server names (main_window.py header links): the 360 dash has no place for them
            rows.extend(
                crate::notices::links()
                    .into_iter()
                    .map(|(name, url)| Row::new(format!("link:{url}"), name).icon("ico_32x_weblink.png").value(url)),
            );
            rows
        }
        "folders" => {
            let has_azimuth = Path::new(&s.azimuth_dir).join("azimuth.exe").is_file();
            let mut rows = vec![
                Row::new("azimuth", "Azimuth")
                    .icon("ico_32x_Folder.png")
                    .value(folder_value(c, &s.azimuth_dir)),
            ];
            rows.extend(GAMES.iter().map(|(key, t)| {
                Row::new(*key, t.name)
                    .icon("ico_32x_Folder.png")
                    .value(folder_value(c, &game_folder(&s.azimuth_dir, t)))
                    .enabled(has_azimuth)
            }));
            rows.push(
                Row::new("data-folder", c.tr("row-data-folder"))
                    .icon("ico_32x_Folder.png")
                    .value(c.config().display().to_string()),
            );
            rows
        }
        "controller" => vec![
            Row::new("pad", c.tr("row-controller"))
                .icon("ico_32x_controller.png")
                .value(c.tr(if crate::pad::connected() { "pad-connected" } else { "pad-not-connected" })),
        ],
        "sounds" => vec![toggle_row(c, s, "sounds", toggle_label(c, "sounds"), "ico_32x_volume.png")],
        _ => return None,
    };
    Some(c.form(tile, &title, rows))
}

pub fn gamerpic(n: u32) -> String {
    format!("64_fffe07d10002{n:04x}0001{n:04x}.png", n = n.min(12))
}

/// A list of choices for setting `key` (value, label): nothing marked in the list, which opens on the current one; the current one's label
/// is the right panel's value (dashSysCslSetClockFormat.xur, dashSysCslSetAutoOff.xur).
fn choices(c: &Ctx, key: &str, title: &str, options: Vec<(String, String)>, current: &str) -> Form {
    let focus = options.iter().position(|(v, _)| v == current).unwrap_or(0);
    let setting = options.get(focus).map(|(_, l)| l.clone());
    let rows = options.into_iter().map(|(v, label)| Row::new(v, label)).collect();
    let mut f = Form::new(format!("choice:{key}"), title, rows, c.tr("current-setting"), focus);
    f.setting = setting;
    f
}

/// Profile > Gamer Picture: the stock pictures as the 360's chooser has them (809_ChangeGamerTile.xur: `List_tileGrid`, four to a row, the
/// gamer card with the focused picture on the right), opening on the one worn. The chooser has no slot for a picture of one's own.
pub fn gamerpic_grid(c: &Ctx, s: &Settings) -> Form {
    let rows = (0..13u32)
        .map(|n| {
            Row::new(
                n.to_string(),
                c.strings.tr_args("gamer-picture-n", &[("n", FluentValue::from(n as i64 + 1))]),
            )
            .picture(&gamerpic(n))
        })
        .collect();
    let mut f = Form::new("choice:gamerpic", c.tr("row-change-gamer-picture"), rows, "", s.gamerpic.min(12) as usize).kind(Kind::Tiles);
    f.gamertag = s.gamertag.clone();
    f
}

/// Preferences > Theme: every Guide theme, opening on the one in use.
pub fn theme_list(c: &Ctx) -> Form {
    choices(
        c,
        "theme",
        &c.tr("row-theme"),
        theme_choices(),
        &crate::theme::canonical(&c.settings().theme),
    )
}

/// Home > News: the server's headlines, A opens one in the browser.
pub fn news_form(c: &Ctx, news: &[(String, String)]) -> Form {
    let rows = news
        .iter()
        .map(|(title, url)| Row::new(url.clone(), title.clone()).icon("ico_32x_weblink.png"))
        .collect();
    c.form("news", &c.tr("tile-news"), rows)
}

/// A row of `form` was pressed.
pub fn act(c: &Ctx, form: &Form, row: usize) -> Outcome {
    let (outcome, changed) = decide(c, c.settings(), form, row);
    if let Some(s) = changed {
        c.save(&s);
    }
    outcome
}

/// What pressing `row` of `form` does with the settings `s`: the outcome, and the settings to save when they changed.
fn decide(c: &Ctx, s: Settings, form: &Form, row: usize) -> (Outcome, Option<Settings>) {
    let Some(r) = form.rows.get(row) else { return (Outcome::Nothing, None) };
    if let Some(key) = form.tag.strip_prefix("choice:") {
        let mut s = s;
        match key {
            "theme" => s.theme = r.key.clone(),
            "language" => s.language = r.key.clone(),
            "channel" => s.channel = r.key.clone(),
            "gamerpic" => s.gamerpic = r.key.parse().unwrap_or(0),
            _ => return (Outcome::Nothing, None),
        }
        tracing::info!(target: "settings", setting = key, value = %r.key, "settings.changed");
        return (Outcome::Back, Some(s));
    }
    if let Some(key) = form.tag.strip_prefix("toggle:") {
        let mut s = s;
        if !set_toggle(&mut s, key, r.key == "on") {
            return (Outcome::Nothing, None);
        }
        tracing::info!(target: "settings", setting = key, value = %r.key, "settings.changed");
        let mut f = toggle_form(c, &s, key);
        f.set_focus(row);
        f.sounds.clear();
        f.snap();
        return (Outcome::Changed(Box::new(f)), Some(s));
    }
    if let Some(rest) = form.tag.strip_prefix("folder:") {
        let o = match r.key.as_str() {
            "" => Outcome::Nothing,
            k => open(folder_list(c, rest.split_once(':').map(|x| x.0).unwrap_or(rest), Some(Path::new(k)))),
        };
        return (o, None);
    }
    if form.tag == "news" {
        return (Outcome::Link(r.key.clone()), None);
    }
    let label = r.label.clone();
    let opts = |pairs: &[(&str, &str)]| pairs.iter().map(|(v, id)| (v.to_string(), c.tr(id))).collect::<Vec<_>>();
    let o = match r.key.as_str() {
        "theme" => open(choices(c, "theme", &label, theme_choices(), &crate::theme::canonical(&s.theme))),
        "language" => {
            let mut o = vec![(String::new(), c.tr("language-system"))];
            o.extend(encore_core::i18n::available().into_iter().map(|l| (l.to_string(), l.to_string())));
            open(choices(c, "language", &label, o, &s.language))
        }
        k if toggle_value(&s, k).is_some() => open(toggle_form(c, &s, k)),
        "channel" => open(choices(
            c,
            "channel",
            &label,
            opts(&[("stable", "server-stable"), ("dev", "server-dev")]),
            &s.channel,
        )),
        "gamerpic" => open(gamerpic_grid(c, &s)),
        "azimuth" => {
            let start = (!s.azimuth_dir.is_empty()).then(|| PathBuf::from(&s.azimuth_dir));
            open(folder_list(c, "azimuth", start.as_deref()))
        }
        k if k.starts_with("game-") => {
            let cur = GAMES
                .iter()
                .find(|(g, _)| *g == k)
                .map(|(_, t)| game_folder(&s.azimuth_dir, t))
                .unwrap_or_default();
            let start = (!cur.is_empty()).then(|| PathBuf::from(&cur));
            open(folder_list(c, k, start.as_deref()))
        }
        "data-folder" => Outcome::Reveal(c.config()),
        "setup" if form.tag == "fh2" => Outcome::Setup,
        "new-account" => Outcome::Account(AccountFlow::Create),
        "restore" => Outcome::Account(AccountFlow::Restore),
        "gamertag" => Outcome::Account(AccountFlow::Rename),
        "recovery" => Outcome::Account(AccountFlow::AskCode),
        "xuid" => Outcome::Copy(r.value.clone().unwrap_or_default()),
        "update" if form.tag == "preferences" => Outcome::SelfUpdate,
        k if k.starts_with("link:") => {
            crate::notices::open_link(&k["link:".len()..]);
            Outcome::Nothing
        }
        _ => Outcome::Nothing,
    };
    (o, None)
}

/// X on a folder list: that folder becomes the setting.
pub fn choose_folder(c: &Ctx, form: &Form) -> Outcome {
    let Some(rest) = form.tag.strip_prefix("folder:") else {
        return Outcome::Nothing;
    };
    let (key, path) = rest.split_once(':').unwrap_or((rest, ""));
    if path.is_empty() {
        return Outcome::Nothing;
    }
    let mut s = c.settings();
    if key == "azimuth" {
        s.azimuth_dir = path.to_string();
    } else if let Some((_, t)) = GAMES.iter().find(|(g, _)| *g == key) {
        // the game's own folder, written where Azimuth reads it; Play makes it the one Azimuth starts
        if !encore_core::azimuth::is_game_dir(t, Path::new(path)) {
            return Outcome::Note(c.strings.tr_args("folder-not-game", &[("game", FluentValue::from(t.name))]));
        }
        let az = Path::new(&s.azimuth_dir);
        let mut ini = Ini::read(az).unwrap_or_else(|_| Ini::new_file());
        let sec = format!("title-{}", t.id);
        ini.set(&sec, "folder", path);
        ini.set(&sec, "name", t.name);
        if let Err(e) = ini.write(az) {
            return Outcome::Note(e.to_string());
        }
    }
    c.save(&s);
    tracing::info!(target: "settings", setting = key, folder = %path, "settings.folder_chosen");
    Outcome::Back
}

/// The drives (Windows) or `/` and the home folder, at the top of a folder list.
fn roots() -> Vec<PathBuf> {
    if cfg!(windows) {
        (b'A'..=b'Z')
            .map(|d| PathBuf::from(format!("{}:\\", d as char)))
            .filter(|p| p.is_dir())
            .collect()
    } else {
        let mut v = vec![PathBuf::from("/")];
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(h));
        }
        v
    }
}

/// A folder's sub-folders as a list (`at` None: the drives). Its tag carries the setting and the folder: `folder:<key>:<path>`.
pub fn folder_list(c: &Ctx, key: &str, at: Option<&Path>) -> Form {
    let at = at.filter(|p| p.is_dir());
    let mut rows = Vec::new();
    match at {
        None => rows.extend(
            roots()
                .into_iter()
                .map(|p| Row::new(p.display().to_string(), p.display().to_string()).icon("ico_32x_MU.png")),
        ),
        Some(p) => {
            let up = p.parent().map(|q| q.display().to_string()).unwrap_or_default();
            // the drives when this is a drive's root
            rows.push(Row::new(if up.is_empty() { "?".to_string() } else { up }, c.tr("folder-up")).icon("ico_32x_Back.png"));
            let mut dirs: Vec<PathBuf> = std::fs::read_dir(p)
                .map(|rd| rd.flatten().map(|e| e.path()).filter(|q| q.is_dir()).collect())
                .unwrap_or_default();
            dirs.sort_by_key(|d| d.file_name().map(|n| n.to_string_lossy().to_lowercase()));
            rows.extend(dirs.into_iter().filter_map(|d| {
                let name = d.file_name()?.to_string_lossy().to_string();
                (!name.starts_with('$')).then(|| Row::new(d.display().to_string(), name).icon("ico_32x_Folder.png"))
            }));
        }
    }
    let title = at.map(|p| p.display().to_string()).unwrap_or_else(|| "Azimuth".into());
    let mut f = Form::new(
        format!("folder:{key}:{}", at.map(|p| p.display().to_string()).unwrap_or_default()),
        title,
        rows,
        "",
        0,
    );
    if at.is_some() {
        f.legend.push(("Legend_X.png", "button-choose-folder"));
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(strings: &Strings, dev: bool) -> Ctx<'_> {
        Ctx { dev, strings, update: None }
    }

    fn keys(f: &Form) -> Vec<&str> {
        f.rows.iter().map(|r| r.key.as_str()).collect()
    }

    #[test]
    fn a_folder_list_holds_the_way_up_and_the_sub_folders() {
        let d = std::env::temp_dir().join(format!("encore-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::create_dir_all(d.join("A")).unwrap();
        std::fs::write(d.join("file.txt"), b"x").unwrap();
        let strings = Strings::new("en-US");
        let c = ctx(&strings, true);
        let f = folder_list(&c, "azimuth", Some(&d));
        let labels: Vec<&str> = f.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Up one level", "A", "b"]);
        assert!(f.tag.starts_with("folder:azimuth:"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Account's rows each do something: the gamertag opens the rename keyboard, the recovery code asks first, the id is copied.
    #[test]
    fn account_rows_open_the_rename_ask_before_the_code_and_copy_the_id() {
        let strings = Strings::new("en-US");
        let c = Ctx {
            dev: true,
            strings: &strings,
            update: None,
        };
        let account = Form::new(
            "account",
            "Account",
            vec![
                Row::new("gamertag", "Gamertag").value("Maplefox"),
                Row::new("recovery", "Recovery Code"),
                Row::new("xuid", "Account ID").value(account::xuid_hex(0x9000_0000_0000_0001)),
            ],
            "",
            0,
        );
        assert!(matches!(act(&c, &account, 0), Outcome::Account(AccountFlow::Rename)));
        assert!(matches!(act(&c, &account, 1), Outcome::Account(AccountFlow::AskCode)));
        let Outcome::Copy(id) = act(&c, &account, 2) else { panic!("not copied") };
        assert_eq!(id, "0x9000000000000001");
    }

    #[test]
    fn without_an_account_the_rows_open_the_keyboards() {
        let strings = Strings::new("en-US");
        let c = Ctx {
            dev: true,
            strings: &strings,
            update: None,
        };
        let f = Form::new(
            "account",
            "Account",
            vec![Row::new("new-account", "Create Account"), Row::new("restore", "Enter Recovery Code")],
            "",
            0,
        );
        assert!(matches!(act(&c, &f, 0), Outcome::Account(AccountFlow::Create)));
        assert!(matches!(act(&c, &f, 1), Outcome::Account(AccountFlow::Restore)));
    }

    #[test]
    fn preferences_hold_update_encore_with_the_new_version_only_when_there_is_one() {
        let strings = Strings::new("en-US");
        let mut c = ctx(&strings, true);
        let s = Settings::default();
        assert_eq!(keys(&build(&c, &s, "preferences").unwrap()), ["theme", "language"]);
        c.update = Some("2.0.1".into());
        let f = build(&c, &s, "preferences").unwrap();
        assert_eq!(keys(&f), ["theme", "language", "update"]);
        let row = &f.rows[2];
        assert_eq!((row.label.as_str(), row.value.as_deref()), ("Update Encore", Some("2.0.1")));
        assert!(matches!(decide(&c, s, &f, 2).0, Outcome::SelfUpdate));
    }

    #[test]
    fn a_player_sees_no_language_row_while_english_is_the_only_one_and_no_test_servers() {
        let strings = Strings::new("en-US");
        let s = Settings::default();
        let player = ctx(&strings, false);
        if encore_core::i18n::available().len() == 1 {
            assert_eq!(keys(&build(&player, &s, "preferences").unwrap()), ["theme"]);
        }
        assert!(build(&player, &s, "servers").is_none(), "the Servers tile has nothing for a player");
        assert_eq!(keys(&build(&ctx(&strings, true), &s, "servers").unwrap()), ["channel"]);
    }

    #[test]
    fn the_theme_list_marks_nothing_opens_on_the_theme_in_use_and_names_it_as_the_current_setting() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, true);
        let f = choices(&c, "theme", "Theme", theme_choices(), &crate::theme::canonical("fh2mp"));
        let labels: Vec<&str> = f.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Xbox",
                "FH2MP",
                "Red",
                "Orange",
                "Yellow",
                "Green",
                "Blue",
                "Pink",
                "Red Plastic",
                "Orange Plastic",
                "Yellow Plastic",
                "Green Plastic",
                "Blue Plastic",
                "Pink Plastic"
            ]
        );
        assert_eq!(f.focus, 1);
        assert!(
            f.rows.iter().all(|r| r.icon.is_none() && r.value.is_none() && !r.checked),
            "no check, no per-row value"
        );
        assert_eq!((f.current.as_str(), f.setting.as_deref()), ("Current Setting", Some("FH2MP")));
    }

    #[test]
    fn every_option_of_the_old_settings_dialog_is_on_the_forza_horizon_2_tile() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let f = build(&c, &Settings::default(), "fh2").unwrap();
        // the old header's links (Website, and Patreon when the server names one) close the list; which ones depends on the server
        let links = f.rows.iter().filter(|r| r.key.starts_with("link:https://")).count();
        assert!(
            links >= 1 && f.rows[f.rows.len() - links..].iter().all(|r| r.key.starts_with("link:")),
            "links last: {:?}",
            keys(&f)
        );
        let f = Form::new(f.tag.clone(), f.title.clone(), f.rows[..f.rows.len() - links].to_vec(), "", 0);
        assert_eq!(
            keys(&f),
            [
                "offline",
                "extra-options",
                "achievements",
                "nitro-system",
                "underglow",
                "tcp",
                "crash-reports",
                "setup",
                "saves"
            ]
        );
        let labels: Vec<&str> = f.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Offline Mode",
                "FH2 Extra Options",
                "Achievements",
                "NitroSystem",
                "Underglow",
                "Connect over TCP",
                "Offer Crash Reports",
                "Check My Setup",
                "Save Manager"
            ]
        );
        // the defaults of the FH2MP launcher (settings.py DEFAULTS): offline off, EO and Achievements on, NitroSystem and Underglow off,
        // TCP off, the crash report offer on
        let values: Vec<&str> = f.rows[..7].iter().map(|r| r.value.as_deref().unwrap()).collect();
        assert_eq!(values, ["Off", "On", "On", "Off", "Off", "Off", "On"]);
        let note = |k: &str| f.rows.iter().find(|r| r.key == k).and_then(|r| r.note.clone());
        assert_eq!(note("extra-options").as_deref(), Some("Needed for online play\nRokkuDayo · GPL-3.0"));
        assert_eq!(note("achievements").as_deref(), Some("Trinculo54 · GPL-3.0"));
        assert_eq!(note("nitro-system").as_deref(), Some("qiangqiang101 · MIT"));
        assert_eq!(note("underglow").as_deref(), Some("qiangqiang101 · MIT"));
        assert_eq!(note("tcp").as_deref(), Some("Experimental"));
        assert!(!f.rows[8].enabled, "the save manager waits for wave 2");
        assert!(matches!(decide(&c, Settings::default(), &f, 7).0, Outcome::Setup));
    }

    #[test]
    fn an_on_off_setting_opens_the_radio_pair_and_a_choice_dots_it_and_saves_it() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let s = Settings::default();
        let tile = build(&c, &s, "fh2").unwrap();
        let Outcome::Open(f) = decide(&c, s.clone(), &tile, 0).0 else {
            panic!("offline opens its pair")
        };
        assert_eq!(
            (f.tag.as_str(), f.title.as_str(), f.kind),
            ("toggle:offline", "Offline Mode", Kind::Radio)
        );
        let rows: Vec<(&str, bool)> = f.rows.iter().map(|r| (r.label.as_str(), r.checked)).collect();
        assert_eq!(rows, [("On", false), ("Off", true)]);
        assert_eq!((f.focus, f.setting.as_deref()), (0, Some("Off")), "DefaultFocus is the On button");
        let (o, saved) = decide(&c, s, &f, 0);
        let saved = saved.expect("the choice is saved");
        assert!(saved.offline_mode);
        let Outcome::Changed(f) = o else { panic!("the pair stays") };
        let rows: Vec<bool> = f.rows.iter().map(|r| r.checked).collect();
        assert_eq!((rows, f.setting.as_deref()), (vec![true, false], Some("On")));
    }

    #[test]
    fn an_add_on_toggle_writes_the_games_own_settings_that_play_reads() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let s = Settings::default();
        let f = toggle_form(&c, &s, "extra-options");
        assert_eq!(f.body.as_deref(), Some("Needed for online play\nRokkuDayo · GPL-3.0"));
        let (_, saved) = decide(&c, s, &f, 1);
        let saved = saved.unwrap();
        let fh2: Fh2Settings = serde_json::from_value(saved.game("fh2")).unwrap();
        assert!(!fh2.extra_options && fh2.achievements, "only Extra Options changed");
        let (_, saved) = decide(&c, saved, &toggle_form(&c, &Settings::default(), "tcp"), 0);
        assert!(saved.unwrap().tcp_fallback);
    }

    #[test]
    fn the_gamer_picture_is_a_grid_of_the_13_pictures_on_the_one_worn() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let s = Settings {
            gamerpic: 5,
            gamertag: "DebugFox".into(),
            ..Settings::default()
        };
        let f = gamerpic_grid(&c, &s);
        assert_eq!((f.kind, f.rows.len(), f.focus, f.gamertag.as_str()), (Kind::Tiles, 13, 5, "DebugFox"));
        assert_eq!(f.rows[12].icon.as_deref(), Some("64_fffe07d10002000c0001000c.png"));
        let (o, saved) = decide(&c, s, &f, 12);
        assert!(matches!(o, Outcome::Back));
        assert_eq!(saved.unwrap().gamerpic, 12);
    }

    #[test]
    fn game_folders_end_with_the_data_folder_which_opens_in_the_file_manager() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let f = build(&c, &Settings::default(), "folders").unwrap();
        assert_eq!(keys(&f), ["azimuth", "game-fh2", "game-fh3", "data-folder"]);
        assert_eq!(f.rows[3].label, "Data Folder");
        assert!(matches!(decide(&c, Settings::default(), &f, 3).0, Outcome::Reveal(p) if p == c.config()));
    }

    #[test]
    fn a_news_headline_opens_its_link() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let news = vec![("Release 1.4.4".to_string(), "https://forza.scuffed.af/news/144".to_string())];
        let f = news_form(&c, &news);
        assert_eq!((f.title.as_str(), f.rows[0].label.as_str()), ("News", "Release 1.4.4"));
        assert!(matches!(decide(&c, Settings::default(), &f, 0).0, Outcome::Link(u) if u == "https://forza.scuffed.af/news/144"));
    }
}

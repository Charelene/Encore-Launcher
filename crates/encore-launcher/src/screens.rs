//! The settings screens behind the settings page's tiles, as lists (form.rs), and what their rows do. As in the dash's System Settings:
//! a row with a choice opens the list of choices, which marks nothing and opens on the current one, the current value in the right panel
//! under "Current Setting" (dashSysCslSetClockFormat.xur); an On / Off setting opens a pair of radio buttons
//! (dashSysCslSetConsoleDiscoverable.xur); the gamer picture opens the picture grid (809_ChangeGamerTile.xur); a folder row opens a folder
//! list driven like any other list.

use std::path::{Path, PathBuf};

use encore_core::i18n::{FluentValue, Strings};
use encore_core::settings::Settings;

use encore_core::azimuth::{Ini, Title, title_folder};
use encore_core::home::Card;
use encore_fh2::pins;
use encore_fh2::play::Fh2Settings;

use crate::account;
use crate::form::{Form, Kind, Row};

/// An account flow on the HUD (firstrun.rs) a row starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountFlow {
    /// One of the profile's texts (account::PROFILE_FIELDS), typed on the keyboard.
    ProfileText(&'static str),
    /// A setting of this PC typed on the keyboard (firstrun.rs SETTING_FIELDS: Linux's launch command).
    SettingText(&'static str),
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
    /// This folder in the system's file manager.
    Reveal(PathBuf),
    /// This link in the browser.
    Link(String),
    /// This picture file as the account's gamer picture (uploaded).
    Picture(PathBuf),
    /// The account's gamer picture removed.
    RemovePicture,
    /// Stock picture `n` chosen: shown, and uploaded as the account's picture.
    StockPicture(u32),
    /// News item `i` (of the dash's notices then posts, as `news_form` listed them) in the reader.
    Read(usize),
    /// Azimuth with its own window for this game (its settings), then the game.
    AzimuthWindow(crate::details::Game),
    /// Azimuth into its folder (System > Game Folders > Azimuth): downloaded from the mirror, or from this ZIP.
    InstallAzimuth(Option<PathBuf>),
    /// Copy a Save's second list chose: the box asks about this copy.
    SaveCopy(crate::savecopy::Ask),
    /// The avatar editor (avatar.rs), opened once its pack and data are read.
    Avatar,
}

/// Azimuth's author's Ko-fi, as the FH2MP launcher's setup credits it (wizard.py _acquire_page).
const AZIMUTH_KOFI: &str = "https://ko-fi.com/F1L5254Z5I";

/// The games whose folder Azimuth is told: (row key, title).
const GAMES: [(&str, Title); 2] = [("game-fh2", encore_fh2::TITLE), ("game-fh3", encore_fh3::TITLE)];

/// The add-ons Play installs when they are missing, by row key: (pin, whether online Play needs it).
const ADDONS: [(&str, &pins::Upstream); 6] = [
    ("extra-options", &pins::EXTRA_OPTIONS),
    ("achievements", &pins::ACHIEVEMENTS),
    ("nitro-system", &pins::NITRO_SYSTEM),
    ("underglow", &pins::UNDERGLOW),
    ("lightbars", &pins::POLICE_LIGHTBARS),
    ("quick-chat", &pins::QUICK_CHAT),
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
    /// A newer Encore is there: the Update Encore row (updater.rs).
    pub update: Option<UpdateRow>,
}

/// The Update Encore row of Settings > System: its value (the version, or how far its download is), and whether the version is ready,
/// when the row is Restart to Update and a press restarts into it.
#[derive(Clone, Debug, PartialEq)]
pub struct UpdateRow {
    pub ready: bool,
    pub value: String,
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

/// Whether a row opens a list of its own (the Encore theme draws a chevron on it): a sub-list, a list of choices, a folder list, a game's
/// settings. On / Off rows open their pair too, but the board shows them as values, without one.
fn opens_list(key: &str) -> bool {
    ["open:", "az:", "eo:", "game-", "from:"].iter().any(|p| key.starts_with(p))
        || matches!(
            key,
            "theme" | "type" | "color" | "language" | "channel" | "gamerpic" | "proton" | "prefix" | "azimuth" | "run-with"
        )
}

/// Preferences > Theme's choices: the dash's looks (the `dash` setting), by their own names. The Xbox One dash is hidden for now (the
/// user, 2026-11-26: "hide xb1 setting for now everywhere, it's very WIP"); `--dash xb1` still opens it.
fn theme_choices(c: &Ctx) -> Vec<(String, String)> {
    ["360", "encore"]
        .into_iter()
        .map(|d| (d.to_string(), c.tr(&format!("setting-dash-{d}"))))
        .collect()
}

/// What Preferences calls the `dash` setting's value; an unknown one is the Xbox 360 dash, as the dash itself reads it.
fn theme_name(c: &Ctx, dash: &str) -> String {
    let d = if matches!(dash, "xb1" | "encore") { dash } else { "360" };
    c.tr(&format!("setting-dash-{d}"))
}

fn type_name(c: &Ctx, key: &str) -> String {
    c.tr(if crate::theme::is_plastic(&crate::theme::canonical(key)) {
        "type-plastic"
    } else {
        "type-normal"
    })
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

/// The games start through Proton here (System > Proton is listed).
const LINUX: bool = cfg!(target_os = "linux");

/// The Proton Version setting's value: Automatic, or the name of the Proton's folder (the setting is its `proton` script or the folder).
fn proton_name(c: &Ctx, p: &str) -> String {
    let p = Path::new(p.trim());
    if p.as_os_str().is_empty() {
        return c.tr("value-automatic");
    }
    let dir = if p.file_name().is_some_and(|n| n == "proton") {
        p.parent().unwrap_or(p)
    } else {
        p
    };
    dir.file_name()
        .map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Linux's Run With (the FH2MP launcher's Settings, dialogs.py): Automatic (the Proton found, or the launch command when there is one),
/// Proton, Wine (only when asked for: distro Wine fails Azimuth, launch.py build_command), or the launch command.
fn run_with_choices(c: &Ctx) -> Vec<(String, String)> {
    [
        ("auto", "value-automatic"),
        ("proton", "run-proton"),
        ("wine", "run-wine"),
        ("custom", "run-custom"),
    ]
    .into_iter()
    .map(|(k, id)| (k.to_string(), c.tr(id)))
    .collect()
}

fn run_with_name(c: &Ctx, mode: &str) -> String {
    run_with_choices(c)
        .into_iter()
        .find(|(k, _)| k == mode)
        .map_or_else(|| c.tr("value-automatic"), |(_, n)| n)
}

/// Every Proton found on this PC as a choice (its script, its folder's name), Automatic first.
fn proton_choices(c: &Ctx) -> Vec<(String, String)> {
    let mut o = vec![(String::new(), c.tr("value-automatic"))];
    o.extend(encore_core::launch::find_protons().into_iter().map(|p| {
        let key = p.display().to_string();
        (key.clone(), proton_name(c, &key))
    }));
    o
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
        "fullscreen" => s.fullscreen,
        "offline" => s.offline_mode,
        "tcp" => s.tcp_fallback,
        "crash-reports" => s.crash_report_ask,
        "discord-presence" => s.discord_presence,
        "extra-options" => fh2.extra_options,
        "achievements" => fh2.achievements,
        "nitro-system" => fh2.nitro_system,
        "underglow" => fh2.underglow,
        "lightbars" => fh2.lightbars,
        "quick-chat" => fh2.quick_chat,
        _ => return None,
    })
}

/// Sets an On / Off setting in `s`. False when `key` is none.
fn set_toggle(s: &mut Settings, key: &str, on: bool) -> bool {
    let mut fh2 = fh2_of(s);
    match key {
        "sounds" => s.sounds = on,
        "fullscreen" => s.fullscreen = on,
        "offline" => s.offline_mode = on,
        "tcp" => s.tcp_fallback = on,
        "crash-reports" => s.crash_report_ask = on,
        "discord-presence" => s.discord_presence = on,
        "extra-options" => fh2.extra_options = on,
        "achievements" => fh2.achievements = on,
        "nitro-system" => fh2.nitro_system = on,
        "underglow" => fh2.underglow = on,
        "lightbars" => fh2.lightbars = on,
        "quick-chat" => fh2.quick_chat = on,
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
        lines.push(format!("By {}, {} licence", p.author, p.license));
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
        "fullscreen" => "row-fullscreen",
        "offline" => "row-offline-mode",
        "tcp" => "row-tcp",
        "discord-presence" => "row-discord-presence",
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

/// An Extra Options setting's value as its row shows it: On / Off for a switch, the number for the others, "Not set" when the file has
/// none.
fn eo_value(c: &Ctx, st: &encore_fh2::extra::Setting, cur: Option<&str>) -> String {
    match cur {
        None => c.tr("value-not-set"),
        Some("1") if st.choices.is_empty() => c.tr("value-on"),
        Some("0") if st.choices.is_empty() => c.tr("value-off"),
        Some(v) => v.to_string(),
    }
}

/// An Extra Options switch as the dash's pair of radio buttons (as `toggle_form`), on its value in the ini.
fn eo_toggle_form(c: &Ctx, st: &encore_fh2::extra::Setting, on: bool) -> Form {
    let rows = vec![
        Row::new("on", c.tr("value-on")).checked(on),
        Row::new("off", c.tr("value-off")).checked(!on),
    ];
    let tag = format!("eotoggle:{}:{}", st.section, st.key);
    let mut f = Form::new(tag, st.label, rows, c.tr("current-setting"), 0).kind(Kind::Radio);
    f.setting = Some(on_off(c, on));
    f
}

/// `eo:<section>:<key>` set to `value` in Forza Horizon 2's Extra Options ini: a list of values goes back, a pair (`pair_row`) stays with
/// the new one dotted; the lists under it are read again.
fn eo_write(c: &Ctx, s: &Settings, k: &str, value: &str, pair_row: Option<usize>) -> (Outcome, Option<Settings>) {
    let (section, key) = k["eo:".len()..].split_once(':').unwrap_or_default();
    let Some(st) = encore_fh2::extra::setting(section, key) else {
        return (Outcome::Nothing, None);
    };
    let folder = crate::details::folder(crate::details::Game::Fh2, s, c.dev);
    match encore_fh2::extra::set_option(&folder, section, key, value) {
        Ok(_) => {
            tracing::info!(target: "settings", setting = %format!("extra_options.{section}.{key}"), value, "settings.changed");
            match pair_row {
                Some(row) => {
                    let mut f = eo_toggle_form(c, st, value == "1");
                    f.set_focus(row);
                    f.sounds.clear();
                    f.snap();
                    (Outcome::Changed(Box::new(f)), None)
                }
                None => (Outcome::Back, None),
            }
        }
        Err(e) => (Outcome::Note(e.to_string()), None),
    }
}

/// The screen a settings tile opens, built from the settings as they are now.
pub fn for_tile(c: &Ctx, tile: &str) -> Option<Form> {
    build(c, &c.settings(), tile)
}

/// The screen of `tile` for the settings `s`.
pub fn build(c: &Ctx, s: &Settings, tile: &str) -> Option<Form> {
    let title = match tile {
        t if t.starts_with("game-azimuth:") => "Azimuth".to_string(),
        t if t.starts_with("game-online:") => c.tr("row-online"),
        "game-extra" => encore_fh2::pins::EXTRA_OPTIONS.name.to_string(),
        "azimuth" => format!("Azimuth {}", encore_core::azimuth::VERSION),
        t if t.starts_with("game-extra:") => {
            let id = &t["game-extra:".len()..];
            encore_fh2::extra::SETTING_GROUPS.iter().find(|g| g.0 == id)?.1.to_string()
        }
        t if t.starts_with("savefrom:") => c.tr("title-copy-from"),
        t if t.starts_with("saveto:") => c.tr("title-copy-to"),
        t => c.tr(&format!("tile-{t}")),
    };
    // a row that opens a sub-list of this map
    let sub = |name: &str, icon: &str| Row::new(format!("open:{name}"), c.tr(&format!("tile-{name}"))).icon(icon);
    let rows = match tile {
        // you (the 360's Edit Profile): picture, gamertag, and the account behind them
        "profile" => {
            let mut rows = vec![
                Row::new("gamerpic", c.tr("row-gamer-picture"))
                    .picture(&crate::art::player_picture(s.gamerpic))
                    .value(c.strings.tr_args("gamer-picture-n", &[("n", FluentValue::from(s.gamerpic as i64 + 1))])),
                // the avatar editor, as the Guide's Edit Profile has its Avatar row
                Row::new("avatar", c.tr("row-avatar")).icon("ico_32x_CustomizeAvatar.png"),
            ];
            if account::has_key(c.dev) {
                rows.push(
                    Row::new("gamertag", c.tr("row-gamertag"))
                        .icon("ico_32x_Friend.png")
                        .value(s.gamertag.clone())
                        .enabled(!s.gamertag.is_empty()),
                );
                // the gamercard's texts (the server's /v1/community/profile), as the 360's Edit Profile has them
                rows.extend(account::PROFILE_FIELDS.iter().map(|(field, id, _)| {
                    Row::new(format!("profile:{field}"), c.tr(id))
                        .icon("ico_32x_Friend.png")
                        .value(account::cached(field))
                }));
            }
            rows.push(sub("account", "ico_32x_lock.png"));
            rows
        }
        "account" if account::has_key(c.dev) => {
            let mut rows = Vec::new();
            // the account's id, as the FH2MP launcher's profile menu showed it: A copies it
            if s.xuid != 0 {
                rows.push(
                    Row::new("xuid", c.tr("row-account-id"))
                        .icon("ico_32x_AllItems.png")
                        .value(account::xuid_hex(s.xuid)),
                );
            }
            rows.push(Row::new("recovery", c.tr("row-recovery-code")).icon("ico_32x_lock.png"));
            rows
        }
        "account" => vec![
            Row::new("new-account", c.tr("row-new-account")).icon("ico_32x_addfriend.png"),
            Row::new("restore", c.tr("row-restore-account")).icon("ico_32x_lock.png"),
        ],
        // the dash: how it looks and sounds
        "preferences" => {
            // Theme, Type and Color apart (the user, 2026-11-17); Xbox and Encore come in no plastic, so their Type is Normal and stays
            let mut rows = vec![
                Row::new("theme", c.tr("row-theme"))
                    .icon("ico_32x_home.png")
                    .value(theme_name(c, &s.dash)),
                Row::new("type", c.tr("row-type"))
                    .icon("ico_32x_aspect.png")
                    .value(type_name(c, &s.theme))
                    .enabled(crate::theme::preset(&s.theme).plastic_too),
                Row::new("color", c.tr("row-color"))
                    .icon("ico_32x_changeTheme.png")
                    .value(crate::theme::preset(&s.theme).name),
                toggle_row(c, s, "fullscreen", toggle_label(c, "fullscreen"), "ico_32x_FullScreen.png"),
                toggle_row(c, s, "sounds", toggle_label(c, "sounds"), "ico_32x_volume.png"),
                toggle_row(c, s, "discord-presence", toggle_label(c, "discord-presence"), "ico_32x_Friend.png"),
            ];
            if has_languages(c) {
                rows.push(
                    Row::new("language", c.tr("row-language"))
                        .icon("ico_32x_systemSet.png")
                        .value(language_name(c, &s.language)),
                );
            }
            rows
        }
        // this PC
        "system" => {
            let mut rows = vec![sub("folders", "ico_32x_Folder.png"), sub("storage", "ico_32x_MU.png")];
            if LINUX {
                rows.push(sub("proton", "ico_32x_systemSet.png"));
            }
            if let Some(u) = &c.update {
                let label = if u.ready { "row-restart-update" } else { "row-update-encore" };
                rows.push(Row::new("update", c.tr(label)).icon("ico_32x_Download.png").value(u.value.clone()));
            }
            rows.push(
                Row::new("version", c.tr("row-version"))
                    .icon("ico_32x_info.png")
                    .value(encore_core::version().to_string())
                    .enabled(false),
            );
            // Live or PTR (the dev stack): the launcher's server and the games' (channel "dev": api::set_server, Api::from_settings)
            rows.push(
                Row::new("channel", c.tr("row-server"))
                    .icon("ico_32x_network.png")
                    .value(server_name(c, &s.channel)),
            );
            rows
        }
        "folders" => {
            let has_azimuth = Path::new(&s.azimuth_dir).join("azimuth.exe").is_file();
            let mut rows = vec![
                Row::new("open:azimuth", "Azimuth")
                    .icon("ico_32x_Folder.png")
                    .value(folder_value(c, &s.azimuth_dir)),
            ];
            // Forza Horizon 2's folder only while this Encore runs it (details::FH2_ON)
            rows.extend(
                GAMES
                    .iter()
                    .filter(|(key, _)| *key != "game-fh2" || crate::details::fh2_on())
                    .map(|(key, t)| {
                        Row::new(*key, t.name)
                            .icon("ico_32x_Folder.png")
                            .value(folder_value(c, &game_folder(&s.azimuth_dir, t)))
                            .enabled(has_azimuth)
                    }),
            );
            rows
        }
        // a game's Azimuth settings (Game Details > options): in its azimuth.ini where Azimuth's window writes them, the game's own
        // [title-<id>] or [launcher] (azimuth::setting_section, SETTING_CHOICES); and Azimuth's window itself
        t if t.starts_with("game-azimuth:") => {
            let g = crate::details::Game::from_id(&t["game-azimuth:".len()..]);
            let ini = Ini::read(&crate::details::folder(g, s, c.dev)).ok();
            let mut rows: Vec<Row> = encore_core::azimuth::SETTING_CHOICES
                .iter()
                .map(|(key, label, opts)| {
                    let cur = ini
                        .as_ref()
                        .and_then(|i| encore_core::azimuth::get_setting(i, g.title(), key))
                        .unwrap_or_default();
                    // a value of Azimuth's window the list has not (a custom aspect ratio) as Azimuth wrote it
                    let shown = match opts.iter().find(|(_, v)| *v == cur) {
                        Some((n, _)) => n.to_string(),
                        None if cur.is_empty() => c.tr("value-not-set"),
                        None => cur,
                    };
                    Row::new(format!("az:{}:{key}", g.id()), *label)
                        .icon("ico_32x_systemSet.png")
                        .value(shown)
                        .enabled(ini.as_ref().is_some_and(|i| encore_core::azimuth::can_set(i, g.title(), key)))
                })
                .collect();
            rows.push(Row::new(format!("az-window:{}", g.id()), c.tr("row-azimuth-window")).icon("ico_32x_app.png"));
            rows
        }
        // Forza Horizon 2's Extra Options settings (its FH2_ExtraOptions.ini, the player's own file), in groups as a player looks for them
        "game-extra" => encore_fh2::extra::SETTING_GROUPS
            .iter()
            .map(|(id, name, _)| Row::new(format!("open:game-extra:{id}"), *name).icon("ico_32x_systemSet.png"))
            .collect(),
        t if t.starts_with("game-extra:") => {
            let id = &t["game-extra:".len()..];
            let group = encore_fh2::extra::SETTING_GROUPS.iter().find(|g| g.0 == id)?;
            let ini = encore_fh2::extra::read_ini(&crate::details::folder(crate::details::Game::Fh2, s, c.dev));
            group
                .2
                .iter()
                .map(|st| {
                    let cur = ini.as_deref().and_then(|d| encore_fh2::extra::get_in(d, st.section, st.key));
                    Row::new(format!("eo:{}:{}", st.section, st.key), st.label)
                        .icon("ico_32x_systemSet.png")
                        .value(eo_value(c, st, cur.as_deref()))
                        .enabled(ini.is_some())
                })
                .collect()
        }
        // a game's online settings (FH2MP's Settings dialog). Forza Horizon 3 has the crash reports only: nothing it plays offline goes
        // online, and its relay stands in for TCP (encore-fh3 play.rs)
        "game-online:fh2" => vec![
            toggle_row(c, s, "offline", toggle_label(c, "offline"), "ico_32x_OfflineCapability.png"),
            toggle_row(c, s, "tcp", toggle_label(c, "tcp"), "ico_32x_network.png"),
            toggle_row(c, s, "crash-reports", toggle_label(c, "crash-reports"), "ico_32x_info.png"),
        ],
        "game-online:fh3" => vec![toggle_row(c, s, "crash-reports", toggle_label(c, "crash-reports"), "ico_32x_info.png")],
        // Game Details > saves > Copy a Save (the FH2MP launcher's save manager, More options): what is copied, then onto which profile
        t if t.starts_with("savefrom:") => {
            let g = crate::details::Game::from_id(&t["savefrom:".len()..]);
            let folder = crate::details::folder(g, s, c.dev);
            crate::details::copy_sources(g, &folder, s.xuid, &s.gamertag, c.strings)
                .into_iter()
                .map(|p| pick_row("from", p))
                .collect()
        }
        t if t.starts_with("saveto:") => {
            let (g, from) = t["saveto:".len()..].split_once(':')?;
            let g = crate::details::Game::from_id(g);
            let folder = crate::details::folder(g, s, c.dev);
            crate::details::copy_targets(g, &folder, s.xuid, &s.gamertag, Path::new(from), c.strings)
                .into_iter()
                .map(|p| pick_row("to", p))
                .collect()
        }
        // the gamer picture: the 360's stock ones, one from this PC, or none (the server keeps the one the others see)
        "gamerpic" => vec![
            Row::new("stock", c.tr("row-stock-pictures")).icon("ico_32x_GamerPics.png"),
            Row::new("upload", c.tr("row-picture-from-pc")).icon("ico_32x_PC.png"),
            Row::new("remove", c.tr("row-remove-picture"))
                .icon("ico_32x_No.png")
                .enabled(crate::art::OWN_PICTURE.load(std::sync::atomic::Ordering::Relaxed)),
        ],
        // Azimuth (the FH2MP launcher's wizard.py _azimuth and _acquire_page, canvas board 8's Azimuth scene): its folder (one with
        // azimuth.exe, or an empty one; Encore's own while none is chosen), getting it into that folder (downloaded from the mirror, as
        // Play does when it is missing, or from the player's ZIP), and its author's Ko-fi; the credit is the list's body
        "azimuth" => {
            let has = !s.azimuth_dir.is_empty() && Path::new(&s.azimuth_dir).join("azimuth.exe").is_file();
            let mut download = Row::new("azimuth-download", c.tr("row-download-azimuth"))
                .icon("ico_32x_Download.png")
                .enabled(!has);
            if has {
                download = download.value(c.tr("value-installed"));
            }
            vec![
                Row::new("azimuth", c.tr("row-azimuth-folder"))
                    .icon("ico_32x_Folder.png")
                    .value(if s.azimuth_dir.is_empty() {
                        c.tr("value-automatic")
                    } else {
                        s.azimuth_dir.clone()
                    }),
                download,
                Row::new("azimuth-zip", c.tr("row-azimuth-zip")).icon("ico_32x_MU.png"),
                Row::new("support-azimuth", c.tr("row-support-azimuth")).icon("ico_32x_weblink.png"),
            ]
        }
        // Linux: what the games start with (encore-core launch.rs build_command): Proton, Wine or the player's own command; the Proton and
        // its prefix (proton_target), Encore's choice unless set; the command with {exe} and {dir} for Azimuth and its folder
        "proton" => vec![
            Row::new("run-with", c.tr("row-run-with"))
                .icon("ico_32x_app.png")
                .value(run_with_name(c, &s.launch_mode)),
            Row::new("proton", c.tr("row-proton-version"))
                .icon("ico_32x_systemSet.png")
                .value(proton_name(c, &s.proton)),
            Row::new("prefix", c.tr("row-proton-prefix"))
                .icon("ico_32x_Folder.png")
                .value(if s.prefix.is_empty() {
                    c.tr("value-automatic")
                } else {
                    s.prefix.clone()
                }),
            Row::new("command", c.tr("row-launch-command"))
                .icon("ico_32x_systemSet.png")
                .value(if s.custom_command.trim().is_empty() {
                    c.tr("value-not-set")
                } else {
                    s.custom_command.clone()
                })
                .note(c.tr("note-launch-command")),
        ],
        "storage" => vec![
            Row::new("data-folder", c.tr("row-data-folder"))
                .icon("ico_32x_Folder.png")
                .value(c.config().display().to_string()),
            Row::new("logs-folder", c.tr("row-logs-folder"))
                .icon("ico_32x_Folder.png")
                .value(encore_core::paths::cache_dir(c.dev).display().to_string()),
        ],
        _ => return None,
    };
    let rows = rows.into_iter().map(|r| {
        let more = opens_list(&r.key);
        r.more(more)
    });
    let mut f = c.form(tile, &title, rows.collect());
    if tile == "azimuth" {
        f.body = Some(c.tr("azimuth-credit"));
    }
    // saves are not settings: no "Current Setting" over them (the panel reads the save itself, as the news list's)
    if is_copy_list(tile) {
        f.current.clear();
    }
    Some(f)
}

/// A save of Copy a Save's lists as a row: `from:<folder>` or `to:<folder>`.
fn pick_row(side: &str, p: crate::details::Pick) -> Row {
    Row::new(format!("{side}:{}", p.path.display()), p.name)
        .icon(p.icon)
        .value(p.value)
        .note(p.note)
        .enabled(p.enabled)
}

/// Copy a Save's lists: `savefrom:<game>`, `saveto:<game>:<from folder>`.
pub fn is_copy_list(tag: &str) -> bool {
    tag.starts_with("savefrom:") || tag.starts_with("saveto:")
}

/// A row of Copy a Save's lists, for the settings `s`: a save to copy opens the profiles to copy it onto (a list over this one, so B
/// comes back to it); a profile there is the copy the box asks about. None for any other list.
pub fn copy_pick(c: &Ctx, s: &Settings, form: &Form, row: usize) -> Option<Outcome> {
    let r = form.rows.get(row)?;
    if let Some(g) = form.tag.strip_prefix("savefrom:") {
        let from = r.key.strip_prefix("from:")?;
        return Some(build(c, s, &format!("saveto:{g}:{from}")).map_or(Outcome::Nothing, open));
    }
    let (g, from) = form.tag.strip_prefix("saveto:")?.split_once(':')?;
    let to = r.key.strip_prefix("to:")?;
    let game = crate::details::Game::from_id(g);
    // the save by the name its list gave it
    let folder = crate::details::folder(game, s, c.dev);
    let from_name = crate::details::copy_sources(game, &folder, s.xuid, &s.gamertag, c.strings)
        .into_iter()
        .find(|p| p.path == Path::new(from))
        .map_or_else(|| from.to_string(), |p| p.name);
    Some(Outcome::SaveCopy(crate::savecopy::Ask {
        game,
        from: PathBuf::from(from),
        to: PathBuf::from(to),
        from_name,
        to_name: r.label.clone(),
    }))
}

/// Preferences > Theme, Type or Color (`which`): its choices, opening on the one in use, whose name is the right panel's value. Theme is
/// the dash (Xbox 360, Xbox One, Encore); Type is Normal or Plastic; Color is the Guide's eight presets in its order.
pub fn theme_form(c: &Ctx, s: &Settings, which: &str) -> Form {
    let key = crate::theme::canonical(&s.theme);
    let (title, options, at) = match which {
        "type" => (
            c.tr("row-type"),
            vec![("normal".to_string(), c.tr("type-normal")), ("plastic".to_string(), c.tr("type-plastic"))],
            if crate::theme::is_plastic(&key) { "plastic" } else { "normal" }.to_string(),
        ),
        "color" => (
            c.tr("row-color"),
            crate::theme::PRESETS.iter().map(|p| (p.key.to_string(), p.name.to_string())).collect(),
            crate::theme::preset(&key).key.to_string(),
        ),
        _ => {
            let at = if matches!(s.dash.as_str(), "xb1" | "encore") {
                s.dash.clone()
            } else {
                "360".into()
            };
            (c.tr("row-theme"), theme_choices(c), at)
        }
    };
    choices(c, which, &title, options, &at)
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

/// Preferences > Theme (`--screen theme`), Type or Color (`--screen color`), opening on the one in use.
pub fn theme_list(c: &Ctx, which: &str) -> Form {
    theme_form(c, &c.settings(), which)
}

/// Seconds since 1970, now.
pub fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// What an item is, as its card's tag says it ("PATCH NOTES" -> "Patch Notes"; a word with a digit, a game's name, stays as written).
fn kind_words(tag: &str) -> String {
    tag.split_whitespace()
        .map(|w| {
            if w.chars().any(|ch| ch.is_ascii_digit()) {
                return w.to_string();
            }
            let mut cs = w.chars();
            cs.next()
                .map(|f| f.to_uppercase().chain(cs.flat_map(char::to_lowercase)).collect())
                .unwrap_or_default()
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// A post's time as the Guide's message view writes it (messages.cpp `draw_message`): "11/16/2026", "8:22 PM" (the Guide puts two
/// spaces before AM/PM; one reads as a time), and how long ago.
fn dated(at: f64, now: f64) -> [String; 3] {
    use chrono::TimeZone;
    let Some(t) = chrono::Local.timestamp_opt(at as i64, 0).single() else {
        return Default::default();
    };
    [
        t.format("%-m/%-d/%Y").to_string(),
        t.format("%-I:%M %p").to_string(),
        encore_core::home::ago(&serde_json::json!(at), now),
    ]
}

/// Home > News' items: the server's announcements (the message of the day, a hotfix notice; blank ones left out), each under the game it
/// is from, then the server's posts.
pub fn news_items(c: &Ctx, notices: &[Option<&str>], posts: &[Card]) -> Vec<Card> {
    notices
        .iter()
        .flatten()
        .filter(|t| !t.trim().is_empty())
        .map(|t| Card {
            kind: "notice".into(),
            tag: c.tr("notice-kind"),
            title: c.tr("notice-title"),
            text: t.trim().to_string(),
            ..Default::default()
        })
        .chain(posts.iter().cloned())
        .collect()
}

/// Home > News: the server's announcements first (the message of the day and a hotfix notice, each under its game's name; the FH2MP
/// launcher showed them as a banner, never as a box over the window), then the posts. The right panel says what the focused one is and
/// when it came, and its first lines; A opens it in the reader.
pub fn news_form(c: &Ctx, items: &[Card], now: f64) -> Form {
    let rows = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            // which game it is from, what it is, how long ago
            let ago = it.at.map(|t| dated(t, now)[2].clone()).unwrap_or_default();
            let head = [it.game.clone(), kind_words(&it.tag), ago]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            let icon = if it.kind == "notice" {
                "ico_32x_info.png"
            } else {
                "ico_32x_weblink.png"
            };
            Row::new(format!("read:{i}"), it.title.clone())
                .icon(icon)
                .value(head)
                .note(it.text.trim())
        })
        .collect();
    // news and notices are not settings: no "Current Setting" over them (the panel reads the item itself)
    Form::new("news", c.tr("tile-news"), rows, "", 0)
}

/// A post or a notice in the reader (form.rs Kind::Reader, the Guide's message view): what it is and when on the left, Open in Browser
/// under them when it has a link (X does the same), its picture and text on the right.
pub fn reader(c: &Ctx, it: &Card, now: f64) -> Form {
    let rows = if it.url.is_empty() {
        Vec::new()
    } else {
        vec![Row::new("link", c.tr("row-open-in-browser")).icon("ico_32x_weblink.png")]
    };
    let empty = rows.is_empty();
    let mut f = Form::new(format!("read:{}", it.url), it.title.clone(), rows, "", 0).kind(Kind::Reader);
    f.facts = std::iter::once(it.game.clone())
        .chain(std::iter::once(kind_words(&it.tag)))
        .chain(it.at.into_iter().flat_map(|t| dated(t, now)))
        .filter(|l| !l.is_empty())
        .collect();
    let body = if it.body.trim().is_empty() { &it.text } else { &it.body };
    f.body = Some(body.clone());
    f.picture = (!it.image.is_empty()).then(|| format!("file:{}", it.image));
    if empty {
        f.legend = vec![("Legend_B.png", "button-back")];
    }
    f
}

/// A row of `form` was pressed.
pub fn act(c: &Ctx, form: &Form, row: usize) -> Outcome {
    let (outcome, changed) = decide(c, c.settings(), form, row);
    if let Some(s) = changed {
        c.save(&s);
    }
    outcome
}

/// A System row's action by its key and words alone: the first run's setup pages (canvas A0) act as System's rows do.
pub fn act_key(c: &Ctx, key: &str, label: &str) -> Outcome {
    act(c, &Form::new("setup", "", vec![Row::new(key, label)], "", 0), 0)
}

/// `path` as the folder of `key` (azimuth, prefix, game-<id>), as X on its folder list chooses it: Back once set, else a Note why not.
pub fn use_folder(c: &Ctx, key: &str, path: &str) -> Outcome {
    choose_folder(c, &Form::new(format!("folder:{key}:{path}"), "", vec![], "", 0))
}

/// What pressing `row` of `form` does with the settings `s`: the outcome, and the settings to save when they changed.
fn decide(c: &Ctx, s: Settings, form: &Form, row: usize) -> (Outcome, Option<Settings>) {
    let Some(r) = form.rows.get(row) else { return (Outcome::Nothing, None) };
    if is_copy_list(&form.tag) {
        return (copy_pick(c, &s, form, row).unwrap_or(Outcome::Nothing), None);
    }
    if let Some(key) = form.tag.strip_prefix("choice:") {
        let mut s = s;
        match key {
            // Theme: the dash; Xbox One takes over at once (dash.rs Both), Encore and Xbox 360 swap the look of this one
            "theme" => s.dash = r.key.clone(),
            "type" => s.theme = crate::theme::typed(&s.theme, r.key == "plastic"),
            "color" => s.theme = crate::theme::colored(&s.theme, &r.key),
            "language" => s.language = r.key.clone(),
            "channel" => {
                s.channel = r.key.clone();
                encore_core::api::set_server(&s.channel);
            }
            "launch_mode" => s.launch_mode = r.key.clone(),
            // a Proton of the player's: the games start with it (mode "proton" also passes over a custom launch command); Automatic:
            // the newest found
            "proton" => {
                s.proton = r.key.clone();
                s.launch_mode = if r.key.is_empty() { "auto" } else { "proton" }.into();
            }
            "gamerpic" => {
                s.gamerpic = r.key.parse().unwrap_or(0);
                tracing::info!(target: "settings", setting = "gamerpic", value = %r.key, "settings.changed");
                return (Outcome::StockPicture(s.gamerpic), Some(s));
            }
            // an Azimuth setting: written into that game's azimuth.ini, as Azimuth's own window would
            k if k.starts_with("azimuth:") => {
                let mut parts = k["azimuth:".len()..].splitn(2, ':');
                let (g, setting) = (crate::details::Game::from_id(parts.next().unwrap_or("")), parts.next().unwrap_or(""));
                let folder = crate::details::folder(g, &s, c.dev);
                return match encore_core::azimuth::set_settings(&folder, g.title(), &[(setting, r.key.as_str())]) {
                    Ok(()) => {
                        tracing::info!(target: "settings", setting = %format!("azimuth.{setting}"), value = %r.key, game = g.id(), "settings.changed");
                        (Outcome::Back, None)
                    }
                    Err(e) => (Outcome::Note(e.to_string()), None),
                };
            }
            // an Extra Options setting with values: written into its ini
            k if k.starts_with("eo:") => return eo_write(c, &s, k, &r.key, None),
            _ => return (Outcome::Nothing, None),
        }
        tracing::info!(target: "settings", setting = key, value = %r.key, "settings.changed");
        return (Outcome::Back, Some(s));
    }
    // an Extra Options On / Off: written, and the pair stays with the new one dotted
    if let Some(k) = form.tag.strip_prefix("eotoggle:") {
        let value = if r.key == "on" { "1" } else { "0" };
        return eo_write(c, &s, &format!("eo:{k}"), value, Some(row));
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
    // Azimuth's ZIP: folders open, a ZIP is checked at once (every file, the pinned exe) and installed when it is Azimuth's
    if form.tag.starts_with("zipfile:") {
        let o = match r.key.split_once(':') {
            Some(("dir", d)) => open(zip_list(c, (!d.is_empty()).then(|| Path::new(d)))),
            Some(("file", f)) => match encore_core::azimuth_install::validate_archive(Path::new(f)) {
                Ok(_) => Outcome::InstallAzimuth(Some(PathBuf::from(f))),
                Err(e) => Outcome::Note(e),
            },
            _ => Outcome::Nothing,
        };
        return (o, None);
    }
    // a picture to upload: folders open, an image file is the choice
    if form.tag.starts_with("picfile:") {
        let o = match r.key.split_once(':') {
            Some(("dir", d)) => open(picture_list(c, (!d.is_empty()).then(|| Path::new(d)))),
            Some(("file", f)) => Outcome::Picture(PathBuf::from(f)),
            _ => Outcome::Nothing,
        };
        return (o, None);
    }
    if let Some(rest) = form.tag.strip_prefix("folder:") {
        let key = rest.split_once(':').map(|x| x.0).unwrap_or(rest);
        let o = match r.key.as_str() {
            "" => Outcome::Nothing,
            // the prefix list's Automatic row
            AUTOMATIC if key == "prefix" => {
                let mut s = s;
                s.prefix.clear();
                tracing::info!(target: "settings", setting = "prefix", value = "automatic", "settings.changed");
                return (Outcome::Back, Some(s));
            }
            k => open(folder_list(c, key, Some(Path::new(k)))),
        };
        return (o, None);
    }
    if form.tag == "news" {
        let o = r
            .key
            .strip_prefix("read:")
            .and_then(|i| i.parse().ok())
            .map_or(Outcome::Nothing, Outcome::Read);
        return (o, None);
    }
    if let Some(url) = form.tag.strip_prefix("read:") {
        let o = if r.key == "link" {
            Outcome::Link(url.to_string())
        } else {
            Outcome::Nothing
        };
        return (o, None);
    }
    let label = r.label.clone();
    let opts = |pairs: &[(&str, &str)]| pairs.iter().map(|(v, id)| (v.to_string(), c.tr(id))).collect::<Vec<_>>();
    let o = match r.key.as_str() {
        k @ ("theme" | "type" | "color") => open(theme_form(c, &s, k)),
        k if k.starts_with("open:") => build(c, &s, &k["open:".len()..]).map_or(Outcome::Nothing, open),
        "logs-folder" => Outcome::Reveal(encore_core::paths::cache_dir(c.dev)),
        k if k.starts_with("az:") => {
            let mut parts = k["az:".len()..].splitn(2, ':');
            let (g, setting) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            match encore_core::azimuth::SETTING_CHOICES.iter().find(|(key, _, _)| *key == setting) {
                Some((key, label, opts)) => {
                    let game = crate::details::Game::from_id(g);
                    let cur = Ini::read(&crate::details::folder(game, &s, c.dev))
                        .ok()
                        .and_then(|i| encore_core::azimuth::get_setting(&i, game.title(), key))
                        .unwrap_or_default();
                    let o = opts.iter().map(|(n, v)| (v.to_string(), n.to_string())).collect();
                    open(choices(c, &format!("azimuth:{g}:{key}"), label, o, &cur))
                }
                None => Outcome::Nothing,
            }
        }
        k if k.starts_with("az-window:") => Outcome::AzimuthWindow(crate::details::Game::from_id(&k["az-window:".len()..])),
        k if k.starts_with("eo:") => {
            let (section, key) = k["eo:".len()..].split_once(':').unwrap_or_default();
            match encore_fh2::extra::setting(section, key) {
                Some(st) => {
                    let ini = encore_fh2::extra::read_ini(&crate::details::folder(crate::details::Game::Fh2, &s, c.dev));
                    let cur = ini
                        .as_deref()
                        .and_then(|d| encore_fh2::extra::get_in(d, section, key))
                        .unwrap_or_default();
                    if st.choices.is_empty() {
                        open(eo_toggle_form(c, st, cur == "1"))
                    } else {
                        let o = st.choices.iter().map(|v| (v.to_string(), v.to_string())).collect();
                        open(choices(c, &format!("eo:{section}:{key}"), st.label, o, &cur))
                    }
                }
                None => Outcome::Nothing,
            }
        }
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
        "gamerpic" => build(c, &s, "gamerpic").map_or(Outcome::Nothing, open),
        "avatar" => Outcome::Avatar,
        "stock" => open(gamerpic_grid(c, &s)),
        "upload" => {
            let pictures = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|h| PathBuf::from(h).join("Pictures"))
                .filter(|p| p.is_dir());
            open(picture_list(c, pictures.as_deref()))
        }
        "remove" => Outcome::RemovePicture,
        "proton" => open(choices(c, "proton", &label, proton_choices(c), &s.proton)),
        "run-with" => open(choices(c, "launch_mode", &label, run_with_choices(c), &s.launch_mode)),
        "command" => Outcome::Account(AccountFlow::SettingText("custom_command")),
        "prefix" => {
            let start = (!s.prefix.is_empty()).then(|| PathBuf::from(&s.prefix));
            open(folder_list(c, "prefix", start.as_deref()))
        }
        "azimuth" => {
            let start = (!s.azimuth_dir.is_empty()).then(|| PathBuf::from(&s.azimuth_dir));
            open(folder_list(c, "azimuth", start.as_deref()))
        }
        "azimuth-download" => Outcome::InstallAzimuth(None),
        "azimuth-zip" => open(zip_list(c, None)),
        "support-azimuth" => Outcome::Link(AZIMUTH_KOFI.into()),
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
        "new-account" => Outcome::Account(AccountFlow::Create),
        "restore" => Outcome::Account(AccountFlow::Restore),
        "gamertag" => Outcome::Account(AccountFlow::Rename),
        k if k.starts_with("profile:") => match account::PROFILE_FIELDS.iter().find(|(f, _, _)| *f == &k["profile:".len()..]) {
            Some((field, _, _)) => Outcome::Account(AccountFlow::ProfileText(field)),
            None => Outcome::Nothing,
        },
        "recovery" => Outcome::Account(AccountFlow::AskCode),
        "xuid" => Outcome::Copy(r.value.clone().unwrap_or_default()),
        "update" if form.tag == "system" => Outcome::SelfUpdate,
        k if k.starts_with("link:") => Outcome::Link(k["link:".len()..].to_string()),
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
        // one with Azimuth in it, or an empty one Azimuth goes into (wizard.py _fresh_install: "This folder contains other files")
        let p = Path::new(path);
        let empty = std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_none());
        if !p.join("azimuth.exe").is_file() && !empty {
            return Outcome::Note(c.tr("folder-not-azimuth"));
        }
        s.azimuth_dir = path.to_string();
    } else if key == "prefix" {
        if !prefix_folder(Path::new(path)) {
            return Outcome::Note(c.tr("folder-not-prefix"));
        }
        s.prefix = path.to_string();
    } else if let Some((_, t)) = GAMES.iter().find(|(g, _)| *g == key) {
        // the game's own folder, written where Azimuth reads it; Play makes it the one Azimuth starts
        if !encore_core::azimuth::is_game_dir(t, Path::new(path)) {
            return Outcome::Note(c.strings.tr_args("folder-not-game", &[("game", FluentValue::from(t.name))]));
        }
        let az = Path::new(&s.azimuth_dir);
        let mut ini = Ini::read(az).unwrap_or_else(|_| Ini::new_file());
        let sec = format!("title-{}", t.id);
        // as Azimuth sees it: off Windows the folder's Z:\ path, which every prefix has
        ini.set(&sec, "folder", &encore_core::azimuth::wine_path(Path::new(path)));
        ini.set(&sec, "name", t.name);
        if let Err(e) = ini.write(az) {
            return Outcome::Note(e.to_string());
        }
    }
    c.save(&s);
    tracing::info!(target: "settings", setting = key, folder = %path, "settings.folder_chosen");
    Outcome::Back
}

/// A folder's sub-folders and pictures (PNG, JPEG, WebP, BMP), to pick a gamer picture (`at` None: the drives). A folder opens, a
/// picture is the choice.
pub fn picture_list(c: &Ctx, at: Option<&Path>) -> Form {
    file_list(
        c,
        at,
        "picfile",
        &c.tr("row-picture-from-pc"),
        &["png", "jpg", "jpeg", "webp", "bmp"],
        "ico_32x_GamerPics.png",
    )
}

/// A folder's sub-folders and ZIP files, to pick Azimuth's ZIP (wizard.py _zip_browse; `at` None: the drives).
pub fn zip_list(c: &Ctx, at: Option<&Path>) -> Form {
    file_list(c, at, "zipfile", &c.tr("row-azimuth-zip"), &["zip"], "ico_32x_MU.png")
}

/// A folder's sub-folders and its files of the extensions `exts` (`at` None: the drives), as a list tagged `<tag>:<folder>` whose rows are
/// `dir:<path>` and `file:<path>`; `top` is its title at the drives.
fn file_list(c: &Ctx, at: Option<&Path>, tag: &str, top: &str, exts: &[&str], icon: &str) -> Form {
    let at = at.filter(|p| p.is_dir());
    let mut rows = Vec::new();
    match at {
        None => rows.extend(
            roots()
                .into_iter()
                .map(|p| Row::new(format!("dir:{}", p.display()), p.display().to_string()).icon("ico_32x_MU.png")),
        ),
        Some(p) => {
            let up = p.parent().map(|q| q.display().to_string()).unwrap_or_default();
            rows.push(Row::new(format!("dir:{up}"), c.tr("folder-up")).icon("ico_32x_Back.png"));
            let mut entries: Vec<PathBuf> = std::fs::read_dir(p)
                .map(|rd| rd.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            entries.sort_by_key(|d| (!d.is_dir(), d.file_name().map(|n| n.to_string_lossy().to_lowercase())));
            let wanted = |q: &Path| {
                q.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| exts.contains(&e.to_ascii_lowercase().as_str()))
            };
            rows.extend(entries.into_iter().filter_map(|d| {
                let name = d.file_name()?.to_string_lossy().to_string();
                if name.starts_with(['$', '.']) {
                    return None;
                }
                if d.is_dir() {
                    Some(Row::new(format!("dir:{}", d.display()), name).icon("ico_32x_Folder.png"))
                } else if wanted(&d) {
                    Some(Row::new(format!("file:{}", d.display()), name).icon(icon))
                } else {
                    None
                }
            }));
        }
    }
    let title = at.map_or_else(|| top.to_string(), |p| p.display().to_string());
    Form::new(
        format!("{tag}:{}", at.map(|p| p.display().to_string()).unwrap_or_default()),
        title,
        rows,
        "",
        0,
    )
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

/// The prefix folder list's first row: the setting back to Encore's choice (no folder is named so: folder rows are absolute paths).
const AUTOMATIC: &str = "automatic:";

/// A folder that can be the Proton prefix: an empty one, where Play makes the prefix (encore-core linux.rs prepare), or one Proton made.
fn prefix_folder(p: &Path) -> bool {
    std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_none()) || p.join("pfx").is_dir()
}

/// A folder's sub-folders as a list (`at` None: the drives). Its tag carries the setting and the folder: `folder:<key>:<path>`. The
/// prefix's list starts with Automatic.
pub fn folder_list(c: &Ctx, key: &str, at: Option<&Path>) -> Form {
    let at = at.filter(|p| p.is_dir());
    let mut rows = Vec::new();
    if key == "prefix" {
        rows.push(Row::new(AUTOMATIC, c.tr("value-automatic")).icon("ico_32x_systemSet.png"));
    }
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
    let title = at
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| if key == "prefix" { c.tr("row-proton-prefix") } else { "Azimuth".into() });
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

    /// The user's map (2026-11-16): Profile is you, Preferences the dash, System this PC; each holds only its own rows, sub-lists open
    /// by name. Expected rows are the plan's, row by row.
    #[test]
    fn every_setting_lives_in_one_place_as_the_users_map_says() {
        let strings = Strings::new("en-US");
        let player = ctx(&strings, false);
        let s = Settings::default();
        let rows = |tile: &str| keys(&build(&player, &s, tile).unwrap()).iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let english_only = encore_core::i18n::available().len() == 1;
        if english_only {
            assert_eq!(rows("preferences"), ["theme", "type", "color", "fullscreen", "sounds"]);
        }
        let system: &[&str] = if LINUX {
            &["open:folders", "open:storage", "open:proton", "version", "channel"]
        } else {
            &["open:folders", "open:storage", "version", "channel"]
        };
        assert_eq!(rows("system"), system, "Server (Live or PTR) for every player");
        assert_eq!(rows("proton"), ["run-with", "proton", "prefix", "command"]);
        assert_eq!(rows("folders"), ["open:azimuth", "game-fh2", "game-fh3"]);
        assert_eq!(rows("azimuth"), ["azimuth", "azimuth-download", "azimuth-zip", "support-azimuth"]);
        assert_eq!(rows("storage"), ["data-folder", "logs-folder"]);
        assert!(rows("profile").starts_with(&["gamerpic".to_string()]) && rows("profile").ends_with(&["open:account".to_string()]));
        for gone in ["fh2", "sounds", "servers", "controller", "game-folders"] {
            assert!(build(&player, &s, gone).is_none(), "{gone} is no screen of its own any more");
        }
    }

    /// System > Server: Live or PTR; PTR is the dev channel, and the launcher's own server follows the choice at once.
    #[test]
    fn the_server_row_picks_live_or_ptr_and_the_launcher_follows() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let s = Settings::default();
        let system = build(&c, &s, "system").unwrap();
        let row = system.rows.iter().position(|r| r.key == "channel").expect("a Server row");
        assert_eq!(
            (system.rows[row].label.as_str(), system.rows[row].value.as_deref().unwrap_or("")),
            ("Server", "Live")
        );
        let Outcome::Open(pick) = decide(&c, s.clone(), &system, row).0 else {
            panic!("Server opens its choices")
        };
        let names: Vec<&str> = pick.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(names, ["Live", "PTR"]);
        let (_, saved) = decide(&c, s.clone(), &pick, 1);
        assert_eq!(saved.expect("saved").channel, "dev");
        assert!(encore_core::api::on_ptr());
        assert_eq!(encore_core::api::Api::current().base(), encore_core::api::API_DEV);
        let (_, saved) = decide(&c, s, &pick, 0);
        assert_eq!(saved.expect("saved").channel, "stable");
        assert!(!encore_core::api::on_ptr());
    }

    #[test]
    fn a_sub_list_row_opens_its_list_and_storage_rows_open_their_folders() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let s = Settings::default();
        let system = build(&c, &s, "system").unwrap();
        let Outcome::Open(f) = decide(&c, s.clone(), &system, 0).0 else {
            panic!("Game Folders opens its list")
        };
        assert_eq!((f.tag.as_str(), f.title.as_str()), ("folders", "Game Folders"));
        let storage = build(&c, &s, "storage").unwrap();
        assert!(matches!(decide(&c, s.clone(), &storage, 0).0, Outcome::Reveal(p) if p == c.config()));
        assert!(matches!(decide(&c, s, &storage, 1).0, Outcome::Reveal(p) if p == encore_core::paths::cache_dir(false)));
    }

    /// wizard.py _azimuth and _acquire_page (canvas board 8's Azimuth scene): the folder, Download, a ZIP that is checked at once,
    /// the author's Ko-fi and credit; a folder with other files is refused (wizard.py _fresh_install).
    #[test]
    fn the_azimuth_list_picks_a_folder_downloads_installs_a_zip_and_credits_its_author() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let d = std::env::temp_dir().join(format!("encore-azimuth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for sub in ["az", "empty", "other"] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
        }
        std::fs::write(d.join("az").join("azimuth.exe"), b"x").unwrap();
        std::fs::write(d.join("other").join("notes.txt"), b"x").unwrap();
        std::fs::write(d.join("azimuth.zip"), b"not a zip").unwrap();
        std::fs::write(d.join("readme.txt"), b"x").unwrap();

        let s = Settings::default();
        let f = build(&c, &s, "azimuth").unwrap();
        assert_eq!(f.title, format!("Azimuth {}", encore_core::azimuth::VERSION));
        assert_eq!(
            f.body.as_deref(),
            Some("Azimuth is by Almost There Games. Encore is not affiliated with Almost There Games.")
        );
        let labels: Vec<&str> = f.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Azimuth Folder", "Download Azimuth", "Use a ZIP File", "Support Azimuth"]);
        assert_eq!(f.rows[0].value.as_deref(), Some("Automatic"), "Encore's own folder while none is chosen");
        assert!(f.rows[1].enabled);
        assert!(matches!(decide(&c, s.clone(), &f, 1).0, Outcome::InstallAzimuth(None)));
        assert!(matches!(decide(&c, s.clone(), &f, 3).0, Outcome::Link(u) if u == "https://ko-fi.com/F1L5254Z5I"));
        let Outcome::Open(zips) = decide(&c, s.clone(), &f, 2).0 else {
            panic!("Use a ZIP File browses for it")
        };
        assert_eq!(zips.tag, "zipfile:");
        let at = zip_list(&c, Some(&d));
        let want = [
            format!("dir:{}", d.parent().unwrap().display()),
            format!("dir:{}", d.join("az").display()),
            format!("dir:{}", d.join("empty").display()),
            format!("dir:{}", d.join("other").display()),
            format!("file:{}", d.join("azimuth.zip").display()),
        ];
        assert_eq!(keys(&at), want, "folders, then ZIPs only");
        assert!(
            matches!(decide(&c, s.clone(), &at, 4).0, Outcome::Note(_)),
            "a ZIP that is not Azimuth's is refused at once"
        );

        let own = Settings {
            azimuth_dir: d.join("az").display().to_string(),
            ..Settings::default()
        };
        let f = build(&c, &own, "azimuth").unwrap();
        assert_eq!((f.rows[1].enabled, f.rows[1].value.as_deref()), (false, Some("Installed")));
        let other = folder_list(&c, "azimuth", Some(&d.join("other")));
        assert!(matches!(
            choose_folder(&c, &other),
            Outcome::Note(n) if n == "This folder holds other files. Choose an Azimuth folder or an empty one."
        ));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// dialogs.py Settings (not on Windows): Run With is Automatic, Proton, Wine or the launch command, which is typed on the keyboard;
    /// launch.py build_command reads them (encore-core launch.rs, tested there).
    #[test]
    fn run_with_picks_proton_wine_or_the_launch_command_which_is_typed() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let s = Settings::default();
        let list = build(&c, &s, "proton").unwrap();
        let Outcome::Open(modes) = decide(&c, s.clone(), &list, 0).0 else {
            panic!("Run With opens its choices")
        };
        let labels: Vec<&str> = modes.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Automatic", "Proton", "Wine", "Launch Command"]);
        assert_eq!((modes.tag.as_str(), modes.focus), ("choice:launch_mode", 0));
        let (o, saved) = decide(&c, s.clone(), &modes, 2);
        assert!(matches!(o, Outcome::Back));
        let wine = saved.unwrap();
        assert_eq!(wine.launch_mode, "wine");
        assert_eq!(build(&c, &wine, "proton").unwrap().rows[0].value.as_deref(), Some("Wine"));
        assert!(matches!(
            decide(&c, s.clone(), &list, 3).0,
            Outcome::Account(AccountFlow::SettingText("custom_command"))
        ));
        let own = Settings {
            custom_command: "gamescope -- wine {exe}".into(),
            ..s
        };
        let row = &build(&c, &own, "proton").unwrap().rows[3];
        assert_eq!(row.value.as_deref(), Some("gamescope -- wine {exe}"));
        assert_eq!(row.note.as_deref(), Some("{exe} is Azimuth, {dir} its folder."));
    }

    #[test]
    fn proton_version_is_automatic_or_a_chosen_proton_which_the_games_then_start_with() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let values = |s: &Settings| {
            build(&c, s, "proton")
                .unwrap()
                .rows
                .iter()
                .map(|r| r.value.clone().unwrap_or_default())
                .collect::<Vec<_>>()
        };
        let s = Settings::default();
        assert_eq!(values(&s), ["Automatic", "Automatic", "Automatic", "Not set"]);
        let own = Settings {
            proton: "/home/a/.steam/steam/compatibilitytools.d/GE-Proton10-25/proton".into(),
            prefix: "/home/a/Games/prefix".into(),
            ..Settings::default()
        };
        assert_eq!(values(&own), ["Automatic", "GE-Proton10-25", "/home/a/Games/prefix", "Not set"]);
        assert_eq!(proton_name(&c, "/opt/Proton 11.0"), "Proton 11.0", "a folder works as well as its script");

        let list = build(&c, &s, "proton").unwrap();
        let Outcome::Open(versions) = decide(&c, s.clone(), &list, 1).0 else {
            panic!("Proton Version opens its choices")
        };
        assert_eq!((versions.tag.as_str(), versions.rows[0].label.as_str()), ("choice:proton", "Automatic"));
        let mut picked = versions;
        picked.rows.push(Row::new("/p/GE-Proton10-25/proton", "GE-Proton10-25"));
        let (o, saved) = decide(&c, s.clone(), &picked, picked.rows.len() - 1);
        let saved = saved.expect("saved");
        assert!(matches!(o, Outcome::Back));
        assert_eq!(
            (saved.proton.as_str(), saved.launch_mode.as_str()),
            ("/p/GE-Proton10-25/proton", "proton")
        );
        let (_, back) = decide(&c, saved, &picked, 0);
        let back = back.unwrap();
        assert_eq!((back.proton.as_str(), back.launch_mode.as_str()), ("", "auto"));
    }

    #[test]
    fn the_prefix_list_starts_with_automatic_and_takes_empty_folders_and_prefixes_only() {
        let d = std::env::temp_dir().join(format!("encore-prefix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("empty")).unwrap();
        std::fs::create_dir_all(d.join("steam/pfx")).unwrap();
        std::fs::create_dir_all(d.join("photos")).unwrap();
        std::fs::write(d.join("photos/a.png"), b"x").unwrap();
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let f = folder_list(&c, "prefix", Some(&d));
        assert_eq!(
            f.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
            ["Automatic", "Up one level", "empty", "photos", "steam"]
        );
        let own = Settings {
            prefix: d.join("steam").display().to_string(),
            ..Settings::default()
        };
        let (o, saved) = decide(&c, own, &f, 0);
        assert!(matches!(o, Outcome::Back));
        assert_eq!(saved.unwrap().prefix, "");
        assert!(
            folder_list(&c, "azimuth", Some(&d)).rows.iter().all(|r| r.key != AUTOMATIC),
            "the prefix's list only"
        );
        assert!(prefix_folder(&d.join("empty")) && prefix_folder(&d.join("steam")) && !prefix_folder(&d.join("photos")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn system_holds_update_encore_with_the_new_version_only_when_there_is_one() {
        let strings = Strings::new("en-US");
        let mut c = ctx(&strings, false);
        let s = Settings::default();
        assert!(!keys(&build(&c, &s, "system").unwrap()).contains(&"update"));
        c.update = Some(UpdateRow {
            ready: false,
            value: "40 %".into(),
        });
        let f = build(&c, &s, "system").unwrap();
        let i = f.rows.iter().position(|r| r.key == "update").expect("Update Encore is there");
        assert_eq!((f.rows[i].label.as_str(), f.rows[i].value.as_deref()), ("Update Encore", Some("40 %")));
        // in place: the row restarts into it
        c.update = Some(UpdateRow {
            ready: true,
            value: "2.1.1".into(),
        });
        let f = build(&c, &s, "system").unwrap();
        let i = f.rows.iter().position(|r| r.key == "update").unwrap();
        assert_eq!(
            (f.rows[i].label.as_str(), f.rows[i].value.as_deref()),
            ("Restart to Update", Some("2.1.1"))
        );
        assert!(matches!(decide(&c, s, &f, i).0, Outcome::SelfUpdate));
    }

    /// The user, 2026-11-17: "why dont we make Theme (xb1,xb360,encore) section and then for each Type (normal, plastic), and then Color
    /// (with bunch-a-colors)".
    #[test]
    fn preferences_has_theme_type_and_color_apart_each_opening_on_the_one_in_use() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, true);
        let labels = |f: &Form| f.rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>();
        let mut s = Settings::default();
        let prefs = build(&c, &s, "preferences").unwrap();
        let value = |f: &Form, k: &str| f.rows.iter().find(|r| r.key == k).and_then(|r| r.value.clone()).unwrap();
        assert_eq!(
            (value(&prefs, "theme"), value(&prefs, "type"), value(&prefs, "color")),
            ("Encore".to_string(), "Normal".to_string(), "Encore".to_string())
        );
        assert!(!prefs.rows[1].enabled, "Encore comes in no plastic");

        let theme = theme_form(&c, &s, "theme");
        assert_eq!(labels(&theme), ["Xbox 360", "Encore"]);
        assert_eq!((theme.focus, theme.setting.as_deref()), (1, Some("Encore")), "Encore by default");
        assert!(
            theme.rows.iter().all(|r| r.icon.is_none() && r.value.is_none() && !r.checked),
            "no check, no per-row value"
        );
        let (o, saved) = decide(&c, s.clone(), &theme, 0);
        assert!(matches!(o, Outcome::Back));
        assert_eq!(saved.unwrap().dash, "360");

        let color = theme_form(&c, &s, "color");
        assert_eq!(labels(&color), ["Xbox", "Encore", "Red", "Orange", "Yellow", "Green", "Blue", "Pink"]);
        assert_eq!(color.focus, 1);
        s = decide(&c, s, &color, 2).1.unwrap();
        assert_eq!(s.theme, "red");
        let prefs = build(&c, &s, "preferences").unwrap();
        assert!(prefs.rows[1].enabled, "Red comes in plastic");

        let ty = theme_form(&c, &s, "type");
        assert_eq!((labels(&ty), ty.focus), (vec!["Normal".to_string(), "Plastic".to_string()], 0));
        s = decide(&c, s, &ty, 1).1.unwrap();
        assert_eq!(s.theme, "red-plastic");
        assert_eq!(theme_form(&c, &s, "type").focus, 1);
        let color = theme_form(&c, &s, "color");
        assert_eq!(color.focus, 2, "Red, whatever its type");
        assert_eq!(
            decide(&c, s.clone(), &color, 6).1.unwrap().theme,
            "blue-plastic",
            "the type stays with a new colour"
        );
        assert_eq!(decide(&c, s, &color, 1).1.unwrap().theme, "encore", "Encore is Normal");
    }

    /// Game Details > options > Extra Options (the user's list, 2026-11-16): its groups, each setting with its value from the player's
    /// FH2_ExtraOptions.ini; a switch is a radio pair that writes 1 / 0 and stays, a number is a list of values that writes and goes back.
    #[test]
    fn extra_options_shows_its_groups_and_writes_the_players_own_ini() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let d = std::env::temp_dir().join(format!("encore-eo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ini = d.join(encore_fh2::extra::EXTRA_INI);
        std::fs::write(
            &ini,
            "[Global]\r\nEnabled=1\r\n[Autodrive]\r\nEnabled=1\r\n[Experiments]\r\nMaxDrivatarLiveries=5\r\n",
        )
        .unwrap();
        let s = Settings {
            azimuth_dir: d.display().to_string(),
            ..Settings::default()
        };
        let labels = |f: &Form| f.rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>();
        let groups = build(&c, &s, "game-extra").unwrap();
        assert_eq!(groups.title, "FH2 Extra Options");
        assert_eq!(labels(&groups), ["Content", "Menus", "Driving & Photo", "Drivatars", "Experimental"]);
        let Outcome::Open(driving) = decide(&c, s.clone(), &groups, 2).0 else {
            panic!("a group opens")
        };
        let values: Vec<Option<&str>> = driving.rows.iter().map(|r| r.value.as_deref()).collect();
        assert_eq!(
            values,
            [Some("On"), Some("Not set")],
            "Autodrive's own Enabled, not [Global]'s; Free Camera not in the file"
        );
        let Outcome::Open(pair) = decide(&c, s.clone(), &driving, 0).0 else {
            panic!("a switch opens its pair")
        };
        assert_eq!((pair.kind, pair.setting.as_deref()), (Kind::Radio, Some("On")));
        let Outcome::Changed(pair) = decide(&c, s.clone(), &pair, 1).0 else {
            panic!("the pair stays")
        };
        assert_eq!(pair.setting.as_deref(), Some("Off"));
        let text = std::fs::read_to_string(&ini).unwrap();
        assert!(
            text.contains("[Global]\r\nEnabled=1\r\n[Autodrive]\r\nEnabled=0\r\n"),
            "only Autodrive's switch changed: {text}"
        );
        let Outcome::Open(drivatars) = decide(&c, s.clone(), &groups, 3).0 else {
            panic!()
        };
        let Outcome::Open(list) = decide(&c, s.clone(), &drivatars, 1).0 else {
            panic!("a number opens its values")
        };
        assert_eq!(
            (list.rows[list.focus].key.as_str(), list.setting.as_deref()),
            ("5", Some("5")),
            "opens on the current one"
        );
        let twelve = list.rows.iter().position(|r| r.key == "12").unwrap();
        assert!(matches!(decide(&c, s.clone(), &list, twelve).0, Outcome::Back));
        assert_eq!(
            encore_fh2::extra::get_in(&std::fs::read(&ini).unwrap(), "Experiments", "MaxDrivatarLiveries").as_deref(),
            Some("12")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_on_off_setting_opens_the_radio_pair_and_a_choice_dots_it_and_saves_it() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let s = Settings::default();
        let prefs = build(&c, &s, "preferences").unwrap();
        let i = prefs.rows.iter().position(|r| r.key == "sounds").unwrap();
        let Outcome::Open(f) = decide(&c, s.clone(), &prefs, i).0 else {
            panic!("navigation sounds opens its pair")
        };
        assert_eq!((f.tag.as_str(), f.kind), ("toggle:sounds", Kind::Radio));
        // sounds are on by default (the FH2MP launcher's settings.py DEFAULTS)
        let rows: Vec<(&str, bool)> = f.rows.iter().map(|r| (r.label.as_str(), r.checked)).collect();
        assert_eq!(rows, [("On", true), ("Off", false)]);
        assert_eq!((f.focus, f.setting.as_deref()), (0, Some("On")), "DefaultFocus is the On button");
        let (o, saved) = decide(&c, s, &f, 1);
        assert!(!saved.expect("the choice is saved").sounds);
        let Outcome::Changed(f) = o else { panic!("the pair stays") };
        let rows: Vec<bool> = f.rows.iter().map(|r| r.checked).collect();
        assert_eq!((rows, f.setting.as_deref()), (vec![false, true], Some("Off")));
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
        // a stock picture is the account's picture online too: the dash uploads it
        let (o, saved) = decide(&c, s, &f, 12);
        assert!(matches!(o, Outcome::StockPicture(12)));
        assert_eq!(saved.unwrap().gamerpic, 12);
    }

    #[test]
    fn picture_from_this_pc_lists_folders_then_pictures_and_a_picture_is_the_choice() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let d = std::env::temp_dir().join(format!("encore-pictures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Album")).unwrap();
        for f in ["me.PNG", "car.jpg", "notes.txt", ".hidden.png"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let f = picture_list(&c, Some(&d));
        let labels: Vec<&str> = f.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Up one level", "Album", "car.jpg", "me.PNG"],
            "folders first, pictures only, nothing hidden"
        );
        assert!(matches!(decide(&c, Settings::default(), &f, 3).0, Outcome::Picture(p) if p == d.join("me.PNG")));
        let Outcome::Open(album) = decide(&c, Settings::default(), &f, 1).0 else {
            panic!("a folder opens")
        };
        assert!(album.tag.ends_with("Album"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn news_lists_the_notices_then_the_posts_and_reads_them_in_the_launcher() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let now = 1_794_860_523.0; // 2026-11-16 20:22:03 UTC
        let post = Card {
            kind: "news".into(),
            tag: "PATCH NOTES".into(),
            title: "FH2MP v1.4.4 (hotfix)".into(),
            text: "The game freezing right after joining an online Free Roam".into(),
            url: "https://github.com/Charelene/FH2MP/releases/tag/v1.4.4".into(),
            body: "## Fixed\n\n- **The game freezing** right after joining.".into(),
            at: Some(now - 3.0 * 3600.0),
            ..Default::default()
        };
        let motd = "Voice chat has been implemented in 1.4.0.";
        let items = news_items(&c, &[Some(motd), Some(" "), None], std::slice::from_ref(&post));
        assert_eq!(items.len(), 2, "a blank notice is left out");
        let f = news_form(&c, &items, now);
        let row = |i: usize| {
            let r = &f.rows[i];
            (r.label.as_str(), r.value.as_deref(), r.note.as_deref())
        };
        assert_eq!(f.title, "News");
        assert_eq!(
            row(0),
            ("FH2MP", Some("Notice"), Some(motd)),
            "the game's notice, its text in the right panel"
        );
        assert_eq!(
            row(1),
            (
                "FH2MP v1.4.4 (hotfix)",
                Some("Patch Notes\n3 h ago"),
                Some("The game freezing right after joining an online Free Roam")
            ),
            "what it is, when it came, its first lines"
        );
        assert!(
            matches!(decide(&c, Settings::default(), &f, 1).0, Outcome::Read(1)),
            "A reads it in the launcher"
        );

        let r = reader(&c, &items[1], now);
        assert_eq!(
            (r.kind, r.title.as_str(), r.tag.as_str()),
            (
                Kind::Reader,
                "FH2MP v1.4.4 (hotfix)",
                "read:https://github.com/Charelene/FH2MP/releases/tag/v1.4.4"
            )
        );
        assert_eq!(r.facts[0], "Patch Notes");
        assert_eq!(r.facts.len(), 4, "what it is, the date, the time, how long ago: {:?}", r.facts);
        assert_eq!(r.facts[3], "3 h ago");
        assert_eq!(r.body.as_deref(), Some(post.body.as_str()));
        assert!(matches!(decide(&c, Settings::default(), &r, 0).0, Outcome::Link(u) if u == post.url));

        let n = reader(&c, &items[0], now);
        assert_eq!(
            (n.facts.as_slice(), n.rows.len(), n.body.as_deref()),
            (&["Notice".to_string()][..], 0, Some(motd)),
            "no date, no link: nothing to press"
        );
        assert_eq!(n.legend, [("Legend_B.png", "button-back")]);
    }

    #[test]
    fn a_reader_page_longer_than_the_panel_scrolls_and_stops_at_its_ends() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let mut f = reader(
            &c,
            &Card {
                title: "Long".into(),
                body: "x".into(),
                ..Default::default()
            },
            0.0,
        );
        f.step(true);
        assert_eq!(f.scroll_marks(), (false, false), "a page that fits does not move");
        f.set_page_height(1000.0);
        assert_eq!(f.scroll_marks(), (false, true), "more below");
        for _ in 0..100 {
            f.step(true);
        }
        assert_eq!(f.scroll_marks(), (true, false), "at its end, more above only");
        f.step(false);
        assert_eq!(f.scroll_marks(), (true, true));
    }

    /// Copy a Save (the save manager's More options: Source profile, Destination, then "Replace destination save?"): its first list is
    /// what can be copied, not settings (no "Current Setting"), each opening the second list over it; the second is the profiles, the
    /// save itself not chosen; a profile there is the copy the box asks about, by the names the lists gave the two. A row with no save
    /// in it does not act.
    #[test]
    fn copy_a_save_picks_what_then_where_then_asks() {
        let strings = Strings::new("en-US");
        let c = ctx(&strings, false);
        let az = crate::details::save_fixture("screens");
        let slot = encore_core::saves::account_save_path(&az, encore_fh2::TITLE_DIR, 1)
            .parent()
            .unwrap()
            .to_path_buf();
        let s = Settings {
            azimuth_dir: az.display().to_string(),
            xuid: 0x123,
            gamertag: "Tester".into(),
            ..Settings::default()
        };
        let mut from = build(&c, &s, "savefrom:fh2").unwrap();
        assert_eq!((from.title.as_str(), from.current.as_str()), ("Copy From", ""));
        let labels: Vec<&str> = from.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Tester",
                "User_ABC",
                "Azimuth",
                "User_DEF",
                "Azimuth Backup (Azimuth)",
                "Copied Save from 2026-11-18 21:05",
                "Replaced Save from 2026-11-18 21:05"
            ]
        );
        assert_eq!(from.rows[1].key, format!("from:{}", slot.join("User_ABC").display()));
        assert!(from.rows.iter().all(|r| r.more), "each opens a list");
        from.set_focus(3);
        from.press();
        assert_eq!(from.activated, None, "the empty profile is not chosen");

        let Some(Outcome::Open(mut to)) = copy_pick(&c, &s, &from, 1) else {
            panic!("a save opens the profiles to copy it onto")
        };
        assert_eq!(to.tag, format!("saveto:fh2:{}", slot.join("User_ABC").display()));
        assert_eq!((to.title.as_str(), to.current.as_str()), ("Copy To", ""));
        let rows: Vec<(&str, bool, bool)> = to.rows.iter().map(|r| (r.label.as_str(), r.enabled, r.more)).collect();
        assert_eq!(
            rows,
            [
                ("Tester", true, false),
                ("User_ABC", false, false),
                ("Azimuth", true, false),
                ("User_DEF", true, false)
            ]
        );
        to.set_focus(1);
        to.press();
        assert_eq!(to.activated, None, "a profile is never copied onto itself");

        let ask = crate::savecopy::Ask {
            game: crate::details::Game::Fh2,
            from: slot.join("User_ABC"),
            to: slot.join(encore_core::saves::LEGACY_SAVE_DIR),
            from_name: "User_ABC".into(),
            to_name: "Azimuth".into(),
        };
        assert!(matches!(copy_pick(&c, &s, &to, 2), Some(Outcome::SaveCopy(a)) if a == ask));
        // pressed, the row goes the same way (act's path), and nothing is saved in the settings
        let (o, changed) = decide(&c, s.clone(), &to, 2);
        assert!(matches!(o, Outcome::SaveCopy(a) if a == ask) && changed.is_none());

        // a backup's half is copied as a profile is, by its name
        let Some(Outcome::Open(to)) = copy_pick(&c, &s, &from, 6) else {
            panic!()
        };
        assert!(to.rows.iter().all(|r| r.enabled));
        let Some(Outcome::SaveCopy(a)) = copy_pick(&c, &s, &to, 0) else {
            panic!()
        };
        assert_eq!(
            (a.from_name.as_str(), a.to_name.as_str()),
            ("Replaced Save from 2026-11-18 21:05", "Tester")
        );
        assert_eq!(a.to, slot.join("User_123"));
        assert!(
            copy_pick(&c, &s, &build(&c, &s, "folders").unwrap(), 0).is_none(),
            "other lists are not Copy a Save's"
        );
        std::fs::remove_dir_all(&az).ok();
    }
}

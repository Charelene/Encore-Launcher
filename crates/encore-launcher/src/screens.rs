//! The settings screens behind the settings page's tiles, as lists (form.rs), and what their rows do. A row with a choice opens the list
//! of choices, the current one checked, as the 360's option lists do; a folder row opens a folder list driven like any other list.

use std::path::{Path, PathBuf};

use encore_core::i18n::{FluentValue, Strings};
use encore_core::settings::Settings;

use encore_core::azimuth::{Ini, Title, title_folder};

use crate::account;
use crate::form::{Form, Row};

/// An account flow on the HUD (firstrun.rs) a row starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountFlow {
    /// No account: straight to the keyboard for a new gamertag, or for a recovery code.
    Create,
    Restore,
    /// A new gamertag for this PC's account.
    Rename,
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
    /// This text onto the clipboard.
    Copy(String),
    /// Under the focused row's value: what the row just did.
    Note(String),
    /// Update Encore: download the newer Encore and start its installer.
    SelfUpdate,
}

/// The games whose folder Azimuth is told: (row key, title).
const GAMES: [(&str, Title); 2] = [("game-fh2", encore_fh2::TITLE), ("game-fh3", encore_fh3::TITLE)];

/// The Azimuth folder's ini: the game folder Azimuth has for `t`, or "".
fn game_folder(azimuth_dir: &str, t: &Title) -> String {
    Ini::read(Path::new(azimuth_dir)).map(|i| title_folder(&i, t)).unwrap_or_default()
}

/// Account > Recovery Code asks first: the code is the account. A stand-in laid out as the dash's Yes / No alert (form.rs
/// `Form::dialog`), to be swapped for the HUD message box the w1-boxes work ports from the FH2MP Guide.
pub fn recovery_question(c: &Ctx) -> Form {
    Form::dialog(
        "confirm:recovery",
        c.tr("row-recovery-code"),
        c.tr("recovery-question"),
        vec![Row::new("yes", c.tr("button-yes")), Row::new("no", c.tr("button-no"))],
    )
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

/// The screen a settings tile opens, built from the settings as they are now.
pub fn for_tile(c: &Ctx, tile: &str) -> Option<Form> {
    let s = c.settings();
    let title = c.tr(&format!("tile-{}", if tile == "folders" { "game-folders" } else { tile }));
    let rows = match tile {
        "preferences" => {
            let mut rows = vec![
                Row::new("theme", c.tr("row-theme"))
                    .icon("ico_32x_changeTheme.png")
                    .value(crate::theme::name(&s.theme)),
                Row::new("language", c.tr("row-language"))
                    .icon("ico_32x_systemSet.png")
                    .value(language_name(c, &s.language)),
            ];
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
        "servers" => vec![
            Row::new("channel", c.tr("row-server"))
                .icon("ico_32x_network.png")
                .value(server_name(c, &s.channel)),
        ],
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
            rows
        }
        "controller" => vec![
            Row::new("pad", c.tr("row-controller"))
                .icon("ico_32x_controller.png")
                .value(c.tr(if crate::pad::connected() { "pad-connected" } else { "pad-not-connected" })),
        ],
        "sounds" => vec![
            Row::new("sounds", c.tr("row-sounds"))
                .icon("ico_32x_volume.png")
                .value(on_off(c, s.sounds)),
        ],
        _ => return None,
    };
    Some(c.form(tile, &title, rows))
}

pub fn gamerpic(n: u32) -> String {
    format!("64_fffe07d10002{n:04x}0001{n:04x}.png", n = n.min(12))
}

/// A list of choices for setting `key`, the current one checked: (value, label).
fn choices(c: &Ctx, key: &str, title: &str, options: Vec<(String, String)>, current: &str, pictures: bool) -> Form {
    let focus = options.iter().position(|(v, _)| v == current).unwrap_or(0);
    let rows = options
        .into_iter()
        .map(|(v, label)| {
            let row = Row::new(v.clone(), label);
            if pictures {
                row.picture(&gamerpic(v.parse().unwrap_or(0)))
            } else if v == current {
                row.icon("ico_32x_check.png")
            } else {
                row
            }
        })
        .collect();
    Form::new(format!("choice:{key}"), title, rows, c.tr("current-setting"), focus)
}

/// Preferences > Theme: every Guide theme, the one in use checked.
pub fn theme_list(c: &Ctx) -> Form {
    choices(
        c,
        "theme",
        &c.tr("row-theme"),
        theme_choices(),
        &crate::theme::canonical(&c.settings().theme),
        false,
    )
}

/// A row of `form` was pressed.
pub fn act(c: &Ctx, form: &Form, row: usize) -> Outcome {
    let Some(r) = form.rows.get(row) else { return Outcome::Nothing };
    let s = c.settings();
    if let Some(key) = form.tag.strip_prefix("choice:") {
        let mut s = s;
        match key {
            "theme" => s.theme = r.key.clone(),
            "language" => s.language = r.key.clone(),
            "sounds" => s.sounds = r.key == "on",
            "channel" => s.channel = r.key.clone(),
            "gamerpic" => s.gamerpic = r.key.parse().unwrap_or(0),
            _ => return Outcome::Nothing,
        }
        c.save(&s);
        tracing::info!(target: "settings", setting = key, value = %r.key, "settings.changed");
        return Outcome::Back;
    }
    if let Some(rest) = form.tag.strip_prefix("folder:") {
        return match r.key.as_str() {
            "" => Outcome::Nothing,
            k => open(folder_list(c, rest.split_once(':').map(|x| x.0).unwrap_or(rest), Some(Path::new(k)))),
        };
    }
    let label = r.label.clone();
    let opts = |pairs: &[(&str, &str)]| pairs.iter().map(|(v, id)| (v.to_string(), c.tr(id))).collect::<Vec<_>>();
    match r.key.as_str() {
        "theme" => open(theme_list(c)),
        "language" => {
            let mut o = vec![(String::new(), c.tr("language-system"))];
            o.extend(encore_core::i18n::available().into_iter().map(|l| (l.to_string(), l.to_string())));
            open(choices(c, "language", &label, o, &s.language, false))
        }
        "sounds" => open(choices(
            c,
            "sounds",
            &label,
            opts(&[("on", "value-on"), ("off", "value-off")]),
            if s.sounds { "on" } else { "off" },
            false,
        )),
        "channel" => open(choices(
            c,
            "channel",
            &label,
            opts(&[("stable", "server-stable"), ("dev", "server-dev")]),
            &s.channel,
            false,
        )),
        "gamerpic" => {
            let o = (0..13u32)
                .map(|n| {
                    (
                        n.to_string(),
                        c.strings.tr_args("gamer-picture-n", &[("n", FluentValue::from(n as i64 + 1))]),
                    )
                })
                .collect();
            open(choices(c, "gamerpic", &label, o, &s.gamerpic.to_string(), true))
        }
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
        "new-account" => Outcome::Account(AccountFlow::Create),
        "restore" => Outcome::Account(AccountFlow::Restore),
        "gamertag" => Outcome::Account(AccountFlow::Rename),
        "recovery" => open(recovery_question(c)),
        "yes" if form.tag == "confirm:recovery" => Outcome::Account(AccountFlow::ShowCode),
        "no" if form.tag == "confirm:recovery" => Outcome::Back,
        "xuid" => Outcome::Copy(r.value.clone().unwrap_or_default()),
        "update" if form.tag == "preferences" => Outcome::SelfUpdate,
        _ => Outcome::Nothing,
    }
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

    #[test]
    fn a_folder_list_holds_the_way_up_and_the_sub_folders() {
        let d = std::env::temp_dir().join(format!("encore-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::create_dir_all(d.join("A")).unwrap();
        std::fs::write(d.join("file.txt"), b"x").unwrap();
        let strings = Strings::new("en-US");
        let c = Ctx {
            dev: true,
            strings: &strings,
            update: None,
        };
        let f = folder_list(&c, "azimuth", Some(&d));
        let labels: Vec<&str> = f.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Up one level", "A", "b"]);
        assert!(f.tag.starts_with("folder:azimuth:"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Account's rows each do something: the gamertag opens the rename keyboard, the recovery code asks first, the id is copied.
    #[test]
    fn account_rows_open_the_rename_the_question_and_copy_the_id() {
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
        let Outcome::Open(q) = act(&c, &account, 1) else { panic!("no question") };
        assert_eq!(q.tag, "confirm:recovery");
        assert_eq!(q.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["Yes", "No"]);
        assert!(q.body.as_deref().is_some_and(|b| !b.is_empty()));
        assert!(matches!(act(&c, &q, 0), Outcome::Account(AccountFlow::ShowCode)));
        assert!(matches!(act(&c, &q, 1), Outcome::Back));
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
        let mut c = Ctx {
            dev: true,
            strings: &strings,
            update: None,
        };
        let keys = |f: &Form| f.rows.iter().map(|r| r.key.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&for_tile(&c, "preferences").unwrap()), ["theme", "language"]);
        c.update = Some("2.0.1".into());
        let f = for_tile(&c, "preferences").unwrap();
        assert_eq!(keys(&f), ["theme", "language", "update"]);
        let row = &f.rows[2];
        assert_eq!((row.label.as_str(), row.value.as_deref()), ("Update Encore", Some("2.0.1")));
        assert!(matches!(act(&c, &f, 2), Outcome::SelfUpdate));
    }

    #[test]
    fn the_theme_list_is_the_guides_with_the_current_one_checked() {
        let strings = Strings::new("en-US");
        let c = Ctx {
            dev: true,
            strings: &strings,
            update: None,
        };
        let f = choices(&c, "theme", "Theme", theme_choices(), &crate::theme::canonical("red-plastic"), false);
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
        assert_eq!(f.focus, 8);
        let checked: Vec<&str> = f.rows.iter().filter(|r| r.icon.is_some()).map(|r| r.key.as_str()).collect();
        assert_eq!(checked, ["red-plastic"]);
    }
}

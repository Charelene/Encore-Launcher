//! The player's settings: `<config dir>/settings.json`. Nothing secret lives here; the key is in keystore.rs.
//!
//! What every game shares is a field here; what one game needs is in `games.<id>`, which only that game's pack reads (encore-fh2's
//! settings), so this file names no game. On the first start the FH2MP launcher's settings.json is copied in (`import_legacy`); that file
//! is never written, so the FH2MP launcher keeps working beside Encore.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// launcher/fh2mp_launcher/settings.py DEFAULTS that every game shares. The rest of that file's keys belong to Forza Horizon 2.
pub const SHARED_LEGACY_KEYS: &[&str] = &[
    "setup_revision",
    "azimuth_dir",
    "channel",
    "api_base",
    "allow_insecure",
    "launch_mode",
    "proton",
    "prefix",
    "custom_command",
    "check_updates",
    "seen_release",
    "offline_mode",
    "gamertag",
    "xuid",
    "extra_args",
    "tcp_fallback",
    "tcp_auto",
    "crash_report_ask",
    "crash_handled",
    "last_game_memory",
    "pin_shim",
    "extra_env",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Set on the first-run wizard's last page; independent of the account.
    pub setup_revision: u32,
    /// The launcher's language (a locale such as de-DE); "" = the system's.
    pub language: String,
    /// The dash's theme (Preferences > Theme): `encore` (the default: the 360's layout flat in the FH2MP Guide's style), `360` (Xbox 360)
    /// or `xb1` (Xbox One). An install that never chose one (no `dash` in its file) takes the default.
    pub dash: String,
    /// The game picked on Home (the canvas's disc in the tray): what Play Game starts.
    pub selected_game: String,
    /// The dash's colours (Preferences > Type and Color), a Guide theme key: `encore` (the default; the Guide's `fh2mp`), `xbox`, `red`,
    /// `orange`, `yellow`, `green`, `blue`, `pink`, or one of the six colours with `-plastic`. Older builds' `xbox360` reads as `xbox`,
    /// `fh2mp` as `encore`.
    pub theme: String,
    /// Which of the 360's stock gamer pictures the player wears (0-12; 0 is the Xbox logo).
    pub gamerpic: u32,
    /// The dash's navigation sounds.
    pub sounds: bool,
    /// The dash fills the screen (F11 or Alt+Enter switch it).
    pub fullscreen: bool,
    pub azimuth_dir: String,
    /// `stable` or `dev`.
    pub channel: String,
    /// Empty: the channel's own server.
    pub api_base: String,
    /// Plain http to a server that is not this computer (testing only).
    pub allow_insecure: bool,
    /// auto | proton | wine | custom (Windows always starts azimuth.exe itself).
    pub launch_mode: String,
    /// The `proton` script (Linux).
    pub proton: String,
    /// The Proton prefix, STEAM_COMPAT_DATA_PATH (Linux).
    pub prefix: String,
    /// e.g. `steam steam://rungameid/1234567890`; `{exe}` and `{dir}` are replaced.
    pub custom_command: String,
    pub check_updates: bool,
    /// channel -> newest signed manifest tag seen: an older one served later (a replay) is refused.
    pub seen_release: BTreeMap<String, String>,
    /// Solo play without sign-in, server checks or downloads.
    pub offline_mode: bool,
    /// Last known, for display before the server answers.
    pub gamertag: String,
    pub xuid: u64,
    pub extra_args: String,
    /// Carry the game's UDP over TCP always.
    pub tcp_fallback: bool,
    /// Switch to TCP for a start when the server's UDP probe gets no answer.
    pub tcp_auto: bool,
    /// Offer to send a report when the game crashed.
    pub crash_report_ask: bool,
    /// Show what the player is doing on their Discord profile (Discord Rich Presence, discord.rs).
    pub discord_presence: bool,
    /// Crashes recorded before this time (epoch seconds) were already offered; 0 = not set up yet.
    pub crash_handled: f64,
    /// What the memory watch saw of the last game, for its crash report.
    pub last_game_memory: Value,
    /// The server notices already shown, by kind (`motd`, `hotfix`): each is shown once per new text.
    pub notices_seen: BTreeMap<String, String>,
    /// Developer: never replace the installed shim automatically.
    pub pin_shim: bool,
    /// Developer: KEY=VALUE lines added to the game's environment.
    pub extra_env: String,
    /// Each game's own settings, by game id; read and written by that game's pack.
    pub games: BTreeMap<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            setup_revision: 0,
            language: String::new(),
            dash: "encore".into(),
            selected_game: String::new(),
            theme: "encore".into(),
            gamerpic: 0,
            sounds: true,
            fullscreen: false,
            azimuth_dir: String::new(),
            channel: "stable".into(),
            api_base: String::new(),
            allow_insecure: false,
            launch_mode: "auto".into(),
            proton: String::new(),
            prefix: String::new(),
            custom_command: String::new(),
            check_updates: true,
            seen_release: BTreeMap::new(),
            offline_mode: false,
            gamertag: String::new(),
            xuid: 0,
            extra_args: String::new(),
            tcp_fallback: false,
            tcp_auto: true,
            crash_report_ask: true,
            discord_presence: true,
            crash_handled: 0.0,
            last_game_memory: Value::Object(Map::new()),
            notices_seen: BTreeMap::new(),
            pin_shim: false,
            extra_env: String::new(),
            games: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// The dev launcher's defaults: the test stack, plain http allowed, the installed shim left alone.
    pub fn dev_defaults() -> Settings {
        Settings {
            channel: "dev".into(),
            allow_insecure: true,
            pin_shim: true,
            ..Settings::default()
        }
    }

    /// `settings.json` in `dir`. A missing file is a first start; an unreadable one is an error in the log and every setting falls back to
    /// its default (its content is not logged). When Encore has no file yet, the FH2MP launcher's in `legacy_dir` is copied in.
    /// `FH2MP_API` overrides the server, as for the FH2MP launcher. Encore's own folder always reads the FH2MP launcher's beside it, whatever
    /// the caller passed; and a file that has no Azimuth folder, or no account, takes them from there (2026-11-16: the dash's first save
    /// loaded without the FH2MP settings and wrote the defaults, so the folder and the account were gone).
    pub fn load(dir: &Path, legacy_dir: Option<&Path>, dev: bool) -> Settings {
        let own = (legacy_dir.is_none() && dir == crate::paths::config_dir(dev)).then(|| crate::keystore::config_dir(dev));
        let legacy_dir = legacy_dir.or(own.as_deref());
        let path = dir.join("settings.json");
        let base = if dev { Settings::dev_defaults() } else { Settings::default() };
        let mut s = match std::fs::read(&path) {
            Ok(raw) => match merge(&base, serde_json::from_slice::<Value>(&raw).ok()) {
                Some(mut s) => {
                    // Encore's own default folder (azimuth_install::default_folder) only stands in when the player had no Azimuth: with
                    // the folder empty, Play installed a fresh one there (2026-11-16); the FH2MP launcher's folder, holding the player's
                    // Azimuth, mods and saves, wins over it
                    let stand_in = s.azimuth_dir == crate::azimuth_install::default_folder(dev).display().to_string();
                    if (s.azimuth_dir.is_empty() || stand_in || (s.gamertag.is_empty() && s.xuid == 0))
                        && let Some(old) = legacy_dir.and_then(|d| import_legacy(d, &base))
                    {
                        let mut took = Vec::new();
                        let real = !old.azimuth_dir.is_empty() && Path::new(&old.azimuth_dir).join(crate::azimuth::EXE).is_file();
                        if (s.azimuth_dir.is_empty() && !old.azimuth_dir.is_empty()) || (stand_in && real) {
                            s.azimuth_dir = old.azimuth_dir;
                            took.push("azimuth_dir");
                        }
                        if s.gamertag.is_empty() && s.xuid == 0 && (old.xuid != 0 || !old.gamertag.is_empty()) {
                            (s.gamertag, s.xuid) = (old.gamertag, old.xuid);
                            took.push("account");
                        }
                        if !took.is_empty() {
                            tracing::info!(target: "settings", took = ?took, reason = "empty in Encore's file", "settings.repaired");
                        }
                    }
                    s
                }
                None => {
                    tracing::error!(target: "settings", path = %path.display(), error = "not a settings object", effect = "defaults used",
                        "settings.unreadable");
                    base
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => match legacy_dir.and_then(|d| import_legacy(d, &base)) {
                Some(s) => {
                    tracing::info!(target: "settings", from = %legacy_dir.unwrap_or(Path::new("")).display(), "settings.imported");
                    s
                }
                None => base,
            },
            Err(e) => {
                tracing::error!(target: "settings", path = %path.display(), error = %e.kind(), effect = "defaults used", "settings.unreadable");
                base
            }
        };
        if let Ok(api) = std::env::var("FH2MP_API") {
            s.api_base = api;
        }
        s.migrate();
        s
    }

    /// Values older Encore builds wrote: the dash's own theme key `xbox360` is the Guide's `xbox`, and the FH2MP colour is Encore's.
    fn migrate(&mut self) {
        if self.theme == "xbox360" {
            self.theme = "xbox".into();
        } else if self.theme == "fh2mp" {
            self.theme = "encore".into();
        }
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = serde_json::to_vec_pretty(self).expect("settings serialise");
        crate::paths::atomic_write(&dir.join("settings.json"), &text, 0o600, false)
    }

    /// The settings file's path in `dir`.
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    /// One game's own settings (`games.<id>`), `null` when it has none yet.
    pub fn game(&self, id: &str) -> Value {
        self.games.get(id).cloned().unwrap_or(Value::Null)
    }

    pub fn set_game(&mut self, id: &str, v: Value) {
        self.games.insert(id.to_string(), v);
    }

    /// A server notice of `kind` is to be shown: it has text, and not the text shown last time.
    pub fn notice_is_new(&self, kind: &str, text: &str) -> bool {
        !text.trim().is_empty() && self.notices_seen.get(kind).map(String::as_str) != Some(text)
    }

    /// When the game `id` last ended (epoch seconds; `games.<id>.last_played`), 0 when never.
    pub fn last_played(&self, id: &str) -> f64 {
        self.games.get(id).and_then(|g| g["last_played"].as_f64()).unwrap_or(0.0)
    }

    /// `f` applied to the settings file as it is on disk now and saved: for a part of the launcher that holds settings loaded a while ago
    /// (a Play that ran for hours) and must not write back what others changed since. -> the settings as saved.
    pub fn edit(dir: &Path, dev: bool, f: impl FnOnce(&mut Settings)) -> std::io::Result<Settings> {
        let mut s = Settings::load(dir, None, dev);
        f(&mut s);
        s.save(dir)?;
        Ok(s)
    }
}

/// `v` over `base`, field by field: a field of the wrong type keeps its default instead of losing the whole file.
fn merge(base: &Settings, v: Option<Value>) -> Option<Settings> {
    let Value::Object(loaded) = v? else { return None };
    let Value::Object(mut out) = serde_json::to_value(base).expect("settings serialise") else {
        unreachable!()
    };
    for (k, val) in loaded {
        if let Some(slot) = out.get(&k) {
            let mut trial = out.clone();
            trial.insert(k.clone(), val.clone());
            if serde_json::from_value::<Settings>(Value::Object(trial)).is_ok() {
                out.insert(k, val);
            } else {
                tracing::warn!(target: "settings", key = %k, kept = %slot, "settings.value_ignored");
            }
        }
    }
    serde_json::from_value(Value::Object(out)).ok()
}

/// The FH2MP launcher's keys Encore does not take: its Proton and its prefix. Encore starts the game with Valve's Proton in a prefix of its
/// own unless the player picks others in Encore (launch.rs proton_target); the FH2MP launcher's were often a Steam shortcut's prefix and
/// a distribution's Proton (the user, 2026-11-20: "setups we picked up were sloppy").
const NOT_IMPORTED: &[&str] = &["proton", "prefix", "dev_api_revision"];

/// The FH2MP launcher's settings.json in `legacy_dir` as Encore settings: the shared keys at the top, every other key under `games.fh2`
/// (they were all Forza Horizon 2's) but [`NOT_IMPORTED`], and Forza Horizon 2 as the selected game. None when there is no readable file.
pub fn import_legacy(legacy_dir: &Path, base: &Settings) -> Option<Settings> {
    let raw = std::fs::read(legacy_dir.join("settings.json")).ok()?;
    let Value::Object(old) = serde_json::from_slice::<Value>(&raw).ok()? else {
        return None;
    };
    let mut shared = Map::new();
    let mut fh2 = Map::new();
    for (k, v) in old {
        if NOT_IMPORTED.contains(&k.as_str()) {
            continue;
        } else if SHARED_LEGACY_KEYS.contains(&k.as_str()) {
            shared.insert(k, v);
        } else {
            fh2.insert(k, v);
        }
    }
    let mut s = merge(base, Some(Value::Object(shared)))?;
    s.selected_game = "fh2".into();
    s.games.insert("fh2".into(), Value::Object(fh2));
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A server notice shows once per new text; an empty one never.
    #[test]
    fn a_notice_is_new_until_its_text_was_seen() {
        let d = dir("notices");
        let s = Settings::default();
        assert!(!s.notice_is_new("motd", "  "));
        assert!(s.notice_is_new("motd", "Voice chat is here."));
        Settings::edit(&d, false, |s| {
            s.notices_seen.insert("motd".into(), "Voice chat is here.".into());
        })
        .unwrap();
        let s = Settings::load(&d, None, false);
        assert!(!s.notice_is_new("motd", "Voice chat is here."));
        assert!(s.notice_is_new("motd", "Servers restart at 20:00 UTC."));
        assert!(s.notice_is_new("hotfix", "Voice chat is here."), "each kind on its own");
    }

    #[test]
    fn a_first_start_has_the_defaults_and_saves_them() {
        let d = dir("first");
        let s = Settings::load(&d, None, false);
        assert_eq!(s, Settings::default());
        assert_eq!((s.channel.as_str(), s.tcp_auto, s.check_updates), ("stable", true, true));
        s.save(&d).unwrap();
        assert_eq!(Settings::load(&d, None, false), s);
        assert_eq!(Settings::load(&dir("dev"), None, true).channel, "dev");
    }

    #[test]
    fn the_fh2mp_launchers_settings_are_copied_in_once() {
        let (legacy, d) = (dir("legacy"), dir("encore"));
        std::fs::write(
            legacy.join("settings.json"),
            r#"{"azimuth_dir": "S:/Azimuth", "gamertag": "DebugFox", "xuid": 2533274790395904, "keep_car_packs": true,
                "shim_signed": {"version": "1.4.1"}, "dev_api_revision": 1, "tcp_auto": false, "launch_mode": "proton",
                "proton": "/usr/share/steam/compatibilitytools.d/proton-cachyos-native/proton",
                "prefix": "/home/a/.local/share/Steam/steamapps/compatdata/2179653057"}"#,
        )
        .unwrap();
        let s = Settings::load(&d, Some(&legacy), false);
        assert_eq!(
            (s.azimuth_dir.as_str(), s.gamertag.as_str(), s.xuid, s.tcp_auto),
            ("S:/Azimuth", "DebugFox", 2533274790395904, false)
        );
        assert_eq!(s.selected_game, "fh2");
        assert_eq!(s.game("fh2")["keep_car_packs"], Value::Bool(true));
        assert_eq!(s.game("fh2")["shim_signed"]["version"], "1.4.1");
        assert!(s.game("fh2").get("dev_api_revision").is_none());
        // the FH2MP launcher's Proton and prefix stay behind: Encore's own are used (launch.rs proton_target)
        assert_eq!((s.launch_mode.as_str(), s.proton.as_str(), s.prefix.as_str()), ("proton", "", ""));
        assert!(s.game("fh2").get("proton").is_none() && s.game("fh2").get("prefix").is_none());
        // the legacy file is never written, and once Encore has its own file it is not read again
        s.save(&d).unwrap();
        std::fs::write(legacy.join("settings.json"), r#"{"gamertag": "Other"}"#).unwrap();
        assert_eq!(Settings::load(&d, Some(&legacy), false).gamertag, "DebugFox");
    }

    #[test]
    fn the_old_xbox360_theme_reads_as_xbox() {
        let d = dir("theme");
        std::fs::write(d.join("settings.json"), r#"{"theme": "xbox360"}"#).unwrap();
        assert_eq!(Settings::load(&d, None, false).theme, "xbox");
        std::fs::write(d.join("settings.json"), r#"{"theme": "pink-plastic"}"#).unwrap();
        assert_eq!(Settings::load(&d, None, false).theme, "pink-plastic");
        std::fs::write(d.join("settings.json"), r#"{"theme": "fh2mp"}"#).unwrap();
        assert_eq!(Settings::load(&d, None, false).theme, "encore", "the FH2MP colour is Encore's");
        assert_eq!(Settings::default().theme, "encore", "Encore is the colour a new install opens in");
    }

    #[test]
    fn an_unreadable_file_falls_back_to_defaults_and_a_bad_value_only_loses_itself() {
        let d = dir("bad");
        std::fs::write(d.join("settings.json"), r#"{"azimuth_dir": "C:/secret-looking""#).unwrap();
        assert_eq!(Settings::load(&d, None, false), Settings::default());
        std::fs::write(
            d.join("settings.json"),
            r#"{"azimuth_dir": "C:/A", "xuid": "not a number", "unknown": 1}"#,
        )
        .unwrap();
        let s = Settings::load(&d, None, false);
        assert_eq!((s.azimuth_dir.as_str(), s.xuid), ("C:/A", 0));
    }

    /// 2026-11-16: the dash's first save (the crash check) loaded Encore's settings without the FH2MP launcher's and wrote the defaults,
    /// so the Azimuth folder, gamertag and account id were gone from then on (the file existed, so the import never ran again).
    #[test]
    fn a_file_written_without_the_fh2mp_settings_takes_the_folder_and_account_from_them() {
        let (enc, old) = (dir("repair-encore"), dir("repair-fh2mp"));
        let written = r#"{"azimuth_dir": "", "gamertag": "", "xuid": 0, "theme": "red", "crash_handled": 5.0}"#;
        std::fs::write(enc.join("settings.json"), written).unwrap();
        let fh2mp = r#"{"azimuth_dir": "C:/Games/Azimuth", "gamertag": "Charelene", "xuid": 9007199254740993}"#;
        std::fs::write(old.join("settings.json"), fh2mp).unwrap();
        let s = Settings::load(&enc, Some(&old), false);
        assert_eq!(
            (s.azimuth_dir.as_str(), s.gamertag.as_str(), s.xuid),
            ("C:/Games/Azimuth", "Charelene", 9007199254740993)
        );
        assert_eq!((s.theme.as_str(), s.crash_handled), ("red", 5.0), "what Encore saved itself stays");
    }

    /// A folder or account Encore holds itself is never replaced by the FH2MP launcher's.
    #[test]
    fn encores_own_folder_and_account_are_kept() {
        let (enc, old) = (dir("keep-encore"), dir("keep-fh2mp"));
        std::fs::write(enc.join("settings.json"), r#"{"azimuth_dir": "D:/Mine", "gamertag": "New", "xuid": 7}"#).unwrap();
        std::fs::write(old.join("settings.json"), r#"{"azimuth_dir": "C:/Old", "gamertag": "Old", "xuid": 3}"#).unwrap();
        let s = Settings::load(&enc, Some(&old), false);
        assert_eq!((s.azimuth_dir.as_str(), s.gamertag.as_str(), s.xuid), ("D:/Mine", "New", 7));
    }

    /// 2026-11-16: with the folder lost, Play installed a fresh Azimuth into Encore's default folder and saved that; the player's own
    /// Azimuth (the FH2MP launcher's folder, with its mods and saves) is the one to play from.
    #[test]
    fn encores_stand_in_folder_gives_way_to_the_players_azimuth() {
        let (enc, old, real) = (dir("standin-encore"), dir("standin-fh2mp"), dir("standin-azimuth"));
        std::fs::write(real.join("azimuth.exe"), b"MZ").unwrap();
        let stand_in = crate::azimuth_install::default_folder(false).display().to_string();
        let encore = serde_json::json!({"azimuth_dir": stand_in, "gamertag": "Charelene", "xuid": 3});
        std::fs::write(enc.join("settings.json"), encore.to_string()).unwrap();
        std::fs::write(
            old.join("settings.json"),
            serde_json::json!({"azimuth_dir": real.display().to_string()}).to_string(),
        )
        .unwrap();
        assert_eq!(Settings::load(&enc, Some(&old), false).azimuth_dir, real.display().to_string());
        // without Azimuth in the FH2MP launcher's folder, the stand-in stays
        std::fs::remove_file(real.join("azimuth.exe")).unwrap();
        assert_eq!(Settings::load(&enc, Some(&old), false).azimuth_dir, stand_in);
    }
}

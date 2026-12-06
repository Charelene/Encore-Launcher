//! Playing Forza Horizon 2 online and offline (launcher/fh2mp_launcher/core.py: prepare_play, play, play_offline, after_game,
//! status_lines). Every check of the Python launcher, in its order; the only difference is that a missing or outdated FH2MP shim is
//! installed from its signed release as part of Play instead of stopping Play.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Child;

use encore_core::api::{Api, ApiError, friendly, sign_in_code};
use encore_core::azimuth::{self, Ini, title_folder};
use encore_core::crashreport;
use encore_core::hotfix::{self, Outcome};
use encore_core::identity::Identity;
use encore_core::link_wire::Discovery;
use encore_core::manifest::{Releases, entry};
use encore_core::memguard::Guard;
use encore_core::session::{self, Ask};
use encore_core::settings::Settings;
use encore_core::steps::{self, Steps};
use encore_core::tunnel::{self, UdpOverTcp};
use encore_core::{launch, logs, saves, version};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::shim::{self, Installed};
use crate::{TITLE, TITLE_DIR, addons, avatar_driver, extra, gamedb, lightbars, pins, upstream};

/// FH2's own settings (`games.fh2` in settings.json; the FH2MP launcher's keys).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fh2Settings {
    /// {launcher, version, tag}: the shim last installed from a signed manifest.
    pub shim_signed: Value,
    pub extra_options: bool,
    pub achievements: bool,
    pub nitro_system: bool,
    pub underglow: bool,
    /// PoliceLightbars (crate::lightbars): installed when ticked; once installed it stays the player's, and Play uses the server's car
    /// database with its rows.
    pub lightbars: bool,
    /// QuickChat (pins::QUICK_CHAT): installed when ticked; one the player has stays theirs.
    pub quick_chat: bool,
    pub anna_bindings_moved: bool,
    /// The player's UnlockAeroTuning while an online game runs with it at 0.
    pub eo_aero_restore: String,
    pub controls_swapped: bool,
    pub nitro_online_written: String,
    pub lightbars_online_written: String,
    /// When a game Play started last ended (epoch seconds), for Game Details.
    pub last_played: f64,
}

impl Default for Fh2Settings {
    fn default() -> Self {
        Fh2Settings {
            shim_signed: json!({}),
            extra_options: true,
            achievements: true,
            nitro_system: false,
            underglow: false,
            lightbars: false,
            quick_chat: false,
            anna_bindings_moved: false,
            eo_aero_restore: String::new(),
            controls_swapped: false,
            nitro_online_written: String::new(),
            lightbars_online_written: String::new(),
            last_played: 0.0,
        }
    }
}

/// Something the player has to fix first; `code` names it for the window (which action to offer).
#[derive(Clone, Debug, PartialEq)]
pub struct Blocked {
    pub message: String,
    pub code: &'static str,
}

fn blocked(message: impl Into<String>, code: &'static str) -> Blocked {
    Blocked {
        message: message.into(),
        code,
    }
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Under this much free space Azimuth's saves and caches fail with error 112 (#463, #464).
pub use encore_core::launch::DISK_LOW_BYTES;

/// The game server's UDP port as the shim wants it (exactly four digits) and the networked-traffic switch of a server that says so.
pub fn game_port_env(game: &Value) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    if let Some(p) = game["port"].as_u64().filter(|p| (1000..=9999).contains(p)) {
        env.insert("FH2MP_SERVER_PORT".into(), p.to_string());
    }
    if game["traffic"].as_u64() == Some(1) {
        env.insert("FH2MP_NET_TRAFFIC".into(), "1".into());
    }
    env
}

/// The launcher's state for FH2: settings, the server, the account and the game it started.
pub struct Fh2 {
    pub settings: Settings,
    pub fh2: Fh2Settings,
    pub dev: bool,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub server: Value,
    pub manifest: Option<Value>,
    pub identity: Option<Identity>,
    pub token: String,
    pub account: Value,
    pub login: Value,
    pub hotfix: Outcome,
    pub hotfix_disabled: Vec<String>,
    pub game_env: BTreeMap<String, String>,
    pub process: Option<Child>,
    pub guard: Option<Guard>,
    pub tunnel: Option<UdpOverTcp>,
    pub offline_run: Option<(bool, bool)>,
    pub gamedb_synced: bool,
    /// The add-ons whose rows the synced database has ("lightbars"), for the session's gamedb_addons.
    pub gamedb_addons: String,
    pub warnings: Vec<String>,
    /// Who hears what Play is doing, and whether the player cancelled it.
    pub steps: Steps,
    /// The running Encore's chat link for the in-game Guide (MTProto chat P6), written beside the session at Play; None: no link.
    pub chat_link: Option<Discovery>,
}

impl Fh2 {
    pub fn new(settings: Settings, dev: bool, config_dir: PathBuf, cache_dir: PathBuf) -> Fh2 {
        let fh2 = serde_json::from_value(settings.game("fh2")).unwrap_or_default();
        Fh2 {
            settings,
            fh2,
            dev,
            config_dir,
            cache_dir,
            server: json!({}),
            manifest: None,
            identity: None,
            token: String::new(),
            account: Value::Null,
            login: Value::Null,
            hotfix: Outcome::default(),
            hotfix_disabled: vec![],
            game_env: BTreeMap::new(),
            process: None,
            guard: None,
            tunnel: None,
            offline_run: None,
            gamedb_synced: false,
            gamedb_addons: String::new(),
            warnings: vec![],
            steps: Steps::default(),
            chat_link: None,
        }
    }

    pub fn folder(&self) -> PathBuf {
        PathBuf::from(&self.settings.azimuth_dir)
    }

    pub fn save(&mut self) {
        self.settings.set_game("fh2", serde_json::to_value(&self.fh2).expect("json"));
        if let Err(e) = self.settings.save(&self.config_dir) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
    }

    pub fn api(&self) -> Result<Api, Blocked> {
        Api::from_settings(&self.settings.api_base, &self.settings.channel, self.settings.allow_insecure)
            .map(|a| a.with_run(logs::run()))
            .map_err(|e| blocked(e, "server"))
    }

    pub fn refresh_server(&mut self) -> Result<(), Blocked> {
        let mut api = self.api()?;
        self.server = api.config().map_err(|e| blocked(friendly(&e), "unreachable"))?;
        Ok(())
    }

    /// The newest signed FH2MP release manifest of the channel (dev: the highest tag), remembered; a replay is refused.
    pub fn check_updates(&mut self) -> Result<&Value, String> {
        let r = Releases::github("Charelene/FH2MP");
        let tag = if self.settings.channel == "dev" {
            Some(r.highest_tag().map_err(|e| e.0)?)
        } else {
            None
        };
        let m = r.fetch_manifest(tag.as_deref()).map_err(|e| e.0)?;
        let ch = self.settings.channel.clone();
        let seen = encore_core::manifest::refuse_replay(self.settings.seen_release.get(&ch).map(String::as_str), &ch, &m).map_err(|e| e.0)?;
        if self.settings.seen_release.get(&ch) != Some(&seen) {
            self.settings.seen_release.insert(ch, seen);
            self.save();
        }
        self.manifest = Some(m);
        Ok(self.manifest.as_ref().unwrap())
    }

    /// The minimum of the server and the signed manifest; this launcher is too old for it.
    pub fn launcher_outdated(&self) -> bool {
        let need = [
            self.manifest.as_ref().map(|m| m["minLauncher"].clone()),
            Some(self.server["minLauncher"].clone()),
        ]
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .max_by_key(|v| version::vkey(v))
        .unwrap_or_default();
        !version::at_least(&encore_core::version(), &need)
    }

    /// The shim the signed manifest offers (its entry with the manifest's tag).
    pub fn wanted_shim(&self) -> Option<Value> {
        let m = self.manifest.as_ref()?;
        let mut e = m["shim"].clone();
        e["tag"] = m["tag"].clone();
        e["version"].is_string().then_some(e)
    }

    /// The installed shim is the one to play with: the signed release's when one is known, and at least the server's minimum.
    pub fn shim_current(&self, ver: &str) -> bool {
        let wanted = self.wanted_shim().and_then(|e| e["version"].as_str().map(str::to_string));
        wanted.is_none_or(|w| w == ver || (self.dev && self.settings.pin_shim))
            && version::at_least(ver, self.server["minShim"].as_str().unwrap_or(""))
    }

    /// Downloads the signed release's shim package and installs it, with the platform when needed. -> things done.
    /// An Azimuth folder to play from: with none chosen, Encore's own (the setting every game shares); with no azimuth.exe in it, the
    /// pinned Azimuth installed there. -> things done.
    pub fn ensure_azimuth(&mut self, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
        if self.settings.azimuth_dir.is_empty() {
            let d = encore_core::azimuth_install::default_folder(self.dev);
            self.settings.azimuth_dir = d.display().to_string();
            self.save();
            tracing::info!(target: "settings", folder = %d.display(), reason = "no Azimuth folder chosen", "settings.azimuth_default");
        }
        let folder = self.folder();
        Ok(if encore_core::azimuth_install::ensure(&folder, &self.cache_dir, progress, cancelled)? {
            vec![format!("Installed Azimuth {} in {}.", encore_core::azimuth::VERSION, folder.display())]
        } else {
            Vec::new()
        })
    }

    pub fn install_shim(&mut self, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
        let mut first = self.ensure_azimuth(progress, cancelled)?;
        let mut did = self.install_shim_only(progress, cancelled)?;
        first.append(&mut did);
        Ok(first)
    }

    fn install_shim_only(&mut self, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
        if self.manifest.is_none() {
            self.check_updates()?;
        }
        let e = self.wanted_shim().ok_or("The signed release has no FH2MP shim.")?;
        let tag = e["tag"].as_str().unwrap_or("").to_string();
        let ent = entry(&e).ok_or("The signed release's shim entry is not readable.")?;
        let zip = Releases::github("Charelene/FH2MP")
            .download(&tag, &ent, &self.cache_dir, progress, cancelled)
            .map_err(|x| x.to_string())?;
        let files = encore_core::mods::zip_files(&zip).map_err(|x| x.0)?;
        let get = |n: &str| files.iter().find(|(k, _)| k.replace('\\', "/") == n).map(|(_, v)| v.clone());
        let dll = get("fh2-mods/FH2MP.dll").ok_or("the shim package is not what was expected")?;
        if shim::blob_version(&dll) != e["version"].as_str().unwrap_or("") {
            return Err("The FH2MP DLL does not match its signed release.".into());
        }
        let packaged = get("fh2-mods/FH2MPGuide.dll");
        if e["guideSha256"].is_string() && packaged.is_none() {
            return Err("The FH2MP package has no Guide although its signed release names one.".into());
        }
        // the Guide Encore carries goes in after the shim (ensure_guide); a package's own (FH2MP up to 1.4) only when it carries none
        let carried = shim::carried_guide().is_some();
        let (guide, guide_sha256) = if carried { (None, None) } else { (packaged, e["guideSha256"].as_str()) };
        let folder = self.folder();
        let platform = if shim::platform_ok(&folder) {
            None
        } else {
            Some(upstream::fetch(&pins::PLATFORM, &self.cache_dir, progress, cancelled).map_err(|x| x.to_string())?)
        };
        let before = shim::installed(&folder);
        let mut did = shim::install(&folder, &dll, e["dllSha256"].as_str(), platform.as_ref(), guide.as_deref(), guide_sha256).map_err(|x| x.0)?;
        self.fh2.shim_signed = json!({"launcher": encore_core::VERSION, "version": e["version"], "tag": tag});
        self.save();
        if before != Installed::Ours(e["version"].as_str().unwrap_or("").into()) {
            tracing::info!(target: "shim", previous = ?before, version = e["version"].as_str().unwrap_or(""), tag = %tag, "shim.installed");
        }
        did.extend(self.ensure_guide()?);
        Ok(did)
    }

    /// The Guide Encore carries (shim::carried_guide) into fh2-mods, in place of the one there when it is another build. -> what was
    /// done; nothing for a build that carries none, which keeps the Guide of the shim package.
    pub fn ensure_guide(&self) -> Result<Vec<String>, String> {
        let Some(p) = shim::carried_guide() else { return Ok(Vec::new()) };
        let dll = std::fs::read(&p).map_err(|e| format!("could not read the Guide Encore carries ({}): {e}", p.display()))?;
        let did = shim::install_guide(&self.folder(), &dll).map_err(|e| e.0)?;
        if did.is_some() {
            tracing::info!(target: "shim", from = %p.display(), size = dll.len(), sha256 = %encore_core::download::sha256_bytes(&dll),
                why = "the Guide in fh2-mods was another build or missing", "guide.installed");
        }
        Ok(did.into_iter().collect())
    }

    /// An add-on's download, with Play's progress bar and its Cancel (steps).
    fn fetch(&self, pin: &pins::Upstream) -> Result<upstream::Files, String> {
        let (mut progress, cancel) = (self.steps.progress(), self.steps.cancel_check());
        upstream::fetch(pin, &self.cache_dir, &mut progress, &cancel).map_err(|e| e.to_string())
    }

    /// The signed hotfix document (the kept copy without an answer): what it asks of this setup; its mods go off now.
    fn apply_hotfix(&mut self, shim_version: &str) -> Result<(), Blocked> {
        let signed = self.api().ok().and_then(|a| {
            a.hotfix()
                .map_err(|e| tracing::info!(target: "hotfix", error = %e, "hotfix.fetch_failed"))
                .ok()
        });
        let doc = hotfix::Store::new(&self.cache_dir).update(signed.as_ref());
        let folder = self.folder();
        let mods = mod_hashes(&folder);
        let now = chrono::Utc::now().timestamp();
        self.hotfix = hotfix::evaluate(
            doc.as_ref(),
            &encore_core::version(),
            shim_version,
            &mods,
            hotfix::this_os(),
            now,
            self.server["env"].as_str(),
        );
        self.hotfix_disabled =
            hotfix::apply_mods(&folder.join(shim::MODS_DIR), shim::MODS_DIR, shim::DISABLED_LIST, &self.hotfix, &mods).unwrap_or_default();
        if !self.hotfix.rules.is_empty() {
            tracing::info!(target: "hotfix", serial = self.hotfix.serial, rules = %self.hotfix.rules.join(","), switches = %self.hotfix.switches.join(","),
                disabled = %self.hotfix_disabled.join(","), "hotfix.applies");
        }
        if !self.hotfix.refuse.is_empty() {
            return Err(blocked(self.hotfix.refuse.clone(), "hotfix"));
        }
        Ok(())
    }

    /// The game folder Azimuth starts for FH2: kept when it holds FH2; else an FH2 install found on this PC is written in.
    pub fn ensure_game(&self) -> String {
        let folder = self.folder();
        // off Windows: a C:\ game folder in a Steam prefix becomes its Z:\ path, which Encore's own prefix sees
        if let Ok(Some(z)) = azimuth::paths_to_z(&folder, &TITLE) {
            tracing::info!(target: "play", folder = %z, "game.folder_to_z");
        }
        if !folder.is_dir() || azimuth::has_game_configured(&folder, &TITLE) {
            return String::new();
        }
        let own = Ini::read(&folder).map(|i| title_folder(&i, &TITLE)).unwrap_or_default();
        let other = if own.is_empty() {
            String::new()
        } else {
            azimuth::other_game_name(&TITLE, &azimuth::game_dir(&own))
        };
        if !own.is_empty() && other.is_empty() {
            let _ = azimuth::configure_game(&folder, &TITLE, &own, true);
            return own;
        }
        let Some((host, win)) = azimuth::find_game_installs(&TITLE).into_iter().next() else {
            if !other.is_empty() {
                tracing::warn!(target: "play", folder = %own, game = %other, then = "no FH2 install found to put in its place", "game.folder_other_game");
            }
            return String::new();
        };
        if !other.is_empty() {
            tracing::warn!(target: "play", folder = %own, game = %other, then = %format!("replaced by {win}"), "game.folder_other_game");
        }
        let _ = azimuth::configure_game(&folder, &TITLE, &win, false);
        host.display().to_string()
    }

    fn no_game_blocked(&self) -> Blocked {
        let own = Ini::read(&self.folder()).map(|i| title_folder(&i, &TITLE)).unwrap_or_default();
        let other = if own.is_empty() {
            String::new()
        } else {
            azimuth::other_game_name(&TITLE, &azimuth::game_dir(&own))
        };
        if other.is_empty() {
            blocked("Couldn't find your Forza Horizon 2 files.", "no_game")
        } else {
            blocked(
                format!("The game folder set for Forza Horizon 2 holds {other}. Pick your Forza Horizon 2 folder in Azimuth setup."),
                "other_game",
            )
        }
    }

    fn check_azimuth(&self) -> Result<(), Blocked> {
        let info = azimuth::inspect(&self.folder());
        if !info.found {
            return Err(blocked("azimuth.exe not found.", "no_azimuth"));
        }
        // the FH3 expansions installer's azimuth.exe plays Forza Horizon 2 as the released one does (its list is data, FH2's record and
        // the code are as released): one Azimuth folder serves both games
        if !info.playable() {
            return Err(blocked(
                if info.runtime_bad.is_empty() {
                    format!(
                        "This launcher requires Azimuth {}. Run setup to install the supported combination.",
                        azimuth::VERSION
                    )
                } else {
                    format!(
                        "Azimuth's own files in {} come from a different Azimuth version ({}), so Azimuth would stop at start. Run setup and install Azimuth {} into this folder: your settings, saves and mods stay.",
                        self.folder().display(),
                        info.runtime_bad
                            .iter()
                            .map(|p| p.rsplit('/').next().unwrap_or(p))
                            .collect::<Vec<_>>()
                            .join(", "),
                        azimuth::VERSION
                    )
                },
                "azimuth_unsupported",
            ));
        }
        Ok(())
    }

    /// The pinned add-ons in place (each only when missing or not the pinned build), with their settings rules. -> notes for the player.
    fn ensure_mods(&mut self) -> Result<Vec<String>, Blocked> {
        let folder = self.folder();
        let mut notes = Vec::new();
        let fail = |what: &str, e: &str, code| blocked(format!("{what} could not be installed: {e}. Run setup from Settings to get it."), code);
        if self.fh2.extra_options {
            let _ = shim::migrate_legacy(&folder);
            if !extra::complete(&folder) {
                let r = self
                    .fetch(&pins::EXTRA_OPTIONS)
                    .and_then(|f| logged(&pins::EXTRA_OPTIONS, extra::install(&folder, &f).map_err(|e| e.0)));
                if let Err(e) = r {
                    tracing::warn!(target: "play", error = %e, "play.extra_options_failed");
                    if !extra::supported(&folder) {
                        return Err(blocked(
                            format!("FH2 Extra Options {} could not be installed: {e}", pins::EXTRA_OPTIONS.version),
                            "extra_options",
                        ));
                    }
                }
            }
        }
        if !extra::supported(&folder) {
            return Err(blocked(
                format!(
                    "FH2MP needs FH2 Extra Options {} (winmm.dll next to azimuth.exe) and yours is another version. Turn on FH2 Extra Options in Settings > Forza Horizon 2 and press Play: the launcher installs it and keeps your old winmm.dll in the fh2extra folder.",
                    pins::EXTRA_OPTIONS.version
                ),
                "extra_options",
            ));
        }
        match extra::layout_repair(&folder) {
            // the two lists left for the player to sort out is told; the one renamed out of the way is not
            Ok((did, note)) => {
                did.iter().for_each(|d| done_quietly(d));
                notes.extend(Some(note).filter(|n| !n.is_empty()));
            }
            Err(e) => tracing::warn!(target: "play", error = %e, "play.extra_layout_failed"),
        }
        if !addons::honk_complete(&folder) {
            self.fetch(&pins::HONK_HONK)
                .and_then(|f| logged(&pins::HONK_HONK, addons::install_honk(&folder, &f).map_err(|e| e.0)))
                .map_err(|e| self.cancelled_or(fail(&format!("HonkHonk {}", pins::HONK_HONK.version), &e, "honk")))?;
        }
        if !addons::anna_complete(&folder) {
            self.fetch(&pins::ANNA)
                .and_then(|f| logged(&pins::ANNA, addons::install_anna(&folder, &f).map_err(|e| e.0)))
                .map_err(|e| self.cancelled_or(fail(&format!("FH2 ANNA {}", pins::ANNA.version), &e, "anna")))?;
        }
        if !self.fh2.anna_bindings_moved
            && let Ok((found, _)) = extra::anna_bindings(&folder)
            && found
        {
            self.fh2.anna_bindings_moved = true;
        }
        // optional add-ons: the game starts without them
        if self.fh2.achievements && !addons::achievements_installed(&folder).0 {
            let _ = self
                .fetch(&pins::ACHIEVEMENTS)
                .and_then(|f| logged(&pins::ACHIEVEMENTS, addons::install_achievements(&folder, &f).map_err(|e| e.0)));
        }
        if self.fh2.nitro_system && addons::nitro_installed(&folder).0 != addons::Nitro::Switch {
            let _ = self
                .fetch(&pins::NITRO_SYSTEM)
                .and_then(|f| logged(&pins::NITRO_SYSTEM, addons::install_nitro(&folder, &f).map_err(|e| e.0)));
        }
        if self.fh2.underglow && !addons::underglow_installed(&folder).0 {
            let _ = self
                .fetch(&pins::UNDERGLOW)
                .and_then(|f| logged(&pins::UNDERGLOW, addons::install_underglow(&folder, &f).map_err(|e| e.0)));
        }
        if self.fh2.quick_chat && !addons::quick_chat_installed(&folder).0 {
            let _ = self
                .fetch(&pins::QUICK_CHAT)
                .and_then(|f| logged(&pins::QUICK_CHAT, addons::install_quick_chat(&folder, &f).map_err(|e| e.0)));
        }
        if self.fh2.lightbars && !lightbars::installed(&folder) {
            let pin = &pins::POLICE_LIGHTBARS;
            let own = Ini::read(&folder).map(|i| title_folder(&i, &TITLE)).unwrap_or_default();
            let mount = azimuth::game_dir(&own).join("Mount");
            // 639 MiB: Play's progress bar moves and its Cancel stops it
            let (mut progress, cancel) = (self.steps.progress(), self.steps.cancel_check());
            let r = upstream::fetch_zip(pin, &self.cache_dir, &mut progress, &cancel)
                .map_err(|e| e.to_string())
                .and_then(|zip| logged(pin, lightbars::install(&folder, &mount, &zip).map_err(|e| e.0)));
            if r.is_err() {
                notes.push(format!("{} {} could not be installed: the game starts without it", pin.name, pin.version));
            }
        }
        if self.fh2.achievements {
            self.ensure_ach_toast();
        }
        self.ensure_guide_360();
        self.ensure_controls();
        if let Ok(was) = extra::aero_unlock_off(&folder)
            && !was.is_empty()
        {
            if self.fh2.eo_aero_restore.is_empty() {
                self.fh2.eo_aero_restore = was.clone();
            }
            tracing::info!(target: "game", was = %was, why = "it raises a car's PI, online events refuse such cars", "eo.aero_unlock_off");
            notes.push("Extra Options' aero unlock is off for online play (it raises a car's PI); it comes back for offline play".into());
        }
        for name in extra::winsock_plugins(&folder) {
            tracing::info!(target: "play", plugin = %name, why = "it hooks the game's network functions; the shim leaves its hooks in place", "mods.winsock_plugin");
            notes.push(format!("{name} is on: online play may not work while it is"));
        }
        if let Ok((written, note)) = addons::nitro_online(&folder, &self.fh2.nitro_online_written) {
            self.fh2.nitro_online_written = written;
            if !note.is_empty() {
                tracing::info!(target: "play", note = %note, "note");
            }
        }
        if let Ok((written, note)) = lightbars::online(&folder, &self.fh2.lightbars_online_written) {
            self.fh2.lightbars_online_written = written;
            if !note.is_empty() {
                tracing::info!(target: "play", note = %note, "note");
            }
        }
        if let Ok(note) = addons::nitro_hud_default(&folder)
            && !note.is_empty()
        {
            tracing::info!(target: "play", note = %note, "note");
        }
        self.save();
        Ok(notes)
    }

    /// The achievement toast's sounds and pictures from the FH2MP mirror, each checked by size and SHA-256.
    fn ensure_ach_toast(&self) {
        self.ensure_pinned_files(pins::ACH_TOAST_BASE, pins::ACH_TOAST_DIR, pins::ACH_TOAST, "play.ach_toast_failed");
    }

    /// The Guide's Xbox 360 theme sounds from the FH2MP mirror (pins::GUIDE_360), each checked by size and SHA-256; without them that
    /// theme is silent.
    fn ensure_guide_360(&self) {
        self.ensure_pinned_files(pins::GUIDE_360_BASE, pins::GUIDE_360_DIR, pins::GUIDE_360, "play.guide_360_failed");
    }

    /// `files` (name, SHA-256, size) from `base` into the Azimuth folder's `dir`, each fetched only when it is missing or another file;
    /// the first that cannot be fetched stops it, logged as `failed`.
    fn ensure_pinned_files(&self, base: &str, dir: &str, files: &[(&str, &str, u64)], failed: &str) {
        let dest = self.folder().join(dir);
        for (name, sha, size) in files {
            let e = encore_core::download::Entry {
                name: name.to_string(),
                sha256: sha.to_string(),
                size: *size,
            };
            let (mut progress, cancel) = (self.steps.progress(), self.steps.cancel_check());
            if let Err(err) = encore_core::download::fetch(&format!("{base}{name}"), &e, &dest, &mut progress, &cancel) {
                tracing::warn!(target: "play", file = name, error = %err, "{failed}");
                return;
            }
        }
    }

    /// Extra Options' headlight and roof toggles leave the right stick (the horn) once; when the last game says the shim could not move the
    /// horn, the toggles this launcher moved go back.
    fn ensure_controls(&mut self) {
        let folder = self.folder();
        if let Some(note) = extra::read_controls_note(&folder)
            && !note.movable
        {
            if self.fh2.controls_swapped {
                let _ = extra::restore_stick_bindings(&folder);
                self.fh2.controls_swapped = false;
            }
            return;
        }
        if !self.fh2.controls_swapped
            && let Ok((found, _)) = extra::swap_stick_bindings(&folder)
            && found
        {
            self.fh2.controls_swapped = true;
        }
    }

    /// Signs in with the account key, fresh, before the game starts: the server keeps one session per account, so this one becomes the
    /// launcher's shared session (encore_core::session, which logs auth.signed_in), and the friends and lobbies take it. -> the account.
    pub fn sign_in(&mut self) -> Result<Value, ApiError> {
        let id = self.identity.clone().ok_or(ApiError::Refused {
            status: 0,
            code: "no_key".into(),
            message: "no key yet".into(),
        })?;
        let mut api = self.api().map_err(|b| ApiError::Unreachable { detail: b.message })?;
        let client = format!("launcher/{} {}", encore_core::version(), std::env::consts::OS);
        let r = session::global().login(&mut api, &id, &client, Ask::Fresh)?;
        self.token = session::token_of(&r).to_string();
        self.account = r["account"].clone();
        self.login = r;
        let xuid = self.account["xuid"].as_u64().unwrap_or(0);
        self.settings.gamertag = self.account["gamertag"].as_str().unwrap_or("").to_string();
        self.settings.xuid = xuid;
        self.save();
        Ok(self.account.clone())
    }

    /// Everything up to (not including) starting the process. -> notes for the player: what they must know or act on (a warning, a
    /// failure, something that did not install, a feature turned off). What Play did by itself (an install, a repair, a setting put right)
    /// is only in the log (`done_quietly`).
    pub fn prepare_play(&mut self, require_game: bool) -> Result<Vec<String>, Blocked> {
        self.step(steps::AZIMUTH)?;
        let (mut progress, cancel) = (self.steps.progress(), self.steps.cancel_check());
        let installed = self
            .ensure_azimuth(&mut progress, &cancel)
            .map_err(|e| self.cancelled_or(blocked(e, "no_azimuth")))?;
        let folder = self.folder();
        self.step(steps::SERVER)?;
        self.refresh_server()?;
        if self.manifest.is_none()
            && let Err(e) = self.check_updates()
        {
            tracing::warn!(target: "api", error = %e, "update-check call.failed");
        }
        if self.launcher_outdated() {
            return Err(blocked(
                format!(
                    "This launcher ({}) is out of date and can't connect any more. Update it to keep playing.",
                    encore_core::version()
                ),
                "launcher_outdated",
            ));
        }
        self.check_azimuth()?;
        installed.iter().for_each(|d| done_quietly(d));
        let mut notes = Vec::new();
        self.step(steps::SHIM)?;
        let state = shim::installed(&folder);
        let shim_ver = if let Installed::Ours(v) = &state { v.clone() } else { String::new() };
        self.apply_hotfix(&shim_ver)?;
        match &state {
            Installed::Foreign => return Err(blocked("fh2-mods\\FH2MP.dll is not FH2MP's. Move it away, then press Play.", "no_shim")),
            Installed::Ours(v) if self.shim_current(v) => {}
            _ => {
                let (mut progress, cancel) = (self.steps.progress(), self.steps.cancel_check());
                let did = self
                    .install_shim(&mut progress, &cancel)
                    .map_err(|e| self.cancelled_or(blocked(format!("The FH2MP shim could not be installed: {e}"), "no_shim")))?;
                done_quietly(did.last().map_or("", String::as_str));
            }
        }
        // the Guide Encore carries, also when the shim was current already (a new Encore brings a new Guide); one that could not go in is told
        match self.ensure_guide() {
            Ok(did) => did.iter().for_each(|d| done_quietly(d)),
            Err(e) => {
                tracing::warn!(target: "play", error = %e, why = "the Guide in fh2-mods stays as it was", "guide.not_installed");
                notes.push(format!("the Guide was not updated: {e}"));
            }
        }
        if shim::enable(&folder).unwrap_or(false) {
            done_quietly("turned FH2MP back on in the MODS tab");
        }
        shim::restore_tls_helper(&folder).map_err(|e| blocked(e.0, "tls_helper"))?;
        self.step(steps::ADDONS)?;
        notes.extend(self.ensure_mods()?);
        self.ensure_game();
        if azimuth::aspect_to_display(&folder, &TITLE).unwrap_or(false) {
            done_quietly("set the aspect ratio to the screen's");
        }
        if require_game && !azimuth::has_game_configured(&folder, &TITLE) {
            return Err(self.no_game_blocked());
        }
        if let Some(m) = self.server["maintenance"].as_str().filter(|m| !m.is_empty()) {
            return Err(blocked(m, "maintenance"));
        }
        if let Some(n) = self.ensure_proton()? {
            done_quietly(&n);
        }
        // the last point Play can be cancelled at: from the sign-in on, the server holds a session for this Play
        self.step(steps::SIGN_IN)?;
        tracing::info!(target: "auth", why = "play", "auth.sign_in_needed");
        let acct = self.sign_in().map_err(|e| blocked(friendly(&e), sign_in_code(&e)))?;
        let xuid = acct["xuid"].as_u64().unwrap_or(0);
        let others: Vec<PathBuf> = azimuth::find_candidates(&[])
            .into_iter()
            .filter(|c| std::fs::canonicalize(c).ok() != std::fs::canonicalize(&folder).ok())
            .collect();
        let adopted = saves::adopt_saves(&folder, TITLE_DIR, xuid, &others, &saves::copy_profile).map_err(|e| blocked(e.to_string(), "saves"))?;
        self.steps.begin(steps::CARS);
        notes.extend(self.car_database()?);
        let lsp = self.login["lsp"]["url"]
            .as_str()
            .or(self.server["lsp"]["url"].as_str())
            .unwrap_or("")
            .to_string();
        if lsp.is_empty() {
            return Err(blocked("The server sent no address.", "no_lsp"));
        }
        let game = if self.login["game"].is_object() {
            self.login["game"].clone()
        } else {
            self.server["game"].clone()
        };
        self.game_env = game_port_env(&game);
        let gamedb_path = if self.gamedb_synced { gamedb::session_path() } else { String::new() };
        let addons = if self.gamedb_synced { self.gamedb_addons.as_str() } else { "" };
        shim::write_session(
            &folder,
            xuid,
            &self.token,
            &lsp,
            &gamedb_path,
            addons,
            &logs::run(),
            &self.hotfix.switches,
        )
        .map_err(|e| blocked(e.to_string(), "session"))?;
        // the Guide's way to Encore's chat link; without it the Guide keeps its own chat, so a file that cannot be written does not stop Play
        match &self.chat_link {
            Some(l) => {
                if let Err(e) = shim::write_chat_link(&folder, l) {
                    tracing::warn!(target: "play", error = %e, "chat_link.not_written");
                }
            }
            None => shim::clear_chat_link(&folder),
        }
        let _ = shim::write_identity(&folder, xuid);
        if !self.hotfix_disabled.is_empty() {
            notes.push(format!("turned off for a known crash: {}", self.hotfix_disabled.join(", ")));
        }
        if let Some(n) = self.start_tunnel(&game) {
            notes.push(n);
        }
        if !adopted.is_empty() {
            done_quietly(&format!("kept your progress: {adopted}"));
        }
        let shown = azimuth::ingame_name(acct["gamertag"].as_str().unwrap_or(""));
        if azimuth::set_player_name(&folder, &shown).unwrap_or(false) {
            done_quietly(&format!("set the in-game name to {shown}"));
        }
        if Ini::read(&folder).ok().and_then(|i| i.get("launcher", "player_name")) != Some(shown.clone()) {
            notes.push("could not set the in-game name".into());
        }
        let pic = self.sync_gamerpic(xuid);
        // the game's Guide looks as the dash does (its Theme and Color, read now: they may have changed since this Play was made)
        let look = Settings::load(&self.config_dir, None, self.dev);
        match encore_core::guide_look::write(&folder, &look.dash, &look.theme) {
            Ok(true) => tracing::info!(target: "play", dash = %look.dash, colour = %look.theme, "play.guide_look"),
            Ok(false) => {}
            Err(e) => tracing::warn!(target: "play", error = %e, "play.guide_look_failed"),
        }
        // a running Medal (a swap-chain stop at startup, #606) or a GPU with little memory of its own (#496): the player can act on both
        // before the game starts
        notes.extend(encore_core::warnings::pre_play());
        tracing::info!(target: "play", name = %acct["gamertag"].as_str().unwrap_or(""), ingame = %shown, gamerpic = %pic, saves = %adopted, azimuth_dir = %folder.display(), "play.prepared");
        Ok(notes.into_iter().filter(|n| !n.is_empty()).collect())
    }

    /// Every start: the server's car database is put in place, also for a player with Extra Options packages that change the database (car
    /// packs, packs of parts). Extra Options merges those onto the database the game opens (FH2 Extra Options 0.6.1 by RokkuDayo,
    /// shared/addons.c merge_database_impl: a clone of the game's connection, each package applied, the game's connection swapped), so
    /// they play on the server's database, as they did with the FH2MP launcher. Until Encore 2.1.4 such a player kept their own database:
    /// the shim then put back the database another mod had left in mediaoverride (or the platform's build stayed there), and Extra Options
    /// skips a package whose policy.id_conflicts is "error" on any id that database already has, with every package that depends on it
    /// (ZS Extra Tyres Common and ZS FH3/FM5/FM6 Extra Upgrades, FH2MP Discord reports of 2026-11-20). Their custom cars still go to the
    /// server as stand-in candidates. -> a note for the player when the server has no database for an add-on they have; what was done
    /// is only logged.
    fn car_database(&mut self) -> Result<Option<String>, Blocked> {
        let folder = self.folder();
        let api = self.api()?;
        self.gamedb_synced = false;
        self.gamedb_addons.clear();
        // PoliceLightbars installed: the server's database with its rows, so a car with a lightbar fitted loads (the game server shows the bar
        // only to players who have it too). A server without that copy gets the plain one, as before the add-on.
        let mut lightbars_note = "";
        let addon = if lightbars::installed(&folder) {
            match api.gamedb_addon(&self.token, lightbars::ADDON) {
                Ok(Some(m)) => Some(m),
                Ok(None) => {
                    lightbars_note = "this server has no car database for PoliceLightbars: online the lightbars aren't shown and a car with one fitted may not load";
                    None
                }
                Err(e) => return Err(blocked(format!("Couldn't get the car database: {}", friendly(&e)), "gamedb")),
            }
        } else {
            None
        };
        let m = match addon {
            Some(m) => {
                self.gamedb_addons = lightbars::ADDON.into();
                m
            }
            None => match api
                .gamedb(&self.token)
                .map_err(|e| blocked(format!("Couldn't get the car database: {}", friendly(&e)), "gamedb"))?
            {
                Some(m) => m,
                None => return Ok(None),
            },
        };
        let on = gamedb::ensure_media_overrides(&folder).map_err(|e| blocked(e.0, "gamedb"))?;
        let synced = gamedb::sync(&api, &self.token, &m, &folder).map_err(|e| blocked(e.0, "gamedb"))?;
        self.gamedb_synced = true;
        if gamedb::has_database_packs(&folder) {
            let sent = gamedb::custom_standins(&folder).map_err(|e| e.0).and_then(|s| {
                if s.is_empty() {
                    Ok(0)
                } else {
                    api.put_standins(&self.token, &s).map(|_| s.split(',').count()).map_err(|e| e.to_string())
                }
            });
            match sent {
                Ok(cars) => tracing::info!(target: "gamedb", cars, "gamedb.standins_sent"),
                Err(e) => {
                    tracing::warn!(target: "gamedb", error = %e, effect = "the others see the server's fixed stand-in for those cars", "gamedb.standins_failed")
                }
            }
        }
        // what was done (the database in place, the media overrides turned on) is only logged; that the server has no database for an
        // add-on the player has is told
        let done: Vec<&str> = [if on { "turned on Extra Options media overrides" } else { "" }, synced.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        done_quietly(&done.join(", "));
        Ok((!lightbars_note.is_empty()).then(|| lightbars_note.to_string()))
    }

    /// The account's picture into Azimuth's picture file; the copy kept on this PC (Encore's, else the FH2MP launcher's) when the server
    /// cannot be asked.
    fn sync_gamerpic(&self, xuid: u64) -> String {
        let png = self
            .api()
            .ok()
            .and_then(|a| a.gamerpic(xuid).ok())
            .or_else(|| azimuth::kept_picture(self.dev));
        match png {
            None => "no picture".into(),
            Some(p) => match azimuth::write_gamerpic(&self.folder(), &p) {
                Ok(true) => format!("picture updated ({} bytes)", p.len()),
                Ok(false) => String::new(),
                Err(e) => {
                    tracing::warn!(target: "play", error = %e, "play.gamerpic_failed");
                    "picture not updated".into()
                }
            },
        }
    }

    /// The TCP fallback: always with the setting, automatically when the server answers probes, offers TCP and the probe gets no answer.
    /// -> a note for the player when it could not be had (UDP is used); that it runs is only logged.
    fn start_tunnel(&mut self, game: &Value) -> Option<String> {
        if let Some(mut t) = self.tunnel.take() {
            t.stop();
        }
        let host = game["host"].as_str().unwrap_or("");
        let tcp = game["tcp"].as_u64().filter(|p| (1..=65535).contains(p));
        let udp = game["port"].as_u64().filter(|p| (1..=65535).contains(p));
        let offered = tcp.is_some() && !host.is_empty();
        let mut automatic = false;
        if !self.settings.tcp_fallback {
            if !(self.settings.tcp_auto && offered && game["probe"].as_u64() == Some(1) && udp.is_some()) {
                return None;
            }
            if tunnel::probe_udp(host, udp.unwrap() as u16, 3, std::time::Duration::from_millis(1200)) {
                tracing::info!(target: "play", note = %format!("UDP probe to {host}:{} answered: using UDP", udp.unwrap()), "note");
                return None;
            }
            automatic = true;
        }
        if !offered {
            return Some("the server has no TCP connection yet; using UDP".into());
        }
        let port = tunnel::free_udp_port();
        if port == 0 {
            return Some("no free local port for the TCP connection; using UDP".into());
        }
        match UdpOverTcp::start(host, tcp.unwrap() as u16, port) {
            Ok(t) => {
                self.tunnel = Some(t);
                self.game_env.insert("FH2MP_TUNNEL".into(), "1".into());
                self.game_env.insert("FH2MP_SERVER_PORT".into(), port.to_string());
                // working as it should: only logged (a TCP connection that was not possible is told, below and above)
                done_quietly(if automatic {
                    "your network blocks UDP: connecting over TCP"
                } else {
                    "connecting over TCP"
                });
                None
            }
            Err(e) => Some(format!("the TCP connection could not start ({e}); using UDP")),
        }
    }

    /// Play online. `azimuth_window`: Azimuth's own window first (its settings) instead of straight into the game. -> notes.
    pub fn play(&mut self, azimuth_window: bool) -> Result<Vec<String>, Blocked> {
        logs::new_run();
        tracing::info!(target: "play", offline = self.settings.offline_mode, azimuth_window, "play.start");
        let folder = self.folder();
        let _ = shim::take_online_setup_note(&folder);
        if self.settings.offline_mode {
            let mut notes = self.play_offline(azimuth_window)?;
            notes.insert(0, "offline mode: online features and progress sync are off".into());
            return Ok(notes);
        }
        // Play signs in fresh, which ends the session a game of this folder still holds (its Guide, invites and requests are refused 401
        // from then on; prod 2026-11-22, a second Play while the first game ran)
        if let Some(pid) = launch::game_processes(&folder).first() {
            tracing::warn!(target: "play", code = "game_running", pid, folder = %folder.display(), "play.blocked");
            return Err(blocked(
                "Forza Horizon 2 is already running. Close it before you start it again.",
                "game_running",
            ));
        }
        let mut notes = self
            .prepare_play(!azimuth_window)
            .inspect_err(|b| tracing::warn!(target: "play", code = b.code, error = %b.message, "play.blocked"))?;
        notes.extend(launch::start_warnings(&self.folder(), &TITLE));
        notes.extend(self.avatar_driver_kept());
        self.start(azimuth_window)?;
        tracing::info!(target: "play", "play.done");
        Ok(notes)
    }

    /// The player's kept avatar driver (avatar_driver::put) into this Azimuth folder before the game starts, when the folder does not
    /// have that build (made while the game ran, or another folder chosen since), with the DLL this Encore carries. -> its note.
    fn avatar_driver_kept(&self) -> Option<String> {
        let folder = self.folder();
        let carried = avatar_driver::carried_dll().and_then(|p| std::fs::read(p).ok());
        match avatar_driver::install_kept(&folder, &self.cache_dir, pins::EXTRA_OPTIONS.dll_sha256, carried.as_deref()) {
            Ok(Some(avatar_driver::Outcome::Selected(_))) => {
                done_quietly("your avatar is your driver now");
                None
            }
            // in the list, the choice left to the player: that is theirs to act on
            Ok(Some(avatar_driver::Outcome::Listed(_))) => Some("your avatar is in Extra Options' Player Character list".into()),
            Ok(_) => None,
            Err(e) => {
                tracing::warn!(target: "avatar", folder = %folder.display(), error = %e, kept = true, "avatar_driver.not_installed");
                Some(format!("your avatar could not be made your driver: {e}"))
            }
        }
    }

    fn start(&mut self, azimuth_window: bool) -> Result<(), Blocked> {
        self.steps.begin(steps::STARTING);
        let folder = self.folder();
        // the last game stopped loading Azimuth's pipeline cache (crashreport::PIPELINE_CACHE): set aside, Azimuth builds a new one
        if !launch::set_aside_pipeline_cache(&folder).is_empty() {
            done_quietly("Azimuth's damaged graphics pipeline cache was set aside; it builds a new one");
        }
        match launch::start(
            &self.settings,
            &folder,
            !azimuth_window,
            &self.game_env,
            (&self.config_dir, &self.cache_dir),
        ) {
            Ok(child) => {
                let env: BTreeMap<String, String> = std::env::vars().chain(self.game_env.clone()).collect();
                self.guard = Guard::start(child.id(), &folder, &env);
                self.process = Some(child);
                Ok(())
            }
            Err(e) => {
                shim::clear_session(&folder);
                Err(blocked(e.0, "launch"))
            }
        }
    }

    /// Solo play with the account's local save: the shim only sets the save id; its online hooks stay off (or it is turned off on the
    /// MODS tab when there is no account on this PC).
    pub fn play_offline(&mut self, azimuth_window: bool) -> Result<Vec<String>, Blocked> {
        let folder = self.folder();
        if !folder.is_dir() {
            return Err(blocked("Choose your Azimuth folder.", "no_azimuth"));
        }
        self.check_azimuth()?;
        shim::restore_tls_helper(&folder).map_err(|e| blocked(e.0, "tls_helper"))?;
        self.ensure_game();
        let _ = azimuth::aspect_to_display(&folder, &TITLE);
        if !azimuth_window && !azimuth::has_game_configured(&folder, &TITLE) {
            return Err(self.no_game_blocked());
        }
        let xuid = self.settings.xuid;
        let use_identity = xuid != 0 || shim::bin_dir(&folder).join(shim::IDENTITY_FILE).is_file();
        if use_identity && (!matches!(shim::installed(&folder), Installed::Ours(_)) || !shim::supports_offline(&folder)) {
            return Err(blocked(
                "Update the FH2MP shim to use your account save offline.",
                "offline_shim_outdated",
            ));
        }
        if xuid != 0 {
            saves::adopt_saves(&folder, TITLE_DIR, xuid, &[], &saves::copy_profile).map_err(|e| blocked(e.to_string(), "saves"))?;
        }
        self.aero_unlock_restore();
        if let Some(mut t) = self.tunnel.take() {
            t.stop();
        }
        self.token.clear();
        self.account = Value::Null;
        self.game_env = BTreeMap::from([("FH2MP_OFFLINE".to_string(), "1".to_string())]);
        if xuid != 0 {
            self.game_env.insert("FH2MP_XUID".into(), format!("{xuid:x}"));
            let _ = shim::write_identity(&folder, xuid);
        }
        self.gamedb_synced = false;
        shim::clear_session(&folder);
        let enabled = use_identity && shim::enable(&folder).unwrap_or(false);
        let disabled = !use_identity && shim::disable(&folder).unwrap_or(false);
        self.offline_run = Some((enabled, disabled));
        let notes = self.avatar_driver_kept().into_iter().collect();
        if let Err(b) = self.start(azimuth_window) {
            self.undo_offline_switches();
            return Err(b);
        }
        Ok(notes)
    }

    fn undo_offline_switches(&mut self) {
        let folder = self.folder();
        if let Some((enabled, disabled)) = self.offline_run.take() {
            if disabled {
                let _ = shim::enable(&folder);
            }
            if enabled {
                let _ = shim::disable(&folder);
            }
        }
    }

    /// Puts back the aero unlock the online game turned off, when no game runs.
    pub fn aero_unlock_restore(&mut self) -> bool {
        if self.fh2.eo_aero_restore.is_empty() || self.game_running() {
            return false;
        }
        match extra::aero_unlock_restore(&self.folder(), &self.fh2.eo_aero_restore.clone()) {
            Ok(done) => {
                if done {
                    tracing::info!(target: "game", value = %self.fh2.eo_aero_restore, "eo.aero_unlock_restored");
                }
                self.fh2.eo_aero_restore.clear();
                self.save();
                done
            }
            Err(e) => {
                tracing::warn!(target: "game", error = %e, then = "kept for the next try", "eo.aero_unlock_restore_failed");
                false
            }
        }
    }

    /// The game of the current Play runs: the process Play started, or once that one ended, any azimuth.exe of this folder (a game that
    /// restarted itself).
    pub fn game_running(&mut self) -> bool {
        let Some(p) = self.process.as_mut() else { return false };
        matches!(p.try_wait(), Ok(None)) || !launch::game_processes(&PathBuf::from(&self.settings.azimuth_dir)).is_empty()
    }

    /// Keeps the session file fresh while the game runs (the shim takes one older than 30 minutes for a leftover).
    pub fn touch_session(&self) {
        let p = shim::bin_dir(&self.folder()).join(shim::SESSION_FILE);
        if p.is_file() {
            let _ = std::fs::OpenOptions::new()
                .append(true)
                .open(&p)
                .and_then(|f| f.set_modified(std::time::SystemTime::now()));
        }
    }

    /// The game's process ended: the exit code (NTSTATUS in hex), what the memory watch saw, and when (Game Details' Last played). Written
    /// into the settings file as it is now: the dash may have saved other settings while the game ran. -> the memory watch's stop when it
    /// ended the game (core.py note_game_exit's `stopped`; its opt-in kill mode only).
    pub fn note_game_exit(&mut self, code: Option<i32>) -> Option<Value> {
        let code_hex = code.filter(|c| *c != 0).map(|c| format!("{:#x}", c as u32));
        tracing::info!(target: "game", code = ?code, code_hex = ?code_hex, offline = self.offline_run.is_some(), "game.exited");
        let now = chrono::Utc::now().timestamp() as f64;
        let (mut memory, mut stopped) = (None, None);
        if let Some(mut g) = self.guard.take() {
            stopped = g.stopped.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(s) = g.close() {
                tracing::info!(target: "game", summary = %serde_json::to_string(&s).unwrap_or_default(), "game.memory_peak");
                let mut v = serde_json::to_value(&s).unwrap_or(Value::Null);
                v["ended"] = json!(now);
                v["game"] = json!("fh2");
                memory = Some(v);
            }
        }
        self.fh2.last_played = now;
        let edited = Settings::edit(&self.config_dir, self.dev, |s| {
            let mut g = s.game("fh2");
            if !g.is_object() {
                g = json!({});
            }
            g["last_played"] = json!(now);
            s.set_game("fh2", g);
            if let Some(v) = memory {
                s.last_game_memory = v;
            }
        });
        match edited {
            Ok(fresh) => {
                let api_base = std::mem::take(&mut self.settings.api_base);
                self.settings = fresh;
                self.settings.api_base = api_base;
                self.settings.set_game("fh2", serde_json::to_value(&self.fh2).expect("json"));
            }
            Err(e) => tracing::warn!(target: "settings", error = %e, "settings.not_saved"),
        }
        stopped
    }

    /// When Encore starts and when it closes (core.py clear_leftover_session): an online game that ended while Encore was closed gets its
    /// aero unlock back, and the session file an earlier Play left goes, unless a game of this Azimuth folder runs (one the FH2MP
    /// launcher started, say). A leftover lets the game go online without Play, on the old shim and car database, for as long as its token
    /// lives. -> whether one was removed.
    pub fn clear_leftover_session(&mut self) -> bool {
        let folder = self.folder();
        if self.settings.azimuth_dir.is_empty() || !folder.is_dir() || self.game_running() || !launch::game_processes(&folder).is_empty() {
            return false;
        }
        self.aero_unlock_restore();
        let bin = shim::bin_dir(&folder);
        if !bin.join(shim::SESSION_FILE).is_file() && !bin.join(shim::CHAT_FILE).is_file() {
            return false;
        }
        shim::clear_session(&folder);
        tracing::info!(target: "play", game = "fh2", "play.leftover_session_cleared");
        true
    }

    /// While the game runs (core.py online_setup_note): the shim's note that this online run never started its online setup ("Unable to
    /// connect to the Live configuration servers"), read once. -> its text, "" when there is none. Diagnosis only: nothing restarts the
    /// game (the user's decision of 2026-11-01).
    pub fn online_setup_note(&mut self) -> String {
        let folder = self.folder();
        if self.offline_run.is_some() || !shim::online_setup_note_present(&folder) || !self.game_running() {
            return String::new();
        }
        let text = shim::take_online_setup_note(&folder);
        if !text.is_empty() {
            tracing::warn!(target: "game", note = %text, "game.online_setup_missing");
        }
        text
    }

    /// The exit code of the process Play started, once it has ended (a game that restarted itself: its first process's).
    pub fn exit_code(&mut self) -> Option<i32> {
        self.process.as_mut().and_then(|p| p.try_wait().ok().flatten()).and_then(|s| s.code())
    }

    /// Linux: the Proton prefix the game starts in gets Microsoft's shader compiler (encore-core linux.rs); macOS: Encore's CrossOver
    /// bottle is made and gets it (encore-core crossover.rs). -> what was done.
    fn ensure_proton(&self) -> Result<Option<String>, Blocked> {
        if cfg!(windows) {
            return Ok(None);
        }
        self.step(steps::PROTON)?;
        let (mut progress, cancel) = (self.steps.progress(), self.steps.cancel_check());
        if cfg!(target_os = "macos") {
            return encore_core::crossover::ensure_bottle(&self.settings, &self.config_dir, &self.cache_dir, &mut progress, &cancel)
                .map_err(|e| self.cancelled_or(blocked(e.0, "crossover")));
        }
        encore_core::linux::ensure_prefix(&self.settings, &self.config_dir, &self.cache_dir, &mut progress, &cancel)
            .map_err(|e| self.cancelled_or(blocked(e.0, "proton")))
    }

    /// A Play step begins, unless the player cancelled Play.
    fn step(&self, id: &'static str) -> Result<(), Blocked> {
        if self.steps.cancelled() {
            return Err(blocked("Play was cancelled.", "cancelled"));
        }
        self.steps.begin(id);
        Ok(())
    }

    /// A download that stopped because the player cancelled Play is the cancel, not a failure.
    fn cancelled_or(&self, b: Blocked) -> Blocked {
        if self.steps.cancelled() {
            blocked("Play was cancelled.", "cancelled")
        } else {
            b
        }
    }

    /// After the game: the session file goes, the aero unlock comes back, offline switches are undone, the session ends (and is forgotten
    /// as the launcher's shared one, so the friends sign in again).
    pub fn after_game(&mut self) {
        let folder = self.folder();
        shim::clear_session(&folder);
        self.aero_unlock_restore();
        if let Some(mut t) = self.tunnel.take() {
            t.stop();
        }
        if self.offline_run.is_some() {
            self.undo_offline_switches();
            return;
        }
        if !self.token.is_empty() {
            if let Ok(a) = self.api() {
                session::global().end(&a, &self.token);
            }
            self.token.clear();
        }
    }

    /// Between Plays (core.py refresh_hotfix, hotfix_notice): the signed hotfix document's notice when one of its rules applies to this
    /// setup, else "". Nothing is turned off until Play. Wants `refresh_server` first (the document is per server environment).
    pub fn hotfix_notice(&mut self) -> String {
        if self.settings.azimuth_dir.is_empty() {
            return String::new();
        }
        let folder = self.folder();
        let shim_ver = match shim::installed(&folder) {
            Installed::Ours(v) => v,
            _ => String::new(),
        };
        let signed = self.api().ok().and_then(|a| {
            a.hotfix()
                .map_err(|e| tracing::info!(target: "hotfix", error = %e, "hotfix.fetch_failed"))
                .ok()
        });
        let doc = hotfix::Store::new(&self.cache_dir).update(signed.as_ref());
        self.hotfix = hotfix::evaluate(
            doc.as_ref(),
            &encore_core::version(),
            &shim_ver,
            &mod_hashes(&folder),
            hotfix::this_os(),
            chrono::Utc::now().timestamp(),
            self.server["env"].as_str(),
        );
        self.hotfix.notice().to_string()
    }

    /// The report for `crash` exactly as it will be sent (crashreport.py build): the common fields, Extra Options' version, FH2's logs.
    pub fn crash_report(&self, crash: &mut crashreport::Crash) -> crashreport::Report {
        let folder = self.folder();
        let (eo, eo_ver, _) = extra::installed(&folder);
        let launcher = format!("{}{}", encore_core::version(), if self.dev { " (dev)" } else { "" });
        let player = self.account["gamertag"]
            .as_str()
            .filter(|g| !g.is_empty())
            .unwrap_or(&self.settings.gamertag)
            .to_string();
        let eo_text = match (eo, eo_ver.is_empty()) {
            (false, _) => "not installed".to_string(),
            (true, true) => "unknown".to_string(),
            (true, false) => eo_ver,
        };
        crashreport::build(
            crash,
            &self.cache_dir.join("launcher.log"),
            &self.settings.last_game_memory,
            &launcher,
            &player,
            crashreport::GameParts {
                fields: vec![("FH2 Extra Options version".into(), "extraOptions".into(), eo_text)],
                logs: vec![
                    ("fh2mp.log".into(), shim::bin_dir(&folder).join("fh2mp.log")),
                    ("platform.log".into(), folder.join(shim::MODS_DIR).join("platform.log")),
                ],
                log_dirs: &CRASH_LOG_DIRS,
                causes: &CRASH_CAUSES,
            },
        )
    }

    /// The player's setup as (component, installed, needed, ok: Some(true/false) or None for nothing to judge): what a support request
    /// starts with.
    pub fn status_lines(&self) -> Vec<(String, String, String, Option<bool>)> {
        let folder = self.folder();
        let l = |a: &str, b: String, c: String, d: Option<bool>| (a.to_string(), b, c, d);
        let mut out = vec![l(
            "Encore Launcher",
            encore_core::version(),
            self.server["minLauncher"].as_str().unwrap_or("-").to_string(),
            Some(!self.launcher_outdated()),
        )];
        if self.settings.azimuth_dir.is_empty() || !folder.is_dir() {
            out.push(l("Azimuth folder", "not chosen".into(), "choose it in Settings".into(), Some(false)));
            return out;
        }
        let info = azimuth::inspect(&folder);
        out.push(l(
            "Azimuth",
            if info.found { info.version.clone() } else { "not found".into() },
            azimuth::VERSION.into(),
            Some(info.found && info.playable()),
        ));
        let (shim_have, shim_ok) = match shim::installed(&folder) {
            Installed::Ours(v) => (v.clone(), self.shim_current(&v)),
            Installed::Old(v) if !v.is_empty() => (format!("{v}, needs installing again"), false),
            Installed::Old(_) => ("needs installing again".into(), false),
            Installed::Foreign => ("not FH2MP's".into(), false),
            Installed::None => ("not installed".into(), false),
        };
        let want = self
            .wanted_shim()
            .and_then(|e| e["version"].as_str().map(str::to_string))
            .unwrap_or_else(|| "-".into());
        out.push(l("FH2MP shim", shim_have, want, Some(shim_ok)));
        let pv = shim::platform_installed(&folder);
        out.push(l(
            "FH2 Mod Platform",
            pv.clone().unwrap_or_else(|| "not installed".into()),
            pins::PLATFORM.version.into(),
            Some(shim::platform_ok(&folder)),
        ));
        let (eo_have, eo_ver, _) = extra::installed(&folder);
        out.push(l(
            "FH2 Extra Options",
            if eo_have { eo_ver } else { "not installed".into() },
            pins::EXTRA_OPTIONS.version.into(),
            Some(extra::complete(&folder)),
        ));
        let (h, hv) = addons::honk_installed(&folder);
        out.push(l(
            "HonkHonk",
            if h { hv } else { "not installed".into() },
            pins::HONK_HONK.version.into(),
            Some(addons::honk_complete(&folder)),
        ));
        let (a, av) = addons::anna_installed(&folder);
        out.push(l(
            "FH2 ANNA",
            if a { av } else { "not installed".into() },
            pins::ANNA.version.into(),
            Some(addons::anna_complete(&folder)),
        ));
        let (ac, acv) = addons::achievements_installed(&folder);
        out.push(l(
            "Achievements",
            if ac { acv } else { "not installed".into() },
            pins::ACHIEVEMENTS.version.into(),
            ac.then_some(true),
        ));
        let session = shim::bin_dir(&folder).join(shim::SESSION_FILE).exists();
        out.push(l(
            "Session for the game",
            if session {
                "present (written by Play)".into()
            } else {
                "none yet: Play makes it".into()
            },
            "Play writes it".into(),
            None,
        ));
        out.push(l("Car database", "the server's, put in place at Play".into(), "-".into(), None));
        out.push(l(
            "Connection",
            if self.settings.tcp_fallback {
                "TCP always"
            } else if self.settings.tcp_auto {
                "UDP, TCP when the probe fails"
            } else {
                "UDP only"
            }
            .into(),
            "-".into(),
            None,
        ));
        out.push(l(
            "Mode",
            if self.settings.offline_mode { "offline" } else { "online" }.into(),
            "-".into(),
            None,
        ));
        if let Some(h) = hotfix_line(&self.hotfix, &self.hotfix_disabled) {
            out.push(l("Hotfix", h, "-".into(), None));
        }
        out
    }
}

/// The setup's Hotfix line (core.py status_lines): the serial and the rules that apply, with the switches they set and the mods they
/// turned off; None while no rule applies.
fn hotfix_line(h: &Outcome, disabled: &[String]) -> Option<String> {
    if h.rules.is_empty() {
        return None;
    }
    let mut what = Vec::new();
    if !h.switches.is_empty() {
        what.push(format!("switches {}", h.switches.join(", ")));
    }
    if !disabled.is_empty() {
        what.push(format!("turned off {}", disabled.join(", ")));
    }
    let what = what.join(", ");
    let tail = if what.is_empty() { String::new() } else { format!(" ({what})") };
    Some(format!("serial {}: {}{tail}", h.serial, h.rules.join(", ")))
}

/// {sha256: path relative to the Azimuth folder} of the DLLs in fh2-mods and the loaders next to azimuth.exe (the hotfix document names
/// mods by these).
pub fn mod_hashes(folder: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut add = |p: PathBuf| {
        if let Ok(h) = encore_core::download::sha256_file(&p) {
            out.insert(h, p.strip_prefix(folder).unwrap_or(&p).to_string_lossy().replace('\\', "/"));
        }
    };
    if let Ok(rd) = std::fs::read_dir(folder.join(shim::MODS_DIR)) {
        for e in rd.flatten() {
            if e.path().is_file() && e.file_name().to_string_lossy().to_lowercase().ends_with(".dll") {
                add(e.path());
            }
        }
    }
    for n in ["winmm.dll", "dwrite.dll", "d3dcompiler_47.dll"] {
        for p in shim::ci_paths(folder, n) {
            add(p);
        }
    }
    out
}

/// The FH2 Mod Platform's own crash reports (fh2-mods/crashes/crash-*.txt), relative to the Azimuth folder.
pub const MOD_CRASHES: &str = "fh2-mods/crashes";

/// The game the FH2 Mod Platform saw Azimuth start in its last session ("Forza Horizon 3" from `game: Azimuth started Forza Horizon 3
/// (title 4ce1dfab), not ...`), or "". Only the crashed session's platform log counts (platform_log_of_crash).
pub fn platform_started(folder: &Path, near: f64) -> String {
    let log = folder.join(shim::MODS_DIR).join("platform.log");
    let t = std::fs::metadata(&log)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64());
    if !platform_log_of_crash(t, near) {
        return String::new();
    }
    started_in(&crashreport::read_tail(&log, crashreport::MAX_FILE))
}

/// Whether a platform log last written at `written` is the one of the session that crashed at `crash` (epoch seconds): that session
/// wrote it last at about the crash, and up to 6 h before (a long session); one written later than a moment after the crash is a later
/// session's (Azimuth started again, maybe for the other game), which says nothing about this crash.
pub fn platform_log_of_crash(written: f64, crash: f64) -> bool {
    const BEFORE: f64 = 6.0 * 3600.0;
    const AFTER: f64 = 120.0;
    written > 0.0 && written >= crash - BEFORE && written <= crash + AFTER
}

/// The game named by the last `game: Azimuth started <game> (` line of a platform log, or "".
pub fn started_in(text: &str) -> String {
    text.lines()
        .rev()
        .find_map(|l| {
            let rest = &l[l.find("game: Azimuth started ")? + "game: Azimuth started ".len()..];
            Some(rest[..rest.find(" (")?].trim().to_string())
        })
        .unwrap_or_default()
}

/// FH2's log folders a crash report takes logs from (crashreport.py diagnostic_logs: fh2-mods/*.log, fh2-mods/*/*.log, fh2extra/*.log).
const CRASH_LOG_DIRS: [&str; 3] = ["fh2-mods", "fh2-mods/*", "fh2extra"];

/// The FH2 known causes a crash report names, in the order the FH2MP launcher checked them (Azimuth-level ones included).
pub const CRASH_CAUSES: [encore_core::crashreport::Cause; 11] = [
    encore_core::crashreport::RTSS,
    encore_core::crashreport::MIXED_AZIMUTH,
    (
        "crash",
        &[r"fh2wheels\.dll"],
        "The wheel mod that installs fh2wheels.dll crashed the game. Remove that mod or update it, then play again.",
    ),
    (
        "stack",
        &[r"^game\+0x12E0[A-F][0-9A-F]{2}$", r"^game\+0x2D0[1-6][0-9A-F]{2}$"],
        "A car in your garage has no engine data, so the game crashes while it loads your save. This happens when a car pack is removed after you bought one of its cars. Put that car pack back, then play again.",
    ),
    encore_core::crashreport::BINDING_TIER,
    encore_core::crashreport::DEVICE_REMOVED,
    encore_core::crashreport::SWAP_CHAIN_DENIED,
    encore_core::crashreport::DISK_FULL,
    encore_core::crashreport::FILE_READS,
    encore_core::crashreport::PIPELINE_CACHE,
    encore_core::crashreport::NO_AUDIO_OUTPUT,
];

/// Something Play did by itself that the player needs no word of (an install, a repair, a setting put right): only the log has it, in the
/// words it had as a notification (the dash showed five of them at every start until 2026-12-01). What the player must know or act on
/// goes in Play's notes instead.
fn done_quietly(note: &str) {
    if !note.trim().is_empty() {
        tracing::info!(target: "play", note = %note, "note");
    }
}

/// Logs what installing a pinned add-on did (`mods.installed`, nothing when it was already in place) or why it failed.
fn logged(pin: &pins::Upstream, r: Result<Vec<String>, String>) -> Result<Vec<String>, String> {
    match &r {
        Ok(did) if !did.is_empty() => tracing::info!(target: "play", name = pin.name, version = pin.version, did = %did.join("; "), "mods.installed"),
        Ok(_) => {}
        Err(e) => tracing::warn!(target: "play", name = pin.name, version = pin.version, error = %e, "mods.install_failed"),
    }
    r
}

#[cfg(test)]
mod tests {
    /// a Forza Horizon 3 crash, then Forza Horizon 2 started within hours: the platform log is the later session's and must
    /// not name the crash's game. The crashed session's own log (written up to the crash, or a moment after) still does.
    #[test]
    fn only_the_crashed_sessions_platform_log_names_its_game() {
        use super::platform_log_of_crash as of;
        let crash = 1_700_000_000.0;
        assert!(of(crash, crash) && of(crash - 5.0 * 3600.0, crash) && of(crash + 60.0, crash));
        assert!(!of(crash + 3600.0, crash), "a later session's");
        assert!(!of(crash - 7.0 * 3600.0, crash), "an older session's");
        assert!(!of(0.0, crash), "no log");

        let dir = std::env::temp_dir().join(format!("encore-platform-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(super::shim::MODS_DIR)).unwrap();
        let log = dir.join(super::shim::MODS_DIR).join("platform.log");
        let line = "05:03:36.719 game: Azimuth started Forza Horizon 2 (the 24 Nov 2015 exe the mods are made for)\n";
        std::fs::write(&log, line).unwrap();
        let written = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(&log).unwrap().set_modified(written).unwrap();
        assert_eq!(super::platform_started(&dir, crash), "Forza Horizon 2");
        let earlier = super::platform_started(&dir, crash - 3600.0);
        assert_eq!(earlier, "", "the crash came an hour before this log's session");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// core.py status_lines' Hotfix line, word for word: the serial, the rules, then the switches and what was turned off in brackets.
    #[test]
    fn the_hotfix_line_says_the_serial_rules_switches_and_what_it_turned_off() {
        let none = super::Outcome::default();
        assert_eq!(super::hotfix_line(&none, &[]), None, "no rule applies: no line");
        let h = super::Outcome {
            serial: 7,
            rules: vec!["r1".into(), "r2".into()],
            switches: vec!["NO_NITRO".into()],
            ..Default::default()
        };
        assert_eq!(super::hotfix_line(&h, &[]).unwrap(), "serial 7: r1, r2 (switches NO_NITRO)");
        assert_eq!(
            super::hotfix_line(&h, &["fh2-mods/x.dll".into()]).unwrap(),
            "serial 7: r1, r2 (switches NO_NITRO, turned off fh2-mods/x.dll)"
        );
        let bare = super::Outcome {
            serial: 3,
            rules: vec!["r".into()],
            ..Default::default()
        };
        assert_eq!(super::hotfix_line(&bare, &[]).unwrap(), "serial 3: r");
    }

    use super::*;

    #[test]
    fn the_game_servers_port_and_traffic_switch() {
        assert_eq!(
            game_port_env(&json!({"port": 5100, "traffic": 1}))
                .get("FH2MP_SERVER_PORT")
                .map(String::as_str),
            Some("5100")
        );
        assert_eq!(
            game_port_env(&json!({"port": 5100, "traffic": 1}))
                .get("FH2MP_NET_TRAFFIC")
                .map(String::as_str),
            Some("1")
        );
        assert!(game_port_env(&json!({"port": 51000, "traffic": true})).is_empty());
    }

    #[test]
    fn fh2_settings_from_the_imported_fh2mp_settings() {
        // the old launcher's keep_car_packs is gone: car packs are always kept (car_database), so the key is read past
        let s: Fh2Settings = serde_json::from_value(json!({"keep_car_packs": true, "nitro_system": true, "unknown": 1})).unwrap();
        assert!(s.nitro_system && s.extra_options && s.achievements && !s.underglow);
        assert!(serde_json::to_value(&s).unwrap().get("keep_car_packs").is_none());
    }

    #[test]
    fn minimums_from_the_server_and_the_manifest() {
        let mut f = Fh2::new(Settings::default(), false, PathBuf::from("."), PathBuf::from("."));
        f.server = json!({"minLauncher": "1.4.1", "minShim": "1.4.0"});
        assert!(!f.launcher_outdated(), "2.0.0 passes 1.4.1");
        f.manifest = Some(json!({"tag": "v1.4.1", "minLauncher": "9.0.0", "shim": {"version": "1.4.1"}}));
        assert!(f.launcher_outdated() || encore_core::version().ends_with("-debug"));
        assert!(f.shim_current("1.4.1") && !f.shim_current("1.4.0"));
        f.manifest = None;
        assert!(
            f.shim_current("1.4.0") && !f.shim_current("1.3.9"),
            "without a manifest only the server's minimum counts"
        );
        assert!(f.check_azimuth().is_err());
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-fh2-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Game Details' Last played comes from here: the end of the game is written down, into the settings file as it is by then (the dash
    /// saved the theme while the game ran; the Play's own copy of the settings is from before).
    #[test]
    fn a_game_that_ended_is_last_played_and_settings_saved_meanwhile_stay() {
        let d = tmp("exit");
        let mut f = Fh2::new(Settings::default(), false, d.clone(), d.clone());
        f.save();
        Settings::edit(&d, false, |s| s.theme = "red".into()).unwrap();
        let before = chrono::Utc::now().timestamp() as f64;
        f.note_game_exit(Some(0));
        let s = Settings::load(&d, None, false);
        assert!(s.last_played("fh2") >= before, "last played {}", s.last_played("fh2"));
        assert_eq!(s.theme, "red");
        assert_eq!(f.settings.last_played("fh2"), s.last_played("fh2"));
        // a later save of the Play's settings keeps it
        f.save();
        assert_eq!(Settings::load(&d, None, false).last_played("fh2"), s.last_played("fh2"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The shim takes a session file older than 30 minutes for a leftover (core.py touch_session).
    #[test]
    fn touching_the_session_makes_it_fresh() {
        let d = tmp("touch");
        let s = Settings {
            azimuth_dir: d.display().to_string(),
            ..Settings::default()
        };
        let f = Fh2::new(s, false, d.clone(), d.clone());
        let p = shim::bin_dir(&d).join(shim::SESSION_FILE);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "xuid=1\n").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 60);
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().set_modified(old).unwrap();
        f.touch_session();
        let age = std::fs::metadata(&p).unwrap().modified().unwrap().elapsed().unwrap_or_default();
        assert!(age < std::time::Duration::from_secs(60), "{age:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// B on the progress scene: Play stops before its first step and downloads nothing (no Azimuth folder is even chosen).
    #[test]
    fn a_cancelled_play_stops_before_its_first_step() {
        let d = tmp("cancel");
        let mut f = Fh2::new(Settings::default(), false, d.clone(), d.clone());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let s2 = seen.clone();
        f.steps = Steps::new(move |id| s2.lock().unwrap().push(id), |_, _| {}, cancel);
        let e = f.prepare_play(true).unwrap_err();
        assert_eq!(e.code, "cancelled");
        assert!(seen.lock().unwrap().is_empty());
        assert!(f.settings.azimuth_dir.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A one-thread HTTP server on 127.0.0.1 for the calls of Play's car database step: GET /v1/gamedb (the description), GET
    /// /v1/gamedb/blob (the xz bytes), PUT /v1/me/standins. -> (its base URL, the "METHOD path" lines it answered).
    fn gamedb_server(blob: Vec<u8>, describe: Value) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut s) = conn else { return };
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let head_end = loop {
                    let Ok(n) = s.read(&mut buf) else { break None };
                    if n == 0 {
                        break None;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        break Some(i + 4);
                    }
                };
                let Some(head_end) = head_end else { continue };
                let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
                let length = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
                while raw.len() < head_end + length {
                    let Ok(n) = s.read(&mut buf) else { break };
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                let mut words = head.split_whitespace();
                let line = format!("{} {}", words.next().unwrap_or(""), words.next().unwrap_or(""));
                let (status, kind, body): (&str, &str, Vec<u8>) = match line.as_str() {
                    "GET /v1/gamedb" => ("200 OK", "application/json", describe.to_string().into_bytes()),
                    "GET /v1/gamedb/blob" => ("200 OK", "application/octet-stream", blob.clone()),
                    "PUT /v1/me/standins" => ("200 OK", "application/json", b"{}".to_vec()),
                    _ => ("404 Not Found", "application/json", b"{\"error\":\"not_found\"}".to_vec()),
                };
                log.lock().unwrap().push(line);
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .as_bytes(),
                );
                let _ = s.write_all(&body);
            }
        });
        (base, seen)
    }

    /// FH2MP Discord, 2026-11-20 (ZS Extra Tyres Common, ZS FH3/FM5/FM6 Extra Upgrades): a player with an Extra Options package that
    /// changes the database plays on the server's database, put in place by the shim (the session names it), and Extra Options merges the
    /// package onto it; the package's own cars still go to the server as stand-in candidates. Encore 2.1.4 kept the player's own database
    /// instead (no gamedb= in the session), on which those packages were skipped.
    #[test]
    fn a_player_with_extra_options_database_packs_plays_on_the_servers_database() {
        let d = tmp("eo-packs");
        let az = d.join("az");
        let pack = az.join(crate::extra::EXTRA_MODS_DIR).join("ZS Port Pack");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(
            pack.join("mod.json"),
            br#"{"format_version":1,"id":"zs-port-pack","database":"database.json","dependencies":[]}"#,
        )
        .unwrap();
        std::fs::write(
            pack.join("database.json"),
            br#"{"format_version":2,"tables":{"Data_Car":{"key":["Id"],"insert":[{"Id":2728,"ClassID":3,"PerformanceIndex":0.6}]},
                "Data_Car_Buckets":{"key":["CarId"],"insert":[{"CarId":2728,"CarBucket":4}]}}}"#,
        )
        .unwrap();
        std::fs::write(az.join(crate::extra::EXTRA_INI), b"[Files]\r\nEnableMediaOverrides=1\r\n").unwrap();
        assert!(gamedb::has_database_packs(&az));

        // the server's database: two stock cars, one of the pack car's category
        let db_path = d.join("server.slt");
        let con = rusqlite::Connection::open(&db_path).unwrap();
        con.execute_batch(
            "CREATE TABLE Data_Car (Id INTEGER PRIMARY KEY, ClassID INT, PerformanceIndex REAL);
             INSERT INTO Data_Car VALUES (100, 3, 0.58), (101, 5, 0.9);
             CREATE TABLE Data_Car_Buckets (CarId INT, CarBucket INT);
             INSERT INTO Data_Car_Buckets VALUES (100, 4), (101, 4);",
        )
        .unwrap();
        drop(con);
        let raw = std::fs::read(&db_path).unwrap();
        let mut xz = Vec::new();
        lzma_rs::xz_compress(&mut std::io::BufReader::new(&raw[..]), &mut xz).unwrap();
        let describe = json!({"sha256": encore_core::download::sha256_bytes(&raw), "size": raw.len(), "path": "/v1/gamedb/blob"});
        let (base, seen) = gamedb_server(xz, describe);

        let settings = Settings {
            azimuth_dir: az.display().to_string(),
            api_base: base,
            ..Settings::default()
        };
        let mut f = Fh2::new(settings, false, d.clone(), d.clone());
        f.token = "t".into();
        f.car_database().unwrap();

        assert!(
            f.gamedb_synced,
            "the session names the server's database, so the shim puts it in mediaoverride"
        );
        assert_eq!(std::fs::read(az.join(gamedb::DATA_DIR).join(gamedb::LOCAL)).unwrap(), raw);
        assert!(
            seen.lock().unwrap().iter().any(|l| l == "PUT /v1/me/standins"),
            "{:?}",
            seen.lock().unwrap()
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}

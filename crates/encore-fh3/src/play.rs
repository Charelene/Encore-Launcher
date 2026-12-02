//! Playing Forza Horizon 3 online: every step from the server's status to the running game, in the shape of encore-fh2's Play.
//!
//! 1. the FH3MP server's /fh3mp/v1/status (is it up, which shim it wants, whether the launcher relays the game's UDP)
//! 2. the signed release manifest of Charelene/FH3MP (dev channel: the highest tag)
//! 3. Azimuth 1.0.4 (its exe as released, or patched by the FH3 expansions installer), in the same folder as the player's other Forza
//!    games: the shim is bcrypt.dll and only wakes for FH3, so FH2's mod platform (DWrite.dll) and Extra Options (winmm.dll) stay
//! 4. the FH3MP pack (shim and cloud helper) from the release when missing or not the release's; a shim from before v24 (DWrite.dll)
//!    is moved aside
//! 5. the game folder (Opus 1.0.125.0) and [launcher] game=4ce1dfab written into azimuth.ini, so --skip-launcher starts FH3 directly
//! 6. the account signed in at the FH2MP server (the same account and key as Forza Horizon 2)
//! 7. the shim's ini (shimini.rs) and the session for the cloud helper (pack.rs). Saves: the cloud copy is the only truth; an
//!    account's first online start begins from a fresh save, and nothing played offline is ever taken online (fh3mp-cloud)
//! 8. the relay of the game's UDP when the server asks for it (encore_core::relay), then azimuth.exe

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Child;

use encore_core::api::{Api, ApiError, friendly, sign_in_code};
use encore_core::azimuth::{self, Ini, title_folder};
use encore_core::crashreport;
use encore_core::identity::Identity;
use encore_core::manifest::{entry, refuse_replay};
use encore_core::memguard::Guard;
use encore_core::relay::UdpRelay;
use encore_core::session::{self, Ask};
use encore_core::settings::Settings;
use encore_core::steps::{self, Steps};
use encore_core::{launch, logs};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::pack::{self, Installed};
use crate::{NAME, PACKAGE, PACKAGE_VERSION, SERVER_DEV, SERVER_STABLE, TITLE, releases, shimini};

/// FH3's own settings (`games.fh3` in settings.json).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fh3Settings {
    /// The Azimuth folder FH3 plays from ("" = the one in the global settings, shared with the other games).
    pub azimuth_dir: String,
    /// Another FH3MP server than the channel's ("" = the channel's own).
    pub server: String,
    /// {launcher, version, tag}: the pack last installed from a signed manifest.
    pub pack_signed: Value,
    /// When a game Play started last ended (epoch seconds), for Game Details.
    pub last_played: f64,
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

/// Something Play did by itself that the player needs no word of (an install, a repair): only the log has it, in the words it had as a
/// notification (the dash showed them at every start until 2026-12-01). What the player must know or act on goes in Play's notes instead.
fn done_quietly(note: &str) {
    if !note.trim().is_empty() {
        tracing::info!(target: "play", game = "fh3", note = %note, "note");
    }
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// The known causes a Forza Horizon 3 crash report names: the ones of every game under Azimuth (FH3 has no causes of its own yet), in
/// Forza Horizon 2's order (encore-fh2 CRASH_CAUSES).
pub const CRASH_CAUSES: [crashreport::Cause; 6] = [
    crashreport::RTSS,
    crashreport::MIXED_AZIMUTH,
    crashreport::BINDING_TIER,
    crashreport::DEVICE_REMOVED,
    crashreport::SWAP_CHAIN_DENIED,
    crashreport::DISK_FULL,
];

/// The section the FH3 expansions installer adds to azimuth.exe (FH3MP tools/azimuth-dlc).
const EXPANSIONS_SECTION: &[u8] = b".fh3dlc\0";

/// The launcher's state for FH3.
pub struct Fh3 {
    pub settings: Settings,
    pub fh3: Fh3Settings,
    pub dev: bool,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub status: Value,
    pub manifest: Option<Value>,
    pub identity: Option<Identity>,
    pub token: String,
    pub account: Value,
    pub game_env: BTreeMap<String, String>,
    pub process: Option<Child>,
    pub relay: Option<UdpRelay>,
    /// The memory watch on the game Play started (encore_core::memguard: it only measures unless asked).
    pub guard: Option<Guard>,
    /// Who hears what Play is doing, and whether the player cancelled it.
    pub steps: Steps,
}

impl Fh3 {
    pub fn new(settings: Settings, dev: bool, config_dir: PathBuf, cache_dir: PathBuf) -> Fh3 {
        let fh3 = serde_json::from_value(settings.game("fh3")).unwrap_or_default();
        Fh3 {
            settings,
            fh3,
            dev,
            config_dir,
            cache_dir,
            status: json!({}),
            manifest: None,
            identity: None,
            token: String::new(),
            account: Value::Null,
            game_env: BTreeMap::new(),
            process: None,
            relay: None,
            guard: None,
            steps: Steps::default(),
        }
    }

    /// FH3's Azimuth folder: its own setting, else the folder the other games share.
    pub fn folder(&self) -> PathBuf {
        PathBuf::from(if self.fh3.azimuth_dir.is_empty() {
            &self.settings.azimuth_dir
        } else {
            &self.fh3.azimuth_dir
        })
    }

    pub fn save(&mut self) {
        self.settings.set_game("fh3", serde_json::to_value(&self.fh3).expect("json"));
        if let Err(e) = self.settings.save(&self.config_dir) {
            tracing::warn!(target: "settings", error = %e, "settings.not_saved");
        }
    }

    /// The FH3MP server: `ENCORE_FH3_API`, else the setting, else the channel's.
    pub fn server_base(&self) -> String {
        std::env::var("ENCORE_FH3_API")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| (!self.fh3.server.is_empty()).then(|| self.fh3.server.clone()))
            .unwrap_or_else(|| if self.settings.channel == "dev" { SERVER_DEV } else { SERVER_STABLE }.to_string())
            .trim_end_matches('/')
            .to_string()
    }

    fn server(&self) -> Result<Api, Blocked> {
        Api::new(&self.server_base(), self.settings.allow_insecure).map_err(|e| blocked(e, "server"))
    }

    /// The account server (FH2MP's: the accounts are shared), which also takes the crash reports.
    pub fn accounts(&self) -> Result<Api, Blocked> {
        Api::from_settings(&self.settings.api_base, &self.settings.channel, self.settings.allow_insecure)
            .map(|a| a.with_run(logs::run()))
            .map_err(|e| blocked(e, "server"))
    }

    /// The FH3MP server's status. On the dev channel a server from before the status route counts as one without a relay or minimum.
    pub fn refresh_status(&mut self) -> Result<(), Blocked> {
        let api = self.server()?;
        match api.get_json("/fh3mp/v1/status") {
            Ok(v) if v["service"] == "fh3mp" => self.status = v,
            Ok(_) => return Err(blocked(format!("{} is not an FH3MP server.", self.server_base()), "unreachable")),
            // a dev server from before the status route: 404, or 401 where the account gate comes first
            Err(ApiError::Refused { status: 401 | 404, .. }) if self.settings.channel == "dev" => {
                tracing::warn!(target: "api", server = %self.server_base(), "fh3.status_missing");
                self.status = json!({"service": "fh3mp"});
            }
            Err(e) => {
                return Err(blocked(
                    format!("The Forza Horizon 3 server can't be reached: {}", friendly(&e)),
                    "unreachable",
                ));
            }
        }
        Ok(())
    }

    /// The newest signed FH3MP release manifest of the channel (dev: the highest tag), remembered; a replay is refused.
    pub fn check_updates(&mut self) -> Result<&Value, String> {
        let r = releases();
        let tag = if self.settings.channel == "dev" {
            Some(r.highest_tag().map_err(|e| e.0)?)
        } else {
            None
        };
        let m = r.fetch_manifest(tag.as_deref()).map_err(|e| e.0)?;
        let key = format!("fh3:{}", self.settings.channel);
        let seen = refuse_replay(self.settings.seen_release.get(&key).map(String::as_str), &key, &m).map_err(|e| e.0)?;
        if self.settings.seen_release.get(&key) != Some(&seen) {
            self.settings.seen_release.insert(key, seen);
            self.save();
        }
        self.manifest = Some(m);
        Ok(self.manifest.as_ref().unwrap())
    }

    /// The installed shim is the one to play with: the signed release's (with its cloud helper) when one is known, and at least the
    /// server's minimum. The dev launcher with the shim pinned (`pin_shim`, the setting FH2 reads too) keeps any shim of ours, a local
    /// build as well: the pin passes over the release's shim and helper, never the server's minimum or a missing helper.
    pub fn pack_current(&self, ver: &str) -> bool {
        let wanted = self.manifest.as_ref().and_then(pack::wanted);
        let pinned = self.dev && self.settings.pin_shim;
        let release_ok =
            pinned || wanted.is_none_or(|w| w["shimVersion"].as_str() == Some(ver) && pack::cloud_ok(&self.folder(), w["cloudSha256"].as_str()));
        release_ok && pack::cloud_ok(&self.folder(), None) && pack::shim_at_least(ver, self.status["minShim"].as_str().unwrap_or(""))
    }

    /// An Azimuth folder to play from: with none chosen, Encore's own (the setting the other games share, so they find it too); with
    /// no azimuth.exe in it, the pinned Azimuth installed there. -> things done.
    pub fn ensure_azimuth(&mut self, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
        let mut did = Vec::new();
        if self.folder().as_os_str().is_empty() {
            let d = encore_core::azimuth_install::default_folder(self.dev);
            self.settings.azimuth_dir = d.display().to_string();
            self.save();
            tracing::info!(target: "settings", folder = %d.display(), reason = "no Azimuth folder chosen", "settings.azimuth_default");
        }
        let folder = self.folder();
        if encore_core::azimuth_install::ensure(&folder, &self.cache_dir, progress, cancelled)? {
            did.push(format!("Installed Azimuth {} in {}.", azimuth::VERSION, folder.display()));
        }
        Ok(did)
    }

    /// Downloads the signed release's FH3MP package and installs it (and Azimuth first when the folder has none). -> things done.
    pub fn install_pack(&mut self, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
        let mut first = self.ensure_azimuth(progress, cancelled)?;
        let mut did = self.install_pack_only(progress, cancelled)?;
        first.append(&mut did);
        Ok(first)
    }

    fn install_pack_only(&mut self, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
        if self.manifest.is_none() {
            self.check_updates()?;
        }
        let m = self.manifest.clone().ok_or("no signed release")?;
        let tag = m["tag"].as_str().unwrap_or("").to_string();
        let w = pack::wanted(&m).ok_or("The signed release has no FH3MP package.")?.clone();
        let ent = entry(&w).ok_or("The signed release's package entry is not readable.")?;
        let zip = releases()
            .download(&tag, &ent, &self.cache_dir, progress, cancelled)
            .map_err(|x| x.to_string())?;
        let (dll, cloud) = pack::extract(&zip, &w)?;
        let did = pack::install(&self.folder(), &dll, &cloud)?;
        self.fh3.pack_signed = json!({"launcher": encore_core::VERSION, "version": w["version"], "tag": tag});
        self.save();
        tracing::info!(target: "shim", version = w["shimVersion"].as_str().unwrap_or(""), tag = %tag, "fh3.pack_installed");
        Ok(did)
    }

    fn check_azimuth(&self) -> Result<(), Blocked> {
        let folder = self.folder();
        let info = azimuth::inspect(&folder);
        if !info.found {
            return Err(blocked("azimuth.exe not found.", "no_azimuth"));
        }
        if !info.runtime_bad.is_empty() {
            return Err(blocked(
                format!(
                    "Azimuth's own files in {} come from a different Azimuth version, so Azimuth would stop at start. Install Azimuth {} into this folder.",
                    folder.display(),
                    azimuth::VERSION
                ),
                "azimuth_unsupported",
            ));
        }
        if !info.supported && !(info.version == azimuth::VERSION && expansions_patched(&folder)) {
            return Err(blocked(format!("FH3MP requires Azimuth {}.", azimuth::VERSION), "azimuth_unsupported"));
        }
        Ok(())
    }

    /// The game folder Azimuth starts for FH3: kept when its manifest says FH3; else an FH3 install found on this PC whose manifest says
    /// so is written in (with the expansions' content line kept). A configured folder whose manifest cannot be read is kept when no
    /// such install is found, since it may still run the game.
    pub fn ensure_game(&self) {
        let folder = self.folder();
        // off Windows: a C:\ game folder in a Steam prefix becomes its Z:\ path, which Encore's own prefix sees
        if let Ok(Some(z)) = azimuth::paths_to_z(&folder, &TITLE) {
            tracing::info!(target: "play", folder = %z, "game.folder_to_z");
        }
        if !folder.is_dir() {
            return;
        }
        let own = Ini::read(&folder).map(|i| title_folder(&i, &TITLE)).unwrap_or_default();
        let holds_fh3 = |win: &str| azimuth::package_identity(&azimuth::game_dir(win)).0 == PACKAGE;
        let configured = azimuth::has_game_configured(&folder, &TITLE);
        if configured && holds_fh3(&own) {
            return;
        }
        let found = azimuth::find_game_installs(&TITLE);
        if let Some((_, win)) = found.iter().find(|(_, w)| holds_fh3(w)) {
            tracing::info!(target: "play", from = %own, to = %win, why = "the configured folder's manifest does not say FH3", "game.folder_repaired");
            let _ = azimuth::configure_game(&folder, &TITLE, win, true);
            return;
        }
        if configured {
            return;
        }
        if !own.is_empty() && azimuth::other_game_name(&TITLE, &azimuth::game_dir(&own)).is_empty() {
            let _ = azimuth::configure_game(&folder, &TITLE, &own, true);
            return;
        }
        if let Some((_, win)) = found.into_iter().next() {
            let _ = azimuth::configure_game(&folder, &TITLE, &win, true);
        }
    }

    /// The configured game is the build FH3MP is made for.
    fn check_game(&self) -> Result<(), Blocked> {
        let folder = self.folder();
        if !azimuth::has_game_configured(&folder, &TITLE) {
            return Err(blocked(format!("Couldn't find your {NAME} files."), "no_game"));
        }
        let game = Ini::read(&folder).map(|i| title_folder(&i, &TITLE)).unwrap_or_default();
        let (name, ver) = azimuth::package_identity(&azimuth::game_dir(&game));
        if name == PACKAGE && ver != PACKAGE_VERSION {
            return Err(blocked(
                format!("FH3MP is made for {NAME} {PACKAGE_VERSION}; the game folder holds {ver}."),
                "game_version",
            ));
        }
        Ok(())
    }

    /// Signs in with the account key on the account server, fresh, before the game starts: the server keeps one session per account, so
    /// this one becomes the launcher's shared session (encore_core::session, which logs auth.signed_in), and the friends and lobbies take
    /// it. -> the account.
    pub fn sign_in(&mut self) -> Result<Value, ApiError> {
        let id = self.identity.clone().ok_or(ApiError::Refused {
            status: 0,
            code: "no_key".into(),
            message: "no key yet".into(),
        })?;
        let mut api = self.accounts().map_err(|b| ApiError::Unreachable { detail: b.message })?;
        tracing::info!(target: "auth", why = "play", game = "fh3", "auth.sign_in_needed");
        let client = format!("launcher/{} {}", encore_core::version(), std::env::consts::OS);
        let r = session::global().login(&mut api, &id, &client, Ask::Fresh)?;
        self.token = session::token_of(&r).to_string();
        self.account = r["account"].clone();
        let xuid = self.account["xuid"].as_u64().unwrap_or(0);
        self.settings.gamertag = self.account["gamertag"].as_str().unwrap_or("").to_string();
        self.settings.xuid = xuid;
        self.save();
        Ok(self.account.clone())
    }

    /// Everything up to (not including) starting the process. -> notes for the player: what they must know or act on; what Play did by
    /// itself (an install, an old shim moved aside) is only in the log (`done_quietly`).
    pub fn prepare_play(&mut self, require_game: bool) -> Result<Vec<String>, Blocked> {
        self.step(steps::AZIMUTH)?;
        let (mut progress, cancel) = (self.steps.progress(), self.steps.cancel_check());
        let installed = self
            .ensure_azimuth(&mut progress, &cancel)
            .map_err(|e| self.cancelled_or(blocked(e, "no_azimuth")))?;
        installed.iter().for_each(|d| done_quietly(d));
        let mut notes = Vec::new();
        let folder = self.folder();
        self.step(steps::SERVER)?;
        self.refresh_status()?;
        if let Err(e) = self.check_updates() {
            tracing::warn!(target: "api", error = %e, "fh3.update_check_failed");
        }
        self.check_azimuth()?;
        self.step(steps::SHIM)?;
        if let Some(n) = pack::retire_old_shim(&folder).map_err(|e| blocked(e, "no_shim"))? {
            done_quietly(&n);
        }
        match pack::installed(&folder) {
            Installed::Ours(v) if self.pack_current(&v) => {}
            _ => {
                let (mut progress, cancel) = (self.steps.progress(), self.steps.cancel_check());
                let did = self
                    .install_pack(&mut progress, &cancel)
                    .map_err(|e| self.cancelled_or(blocked(format!("The FH3MP files could not be installed: {e}"), "no_shim")))?;
                did.iter().for_each(|d| done_quietly(d));
            }
        }
        self.ensure_game();
        if require_game {
            self.check_game()?;
        }
        if let Some(m) = self.status["maintenance"].as_str().filter(|m| !m.is_empty()) {
            return Err(blocked(m, "maintenance"));
        }
        if let Some(n) = self.ensure_proton()? {
            done_quietly(&n);
        }
        // the last point Play can be cancelled at: from the sign-in on, the server holds a session for this Play
        self.step(steps::SIGN_IN)?;
        let acct = self.sign_in().map_err(|e| blocked(friendly(&e), sign_in_code(&e)))?;
        let xuid = acct["xuid"].as_u64().unwrap_or(0);
        if xuid >> 48 != 0x0009 {
            return Err(blocked(format!("The account id {xuid:#x} cannot be given to the game."), "sign_in"));
        }
        shimini::write_online(&folder, &self.server_base(), xuid).map_err(|e| blocked(format!("{}: {e}", shimini::INI_FILE), "session"))?;
        pack::write_session(&folder, xuid, &self.token, acct["gamertag"].as_str().unwrap_or("")).map_err(|e| blocked(e.to_string(), "session"))?;
        if let Some(n) = self.start_relay()? {
            notes.push(n);
        }
        // the account's picture into this Azimuth's picture file, as Forza Horizon 2's Play does: the server's, else the copy on this PC
        let pic = self
            .accounts()
            .ok()
            .and_then(|a| a.gamerpic(xuid).ok())
            .or_else(|| azimuth::kept_picture(self.dev));
        let gamerpic = match pic.map(|p| azimuth::write_gamerpic(&folder, &p)) {
            None => "no picture".to_string(),
            Some(Ok(true)) => "picture updated".into(),
            Some(Ok(false)) => "unchanged".into(),
            Some(Err(e)) => {
                tracing::warn!(target: "play", game = "fh3", error = %e, "play.gamerpic_failed");
                "picture not updated".into()
            }
        };
        // a running Medal (a swap-chain stop at startup, #606) or a GPU with little memory of its own (#496): the player can act on both
        // before the game starts
        notes.extend(encore_core::warnings::pre_play());
        tracing::info!(target: "play", game = "fh3", name = %acct["gamertag"].as_str().unwrap_or(""), gamerpic = %gamerpic, azimuth_dir = %folder.display(), "play.prepared");
        Ok(notes)
    }

    /// The relay of the game's UDP, when the server's sessions name a loopback host. A second launcher on this PC (two test games) finds
    /// the address taken and leaves it to the first.
    fn start_relay(&mut self) -> Result<Option<String>, Blocked> {
        if let Some(mut r) = self.relay.take() {
            r.stop();
        }
        let Some(server) = self.status["relay"]["server"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let host = self.status["game"]["host"].as_str().unwrap_or("127.0.0.2");
        let port = self.status["game"]["port"].as_u64().unwrap_or(5000);
        let listen = format!("{host}:{port}");
        match UdpRelay::start(&listen, server) {
            Ok(r) => {
                self.relay = Some(r);
                Ok(None)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                tracing::warn!(target: "relay", listen = %listen, "relay.address_taken");
                Ok(Some(format!("{listen} is already relayed by another launcher on this PC")))
            }
            Err(e) => Err(blocked(
                format!("The game's connection to the server could not be set up ({listen} -> {server}): {e}"),
                "relay",
            )),
        }
    }

    /// Play online. `azimuth_window`: Azimuth's own window first instead of straight into the game. -> notes.
    pub fn play(&mut self, azimuth_window: bool) -> Result<Vec<String>, Blocked> {
        logs::new_run();
        tracing::info!(target: "play", game = "fh3", azimuth_window, "play.start");
        let mut notes = self
            .prepare_play(!azimuth_window)
            .inspect_err(|b| tracing::warn!(target: "play", code = b.code, error = %b.message, "play.blocked"))?;
        let folder = self.folder();
        notes.extend(launch::start_warnings(&folder, &TITLE));
        self.steps.begin(steps::STARTING);
        match launch::start(
            &self.settings,
            &folder,
            !azimuth_window,
            &self.game_env,
            (&self.config_dir, &self.cache_dir),
        ) {
            Ok(child) => {
                // the memory watch, as Forza Horizon 2's Play has it (memguard.py): it measures; a stop only in its opt-in kill mode
                let env: BTreeMap<String, String> = std::env::vars().chain(self.game_env.clone()).collect();
                self.guard = Guard::start(child.id(), &folder, &env);
                self.process = Some(child);
            }
            Err(e) => {
                pack::clear_session(&folder);
                if let Some(mut r) = self.relay.take() {
                    r.stop();
                }
                return Err(blocked(e.0, "launch"));
            }
        }
        tracing::info!(target: "play", game = "fh3", "play.done");
        Ok(notes)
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

    /// The game of the current Play runs: the process Play started, or once that one ended, any azimuth.exe of this folder.
    pub fn game_running(&mut self) -> bool {
        let Some(p) = self.process.as_mut() else { return false };
        matches!(p.try_wait(), Ok(None)) || !launch::game_processes(&self.folder()).is_empty()
    }

    /// Keeps the session file fresh while it waits for the game's cloud helper, which takes one older than 30 minutes for a leftover of an
    /// earlier start (fh3mp-cloud readSession); Azimuth's own window can hold the game back that long.
    pub fn touch_session(&self) {
        let p = self.folder().join(pack::SESSION_FILE);
        if p.is_file() {
            let _ = std::fs::OpenOptions::new()
                .append(true)
                .open(&p)
                .and_then(|f| f.set_modified(std::time::SystemTime::now()));
        }
    }

    /// The exit code of the process Play started, once it has ended.
    pub fn exit_code(&mut self) -> Option<i32> {
        self.process.as_mut().and_then(|p| p.try_wait().ok().flatten()).and_then(|s| s.code())
    }

    /// The game's process ended: the exit code (NTSTATUS in hex), what the memory watch saw (the crash report's Memory line), and when
    /// (Game Details' Last played), written into the settings file as it is now (the dash may have saved other settings while the game ran).
    /// -> the memory watch's stop when it ended the game (its opt-in kill mode only).
    pub fn note_game_exit(&mut self, code: Option<i32>) -> Option<Value> {
        let code_hex = code.filter(|c| *c != 0).map(|c| format!("{:#x}", c as u32));
        tracing::info!(target: "game", game = "fh3", code = ?code, code_hex = ?code_hex, "game.exited");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()) as f64;
        let (mut memory, mut stopped) = (None, None);
        if let Some(mut g) = self.guard.take() {
            stopped = g.stopped.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(s) = g.close() {
                tracing::info!(target: "game", game = "fh3", summary = %serde_json::to_string(&s).unwrap_or_default(), "game.memory_peak");
                let mut v = serde_json::to_value(&s).unwrap_or(Value::Null);
                v["ended"] = json!(now);
                // the record is shared with Forza Horizon 2's, whose Last played reads it (details.rs last_played)
                v["game"] = json!("fh3");
                memory = Some(v);
            }
        }
        self.fh3.last_played = now;
        let edited = Settings::edit(&self.config_dir, self.dev, |s| {
            let mut g = s.game("fh3");
            if !g.is_object() {
                g = json!({});
            }
            g["last_played"] = json!(now);
            s.set_game("fh3", g);
            if let Some(v) = memory {
                s.last_game_memory = v;
            }
        });
        match edited {
            Ok(fresh) => {
                let api_base = std::mem::take(&mut self.settings.api_base);
                self.settings = fresh;
                self.settings.api_base = api_base;
                self.settings.set_game("fh3", serde_json::to_value(&self.fh3).expect("json"));
            }
            Err(e) => tracing::warn!(target: "settings", error = %e, "settings.not_saved"),
        }
        stopped
    }

    /// After the game: the session file goes (the helper normally took it already) and the relay stops. The sign-in is not ended here:
    /// the cloud helper makes its last upload with it after the game has closed, and the server lets it expire.
    pub fn after_game(&mut self) {
        pack::clear_session(&self.folder());
        if let Some(mut r) = self.relay.take() {
            r.stop();
        }
        self.token.clear();
    }

    /// When Encore starts and when it closes (core.py clear_leftover_session): the session file an earlier Play left goes, unless a game
    /// of this Azimuth folder runs (it may be one the player started from another launcher). A leftover would let the game sign in
    /// without Play until fh3mp-cloud takes it for stale (30 minutes). -> whether one was removed.
    pub fn clear_leftover_session(&mut self) -> bool {
        let folder = self.folder();
        let p = folder.join(pack::SESSION_FILE);
        if !p.is_file() || self.game_running() || !launch::game_processes(&folder).is_empty() {
            return false;
        }
        pack::clear_session(&folder);
        tracing::info!(target: "play", game = "fh3", "play.leftover_session_cleared");
        true
    }

    /// The report for `crash` exactly as it will be sent (crashreport.py build): the common fields, the game and the FH3MP shim, and
    /// FH3MP's logs. The player's shim writes no crash file or log of its own (FH3MP shim/build.sh RELEASE=1); the cloud helper's log is
    /// there, and a test shim's log when there is one.
    pub fn crash_report(&self, crash: &mut crashreport::Crash) -> crashreport::Report {
        let folder = self.folder();
        let launcher = format!("{}{}", encore_core::version(), if self.dev { " (dev)" } else { "" });
        let player = self.account["gamertag"]
            .as_str()
            .filter(|g| !g.is_empty())
            .unwrap_or(&self.settings.gamertag)
            .to_string();
        let shim = match pack::installed(&folder) {
            Installed::Ours(v) => v,
            Installed::Foreign => "another bcrypt.dll".into(),
            Installed::None => "not installed".into(),
        };
        crashreport::build(
            crash,
            &self.cache_dir.join("launcher.log"),
            &self.settings.last_game_memory,
            &launcher,
            &player,
            crashreport::GameParts {
                fields: vec![
                    ("Game".into(), "game".into(), NAME.into()),
                    ("FH3MP shim version".into(), "shim".into(), shim),
                ],
                logs: vec![
                    ("fh3mp-cloud.log".into(), folder.join("fh3mp-cloud.log")),
                    ("fh3mp-shim.log".into(), folder.join("fh3mp-shim.log")),
                ],
                log_dirs: &[],
                causes: &CRASH_CAUSES,
            },
        )
    }

    /// The setup as (component, installed, needed, ok): what a support request starts with.
    pub fn status_lines(&self) -> Vec<(String, String, String, Option<bool>)> {
        let folder = self.folder();
        let l = |a: &str, b: String, c: String, d: Option<bool>| (a.to_string(), b, c, d);
        let mut out = vec![l("FH3MP server", self.server_base(), "-".into(), Some(self.status["service"] == "fh3mp"))];
        if folder.as_os_str().is_empty() || !folder.is_dir() {
            out.push(l("Azimuth folder", "not chosen".into(), "choose it in Settings".into(), Some(false)));
            return out;
        }
        let info = azimuth::inspect(&folder);
        let patched = expansions_patched(&folder);
        out.push(l(
            "Azimuth",
            if !info.found {
                "not found".into()
            } else if patched {
                format!("{} with the FH3 expansions", info.version)
            } else {
                info.version.clone()
            },
            azimuth::VERSION.into(),
            Some(self.check_azimuth().is_ok()),
        ));
        let want = self
            .manifest
            .as_ref()
            .and_then(pack::wanted)
            .and_then(|w| w["shimVersion"].as_str().map(str::to_string))
            .unwrap_or_else(|| "-".into());
        let (have, ok) = match pack::installed(&folder) {
            Installed::Ours(v) => (v.clone(), self.pack_current(&v)),
            Installed::Foreign => ("another bcrypt.dll".into(), false),
            Installed::None => ("not installed".into(), false),
        };
        out.push(l("FH3MP shim", have, want, Some(ok)));
        let game = Ini::read(&folder).map(|i| title_folder(&i, &TITLE)).unwrap_or_default();
        let (name, ver) = azimuth::package_identity(&azimuth::game_dir(&game));
        out.push(l(
            NAME,
            if game.is_empty() {
                "not set".into()
            } else if name.is_empty() {
                "manifest not found".into()
            } else {
                format!("{name} {ver}")
            },
            format!("{PACKAGE} {PACKAGE_VERSION}"),
            Some(name == PACKAGE && ver == PACKAGE_VERSION),
        ));
        out.push(l(
            "Account",
            if self.settings.gamertag.is_empty() {
                "not signed in".into()
            } else {
                self.settings.gamertag.clone()
            },
            "-".into(),
            None,
        ));
        out
    }
}

/// azimuth.exe carries the FH3 expansions installer's section (its hash is then not the released one).
pub fn expansions_patched(folder: &Path) -> bool {
    use std::io::Read;
    let mut head = vec![0u8; 4096];
    std::fs::File::open(folder.join(azimuth::EXE))
        .and_then(|mut f| f.read(&mut head))
        .is_ok_and(|n| head[..n].windows(EXPANSIONS_SECTION.len()).any(|w| w == EXPANSIONS_SECTION))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_of_each_channel() {
        let mut s = Settings {
            channel: "stable".into(),
            ..Default::default()
        };
        let f = Fh3::new(s.clone(), false, PathBuf::new(), PathBuf::new());
        if std::env::var("ENCORE_FH3_API").is_err() {
            assert_eq!(f.server_base(), SERVER_STABLE);
            s.channel = "dev".into();
            assert_eq!(Fh3::new(s, true, PathBuf::new(), PathBuf::new()).server_base(), SERVER_DEV);
        }
    }

    #[test]
    fn an_unreachable_server_stops_play_first() {
        let d = std::env::temp_dir().join(format!("encore-fh3-play-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // an azimuth.exe already there, so Play's Azimuth step downloads nothing and the server is the first thing it reaches
        std::fs::write(d.join("azimuth.exe"), b"").unwrap();
        let mut s = Settings::default();
        s.set_game("fh3", json!({"azimuth_dir": d.display().to_string()}));
        let mut f = Fh3::new(s, true, d.join("config"), d.join("cache"));
        assert_eq!(f.folder(), d);
        f.fh3.server = "http://127.0.0.1:9".into();
        let b = f.prepare_play(true).unwrap_err();
        assert_eq!(b.code, "unreachable", "{b}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A locally built shim stays on Play in the dev launcher with the shim pinned; the server's minimum and the helper still count.
    #[test]
    fn the_dev_pin_keeps_a_local_shim_above_the_minimum() {
        let d = std::env::temp_dir().join(format!("encore-fh3-pin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let fh3 = |dev: bool, pin: bool| {
            let s = Settings {
                azimuth_dir: d.display().to_string(),
                pin_shim: pin,
                ..Default::default()
            };
            let mut f = Fh3::new(s, dev, d.join("config"), d.join("cache"));
            f.status = json!({"minShim": "26"});
            f.manifest =
                Some(json!({"mod": {"shimVersion": "27", "dllSha256": "00", "cloudSha256": encore_core::download::sha256_bytes(b"MZ cloud")}}));
            f
        };
        // no helper beside azimuth.exe: nothing is current, pinned or not
        assert!(!fh3(true, true).pack_current("27"));
        std::fs::write(d.join(pack::CLOUD_EXE), b"MZ cloud").unwrap();
        for (dev, pin) in [(false, false), (false, true), (true, false), (true, true)] {
            assert!(fh3(dev, pin).pack_current("27"), "the release's shim, dev {dev} pin {pin}");
            assert_eq!(fh3(dev, pin).pack_current("28"), dev && pin, "a local build, dev {dev} pin {pin}");
            assert!(!fh3(dev, pin).pack_current("25"), "below the server's minimum, dev {dev} pin {pin}");
        }
        // a locally built helper: the pin keeps it too
        std::fs::write(d.join(pack::CLOUD_EXE), b"MZ local cloud").unwrap();
        assert!(fh3(true, true).pack_current("28") && !fh3(true, false).pack_current("27") && !fh3(false, true).pack_current("27"));
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod exit_tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-fh3-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Game Details' Last played comes from here: the end of the game is written down, into the settings file as it is by then.
    #[test]
    fn a_game_that_ended_is_last_played_and_settings_saved_meanwhile_stay() {
        let d = tmp("exit");
        let mut f = Fh3::new(Settings::default(), false, d.clone(), d.clone());
        f.save();
        Settings::edit(&d, false, |s| s.theme = "blue".into()).unwrap();
        let before = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as f64;
        f.note_game_exit(Some(-1073741819));
        let s = Settings::load(&d, None, false);
        assert!(s.last_played("fh3") >= before, "last played {}", s.last_played("fh3"));
        assert_eq!(s.theme, "blue");
        f.save();
        assert_eq!(
            Settings::load(&d, None, false).last_played("fh3"),
            s.last_played("fh3"),
            "a later save keeps it"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// fh3mp-cloud takes a session file older than 30 minutes for a leftover.
    #[test]
    fn touching_the_session_makes_it_fresh() {
        let d = tmp("touch");
        let s = Settings {
            azimuth_dir: d.display().to_string(),
            ..Settings::default()
        };
        let f = Fh3::new(s, false, d.clone(), d.clone());
        let p = d.join(pack::SESSION_FILE);
        std::fs::write(&p, "xuid=1\n").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 60);
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().set_modified(old).unwrap();
        f.touch_session();
        let age = std::fs::metadata(&p).unwrap().modified().unwrap().elapsed().unwrap_or_default();
        assert!(age < std::time::Duration::from_secs(60), "{age:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A Forza Horizon 3 crash report says which game crashed and carries FH3MP's own log; the crash is Azimuth's (its log's CRASHED line
    /// in the last session), with no mod platform report to look for.
    #[test]
    fn a_crash_report_names_the_game_and_takes_fh3mps_log() {
        let d = tmp("crash");
        let logs = crashreport::logs_dir(&d);
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join("azimuth.log"),
            "session 3 began 2026-11-17 20:00:00 UTC: Azimuth 1.0.4 (x) on Windows 11\nsettings: a; game folder S:\\Games\\FH3, from its title's section in data\\azimuth.ini\n[+40.1] CRASHED access violation at game+0x1234\n",
        )
        .unwrap();
        std::fs::write(d.join("fh3mp-cloud.log"), "cloud: uploaded User_1\n").unwrap();
        // a .txt in the Azimuth folder (the session file) is no mod platform report
        std::fs::write(d.join(pack::SESSION_FILE), "xuid=1\n").unwrap();
        let mut crash = crashreport::find_crash(&d, 0.0, "").expect("the last session crashed");
        assert!(crash.mod_crash.is_none());
        assert_eq!(crash.game, "S:\\Games\\FH3");
        let mut s = Settings::default();
        s.set_game("fh3", json!({"azimuth_dir": d.display().to_string()}));
        s.gamertag = "DebugFox".into();
        let f = Fh3::new(s, false, d.join("config"), d.join("cache"));
        let r = f.crash_report(&mut crash);
        let p = r.payload();
        assert_eq!(p["fields"]["game"], NAME);
        assert_eq!(p["fields"]["shim"], "not installed");
        assert_eq!(p["fields"]["name"], "DebugFox");
        assert!(p["files"]["fh3mp-cloud.log"].as_str().unwrap().contains("uploaded"));
        assert!(p["files"]["azimuth.log"].as_str().unwrap().contains("CRASHED"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// core.py clear_leftover_session: a session file an earlier Play left goes when Encore starts or closes; nothing is there to remove
    /// the second time.
    #[test]
    fn a_leftover_session_goes_when_no_game_runs() {
        let d = tmp("leftover");
        let mut s = Settings::default();
        s.set_game("fh3", json!({"azimuth_dir": d.display().to_string()}));
        let mut f = Fh3::new(s, false, d.clone(), d.clone());
        std::fs::write(d.join(pack::SESSION_FILE), "xuid=1\n").unwrap();
        assert!(f.clear_leftover_session());
        assert!(!d.join(pack::SESSION_FILE).exists());
        assert!(!f.clear_leftover_session());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_cancelled_play_stops_before_its_first_step() {
        let d = tmp("cancel");
        let mut f = Fh3::new(Settings::default(), false, d.clone(), d.clone());
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        f.steps = Steps::new(|_| panic!("no step begins"), |_, _| {}, cancel);
        assert_eq!(f.prepare_play(true).unwrap_err().code, "cancelled");
        assert!(f.settings.azimuth_dir.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}

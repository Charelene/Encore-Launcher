//! `encore-launcher --cli <command>`: the launcher without a window, for tests, rigs and support.
//!   status   the server's /v1/status and /v1/launcher/config (`ENCORE_API` overrides the channel's server)
//!   key      where this PC's account key is and its public half (never the key itself)
//!   chat     signs in to the chat server and lists the friends (`FH2MP_CHAT_ADDR` + `FH2MP_CHAT_KEY` for a local server)
//!   manifest the newest signed FH2MP release manifest of the channel, verified (dev: the highest tag, pre-releases included)
//!   pins     downloads every pinned FH2 mod release into the cache and checks it (zip, DLL and file hashes)
//!   home     the home page's cards from the server's /v1/home
//!   mods     Forza Horizon 2's mod registry: each mod, and whether it installs with one click, is kept at the launcher's pin, or opens its page
//!   setup    the Forza Horizon 2 setup as a support request starts with it (`--folder <Azimuth folder>` for another folder)
//!   session  every Play step for Forza Horizon 2 up to starting the game: mods, sign-in, car database, the session for the shim (`--key-file <rig>/dev-identity.json` signs in as a test rig)
//!   fh3-manifest  the newest signed FH3MP release manifest (Charelene/FH3MP), verified with the FH3MP release key
//!   fh3-setup     the Forza Horizon 3 setup (`--folder <FH3 Azimuth folder>`; `ENCORE_FH3_API` names another FH3MP server)
//!   fh3-session   every Play step for Forza Horizon 3 up to starting the game: server status, pack, game folder, sign-in, profile, ini, session
//!   fh3-play      the same, then starts the game and stays (the UDP relay runs in this process) until it ends
//!   crossover     macOS: Encore's CrossOver bottle, made and set up as Play's CrossOver step does it, without starting Azimuth
//!   account-new <gamertag> [invite]   makes an account as Settings > Account does (the key goes where the dash keeps it)
//!   account-restore <code>          brings an account back from its recovery code
//!   account-rename <gamertag>       gives the account on this PC a new gamertag, as Settings > Account > Gamertag does
//!   self-update   a newer Encore in Encore's own releases (the settings' channel): gets it ready as the dash does (Setup's layout: unpacked
//!                 into versions\; the AppImage: in place; else the installer), then restarts into it and exits (`--check`: only says
//!                 what there is; `--prepare`: gets it ready, no restart). The restart is refused while a game runs from an Azimuth
//!                 folder of the settings.
//!   release-key   the public key this build trusts for its own updates (the Signer checks it against the key it signs with)
//!   avatar-driver the avatar on this PC (the account's, else `local`) made the Forza Horizon 2 driver as Save and Exit makes it after the
//!                 pictures and the upload (driver.rs): built from the game folders Encore knows, put into the FH2 Azimuth folder of the
//!                 settings (`--folder` for another), or kept for the next Play while the game runs there

use std::process::ExitCode;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use encore_core::api::Api;
use encore_core::{keystore, paths, realm};

pub fn run(dev: bool, args: &[String]) -> ExitCode {
    let cmd = args.iter().find(|a| !a.starts_with("--")).map(String::as_str).unwrap_or("");
    let result = match cmd {
        "version" => {
            // nothing but this build: what release.yml's AppImage smoke test runs, with no display, network or keyring
            println!("Encore {}", encore_core::VERSION);
            match encore_fh2::shim::carried_guide() {
                Some(p) => println!("guide {}", p.display()),
                None => println!("guide none"),
            }
            match encore_fh2::avatar_driver::carried_dll() {
                Some(p) => println!("avatar driver {}", p.display()),
                None => println!("avatar driver none"),
            }
            Ok(())
        }
        "status" => status(dev),
        "key" => key(dev),
        "chat" => chat(dev),
        "manifest" => manifest(dev),
        "pins" => pins(dev),
        "mods" => mods(),
        "home" => home(dev),
        "setup" => setup(dev, args),
        "session" => session(dev, args),
        "fh3-manifest" => fh3_manifest(dev),
        "fh3-setup" => fh3_setup(dev, args),
        "fh3-session" => fh3_session(dev, args, false),
        "fh3-play" => fh3_session(dev, args, true),
        "account-new" | "account-restore" | "account-rename" | "account-profile" => account_cli(dev, cmd, args),
        "self-update" => self_update(dev, args),
        "release-key" => {
            println!("{}", encore_core::selfupdate::release_pubkey());
            Ok(())
        }
        "save-copy" => crate::savecopy::cli(args),
        "avatar-driver" => avatar_driver(dev, args),
        "crossover" => crossover(dev),
        _ => Err("commands: version, status, key, chat, manifest, pins, mods, home, setup, session, fh3-manifest, fh3-setup, fh3-session, fh3-play, crossover, account-new, account-restore, account-rename, self-update, release-key, avatar-driver".to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn api(dev: bool) -> Result<Api, String> {
    match std::env::var("ENCORE_API") {
        Ok(base) => Api::new(&base, dev),
        Err(_) => Ok(Api::for_channel(dev)),
    }
}

fn status(dev: bool) -> Result<(), String> {
    let mut api = api(dev)?;
    let st = api.status().map_err(|e| e.to_string())?;
    let cf = api.config().map_err(|e| e.to_string())?;
    let field = |v: &serde_json::Value, k: &str| v.get(k).map(|x| x.to_string()).unwrap_or_else(|| "-".into());
    println!("server {}", api.base());
    println!("status {st}");
    for k in ["env", "minLauncher", "minShim", "online", "maintenance"] {
        println!("{k} {}", field(&cf, k));
    }
    println!("this launcher {}", encore_core::version());
    Ok(())
}

fn key(dev: bool) -> Result<(), String> {
    match keystore::load(dev)? {
        Some((k, source)) => {
            println!("account key: {source:?}, public {}", URL_SAFE_NO_PAD.encode(k.verifying_key().to_bytes()));
            Ok(())
        }
        None => Err("no account key on this PC".into()),
    }
}

fn chat(dev: bool) -> Result<(), String> {
    use encore_core::chat::{Blocked, Service, Shown, Status, user};
    let realm = realm::pick(dev)?;
    let mut s = Service::start(dev, std::sync::Arc::new(|| {})).map_err(|b| match b {
        Blocked::NoAccount => "no account key on this PC".to_string(),
        Blocked::NoServer(e) => e,
    })?;
    let end = std::time::Instant::now() + Duration::from_secs(20);
    let mut have_friends = false;
    while std::time::Instant::now() < end && !have_friends {
        for x in s.pump_wait(Duration::from_millis(200)) {
            if let Shown::Error(e) = x {
                eprintln!("{e}");
            }
        }
        match &s.state.status {
            Status::Refused { why } => return Err(format!("the chat server refused the sign-in: {why}")),
            Status::SignedOut { reason } => return Err(format!("signed out: {reason}")),
            _ => have_friends = s.state.me.is_some(),
        }
    }
    let Status::Online { xuid, gamertag } = s.state.status.clone() else {
        return Err(format!("no sign-in at {} in 20 s ({:?})", realm.addr, s.state.status));
    };
    println!("signed in to the {} chat as {gamertag} ({xuid:#x})", realm.name);
    println!(
        "{} friends, {} online, {} requests",
        s.state.friends.len(),
        s.state.friends_online(),
        s.state.incoming.len()
    );
    for f in &s.state.friends {
        println!("  {} {:?}", user(f).gamertag, f.presence);
    }
    if let Some(c) = &s.state.club {
        println!("club [{}] {}: {} members", c.tag, c.name, c.members);
    }
    Ok(())
}

fn manifest(dev: bool) -> Result<(), String> {
    let r = encore_core::manifest::Releases::github("Charelene/FH2MP");
    let tag = if dev { Some(r.highest_tag().map_err(|e| e.to_string())?) } else { None };
    let m = r.fetch_manifest(tag.as_deref()).map_err(|e| e.to_string())?;
    println!("verified {} ({}), minLauncher {}", m["tag"], m["kind"], m["minLauncher"]);
    println!("shim {} {}", m["shim"]["version"], m["shim"]["name"]);
    for (flavour, e) in m["launcher"]["assets"].as_object().into_iter().flatten() {
        println!("launcher {flavour}: {} ({} bytes)", e["name"], e["size"]);
    }
    Ok(())
}

fn pins(dev: bool) -> Result<(), String> {
    let cache = paths::cache_dir(dev);
    let mut failed = 0;
    for pin in encore_fh2::pins::ALL {
        match encore_fh2::upstream::fetch(pin, &cache, &mut |_, _| {}, &|| false) {
            Ok(files) => println!("{} {}: ok, {} file(s)", pin.name, pin.version, files.len()),
            Err(e) => {
                failed += 1;
                println!("{} {}: {e}", pin.name, pin.version);
            }
        }
    }
    match encore_core::itch::binary(&cache, &mut |_, _| {}, &|| false) {
        Ok(p) => println!("butler {}: ok, {}", encore_core::itch::VERSION, p.display()),
        Err(e) => {
            failed += 1;
            println!("butler {}: {e}", encore_core::itch::VERSION);
        }
    }
    let cab = encore_core::download::Entry {
        name: encore_core::linux::CAB_NAME.into(),
        sha256: encore_core::linux::CAB_SHA256.into(),
        size: encore_core::linux::CAB_SIZE,
    };
    match encore_core::download::fetch(encore_core::linux::CAB_URL, &cab, &cache.join("linux"), &mut |_, _| {}, &|| false) {
        Ok(_) => println!("shader compiler cab: ok"),
        Err(e) => {
            failed += 1;
            println!("shader compiler cab: {e}");
        }
    }
    if failed == 0 { Ok(()) } else { Err(format!("{failed} pin(s) failed")) }
}

fn mods() -> Result<(), String> {
    use encore_core::mods::{fetch_download_meta, fetch_registry, installable};
    use encore_fh2::modlayout::{REGISTRY_GAME, REGISTRY_URL, locked};
    let list = fetch_registry(REGISTRY_URL, REGISTRY_GAME).map_err(|e| e.to_string())?;
    let (mut one_click, mut page, mut pinned) = (0, 0, 0);
    for m in &list {
        let state = if locked(&m.id) {
            pinned += 1;
            "kept at the launcher's pin".to_string()
        } else {
            match fetch_download_meta(m)
                .map_err(|e| e.0)
                .and_then(|meta| installable(&meta).map_err(|n| format!("{n:?}")))
            {
                Ok(e) => {
                    one_click += 1;
                    format!("one click: {} ({} bytes)", e.name, e.size)
                }
                Err(why) => {
                    page += 1;
                    format!("page: {why}")
                }
            }
        };
        println!("{:<40} {:<10} {}", m.id, m.version, state);
    }
    println!(
        "{} mods: {one_click} one click, {page} by their page, {pinned} kept at the launcher's pins",
        list.len()
    );
    Ok(())
}

/// macOS: Encore's CrossOver bottle as Play's CrossOver step leaves it (encore-core crossover.rs), without starting Azimuth or the game.
fn crossover(dev: bool) -> Result<(), String> {
    let config = paths::config_dir(dev);
    let settings = encore_core::settings::Settings::load(&config, Some(&keystore::config_dir(dev)), dev);
    let bin = encore_core::crossover::find().ok_or(encore_core::crossover::MISSING)?;
    let name = encore_core::crossover::bottle_name(&config);
    println!("crossover {}", bin.display());
    let done = encore_core::crossover::ensure_bottle(&settings, &config, &paths::cache_dir(dev), &mut |_, _| {}, &|| false).map_err(|e| e.0)?;
    let bottle = encore_core::crossover::bottle_dir(&name);
    println!("bottle {name} ({}): {}", bottle.display(), done.unwrap_or_else(|| "ready".into()));
    Ok(())
}

fn home(dev: bool) -> Result<(), String> {
    let h = api(dev)?.home().map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    for c in encore_core::home::cards(&h, now, "FH2MP", "https://forza.scuffed.af") {
        println!("{:<18} {} | {}", c.tag, c.title, c.text);
    }
    Ok(())
}

/// Forza Horizon 2's state as Play sees it: Encore's settings (the FH2MP launcher's imported once), the account key, `--folder`.
pub(crate) fn fh2(dev: bool, args: &[String]) -> Result<encore_fh2::play::Fh2, String> {
    let config = paths::config_dir(dev);
    let mut settings = encore_core::settings::Settings::load(&config, Some(&keystore::config_dir(dev)), dev);
    if let Some(i) = args.iter().position(|a| a == "--folder") {
        settings.azimuth_dir = args.get(i + 1).ok_or("--folder needs a folder")?.clone();
    }
    if let Ok(base) = std::env::var("ENCORE_API") {
        settings.api_base = base;
    }
    let mut f = encore_fh2::play::Fh2::new(settings, dev, config, paths::cache_dir(dev));
    f.identity = match args.iter().position(|a| a == "--key-file") {
        Some(i) => Some(rig_key(args.get(i + 1).ok_or("--key-file needs a file")?)?),
        None => keystore::load(dev)?.map(|(k, _)| encore_core::identity::Identity::from_seed(&k.to_bytes())),
    };
    Ok(f)
}

fn setup(dev: bool, args: &[String]) -> Result<(), String> {
    let mut f = fh2(dev, args)?;
    if let Err(e) = f.refresh_server() {
        println!("server: {e}");
    }
    if let Err(e) = f.check_updates() {
        println!("signed release: {e}");
    }
    for (name, have, need, ok) in f.status_lines() {
        let mark = match ok {
            Some(true) => "ok",
            Some(false) => "FIX",
            None => "",
        };
        println!("{mark:<4}{name:<22} {have} (needs {need})");
    }
    Ok(())
}

fn session(dev: bool, args: &[String]) -> Result<(), String> {
    let mut f = fh2(dev, args)?;
    if f.identity.is_none() {
        return Err("no account key on this PC".into());
    }
    if f.settings.azimuth_dir.is_empty() {
        return Err("no Azimuth folder: pass --folder".into());
    }
    let running = encore_core::launch::game_processes(&f.folder());
    if !running.is_empty() {
        return Err(format!(
            "a game runs from {} (pid {}); Play waits until it ends",
            f.folder().display(),
            running[0]
        ));
    }
    let notes = f.prepare_play(true).map_err(|b| format!("{} ({})", b.message, b.code))?;
    for n in notes {
        println!("note {n}");
    }
    println!(
        "session written for {} ({:#x}), game env {:?}",
        f.settings.gamertag, f.settings.xuid, f.game_env
    );
    if let Some(mut t) = f.tunnel.take() {
        t.stop();
    }
    Ok(())
}

/// A test rig's own account key (`azimuth/<rig>/dev-identity.json`, `{"seed": "<64 hex>"}`), so a rig never uses this PC's account.
fn rig_key(path: &str) -> Result<encore_core::identity::Identity, String> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))?;
    let hex = v["seed"].as_str().filter(|s| s.len() == 64).ok_or(format!("{path}: no 32-byte seed"))?;
    let mut seed = [0u8; 32];
    for (i, b) in seed.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| format!("{path}: the seed is not hex"))?;
    }
    Ok(encore_core::identity::Identity::from_seed(&seed))
}

/// Forza Horizon 3's state as Play sees it: Encore's settings, the account key (or a rig's, `--key-file` / `ENCORE_KEY_FILE`), `--folder`.
pub(crate) fn fh3(dev: bool, args: &[String]) -> Result<encore_fh3::play::Fh3, String> {
    let config = paths::config_dir(dev);
    let mut settings = encore_core::settings::Settings::load(&config, Some(&keystore::config_dir(dev)), dev);
    if let Ok(base) = std::env::var("ENCORE_API") {
        settings.api_base = base;
    }
    let mut f = encore_fh3::play::Fh3::new(settings, dev, config, paths::cache_dir(dev));
    if let Some(i) = args.iter().position(|a| a == "--folder") {
        f.fh3.azimuth_dir = args.get(i + 1).ok_or("--folder needs a folder")?.clone();
        f.save();
    }
    let key_file = match args.iter().position(|a| a == "--key-file") {
        Some(i) => Some(args.get(i + 1).ok_or("--key-file needs a file")?.clone()),
        None => std::env::var("ENCORE_KEY_FILE").ok().filter(|k| !k.is_empty()),
    };
    f.identity = match key_file {
        Some(k) => Some(rig_key(&k)?),
        None => keystore::load(dev)?.map(|(k, _)| encore_core::identity::Identity::from_seed(&k.to_bytes())),
    };
    Ok(f)
}

fn fh3_manifest(dev: bool) -> Result<(), String> {
    let r = encore_fh3::releases();
    let tag = if dev { Some(r.highest_tag().map_err(|e| e.to_string())?) } else { None };
    let m = r.fetch_manifest(tag.as_deref()).map_err(|e| e.to_string())?;
    println!("verified {} ({})", m["tag"], m["kind"]);
    println!("pack {} {}, shim {}", m["mod"]["version"], m["mod"]["name"], m["mod"]["shimVersion"]);
    if let Some(e) = m.get("encore") {
        println!("encore {} {} ({} bytes)", e["version"], e["name"], e["size"]);
    }
    for (flavour, e) in m["launcher"]["assets"].as_object().into_iter().flatten() {
        println!("launcher {flavour}: {} ({} bytes)", e["name"], e["size"]);
    }
    Ok(())
}

fn fh3_setup(dev: bool, args: &[String]) -> Result<(), String> {
    let mut f = fh3(dev, args)?;
    if let Err(e) = f.refresh_status() {
        println!("server: {e}");
    }
    if let Err(e) = f.check_updates() {
        println!("signed release: {e}");
    }
    for (name, have, need, ok) in f.status_lines() {
        let mark = match ok {
            Some(true) => "ok",
            Some(false) => "FIX",
            None => "",
        };
        println!("{mark:<4}{name:<22} {have} (needs {need})");
    }
    Ok(())
}

/// Every Play step for FH3 up to starting the game; `play` also starts it and stays until it ends (the relay runs in this process).
fn fh3_session(dev: bool, args: &[String], start: bool) -> Result<(), String> {
    let mut f = fh3(dev, args)?;
    if f.identity.is_none() {
        return Err("no account key on this PC".into());
    }
    let running = encore_core::launch::game_processes(&f.folder());
    if !running.is_empty() {
        return Err(format!(
            "a game runs from {} (pid {}); Play waits until it ends",
            f.folder().display(),
            running[0]
        ));
    }
    let notes = if start { f.play(false) } else { f.prepare_play(true) }.map_err(|b| format!("{} ({})", b.message, b.code))?;
    for n in notes {
        println!("note {n}");
    }
    println!(
        "ready for {} ({:#x}) on {}; relay {}",
        f.settings.gamertag,
        f.settings.xuid,
        f.server_base(),
        f.relay.as_ref().map_or("off".to_string(), |r| format!("{} -> {}", r.listen, r.server))
    );
    if !start {
        // --keep-session leaves the hand-over for the cloud helper to be tried by hand (fh3mp-cloud -once)
        if !args.iter().any(|a| a == "--keep-session") {
            f.after_game();
        }
        return Ok(());
    }
    println!("the game is starting; this window stays open while it runs");
    while f.game_running() {
        std::thread::sleep(Duration::from_secs(2));
    }
    if let Some(r) = &f.relay {
        use std::sync::atomic::Ordering::Relaxed;
        println!(
            "relay: {} datagrams to the server, {} to the game, {} dropped",
            r.stats.to_server.load(Relaxed),
            r.stats.to_game.load(Relaxed),
            r.stats.dropped.load(Relaxed)
        );
    }
    f.after_game();
    println!("the game ended");
    Ok(())
}

fn account_cli(dev: bool, cmd: &str, args: &[String]) -> Result<(), String> {
    let rest: Vec<&String> = args.iter().filter(|a| !a.starts_with("--") && a.as_str() != cmd).collect();
    let first = rest.first().map(|s| s.to_string()).ok_or("needs a gamertag or a recovery code")?;
    let job = if cmd == "account-new" {
        crate::account::Job::Register {
            gamertag: first,
            invite: rest.get(1).map(|s| s.to_string()).unwrap_or_default(),
        }
    } else if cmd == "account-rename" {
        crate::account::Job::Rename { gamertag: first }
    } else if cmd == "account-profile" {
        let field = crate::account::PROFILE_FIELDS
            .iter()
            .map(|(f, _, _)| *f)
            .find(|f| *f == first)
            .ok_or("a field: motto, name, location or bio")?;
        crate::account::Job::Profile {
            field,
            text: rest.get(1).map(|s| s.to_string()).unwrap_or_default(),
        }
    } else {
        crate::account::Job::Restore { code: first }
    };
    match crate::account::work(job, dev) {
        crate::account::Done::Registered { gamertag, code } => {
            println!(
                "registered {gamertag}
recovery code: {code}"
            );
            Ok(())
        }
        crate::account::Done::Restored { gamertag } => {
            println!("restored {gamertag}");
            Ok(())
        }
        crate::account::Done::Renamed { gamertag } => {
            println!("renamed {gamertag}");
            Ok(())
        }
        crate::account::Done::NeedsInvite { .. } => Err("the server wants an invite code".into()),
        crate::account::Done::ProfileSet { field, .. } => {
            println!("{field} saved");
            Ok(())
        }
        crate::account::Done::GamerpicSet => {
            println!("gamer picture saved");
            Ok(())
        }
        crate::account::Done::AvatarSet => {
            println!("avatar saved");
            Ok(())
        }
        crate::account::Done::Failed(e) => Err(e),
    }
}

/// A newer Encore from Encore's own releases, made ready and restarted into the way the dash's updater and Restart to Update do it.
fn self_update(dev: bool, args: &[String]) -> Result<(), String> {
    use encore_core::selfupdate;
    let feed = selfupdate::feed();
    let have = encore_core::VERSION;
    println!(
        "releases of {}{}",
        feed.repo,
        if selfupdate::own_releases() {
            ""
        } else {
            " (FH3MP's key: this build has no key of its own)"
        }
    );
    let Some(u) = selfupdate::check_saved(&feed, dev, have)? else {
        println!("Encore {have} is the newest on this channel");
        return Ok(());
    };
    println!("Encore {} in {} ({}, {} bytes)", u.version, u.tag, u.entry.name, u.entry.size);
    if args.iter().any(|a| a == "--check") {
        return Ok(());
    }
    if !selfupdate::supported() {
        return Err("this Encore does not update itself: on Linux only the AppImage does".into());
    }
    let p = selfupdate::prepare(
        &feed,
        &u,
        &paths::cache_dir(dev).join("encore"),
        selfupdate::place(u.kind).as_deref(),
        &mut |_, _| {},
        &|| false,
    )
    .map_err(|e| e.to_string())?;
    println!("ready: {}", p.path.display());
    if args.iter().any(|a| a == "--prepare") {
        return Ok(());
    }
    let config = paths::config_dir(dev);
    let s = encore_core::settings::Settings::load(&config, Some(&keystore::config_dir(dev)), dev);
    let fh3 = fh3(dev, &[])?;
    let folders = [std::path::PathBuf::from(&s.azimuth_dir), fh3.folder()];
    let running = || {
        folders
            .iter()
            .filter(|f| !f.as_os_str().is_empty())
            .any(|f| !encore_core::launch::game_processes(f).is_empty())
    };
    let extra = if dev { vec!["--dev".to_string()] } else { Vec::new() };
    selfupdate::restart(&p, &extra, &running, &mut selfupdate::start_prepared).map_err(|e| e.to_string())?;
    match u.kind {
        selfupdate::Kind::App => println!("Encore {} starts once this one has exited", u.version),
        selfupdate::Kind::Installer => println!("started {}; it closes Encore, installs and starts it again", p.path.display()),
        selfupdate::Kind::AppImage => println!("Encore {} took the AppImage's place; it starts when this Encore exits", u.version),
    }
    Ok(())
}

fn avatar_driver(dev: bool, args: &[String]) -> Result<(), String> {
    let mut settings = crate::screens::settings_of(dev);
    if let Some(i) = args.iter().position(|a| a == "--folder") {
        settings.azimuth_dir = args.get(i + 1).ok_or("--folder needs a folder")?.clone();
        settings.save(&paths::config_dir(dev)).map_err(|e| e.to_string())?;
    }
    let loaded = crate::avatar::load(dev, settings.xuid)?;
    let (m, look) = crate::avatar::saved_avatar(dev, settings.xuid)?;
    let failed = std::sync::Mutex::new(None);
    let t = std::time::Instant::now();
    crate::driver::make(dev, loaded.data(), &m, &look, &|msg| {
        println!("{:>6.1} s  {msg:?}", t.elapsed().as_secs_f64());
        if let crate::driver::Msg::Failed(e) = msg {
            *failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
        }
    });
    match failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

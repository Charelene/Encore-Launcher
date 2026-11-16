//! `encore-launcher --cli <command>`: the launcher without a window, for tests, rigs and support.
//!   status   the server's /v1/status and /v1/launcher/config (`ENCORE_API` overrides the channel's server)
//!   key      where this PC's account key is and its public half (never the key itself)
//!   chat     signs in to the chat server and lists the friends (`FH2MP_CHAT_ADDR` + `FH2MP_CHAT_KEY` for a local server)
//!   manifest the newest signed FH2MP release manifest of the channel, verified (dev: the highest tag, pre-releases included)
//!   pins     downloads every pinned FH2 mod release into the cache and checks it (zip, DLL and file hashes)
//!   home     the home page's cards from the server's /v1/home
//!   mods     Forza Horizon 2's mod registry: each mod, and whether it installs with one click, is kept at the launcher's pin, or opens its page

use std::process::ExitCode;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use encore_core::api::Api;
use encore_core::{keystore, paths, realm};
use fh2mp_mtproto::tl::{enums, functions};
use fh2mp_mtproto::{Account, Config, Event, start};

pub fn run(dev: bool, args: &[String]) -> ExitCode {
    let cmd = args.iter().find(|a| !a.starts_with("--")).map(String::as_str).unwrap_or("");
    let result = match cmd {
        "status" => status(dev),
        "key" => key(dev),
        "chat" => chat(dev),
        "manifest" => manifest(dev),
        "pins" => pins(dev),
        "mods" => mods(),
        "home" => home(dev),
        _ => Err("commands: status, key, chat, manifest, pins, mods, home".to_string()),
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
    let realm = realm::pick(dev)?;
    let (key, _) = keystore::load(dev)?.ok_or("no account key on this PC")?;
    let config = paths::config_dir(dev);
    std::fs::create_dir_all(&config).map_err(|e| format!("{}: {e}", config.display()))?;
    let account = Account {
        key,
        device_id: realm::device_id(&config),
    };
    let mut cfg = Config::new(realm.addr.clone(), realm.key.clone());
    cfg.app_version = format!("encore-launcher {}", encore_core::version());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async move {
        let (client, mut ev) = start(cfg, account, None);
        let wait = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                match ev.recv().await {
                    Some(Event::Connected { user, .. }) => return Ok(user),
                    Some(Event::Refused { error }) => return Err(format!("the chat server refused the sign-in: {error}")),
                    Some(Event::SignedOut { reason }) => return Err(format!("signed out: {reason}")),
                    Some(Event::Disconnected { why, .. }) => eprintln!("not connected yet: {why}"),
                    Some(_) => {}
                    None => return Err("the chat session ended".into()),
                }
            }
        });
        let user = match wait.await {
            Ok(r) => r?,
            Err(_) => return Err(format!("no sign-in at {} in 20 s", realm.addr)),
        };
        println!("signed in to the {} chat as {} ({:#x})", realm.name, user.gamertag, user.id);
        let enums::friends::List::List(l) = client.invoke(&functions::friends::Get {}).await.map_err(|e| e.to_string())?;
        println!("{} friends", l.friends.len());
        client.stop();
        Ok(())
    })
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

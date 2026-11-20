//! Save and Exit in the avatar editor makes the avatar the player's Forza Horizon 2 driver. On the thread that made the avatar's
//! pictures and uploaded it (avatar.rs), after both: the avatar exported as the editor shows it, in the colours the player chose
//! (encore_fh2_driver::export::from_editor), the package built from this PC's Forza Horizon 2 (its Mount: media\drivers and media\cars)
//! and Forza Horizon 3 when Encore has it set up or finds it (its female in-car sets; without it every car has the Stig's rig with FH2's
//! own animations), then put into the FH2 Azimuth folder, or kept for the next Play while the game runs there
//! (encore_fh2::avatar_driver). The build runs under catch_unwind; the dash says how it went in toasts, and a failure in a box.

use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use encore_avatar::avatar::Look;
use encore_avatar::editor::data::Data;
use encore_core::azimuth::{self, Ini, Title};
use encore_core::settings::Settings;
use encore_fh2::avatar_driver::{self, Outcome};
use encore_fh2_driver::Games;

/// What the dash hears from a build.
#[derive(Debug, PartialEq)]
pub enum Msg {
    /// It started.
    Making,
    Done(Outcome),
    Failed(String),
}

/// What the rig list's first line says the avatar came from.
const SOURCE: &str = "Encore's avatar editor";

/// One build at a time: a second Save waits for the first, as both write the same folders.
static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What the builds say, for the dash: one channel for the process, as a build outlasts the save that started it and the dash is made
/// again when the settings change.
static SAID: OnceLock<(Sender<Msg>, Mutex<Receiver<Msg>>)> = OnceLock::new();

fn said() -> &'static (Sender<Msg>, Mutex<Receiver<Msg>>) {
    SAID.get_or_init(|| {
        let (tx, rx) = channel();
        (tx, Mutex::new(rx))
    })
}

/// Where a build's word goes.
pub fn sender() -> Sender<Msg> {
    said().0.clone()
}

/// What the builds said since the last look.
pub fn heard() -> Vec<Msg> {
    let rx = said().1.lock().unwrap_or_else(|e| e.into_inner());
    rx.try_iter().collect()
}

/// A game's extracted package: the folder the Azimuth folder's azimuth.ini names for it, else the first one found on this PC.
fn game_dir(azimuth_folder: &Path, title: &Title) -> Option<PathBuf> {
    let named = Ini::read(azimuth_folder)
        .ok()
        .map(|ini| azimuth::title_folder(&ini, title))
        .filter(|w| !w.is_empty())
        .map(|w| azimuth::game_dir(&w));
    named
        .filter(|d| azimuth::is_game_dir(title, d))
        .or_else(|| azimuth::find_game_installs(title).into_iter().map(|(host, _)| host).next())
}

/// The game folders the build reads: FH2's Mount, and FH3's when it has FH3's female driver.
fn games(settings: &Settings, dev: bool) -> Option<Games> {
    let fh3_folder = encore_fh3::play::Fh3::new(settings.clone(), dev, PathBuf::new(), PathBuf::new()).folder();
    let fh2 = game_dir(Path::new(&settings.azimuth_dir), &encore_fh2::TITLE)?.join("Mount");
    let fh3 = game_dir(&fh3_folder, &encore_fh3::TITLE)
        .map(|d| d.join("Mount"))
        .filter(|m| m.join("media").join("drivers").join("female.zip").is_file());
    Some(Games { fh2, fh3 })
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".into())
}

/// The build and the install, for an avatar (`m`, its manifest, and `look`, its colours) the editor's `data` reads.
pub fn build_and_put(data: &Data, m: &[u8], look: &Look, games: &Games, folder: &Path, cache: &Path, dll: &Path) -> Result<Outcome, String> {
    let dll = std::fs::read(dll).map_err(|e| format!("{}: {e}", dll.display()))?;
    let t = Instant::now();
    let export = encore_fh2_driver::export::from_editor(data, m, look)?;
    let exported = t.elapsed();
    let built = encore_fh2_driver::package::build(games, export.avatar()?, SOURCE, &|_, _, _| {})?;
    tracing::info!(target: "avatar", fh2 = %games.fh2.display(), fh3 = ?games.fh3, export_ms = exported.as_millis() as u64,
        build_ms = (t.elapsed() - exported).as_millis() as u64, built = %encore_fh2_driver::package::summary(&built), "avatar_driver.built");
    let running = !encore_core::launch::game_processes(folder).is_empty();
    avatar_driver::put(folder, cache, &built, &dll, running, encore_fh2::pins::EXTRA_OPTIONS.dll_sha256)
}

/// After Save and Exit, on the editor's save thread: the driver made and put in (or kept), `send` told. Nothing when this Encore has
/// no Forza Horizon 2: no Azimuth folder for it, or no game folder.
pub fn make(dev: bool, data: &Data, m: &[u8], look: &Look, send: &dyn Fn(Msg)) {
    if !crate::details::fh2_on() {
        return;
    }
    let settings = crate::screens::settings_of(dev);
    let folder = PathBuf::from(&settings.azimuth_dir);
    if settings.azimuth_dir.is_empty() || !folder.is_dir() {
        tracing::info!(target: "avatar", why = "no Forza Horizon 2 Azimuth folder", "avatar_driver.skipped");
        return;
    }
    let Some(games) = games(&settings, dev) else {
        tracing::info!(target: "avatar", folder = %folder.display(), why = "no Forza Horizon 2 game folder", "avatar_driver.skipped");
        return;
    };
    let Some(dll) = avatar_driver::carried_dll() else {
        tracing::warn!(target: "avatar", why = "this build carries no AvatarDriver.dll", env = avatar_driver::DLL_ENV, "avatar_driver.skipped");
        send(Msg::Failed("this build of Encore has no AvatarDriver.dll".into()));
        return;
    };
    let _one = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    send(Msg::Making);
    let cache = encore_core::paths::cache_dir(dev);
    let r = std::panic::catch_unwind(AssertUnwindSafe(|| build_and_put(data, m, look, &games, &folder, &cache, &dll)))
        .unwrap_or_else(|p| Err(format!("the build stopped: {}", panic_text(p.as_ref()))));
    match r {
        Ok(o) => {
            tracing::info!(target: "avatar", folder = %folder.display(), outcome = ?o, "avatar_driver.done");
            send(Msg::Done(o));
        }
        Err(e) => {
            tracing::warn!(target: "avatar", folder = %folder.display(), error = %e, "avatar_driver.failed");
            send(Msg::Failed(e));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_build_says_waits_for_the_dash_however_often_it_is_made() {
        let tx = sender();
        tx.send(Msg::Making).unwrap();
        sender().send(Msg::Done(Outcome::Listed(14))).unwrap();
        assert_eq!(heard(), vec![Msg::Making, Msg::Done(Outcome::Listed(14))]);
        assert_eq!(heard(), Vec::new());
    }

    #[test]
    fn a_panic_in_the_build_is_its_failure() {
        let r: Result<Outcome, String> = std::panic::catch_unwind(AssertUnwindSafe(|| -> Result<Outcome, String> { panic!("index 3 of 2") }))
            .unwrap_or_else(|p| Err(format!("the build stopped: {}", panic_text(p.as_ref()))));
        assert_eq!(r, Err("the build stopped: index 3 of 2".into()));
        let r: Result<Outcome, String> = std::panic::catch_unwind(AssertUnwindSafe(|| -> Result<Outcome, String> { panic!("{} of {}", 3, 2) }))
            .unwrap_or_else(|p| Err(format!("the build stopped: {}", panic_text(p.as_ref()))));
        assert_eq!(r, Err("the build stopped: 3 of 2".into()));
    }

    #[test]
    fn the_game_folder_is_the_one_azimuth_names() {
        let root = std::env::temp_dir().join(format!("encore-driver-games-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (az, game) = (root.join("Azimuth"), root.join("ForzaHorizon2"));
        std::fs::create_dir_all(game.join("Mount")).unwrap();
        std::fs::create_dir_all(game.join("EmbeddedXvd")).unwrap();
        std::fs::create_dir_all(az.join("data")).unwrap();
        let mut ini = Ini::new_file();
        ini.set(&format!("title-{}", encore_fh2::TITLE.id), "folder", &azimuth::wine_path(&game));
        ini.write(&az).unwrap();
        assert_eq!(game_dir(&az, &encore_fh2::TITLE), Some(azimuth::game_dir(&azimuth::wine_path(&game))));
        let _ = std::fs::remove_dir_all(&root);
    }
}

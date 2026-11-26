//! The avatar editor as a screen (Screen::Avatar): encore_avatar's editor over the whole window, its own loading screen (EditorSplash)
//! from the moment it is opened until the editor is read. Its pack is the avatar pack on the
//! FH2MP mirror (encore_core::x360::AVATAR; `ENCORE_AVATAR_DIR` for a folder on this PC), fetched the first time it opens. The avatar
//! is kept in `<config>/avatar/<xuid>/`: avatar.bin (the 1000-byte manifest) and its .colours, .outfits and .seen. The dash gives the
//! editor the window, the pad as it reads (pad::raw) and its sound out (sound.rs). The Guide still opens over it, and the editor takes
//! no input while it is open. Under Save and Exit's Saving screen the avatar's pictures are rendered into its folder (body.png,
//! head.png), the avatar is uploaded to the account (PUT /v1/me/avatar) when there is one on this PC and made the Forza Horizon 2
//! driver (driver.rs); the screen closes once that is done.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};

use eframe::egui;
use encore_avatar::editor::data::{Data, Paths};
use encore_avatar::editor::pad::State;
use encore_avatar::editor::ui::{App, Done, PadFrom, SPLASH_FILES, SoundTo, Splash, splash_blank};
use encore_avatar::editor::work;
use encore_avatar::pack::Files;
use encore_core::x360::{AVATAR, AVATAR_DIR_ENV, Pack};

/// The window's wgpu renderer, which the editor draws its avatar with: set once from eframe's creation context (dash.rs), as the dash
/// itself is made again when the settings change.
static RENDER: OnceLock<eframe::egui_wgpu::RenderState> = OnceLock::new();

/// Counts the saves whose pictures are written: the dash draws the social page's avatar again when it changes.
pub static PICTURE_VERSION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The player's saved avatar picture (body.png in their avatar folder), as an `Art::tex` name, when there is one.
pub fn body_picture(dev: bool, xuid: u64) -> Option<String> {
    let p = folder(dev, xuid).join("body.png");
    p.is_file().then(|| format!("file:{}", p.display()))
}

pub fn set_render_state(rs: Option<&eframe::egui_wgpu::RenderState>) {
    if let Some(rs) = rs {
        let _ = RENDER.set(rs.clone());
    }
}

/// The avatar pack's files as the editor reads them, names matched without regard to case.
struct PackFiles {
    pack: Pack,
    /// lower-case name -> name
    lower: HashMap<String, String>,
}

impl Files for PackFiles {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.pack.bytes(self.lower.get(&name.to_lowercase())?)
    }
    fn names(&self) -> Vec<String> {
        self.pack.files.keys().cloned().collect()
    }
}

/// Where a player's avatar is kept: `<config>/avatar/<xuid>/` (`local` before an account is signed in).
pub fn folder(dev: bool, xuid: u64) -> PathBuf {
    let who = if xuid == 0 { "local".to_string() } else { xuid.to_string() };
    encore_core::paths::config_dir(dev).join("avatar").join(who)
}

/// The editor's data, read from the pack: made off the UI thread (`load`), the screen from it on the UI thread (`Avatar::new`).
pub struct Loaded(Arc<Data>);

impl Loaded {
    pub fn data(&self) -> &Data {
        &self.0
    }
}

/// The avatar as Save and Exit last wrote it: its manifest (avatar.bin) and the colour variants of its .colours ("record variant"
/// lines), read as the editor reads them when it opens. For `--cli avatar-driver`.
pub fn saved_avatar(dev: bool, xuid: u64) -> Result<(Vec<u8>, encore_avatar::avatar::Look), String> {
    let p = folder(dev, xuid).join("avatar.bin");
    let m = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    if m.len() != encore_avatar::manifest::SIZE {
        return Err(format!("{}: {} bytes, not a manifest", p.display(), m.len()));
    }
    let mut look = encore_avatar::avatar::Look::default();
    for l in std::fs::read_to_string(p.with_extension("bin.colours")).unwrap_or_default().lines() {
        let mut it = l.split_whitespace().filter_map(|v| v.parse::<usize>().ok());
        if let (Some(a), Some(b)) = (it.next(), it.next()) {
            look.palettes.insert(a, b);
        }
    }
    Ok((m, look))
}

/// The pack in the cache (fetched from the mirror where files are missing, every file checked) or `ENCORE_AVATAR_DIR`, and the editor's
/// data read from it, for the avatar of `xuid`. Slow the first time (the pack is about 65 MB): on a thread.
pub fn load(dev: bool, xuid: u64) -> Result<Loaded, String> {
    let pack = AVATAR
        .locate(AVATAR_DIR_ENV, &encore_core::paths::cache_dir(dev), &mut |_, _| {}, &|| false)
        .map_err(|e| e.to_string())?;
    let dir = folder(dev, xuid);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let lower = pack.files.keys().map(|k| (k.to_lowercase(), k.clone())).collect();
    let paths = Paths {
        pack: pack.dir.clone(),
        avatar: dir.join("avatar.bin"),
    };
    let files: Arc<dyn Files> = Arc::new(PackFiles { pack, lower });
    Ok(Loaded(Arc::new(Data::load(paths, files)?)))
}

/// The Encore theme's backdrop under the editor and its loading screen, in place of the 360's green aura (the user's picture, 2026-11-20).
const ENCORE_BACKDROP: &[u8] = include_bytes!("../../../assets/avatar-encore-backdrop.webp");

/// Whether the Encore theme is on: the dash sets it with its theme, and the editor and its splash take the backdrop when it is.
static ENCORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_encore(on: bool) {
    ENCORE.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn encore() -> bool {
    ENCORE.load(std::sync::atomic::Ordering::Relaxed)
}

/// The editor's splash (EditorSplash) from the avatar pack's background.jpg and outerRing.png, fetched on their own ahead of the rest
/// of the pack when they are not on this PC yet (Pinned::first): a first open draws its loading screen while the 65 MB come.
pub fn splash(ctx: &egui::Context, dev: bool) -> Result<Splash, String> {
    let paths = AVATAR
        .first(AVATAR_DIR_ENV, &encore_core::paths::cache_dir(dev), &SPLASH_FILES, &|| false)
        .map_err(|e| e.to_string())?;
    let read = |p: &PathBuf| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let splash = Splash::new(ctx, &read(&paths[0])?, &read(&paths[1])?).ok_or_else(|| "the splash's pictures do not read".to_string())?;
    Ok(if encore() { splash.with_backdrop(ctx, ENCORE_BACKDROP) } else { splash })
}

/// What the editor's loading thread says: the splash once its pictures are here, then what `load` read.
pub enum Msg {
    Splash(Splash),
    Loaded(Result<Loaded, String>),
}

/// The avatar editor screen: its loading screen (the splash) from the moment it is opened, then the editor itself.
pub struct Avatar {
    /// None while the editor's pack is fetched and read.
    app: Option<App>,
    /// What is drawn until then: None before the splash's pictures are here.
    splash: Option<Splash>,
    /// The work on a save (`save`), which the editor's Saving screen stays up for.
    job: Option<std::thread::JoinHandle<()>>,
}

impl Avatar {
    /// The screen before the editor is there: its splash, or its blank until the splash's pictures are here.
    pub fn loading(splash: Option<Splash>) -> Avatar {
        Avatar {
            app: None,
            splash,
            job: None,
        }
    }

    /// The editor on what `load` read, its sound made ready for the dash's output at `rate` and added to it.
    pub fn new(ctx: &egui::Context, loaded: Loaded, rate: u32, gamertag: &str) -> Avatar {
        let mut a = Avatar::loading(None);
        a.open(ctx, loaded, rate, gamertag);
        a
    }

    /// Still the loading screen: the editor is not there yet.
    pub fn is_loading(&self) -> bool {
        self.app.is_none()
    }

    /// The splash's pictures came: the loading screen draws them from now on (one it already has stays, its ring not faded in again).
    pub fn set_splash(&mut self, s: Splash) {
        if self.app.is_none() && self.splash.is_none() {
            self.splash = Some(s);
        }
    }

    /// The editor in place of the loading screen, on what `load` read; its sound made ready for the dash's output at `rate` and added to it.
    pub fn open(&mut self, ctx: &egui::Context, loaded: Loaded, rate: u32, gamertag: &str) {
        let mut app = App::new(ctx, RENDER.get(), loaded.0, None, PadFrom::Host(State::default()), SoundTo::Host { rate });
        app.set_gamertag(gamertag);
        if encore() {
            app.set_backdrop(ctx, ENCORE_BACKDROP);
        }
        crate::sound::add(Some(app.sound()));
        self.app = Some(app);
        self.splash = None;
    }

    /// One frame over `rect` (the whole window): the loading screen, or the editor; `input`: whether the editor takes the pad, the keys
    /// and the mouse (not while the Guide is open). Some once the editor has closed.
    pub fn frame(&mut self, ui: &mut egui::Ui, rect: egui::Rect, input: bool) -> Option<Done> {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let Some(app) = &mut self.app else {
            match &mut self.splash {
                Some(s) => s.frame(&mut child),
                None => splash_blank(&mut child),
            }
            return None;
        };
        app.set_input(input);
        app.set_pad(if input { pad_state(crate::pad::raw()) } else { State::default() });
        app.hold_exit(self.job.as_ref().is_some_and(|j| !j.is_finished()));
        app.frame(&mut child)
    }

    /// Whether Save and Exit wrote the avatar since the last call (the editor's Saving screen is up): time for `save`.
    pub fn take_saved(&mut self) -> bool {
        self.app.as_mut().is_some_and(App::take_saved)
    }

    /// Save and Exit wrote the avatar: on a thread, under the editor's Saving screen (which stays up until this is done), its pictures
    /// (work::portraits) written beside it as body.png and head.png, then the avatar uploaded to the account with its colour lines as
    /// the editor wrote them and the body picture (the upload's result to `tx`; no upload without an account key on this PC), then the
    /// avatar made the Forza Horizon 2 driver (driver.rs; its word to driver::heard).
    pub fn save(&mut self, dev: bool, tx: Sender<crate::account::Done>, wake: impl Fn() + Send + 'static) {
        let Some(app) = &self.app else { return };
        let driver = crate::driver::sender();
        let (m, look) = app.avatar();
        let data = app.data();
        let avatar = data.paths.avatar.clone();
        let Some(dir) = avatar.parent().map(PathBuf::from) else {
            return;
        };
        self.job = Some(std::thread::spawn(move || {
            let (body, head) = work::portraits(&data, &m, &look);
            let (bw, bh) = work::BODY_PICTURE;
            let hs = work::HEAD_PICTURE;
            let body = encore_avatar::png::rgba(bw, bh, &body);
            for (file, png) in [("body.png", body.clone()), ("head.png", encore_avatar::png::rgba(hs, hs, &head))] {
                let p = dir.join(file);
                match std::fs::write(&p, png) {
                    Ok(()) => tracing::info!(target: "avatar", file = %p.display(), "avatar.picture"),
                    Err(e) => tracing::warn!(target: "avatar", file = %p.display(), error = %e, "avatar.picture_failed"),
                }
            }
            PICTURE_VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            wake();
            if crate::account::has_key(dev) {
                let mut colours = avatar.into_os_string();
                colours.push(".colours");
                let job = crate::account::Job::Avatar {
                    manifest: m.clone(),
                    colours: std::fs::read_to_string(PathBuf::from(colours)).unwrap_or_default(),
                    body,
                };
                let _ = tx.send(crate::account::work(job, dev));
                wake();
            }
            crate::driver::make(dev, &data, &m, &look, &|msg| {
                let _ = driver.send(msg);
                wake();
            });
            wake();
        }));
    }
}

/// The editor's sound leaves the dash's output with it.
impl Drop for Avatar {
    fn drop(&mut self) {
        crate::sound::add(None);
    }
}

/// The pad as the editor reads it (its own reader's dead zone of 0.24 on the sticks, triggers 0..1); nothing without a pad.
fn pad_state(raw: Option<crate::pad::Raw>) -> State {
    let Some(r) = raw else { return State::default() };
    let stick = |v: i16| {
        let v = v as f32 / 32767.0;
        if v.abs() < 0.24 { 0.0 } else { v.clamp(-1.0, 1.0) }
    };
    State {
        buttons: r.buttons,
        lt: r.lt as f32 / 255.0,
        rt: r.rt as f32 / 255.0,
        lx: stick(r.lx),
        ly: stick(r.ly),
        rx: stick(r.rx),
        ry: stick(r.ry),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pad_reaches_the_editor_as_its_own_reader_gave_it() {
        let s = pad_state(Some(crate::pad::Raw {
            buttons: crate::pad::bits::A | crate::pad::bits::LB,
            lx: 32767,
            ly: -7000,
            rx: -32768,
            ry: 0,
            lt: 255,
            rt: 0,
        }));
        assert_eq!(s.buttons, encore_avatar::editor::pad::A | encore_avatar::editor::pad::LB);
        assert_eq!(
            (s.lx, s.ly, s.rx, s.lt),
            (1.0, 0.0, -1.0, 1.0),
            "the dead zone and the ends as the editor's reader has them"
        );
        assert_eq!(pad_state(None).buttons, 0);
    }

    #[test]
    fn each_account_keeps_its_own_avatar() {
        assert!(folder(false, 0x0009_0000_0000_0001).ends_with("avatar/2533274790395905"));
        assert!(folder(false, 0).ends_with("avatar/local"));
    }
}

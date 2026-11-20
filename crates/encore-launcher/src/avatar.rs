//! The avatar editor as a screen (Screen::Avatar): encore_avatar's editor over the whole window. Its pack is the avatar pack on the
//! FH2MP mirror (encore_core::x360::AVATAR; `ENCORE_AVATAR_DIR` for a folder on this PC), fetched the first time it opens. The avatar
//! is kept in `<config>/avatar/<xuid>/`: avatar.bin (the 1000-byte manifest) and its .colours, .outfits and .seen. The dash gives the
//! editor the window, the pad as it reads (pad::raw) and its sound out (sound.rs). The Guide still opens over it, and the editor takes
//! no input while it is open. Save and Exit closes the screen, renders the avatar's pictures into its folder (body.png, head.png) and
//! uploads the avatar to the account (PUT /v1/me/avatar) when there is one on this PC, then makes it the Forza Horizon 2 driver (driver.rs).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};

use eframe::egui;
use encore_avatar::editor::data::{Data, Paths};
use encore_avatar::editor::pad::State;
use encore_avatar::editor::ui::{App, Done, PadFrom, SoundTo};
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

pub struct Avatar {
    app: App,
}

impl Avatar {
    /// The editor on what `load` read, its sound made ready for the dash's output at `rate` and added to it.
    pub fn new(ctx: &egui::Context, loaded: Loaded, rate: u32) -> Avatar {
        let app = App::new(ctx, RENDER.get(), loaded.0, None, PadFrom::Host(State::default()), SoundTo::Host { rate });
        crate::sound::add(Some(app.sound()));
        Avatar { app }
    }

    /// One frame of the editor over `rect` (the whole window); `input`: whether it takes the pad, the keys and the mouse (not while the
    /// Guide is open). Some once it has closed.
    pub fn frame(&mut self, ui: &mut egui::Ui, rect: egui::Rect, input: bool) -> Option<Done> {
        self.app.set_input(input);
        self.app.set_pad(if input { pad_state(crate::pad::raw()) } else { State::default() });
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        self.app.frame(&mut child)
    }

    /// After Save and Exit, on a thread: the avatar's pictures (work::portraits) written beside it as body.png and head.png, then the
    /// avatar uploaded to the account with its colour lines as the editor wrote them and the body picture (the upload's result to `tx`;
    /// no upload without an account key on this PC), then the avatar made the Forza Horizon 2 driver (driver.rs; its word to
    /// driver::heard).
    pub fn saved(&self, dev: bool, tx: Sender<crate::account::Done>, wake: impl Fn() + Send + 'static) {
        let driver = crate::driver::sender();
        let (m, look) = self.app.avatar();
        let data = self.app.data();
        let avatar = data.paths.avatar.clone();
        let Some(dir) = avatar.parent().map(PathBuf::from) else {
            return;
        };
        std::thread::spawn(move || {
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
        });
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

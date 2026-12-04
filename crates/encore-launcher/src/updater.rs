//! Encore's own update, whichever dash shows (the 360 one or the Xbox One one): a thread checks Encore's releases
//! (encore-core selfupdate.rs) at start and every six hours (15 minutes after a check or download that failed: offline at start, GitHub
//! down), and gets a newer version ready without a press, Battle.net's way. Installed
//! by Setup, a ready version is already where the stub starts it, so the next start runs it even without Restart to Update; the 360
//! dash's Update Encore row shows the download and restarts into it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use encore_core::selfupdate::{self, InstallError, Prepared};

/// How often a running Encore looks again.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How soon after a round that failed.
const RETRY: Duration = Duration::from_secs(15 * 60);

/// Where Encore's update is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    /// Nothing newer (or not looked yet).
    #[default]
    None,
    Downloading {
        version: String,
        percent: u64,
    },
    /// In place: a restart (or the next start, in Setup's layout) runs it.
    Ready(Prepared),
    Failed {
        version: String,
        error: String,
    },
}

/// The update's status, shared by the thread and the dash.
#[derive(Clone, Default)]
pub struct Updater(Arc<Mutex<Status>>);

impl Updater {
    /// Starts the thread (`dev`: the dev launcher's channel and cache); `wake` repaints the window when the status moves.
    pub fn start(dev: bool, wake: egui::Context) -> Updater {
        let u = Updater::default();
        let me = u.clone();
        let spawned = std::thread::Builder::new().name("encore-update".into()).spawn(move || {
            loop {
                let done = me.round(dev, &wake);
                std::thread::sleep(if done { EVERY } else { RETRY });
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(target: "update", error = %e, "update.thread_not_started");
        }
        u
    }

    pub fn status(&self) -> Status {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, s: Status, wake: &egui::Context) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = s;
        wake.request_repaint();
    }

    /// One check, and the newer version made ready. -> false when the check or the download failed (tried again sooner).
    fn round(&self, dev: bool, wake: &egui::Context) -> bool {
        let feed = selfupdate::feed();
        let u = match selfupdate::check_saved(&feed, dev, encore_core::VERSION) {
            Ok(Some(u)) => u,
            Ok(None) => return true,
            Err(e) => {
                tracing::info!(target: "update", error = %e, then = "again in 15 minutes", "update.check_failed");
                return false;
            }
        };
        if matches!(self.status(), Status::Ready(p) if p.update.version == u.version) {
            return true;
        }
        let version = u.version.clone();
        self.set(
            Status::Downloading {
                version: version.clone(),
                percent: 0,
            },
            wake,
        );
        let cache = encore_core::paths::cache_dir(dev).join("encore");
        let place = selfupdate::place(u.kind);
        let mut last = 0;
        let r = selfupdate::prepare(
            &feed,
            &u,
            &cache,
            place.as_deref(),
            &mut |done, total| {
                let percent = (done * 100).checked_div(total).unwrap_or(0);
                if percent != last {
                    last = percent;
                    self.set(
                        Status::Downloading {
                            version: version.clone(),
                            percent,
                        },
                        wake,
                    );
                }
            },
            &|| false,
        );
        let done = r.is_ok();
        self.set(
            match r {
                Ok(p) => Status::Ready(p),
                Err(e) => Status::Failed {
                    version,
                    error: e.to_string(),
                },
            },
            wake,
        );
        done
    }

    /// Restarts into the ready version (selfupdate::restart): the caller closes the window next. Not while `game_running`.
    pub fn restart(&self, dev: bool, game_running: &dyn Fn() -> bool) -> Result<(), InstallError> {
        let Status::Ready(p) = self.status() else {
            return Err(InstallError::Start("no update is ready".into()));
        };
        let extra = if dev { vec!["--dev".to_string()] } else { Vec::new() };
        selfupdate::restart(&p, &extra, game_running, &mut selfupdate::start_prepared)
    }
}

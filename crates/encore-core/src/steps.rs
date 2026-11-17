//! What Play is doing, for whoever shows it: each step as it begins, how far a download is, and whether the player cancelled. The game
//! packs call it from their Play; the window shows it (encore-launcher progress.rs). The default does nothing and is never cancelled.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The steps of a Play, in the order the packs take them (not every game has every one).
pub const AZIMUTH: &str = "azimuth";
pub const SERVER: &str = "server";
pub const SHIM: &str = "shim";
pub const ADDONS: &str = "addons";
/// Linux: the Proton prefix gets Microsoft's shader compiler (linux.rs `ensure_prefix`).
pub const PROTON: &str = "proton";
pub const SIGN_IN: &str = "signin";
pub const CARS: &str = "cars";
pub const STARTING: &str = "starting";

type StepFn = Arc<dyn Fn(&'static str) + Send + Sync>;
type BytesFn = Arc<dyn Fn(u64, u64) + Send + Sync>;

#[derive(Clone)]
pub struct Steps {
    step: StepFn,
    bytes: BytesFn,
    cancel: Arc<AtomicBool>,
}

impl Default for Steps {
    fn default() -> Steps {
        Steps {
            step: Arc::new(|_| {}),
            bytes: Arc::new(|_, _| {}),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Steps {
    /// `step` hears each step as it begins, `bytes` each download's (done, total); `cancel` set means the player cancelled.
    pub fn new(
        step: impl Fn(&'static str) + Send + Sync + 'static,
        bytes: impl Fn(u64, u64) + Send + Sync + 'static,
        cancel: Arc<AtomicBool>,
    ) -> Steps {
        Steps {
            step: Arc::new(step),
            bytes: Arc::new(bytes),
            cancel,
        }
    }

    pub fn begin(&self, id: &'static str) {
        (self.step)(id)
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// A download's progress callback.
    pub fn progress(&self) -> impl FnMut(u64, u64) + use<> {
        let b = self.bytes.clone();
        move |d, t| b(d, t)
    }

    /// A download's cancel check.
    pub fn cancel_check(&self) -> impl Fn() -> bool + use<> {
        let c = self.cancel.clone();
        move || c.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn steps_reach_the_listener_and_cancelling_is_seen_by_every_copy() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let cancel = Arc::new(AtomicBool::new(false));
        let s = {
            let seen = seen.clone();
            Steps::new(move |id| seen.lock().unwrap().push(id), |_, _| {}, cancel.clone())
        };
        let copy = s.clone();
        s.begin(AZIMUTH);
        copy.begin(SIGN_IN);
        assert_eq!(*seen.lock().unwrap(), [AZIMUTH, SIGN_IN]);
        let check = copy.cancel_check();
        assert!(!s.cancelled() && !check());
        cancel.store(true, Ordering::Relaxed);
        assert!(s.cancelled() && copy.cancelled() && check());
        assert!(!Steps::default().cancelled());
    }
}

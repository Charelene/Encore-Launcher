//! Encore Launcher's core: everything the launcher does that is neither drawing nor about one game. The game packs (`encore-fh2`) and the
//! window (`encore-launcher`) build on it; nothing here names a game.

pub mod activity;
pub mod api;
pub mod azimuth;
pub mod azimuth_install;
pub mod chat;
pub mod community;
pub mod crashreport;
pub mod crossover;
pub mod discord;
pub mod dm;
pub mod dmstore;
pub mod download;
pub mod fh2mp_lobbies;
pub mod garage;
pub mod guide_look;
pub mod home;
pub mod hotfix;
pub mod i18n;
pub mod identity;
pub mod images;
pub mod instance;
pub mod itch;
pub mod keystore;
pub mod launch;
pub mod link_wire;
pub mod linux;
pub mod lobbies;
pub mod logs;
pub mod manifest;
pub mod markdown;
pub mod memguard;
pub mod mods;
pub mod mtbridge;
pub mod paths;
pub mod prereq;
pub mod realm;
pub mod relay;
pub mod saves;
pub mod selfupdate;
pub mod session;
pub mod settings;
pub mod steps;
pub mod tunnel;
pub mod version;
pub mod warnings;
pub mod x360;

/// This launcher's version, as the server compares it with minLauncher.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The version this build announces: debug builds add `-debug`, which the server never refuses (native/internal/lsp/launcher.go).
pub fn version() -> String {
    if cfg!(debug_assertions) {
        format!("{VERSION}-debug")
    } else {
        VERSION.to_string()
    }
}

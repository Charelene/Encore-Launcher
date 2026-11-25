//! Forza Horizon 2 for Encore Launcher: everything that names FH2. Ported from the FH2MP launcher (FH2MP launcher/fh2mp_launcher:
//! constants.py, shim.py, gamedb.py and the FH2 half of core.py) in P1.

/// The game's name as the launcher shows it.
pub const NAME: &str = "Forza Horizon 2";
/// FH2's title in Azimuth's `data/azimuth.ini` (`[title-1a96545b]`; azimuth.py GAME_ID).
pub const AZIMUTH_TITLE: &str = "1a96545b";
/// The package identity in the game folder's `Mount/AppxManifest.xml` (FH3 1.0.125.0 is "Opus" with the same exe name, #470).
pub const PACKAGE: &str = "Anthem";

pub mod achievements;
pub mod activity;
pub mod addons;
pub mod avatar_driver;
pub mod extra;
pub mod gamedb;
pub mod lightbars;
pub mod modlayout;
pub mod pins;
pub mod plates;
pub mod play;
pub mod shim;
pub mod upstream;

/// FH2 as Azimuth knows it.
pub const TITLE: encore_core::azimuth::Title = encore_core::azimuth::Title {
    id: AZIMUTH_TITLE,
    name: NAME,
    package: PACKAGE,
    exe: "forza_durango_release_final.exe",
};
/// Its save folder name (data/titles/<id>).
pub const TITLE_DIR: &str = "1A96545B";

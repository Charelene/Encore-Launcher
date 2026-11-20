//! FH2 Avatar Driver's build in Rust: an Xbox 360 avatar as the player's Forza Horizon 2 driver (Azimuth + FH2
//! Extra Options' Player Character + AvatarDriver.dll on the FH2 Mod Platform), made from the player's own game
//! files. A port of avd (avd/*.go), with the three pieces avd ran from outside replaced: Granny's decompressor
//! (granny::oodle1, from the decompiled exe), BC encoding (block_compression) and the Durango tiling (durango).

pub mod anim;
pub mod avatar;
pub mod cars;
pub mod durango;
pub mod export;
pub mod granny;
pub mod grub;
pub mod img;
pub mod install;
pub mod math;
pub mod model;
pub mod mtpr;
pub mod package;
pub mod rig;
pub mod swatch;
pub mod synth;
pub mod texture;
pub mod verify;
pub mod zipr;
pub mod zipw;

use std::path::{Path, PathBuf};

/// Where the games' files are: the folders that hold `media\` (FH2's `Mount`, FH3's `FH3\Mount`).
#[derive(Clone, Debug)]
pub struct Games {
    pub fh2: PathBuf,
    /// FH3, when installed: its female in-car sets. Without it every car takes FH2's own set on the Stig's rig.
    pub fh3: Option<PathBuf>,
}

impl Games {
    pub fn fh2_drivers(&self) -> PathBuf {
        self.fh2.join("media").join("drivers")
    }
    pub fn fh2_cars(&self) -> PathBuf {
        self.fh2.join("media").join("cars")
    }
    pub fn fh3_drivers(&self) -> Option<PathBuf> {
        self.fh3.as_ref().map(|p| p.join("media").join("drivers"))
    }
    pub fn fh3_cars(&self) -> Option<PathBuf> {
        self.fh3.as_ref().map(|p| p.join("media").join("cars"))
    }
    /// This PC's copies (the defaults of the tools).
    pub fn this_pc() -> Games {
        let fh3 = PathBuf::from(r"S:\Forza\Games\Forza Horizon 3\FH3\Mount");
        Games {
            fh2: PathBuf::from(r"S:\Forza\Games\ForzaHorizon2\Mount"),
            fh3: fh3.join("media").exists().then_some(fh3),
        }
    }
}

pub fn spec(zip: &Path, member: &str) -> String {
    format!("{}::{member}", zip.display())
}

/// The threads the build runs on: every core but one, so the window it runs behind keeps drawing. Outputs do not depend on it (every
/// row and texture block is worked out on its own).
pub fn workers() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .saturating_sub(1)
        .max(1)
}

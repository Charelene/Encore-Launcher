//! The avatar editor, in the manner of the Xbox 360 dashboard's (2.0.17559): its screens (ui), what it loads from the avatar pack
//! (data), the avatar being edited (edit), the GPU renderer (gpu), the start screen's lineup (lineup), its stage and camera (stage),
//! the CPU renderer and its workers (work), its sounds (audio) and the controller (pad). avedit (src/avedit/main.rs) hosts it in a
//! window of its own; the launcher hosts it as a screen.

pub mod audio;
pub mod data;
pub mod edit;
pub mod gpu;
pub mod lineup;
pub mod pad;
pub mod stage;
pub mod ui;
pub mod work;

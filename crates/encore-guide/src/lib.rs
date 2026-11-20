//! The in-game Guide in Encore's dash: the Guide of FH2MPGuide.dll (guide/, C++ with Dear ImGui), compiled into Encore from the same
//! sources (build.rs) and hosted by guide/src/dash_host.cpp instead of the game's overlay. The Guide draws as it does in the game; Encore
//! paints its lists in its own window (egui), passes its pad and keys, gives it the session it is signed in with, the chat link it
//! serves and the faces it draws in, makes its requests to the server with the launcher's own HTTP client (encore_core::api), and does
//! what the Guide asks of the dash (`DashCommand`). One Guide per process. Windows and Linux.

mod host;
pub use host::*;

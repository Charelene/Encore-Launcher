# FH2 Mod Platform (third-party)

[FH2 Mod Platform](https://github.com/Trinculo54/fh2-mod-platform) by **Trinculo54**, MIT License (see `LICENSE` in this folder).

| File | What |
|---|---|
| `fh2mod.h` | The platform's API header from release v2.8.0 (API 9), which AvatarDriver.dll was first built and tested in the game with. The platform loads mods of older API versions; the Guide builds against its own, newer copy (`guide/third_party/fh2-mod-platform`). |
| `LICENSE` | The platform's MIT licence. It applies to `fh2mod.h` (and to the platform DLL, which Encore downloads from the author's release, pinned in `crates/encore-fh2/src/pins.rs`). |
| `VERSION` | The platform release this header is from. |

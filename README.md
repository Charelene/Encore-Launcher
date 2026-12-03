![en-core (n), /ˈɑːnkɔːr/: an extra short performance given at the end of a concert or other performance; a request for this made by an audience calling out](assets/encore.webp)

[![Crowdin](https://badges.crowdin.net/encore-launcher/localized.svg)](https://crowdin.com/project/encore-launcher)

# Encore Launcher

One launcher for the Forza games served by the FH2MP service, with the look of the Xbox 360 dashboard. Written in Rust (egui). It also
carries the in-game Guide (`FH2MPGuide.dll`) and the FH2MP chat client (MTProto 2.0 on the service's own schema).

Forza Horizon 2 is the game it starts today; Forza Horizon 3 has its Play steps (`--cli fh3-play`) and comes to the dash next; Forza Horizon and
Forza Motorsport 4, 5 and 6 are listed as not available.

## Layout

- `crates/encore-core/`: everything that is neither drawing nor about one game: the account key, the service's HTTP API, the folders,
  the chat server realms. Names no game.
- `crates/encore-fh2/`: Forza Horizon 2: the pinned mods, the FH2MP shim, the car database, the session hand-over, the Play checklist.
- `crates/encore-fh3/`: Forza Horizon 3: the FH3MP pack from the signed releases of Charelene/FH3MP, the shim's settings, the save
  profile, the relay of the game's UDP and the Play checklist. FH3 needs an Azimuth folder of its own (FH2's mod platform is a DWrite.dll
  as well).
- `crates/encore-launcher/`: the program (`encore-launcher`): the dash, the in-game Guide's chat link (`chatlink.rs`, chat link v2 of
  `encore-core::link_wire`: the Guide's conversations and posts through Encore, so DM keys stay in Encore), and `--cli` for tests, rigs
  and support.
- `crates/encore-guide/`: the in-game Guide in the dash (Windows and Linux): `guide/`'s C++ compiled into Encore from the same sources as
  FH2MPGuide.dll and hosted by `guide/src/dash_host.cpp` instead of the game's overlay; the dash paints its Dear ImGui lists with egui
  and gives it the session and the chat link (`cargo run -p encore-guide --example shot -- out.png friends` draws it on its own).
- `crates/encore-avatar/`: the Xbox 360 Avatar Editor (dashboard 2.0.17559), carried from Encore-AvatarEditor with its history:
  `avdump` reads the avatar's files from a dump (and exports an avatar as a driver model's source), `avedit` is the editor, and
  `verify-scenes` and `audit` check it against the console's scenes (`AUDIT.md`).
- `crates/encore-fh2-driver/`: the player's avatar as their Forza Horizon 2 driver, carried from FH2-AvatarDriver (its `rust/`): the
  avatar exported from the editor's data, the Extra Options package built from the game's own driver rigs and in-car animations (Granny
  files, BC4/BC5/BC7 textures in the Xbox One's tiling, the car list), and its install into the FH2 Azimuth folder. Save and Exit in the
  avatar editor runs it (`encore-launcher/src/driver.rs`, `encore-fh2/src/avatar_driver.rs`). `fh2driver` and `xgcheck` are its
  development checks against FH2-AvatarDriver's Go build and this PC's `xg.dll`; they are not shipped.
- `avatar-driver/`: `AvatarDriver.dll` (C, a FH2 Mod Platform mod), which poses the avatar in the car, carried from FH2-AvatarDriver
  (its `mod/`); `avatar-driver/build.sh` builds it, and `build.sh test` holds its pose code to `encore-fh2-driver`'s. Encore's release
  builds it, the Signer signs it with Encore's exes, Setup and the zips put it beside the app (the AppImage in `usr/lib/encore/`), and Save
  installs it with the package (`ENCORE_AVATAR_DRIVER_DLL` names another).
- `crates/encore-stub/`: `Encore.exe` as installed on Windows: it starts the newest healthy version under `versions\<version>\`, and the
  previous one when a new version fails before its first frame. Updates go into `versions\` while Encore runs; the stub itself changes
  only with Setup.
- `crates/encore-version/`: version strings as every Encore product compares them (no dependencies, for the stub).
- `crates/encore-winres/`: build helper, the Windows icon and version block of Encore's exes.
- `crates/fh2mp-tl/`, `crates/fh2mp-mtproto/`: the chat schema's Rust types and the MTProto 2.0 client, carried from FH2MP's `client/`
  with their history. The chat itself (session, friends, presence, club chat) is `encore-core::chat`; the dash draws it.
- `proto/fh2mp.tl`, `testdata/`: copies of FH2MP's chat schema and cross-language vectors at the commit in `proto/FH2MP_COMMIT`. FH2MP's
  copies are the masters (the server owns the schema); `release/ci.sh interop` checks that the copies match.
  `testdata/fh3mp-encore-update/` is a manifest made by FH3MP's release tool (`fh3mp-release manifest -encore`, a test key).
- `guide/`: the in-game Guide (C++, Dear ImGui), carried from FH2MP's `guide/` with its history; `guide/build.sh` builds it. It holds
  Trinculo54's line (the 360 Guide's skin, geometry and pages, Settings > Notifications, the Xbox One layout; FH2MP #471 #473 #484),
  merged from branch `guide-xbox-one`. The Guide lives only here from Encore 2.1.0 and FH2MP 1.5.0 on: Encore's release builds
  `FH2MPGuide.dll`, the Signer signs it with Encore's exes, Setup and the zips put it beside the app (the AppImage in
  `usr/lib/encore/`), and Play installs it into the Azimuth folder's `fh2-mods` in place of any Guide a shim package brought
  (`encore-fh2/src/shim.rs` `carried_guide`, `install_guide`; `ENCORE_GUIDE_DLL` names another). Its Xbox 360 theme plays the 360
  Guide's own sounds, which Play puts into `data\bin\guide-360` from the FH2MP mirror (`pins.rs` `GUIDE_360`).
- `release/ci.sh`: the checks, by lane (`rust`, `guide`, `interop`). `.github/workflows/ci.yml` runs every lane once a pull request is
  ready for review, on each push to it after that, and on pushes to `main` (a draft runs nothing): `rust` on Windows and on Linux, `guide`
  and `interop` on Windows. Every test runs once, in the `rust` lane's one `cargo test --workspace`; its chat client tests run against the
  Go test server, which the lane builds from FH2MP (FH2MP_SRC, Go). `interop` only compares the files copied from FH2MP.
- `packaging/windows/`: the Windows installer (Inno Setup 6, `encore.iss`) and its build script (`build.ps1`).
- `packaging/linux/`: the Linux AppImage's build script (`build-appimage.sh`).
- `assets/`: the logo (`fh2mp-color-E.svg`, `.png`) and the exe's icon `encore.ico`, made from the SVG by `tools/icon`
  (`cargo run -p encore-icon -- assets/fh2mp-color-E.svg assets/encore.ico`).
- `assets-xb1/`, `scratch/` (not in git): files unpacked from console software (never committed) and working files.

## Building

Rust (stable, `x86_64-pc-windows-gnu` with MSYS2's mingw64 on Windows) and, for the Guide, MSYS2 mingw64 `g++` and `opus`
(`pacman -S mingw-w64-x86_64-gcc mingw-w64-x86_64-opus`).

```
cargo build --workspace
bash guide/build.sh
bash avatar-driver/build.sh
bash release/ci.sh rust guide interop
```

`interop` needs Go and an FH2MP checkout (`FH2MP_SRC`, default `../FH2MP`).

The Windows installer `dist/EncoreSetup-<version>.exe`, the update zip `Encore-<version>-windows-x64.zip` and the portable zip
`Encore-<version>-windows-x64-portable.zip` need Inno Setup 6 (`winget install JRSoftware.InnoSetup`); the script builds the Guide
with MSYS2's bash:

```
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
```

On Linux (x86_64): Rust, a C and C++ compiler (g++ builds the Guide; with libstdc++.a it is linked in), pkg-config and ALSA's headers
(`apt install build-essential pkg-config libasound2-dev`, or `dnf install gcc gcc-c++ libstdc++-static pkgconf alsa-lib-devel`).
The AppImage `dist/Encore-<version>-x86_64.AppImage` also needs curl: the script downloads
the pinned appimagetool and AppImage runtime and checks their SHA-256 first. Build it on Ubuntu 22.04 (glibc 2.35), whose glibc is the
oldest the AppImage then starts on; the script prints the one it needs (`GLIBC_MAX=2.35` makes a newer one fail it, as release.yml
does). It carries the Guide: `GUIDE_DLL=<FH2MPGuide.dll>`, else `guide/build/FH2MPGuide.dll`, and AvatarDriver.dll:
`AVATAR_DRIVER_DLL=<AvatarDriver.dll>`, else `avatar-driver/build/AvatarDriver.dll` (release.yml hands it the Windows job's of both).

```
GUIDE_DLL=<path to FH2MPGuide.dll> AVATAR_DRIVER_DLL=<path to AvatarDriver.dll> bash packaging/linux/build-appimage.sh
```

## Running

```
encore-launcher                      the dash
encore-launcher --dev                the dev launcher: its own settings, the test server
encore-launcher --cli version        this build's version, the Guide and AvatarDriver.dll it carries (nothing else: no display, network or keyring)
encore-launcher --cli status         the server's status and launcher config
encore-launcher --cli key            where this PC's account key is, and its public half
encore-launcher --cli chat           signs in to the chat server and lists the friends and the club
encore-launcher --cli setup          the Forza Horizon 2 setup, as a support request starts with it
encore-launcher --cli session        every Play step up to starting the game (`--folder`, `--key-file` for a rig)
encore-launcher --cli self-update    a newer Encore from its releases: made ready and restarted into (`--check`, `--prepare`)
encore-launcher --cli release-key    the public key this build trusts for its updates
encore-launcher --cli avatar-driver  the avatar on this PC made the Forza Horizon 2 driver, as Save and Exit does (`--folder`)
encore-launcher --screenshot a.png   draws the dash once and saves it
encore-launcher --xb1               the Xbox One-style dash (or "dash": "xb1" in settings.json)
```

One dash runs per channel (the dev launcher is a channel of its own): starting it again brings the running one to the front.
Encore updates itself from its own releases (Charelene/Encore, the manifest signed by the Signer with Encore's key; Settings > System >
Update Encore, then Restart to Update): Windows as Setup installs it from the `encore-app` entry (`Encore-<version>-windows-x64.zip`,
unpacked into `versions\<version>\` beside the stub), other Windows copies from the `encore` entry (the installer), the Linux AppImage
from its `encore-linux` entry (`Encore-<version>-x86_64.AppImage`, which takes the old AppImage's place under its path and name).
That needs Encore's release key in the build (`selfupdate.rs` `RELEASE_PUBKEY_B64`). A build without it (2.1.0) reads the FH3MP
releases, as 2.0.x did: their `encore` entry (Setup, also for an Encore in Setup's layout or a portable folder, which Setup installs
into with `/DIR`) and `encore-linux` entry, checked with FH3MP's release key, the newest tag kept under 2.0.x's `encore:<channel>`.

Encore 2.1.0 replaces the FH2MP launcher (FH2MP 1.5.0's signed manifest names Encore's files as that launcher's update): Setup
uninstalls an installed FH2MP launcher and starts Encore when that launcher's updater ran it; the portable zip, copied over a portable
FH2MP launcher's folder, makes its `fh2mp-launcher.exe` Encore's stub; an FH2MP launcher AppImage becomes Encore's under its own
name. On its first start Encore takes the FH2MP launcher's settings (the Azimuth folder, the account, Forza Horizon 2's settings; not
its Proton or prefix), and the account key is the same one.

On Linux the games start through Proton: the player's choice in Settings > System > Proton, else Valve's newest stable Proton from
Steam (then Proton Experimental, then any other); in the prefix chosen there, else Encore's own (`~/.local/share/encore/prefix`), never
the FH2MP launcher's or a Steam shortcut's. Azimuth is given the game's folder as its `Z:\` path, which every prefix sees; a `C:\` path
the FH2MP launcher wrote for a game inside a Steam prefix becomes that folder's `Z:\` path at Play, and nothing moves. Play puts
Microsoft's shader compiler into the prefix the first time (Wine's own does not compile Azimuth's shaders). Started from the AppImage,
Encore adds itself to the application menu (`~/.local/share/applications/encore.desktop`). The dash takes the first gamepad among
`/dev/input/event*`, which systemd's uaccess rule lets the player read. On a Steam Deck, Steam holds the built-in controls while it runs
and gives a pad only to what it starts: add Encore to Steam as a non-Steam game and start it from there.

On macOS (Apple silicon) the games start through CrossOver, which the player installs: in a bottle of Encore's own (`Encore`, made
with CrossOver's `cxbottle` the first time Play needs it) that uses Apple's D3DMetal, tells x86-64 programs that the Mac has AVX
(Rosetta 2), and has Azimuth's DLL overrides and Microsoft's shader compiler (`encore-core/src/crossover.rs`). `--cli crossover`
makes it without starting the game. `bash release/mac.sh` builds Encore on a build Mac over SSH.
On the 360-style dash, A on a tile of the settings page opens its settings, as the 360's System Settings looks; Exit closes the
launcher. Both dashes change the same settings, and picking the other Dashboard in either one switches to it at once. The Xbox One-style dash has Home and Settings (A on Home's Settings tile): Settings' pages change the launcher's own settings and save them
to settings.json as they change. It plays the console's UI sounds (Focus, Invoke, GoBack, DashLoad) when they are in `xb1-sounds/` in the
settings folder, as
DashXB1Native's `tools/sounds_build.py` writes them (`<name>.raw`, 16-bit mono 48 kHz). They come from a console dump and are not shipped;
without them the dash is silent.

The 360-style dash plays the player's own notification sound for every notification it shows and every regular achievement toast, in
place of the pack's NotifyPopup and of the downloaded achievement sound: a stereo NotifyPopup saved as `sounds/NotifyPopup_stereo.wav` in
the settings folder (`%APPDATA%\Encore\sounds`, the dev launcher's `%APPDATA%\Encore-Dev\sounds`). It is a WAV file (PCM of 8, 16, 24 or
32 bits or 32-bit float, any rate, mono or stereo), the player's own and not shipped; a file that is missing or does not read leaves the
sound as it was.

Encore keeps its settings in `%APPDATA%\Encore` (`~/.config/encore`); `ENCORE_HOME` puts everything in one folder. `ENCORE_NO_GAMEPAD=1` (or the FH2MP launcher's
`FH2MP_NO_GAMEPAD=1`) turns the gamepad off. The account
key stays where the FH2MP launcher keeps it (the system keyring, service `fh2mp-launcher`), so both launchers use the same account. The chat's own keys
(this PC's chat device key and the key its direct-message history is sealed with) stay on this PC, under the keyring service `fh2mp-chat`.

## Credits

- The Forza Horizon 2 mods FH2MP pins, which Encore installs and lists on Game Details > mods with their authors and licences
  (`encore-fh2/src/pins.rs`, `addons.rs`, `modpage.rs`): FH2 Mod Platform by Trinculo54 (MIT), FH2 Extra Options by RokkuDayo (GPL-3.0),
  HonkHonk by suderek22 (GPL-3.0), FH2 ANNA by qiangqiang101 (MIT), Achievements by Trinculo54 (GPL-3.0), NitroSystem and Underglow by
  qiangqiang101 (MIT), PoliceLightbars by suderek22 (MIT), QuickChat by Trinculo54 (GPL-3.0; only its fh2-mods\QuickChat.dll is taken from
  the zip). Each is downloaded from its author's GitHub release (or the FH2MP mirror's
  copy of that file). PoliceLightbars' car pack is installed as an FH2 Extra Options mod (`encore-fh2/src/lightbars.rs`): each car's
  files that differ from the player's own game, and the release's DLL.
- The avatar as the Forza Horizon 2 driver (`crates/encore-fh2-driver`, `avatar-driver/`) stands on: FH2 Extra Options by RokkuDayo,
  whose Player Character option and package format (`mod.json`, `database.json`) carry the driver (its options file's layout, field
  names and defaults were read off a copy of EO 0.6.1's `winmm.dll`: `install.rs`); the FH2 Mod Platform by Trinculo54, whose mod
  `AvatarDriver.dll` is, built on its API header (MIT, `avatar-driver/third_party/fh2-mod-platform`); and Body Type Two
  (FH2-BodyTypeTwo, FH3's female drivers in FH2), whose driver-load hook and animation-folder swap the DLL uses, and whose Granny reader,
  pose tables, model, texture (`grub`, `swatch`) and material (`mtpr`) code, wristband fit and FH3 animation pack rules the crate ports.
- block_compression by Nils Hasenbanck (MIT), a Rust port of Intel's ISPC Texture Compressor kernels (Intel, MIT): the driver's BC4, BC5
  and BC7 textures (`encore-fh2-driver/src/texture.rs`).
- The Go Authors' math package (BSD-3-Clause, `crates/encore-fh2-driver/third_party/go/LICENSE`; atan and sin from Stephen L. Moshier's
  Cephes Math Library): `encore-fh2-driver/src/math.rs` carries its atan2, sin, cos, hypot, max and min, so the build matches
  FH2-AvatarDriver's Go build bit for bit. Setup, the portable zip and the AppImage carry the licence.
- Granny 2.9.20.1 by RAD Game Tools, the runtime inside Forza Horizon 2's exe: the crate's Oodle1 (and Oodle0) decompressor and its
  sampling are reimplemented from the game's decompiled code (FH2MP's Ghidra export of the exe); nothing of Granny is copied.
- Microsoft's XNA Game Studio 4.0 documentation (the `AvatarBone` enumeration): the avatar's bone names. The Xbox One's texture tiling
  was read off the layouts and offsets of `xg.dll` (Microsoft GDK, on the maintainer's PC only, which `xgcheck` checks `durango.rs`
  against); it has the shape of a GCN macro-tiled surface as AMD's address library (addrlib, MIT) describes it, nothing of which is copied.
  Christer Ericson's Real-Time Collision Detection (5.1.5): the closest point on a triangle (`model.rs`). Encore-AvatarEditor's
  `avdump driver`: the export `export.rs` ports onto encore-avatar. The driver is made from the player's own copies of Forza Horizon 2
  and 3 and of the avatar assets on their PC; nothing of them is in this repository or a release.
- FH2Mods (fh2mods.com, an independent fan project): Forza Horizon 2's mod registry, which Game Details > mods browses and installs
  from: its list (schema 1), each mod's download metadata and its screenshots (`encore-core/src/mods.rs`, `modpage.rs`). Every mod is
  shown with the author the registry names, and its page there is one press away.
- Almost There Games: Azimuth (almost-there-games.itch.io/azimuth), which every game runs through. Encore installs the pinned Azimuth
  1.0.4 from its official ZIP, the FH2MP mirror's copy or one the player downloaded, and links its author's Ko-fi under System > Game
  Folders > Azimuth (`encore-core/src/azimuth_install.rs`, `screens.rs`). Encore is not affiliated with Almost There Games.
- Trinculo54: the Guide's Xbox 360 and Xbox One layouts, its notifications, message box and on-screen keyboard. The dash's message box,
  notification and keyboard are ports of his Guide code (`msgbox.rs`, `toast.rs`, `keyboard.rs`, `guideui.rs`), and the Lobbies screen
  takes its page frame and its one-tab strip from his Guide's Community page (`lobbies.rs`, from `guide/src/community.cpp`); the Encore
  theme's pad keys are his Guide's badges (`encore.rs`, as `keyboard.rs` ports them).
- Google's Material Icons (Apache-2.0, `guide/third_party/material-icons`): the Guide's icons, and the dash's on its Guide pages and in
  the Encore theme (`guideui.rs` ICONS); embedded with the Guide that `encore-guide/build.rs` compiles into Encore.
- Microsoft's Selawik 1.01 (SIL OFL 1.1, `assets/selawik`): Segoe UI's open stand-in, with its metrics. Off Windows the dash and the
  Guide over it draw their words in it where the player has not installed Segoe UI, which Encore never ships (`faces.rs`).
- Dear ImGui 1.92.9b by Omar Cornut (MIT, `guide/third_party/imgui`): what the Guide draws with, in the game and, compiled into
  Encore by `encore-guide/build.rs`, in the dash; and Sean Barrett's stb_image (public domain or MIT, `guide/third_party/stb`),
  which reads the players' pictures for it.
- libopus by the Xiph.Org Foundation and contributors (BSD-3-Clause, `guide/third_party/opus/COPYING`): the Guide's voice codec,
  linked into `FH2MPGuide.dll` from MSYS2's `mingw-w64-x86_64-opus` by `guide/build.sh`; Setup, the portable zip and the AppImage carry
  its licence.
- Microsoft's Xbox 360 dashboard (system update 2.0.17559): the 360 Guide's own sounds that the Guide's Xbox 360 theme plays
  (`guide/src/sfx.cpp`, carried from FH2MP's branch `feature/guide-360-sounds`), decoded from XMA to WAV. They are Microsoft's: never in
  this repository or a release, Play downloads them from the FH2MP mirror by their pinned SHA-256 (`encore-fh2/src/pins.rs`
  `GUIDE_360`). Encore is not affiliated with Microsoft. The dash's avatar stands as that dashboard's XuiAvatar control shows it: its
  camera (eye, focus, 45 degree perspective) was read off `dash.xex` 17559 (`encore-avatar/src/shade/camera.rs`, `hub.rs`), and so were its
  animation (the default stand loop, the weighted random idles) and its right-stick look and wave (`liveavatar.rs`); nothing of
  the dashboard is copied.
- The AppImage project: appimagetool and the type 2 runtime (MIT, github.com/AppImage) build and start the Linux AppImage
  (`packaging/linux/build-appimage.sh` downloads pinned releases of both; the runtime is part of every AppImage).
- CodeWeavers' CrossOver (and the Wine project it builds on, LGPL-2.1): what the games run in on macOS. Encore makes its bottle with
  CrossOver's tools and starts the game through its `wine` (`encore-core/src/crossover.rs`); the player installs and licenses CrossOver.
  Encore is not affiliated with CodeWeavers.
- Stuart Caie's cabextract (GPL): unpacks Microsoft's shader compiler from its cab on Linux and macOS, the system's or the one
  CrossOver carries (`encore-core/src/linux.rs`); butler's extractor does it where there is none.
- The chat's end-to-end direct messages (`fh2mp-mtproto/src/secret.rs`) follow Telegram's end-to-end encryption (core.telegram.org/api/
  end-to-end, its seq_no and perfect forward secrecy pages): MTProto 2.0's key derivation, the sequence numbers and re-keying. The DH
  group is RFC 3526's 2048-bit MODP group 14. AES-256-IGE comes from the grammers project's `grammers-crypto` (Lonami Exo and
  contributors, MIT OR Apache-2.0); the constant-time modular exponentiation from RustCrypto's `crypto-bigint`, with RustCrypto's `sha2`,
  `hmac` and `zeroize` (Apache-2.0 OR MIT), and dalek-cryptography's `subtle` (BSD-3-Clause) for constant-time comparisons. The
  DMs' history on the PC (`encore-core/src/dmstore.rs`) is an SQLite database (SQLite, public domain, through `rusqlite` and its bundled
  `libsqlite3-sys`, MIT) whose texts and keys are sealed with RustCrypto's `chacha20poly1305` (XChaCha20-Poly1305, Apache-2.0 OR MIT).
- Discord's documentation of its local RPC (discord.com/developers/docs/topics/rpc) and the wire format of its reference client
  discord-rpc (Discord, MIT, github.com/discord/discord-rpc): Encore's Rich Presence client (`encore-core/src/discord.rs`) is written
  from them; nothing of discord-rpc is copied. Encore is not affiliated with Discord. The idea of Rich Presence built into Encore is
  suderek22's (FH2MP issue 539).
- The Linux kernel's input subsystem (GPL-2.0): the Linux pad reader (`pad/evdev.rs`) follows its evdev interface (`linux/input.h`,
  `linux/input-event-codes.h`, Documentation/input/gamepad.rst) and the button and axis layouts of its xpad, hid-playstation and
  hid-steam drivers (hid-steam: Rodrigo Rivas Costa and Valve Software).

## Licence

GPL-3.0 (`LICENSE`). The Guide's third-party code keeps its own licences (`guide/third_party/*/LICENSE*`).

## Translations

The launcher's words are Fluent files: `locales/en-US/encore.ftl` is the English source, with a comment for translators above each
group. They are translated on Crowdin (`crowdin.yml`); `.github/workflows/crowdin.yml` uploads the English strings when they change on
`main` and brings finished translations back daily as a pull request into `locales/<locale>/`. A new locale folder is compiled in by the
next build, and the language follows the system unless the player picks one. The workflow needs the secrets `CROWDIN_PROJECT_ID` and
`CROWDIN_PERSONAL_TOKEN`.

Translated by:

- Japanese (`ja-JP`) and Chinese Simplified (`zh-CN`): Eisuke Fujisaki (A9t1tude on Crowdin)
- Russian (`ru-RU`) and Ukrainian (`uk-UA`): TARDIZ (Tardiz159 on Crowdin)

Characters Segoe UI does not have come from the system's own fonts, chosen for the launcher's language (ja-JP and zh-CN draw the shared
Han characters differently), through the egui project's `egui_system_font_provider`.

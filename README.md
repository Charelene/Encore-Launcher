![en-core (n), /ˈɑːnkɔːr/: an extra short performance given at the end of a concert or other performance; a request for this made by an audience calling out](assets/encore.webp)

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
- `crates/encore-launcher/`: the program (`encore-launcher`): the dash, and `--cli` for tests, rigs and support.
- `crates/fh2mp-tl/`, `crates/fh2mp-mtproto/`: the chat schema's Rust types and the MTProto 2.0 client, carried from FH2MP's `client/`
  with their history. The chat itself (session, friends, presence, club chat) is `encore-core::chat`; the dash draws it.
- `proto/fh2mp.tl`, `testdata/`: copies of FH2MP's chat schema and cross-language vectors at the commit in `proto/FH2MP_COMMIT`. FH2MP's
  copies are the masters (the server owns the schema); `release/ci.sh interop` checks that the copies match.
  `testdata/fh3mp-encore-update/` is a manifest made by FH3MP's release tool (`fh3mp-release manifest -encore`, a test key).
- `guide/`: the in-game Guide (C++, Dear ImGui), carried from FH2MP's `guide/` with its history; `guide/build.sh` builds it. It holds
  Trinculo54's line (the 360 Guide's skin, geometry and pages, Settings > Notifications, the Xbox One layout; FH2MP #471 #473 #484),
  merged from branch `guide-xbox-one`.
- `release/ci.sh`: the checks, by lane (`rust`, `guide`, `interop`).
- `packaging/windows/`: the Windows installer (Inno Setup 6, `encore.iss`) and its build script (`build.ps1`).
- `assets/`: the logo (`fh2mp-color-E.svg`, `.png`) and the exe's icon `encore.ico`, made from the SVG by `tools/icon`
  (`cargo run -p encore-icon -- assets/fh2mp-color-E.svg assets/encore.ico`).
- `assets-xb1/`, `scratch/` (not in git): files unpacked from console software (never committed) and working files.

## Building

Rust (stable, `x86_64-pc-windows-gnu` with MSYS2's mingw64 on Windows) and, for the Guide, MSYS2 mingw64 `g++` and `opus`
(`pacman -S mingw-w64-x86_64-gcc mingw-w64-x86_64-opus`).

```
cargo build --workspace
bash guide/build.sh
bash release/ci.sh rust guide interop
```

`interop` needs Go and an FH2MP checkout (`FH2MP_SRC`, default `../FH2MP`).

The Windows installer `dist/EncoreSetup-<version>.exe` needs Inno Setup 6 (`winget install JRSoftware.InnoSetup`):

```
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
```

## Running

```
encore-launcher                      the dash
encore-launcher --dev                the dev launcher: its own settings, the test server
encore-launcher --cli status         the server's status and launcher config
encore-launcher --cli key            where this PC's account key is, and its public half
encore-launcher --cli chat           signs in to the chat server and lists the friends and the club
encore-launcher --cli setup          the Forza Horizon 2 setup, as a support request starts with it
encore-launcher --cli session        every Play step up to starting the game (`--folder`, `--key-file` for a rig)
encore-launcher --cli self-update    a newer Encore from the FH3MP releases: its installer downloaded, checked and started (`--check`)
encore-launcher --screenshot a.png   draws the dash once and saves it
```

One dash runs per channel (the dev launcher is a channel of its own): starting it again brings the running one to the front.
Encore updates itself from the `encore` entry of the signed FH3MP release manifest (Settings > Preferences > Update Encore).

Encore keeps its settings in `%APPDATA%\Encore` (`~/.config/encore`); `ENCORE_HOME` puts everything in one folder. The account key stays
where the FH2MP launcher keeps it (the system keyring, service `fh2mp-launcher`), so both launchers use the same account.

## Credits

- Trinculo54: the Guide's Xbox 360 and Xbox One layouts, its notifications, message box and on-screen keyboard. The dash's message box,
  notification and keyboard are ports of his Guide code (`msgbox.rs`, `toast.rs`, `keyboard.rs`, `guideui.rs`).

## Licence

GPL-3.0 (`LICENSE`). The Guide's third-party code keeps its own licences (`guide/third_party/*/LICENSE*`).

## Translations

The launcher's words are Fluent files: `locales/en-US/encore.ftl` is the English source, with a comment for translators above each
group. They are translated on Crowdin (`crowdin.yml`); `.github/workflows/crowdin.yml` uploads the English strings when they change on
`main` and brings finished translations back daily as a pull request into `locales/<locale>/`. A new locale folder is compiled in by the
next build, and the language follows the system unless the player picks one. The workflow needs the secrets `CROWDIN_PROJECT_ID` and
`CROWDIN_PERSONAL_TOKEN`.

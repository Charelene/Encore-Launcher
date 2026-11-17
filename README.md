![en-core (n), /ˈɑːnkɔːr/: an extra short performance given at the end of a concert or other performance; a request for this made by an audience calling out](assets/encore.webp)

[![Crowdin](https://badges.crowdin.net/encore-launcher/localized.svg)](https://crowdin.com/project/encore-launcher)

# Encore Launcher

One launcher for the Forza games served by the FH2MP service, with the look of the Xbox 360 dashboard. Written in Rust (egui). It also
carries the in-game Guide (`FH2MPGuide.dll`) and the FH2MP chat client (MTProto 2.0 on the service's own schema).

Forza Horizon 2 is the only game it starts today; Forza Horizon, Forza Horizon 3 and Forza Motorsport 4, 5 and 6 are listed as not available.

## Layout

- `crates/encore-core/`: everything that is neither drawing nor about one game: the account key, the service's HTTP API, the folders,
  the chat server realms. Names no game.
- `crates/encore-fh2/`: Forza Horizon 2: the pinned mods, the FH2MP shim, the car database, the session hand-over, the Play checklist.
- `crates/encore-launcher/`: the program (`encore-launcher`): the dash, and `--cli` for tests, rigs and support.
- `crates/fh2mp-tl/`, `crates/fh2mp-mtproto/`: the chat schema's Rust types and the MTProto 2.0 client, carried from FH2MP's `client/`
  with their history. The chat itself (session, friends, presence, club chat) is `encore-core::chat`; the dash draws it.
- `proto/fh2mp.tl`, `testdata/`: copies of FH2MP's chat schema and cross-language vectors at the commit in `proto/FH2MP_COMMIT`. FH2MP's
  copies are the masters (the server owns the schema); `release/ci.sh interop` checks that the copies match.
- `guide/`: the in-game Guide (C++, Dear ImGui), carried from FH2MP's `guide/` with its history; `guide/build.sh` builds it. Branch
  `guide-xbox-one` holds FH2MP develop's Xbox One layout line of the Guide.
- `release/ci.sh`: the checks, by lane (`rust`, `guide`, `interop`).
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

## Running

```
encore-launcher                      the dash
encore-launcher --dev                the dev launcher: its own settings, the test server
encore-launcher --cli status         the server's status and launcher config
encore-launcher --cli key            where this PC's account key is, and its public half
encore-launcher --cli chat           signs in to the chat server and lists the friends and the club
encore-launcher --cli setup          the Forza Horizon 2 setup, as a support request starts with it
encore-launcher --cli session        every Play step up to starting the game (`--folder`, `--key-file` for a rig)
encore-launcher --screenshot a.png   draws the dash once and saves it
encore-launcher --xb1               the Xbox One-style dash (or "dash": "xb1" in settings.json)
```

On the 360-style dash, A on a tile of the settings page opens its settings, as the 360's System Settings looks; Exit closes the
launcher. Both dashes change the same settings, and picking the other Dashboard in either one switches to it at once. The Xbox One-style dash has Home and Settings (A on Home's Settings tile): Settings' pages change the launcher's own settings and save them
to settings.json as they change. It plays the console's UI sounds (Focus, Invoke, GoBack, DashLoad) when they are in `xb1-sounds/` in the
settings folder, as
DashXB1Native's `tools/sounds_build.py` writes them (`<name>.raw`, 16-bit mono 48 kHz). They come from a console dump and are not shipped;
without them the dash is silent.

Encore keeps its settings in `%APPDATA%\Encore` (`~/.config/encore`); `ENCORE_HOME` puts everything in one folder. The account key stays
where the FH2MP launcher keeps it (the system keyring, service `fh2mp-launcher`), so both launchers use the same account.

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
- Russian (`ru-RU`) and Ukrainian (`uk-UA`): TARDIZ (Tardiz159 on Crowdin) and Andrii Korablin

Characters Segoe UI does not have come from the system's own fonts, chosen for the launcher's language (ja-JP and zh-CN draw the shared
Han characters differently), through the egui project's `egui_system_font_provider`.

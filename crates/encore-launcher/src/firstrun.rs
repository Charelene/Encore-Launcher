//! The account flows on the HUD, as the 360's own profile scenes: the first run (no account key on this PC), a new gamertag
//! (Settings > Account > Gamertag) and the recovery code (Settings > Account > Recovery Code, after its question). One HUD screen holds
//! the whole flow, so the blade behind it moves between Half and Full as the 360's does (hud.rs) instead of the dash's screen change.
//!
//! The scenes, and the 360 file each is laid out from (`xurdump xur`):
//! - Choose (first screen): `signin.xex\signin1.xur` (OpenType 1, Half blade): header "Sign In" (Label_Head) at (243,110), the pane
//!   `Scene_Pane0` at (289,163) holding `UserList.xur`'s list (`listUser` at (1,0), Visual List_SignIn, Wrap=true) of `btn_SignIn`
//!   rows 272 x 46: "Create Profile" (signin strings.xus 9) and the recovery row. The 360's own row pictures (CreateProfileIcon.png,
//!   DownloadProfileIcon.png in signin.xex) are not in the asset pack; the dash's ico_64x_AddFriends.png and the HUD's ico_64x_friend.png
//!   (RecoveryIntro.xur's own picture for Download Profile) stand in for them.
//! - Keys: the FH2MP Guide's keyboard page (keyboard.rs, ported from guide-xbox-one messages.cpp), drawn in the Guide's own frame
//!   instead of the HUD's blade. As the 360's createprofile does, it opens straight away for the name; the server's answer about
//!   the name as it is typed goes where the Guide shows its prompt, and so does a refusal: my mapping.
//! - Behind every scene, what is under the flow is dimmed as the Guide dims it (guide.cpp `Guide::draw`: black at 178 of 255, in over
//!   0.26 s with the Guide's curve, out as the flow closes).
//! - Working: `createprofile.xex\AddXboxLive.xur` (OpenType 1): the status text (`statusText` 356 x 70 at (247,266),
//!   XuiLabelCenterJustify: 12 pt (16,18,20) at 0.6, centred). Its spinner (`Loading_Small`, sharedres://loadingRing.png) is not in the
//!   asset pack and is not drawn.
//! - Code and Done: `createprofile.xex\Congratulations.xur` (OpenType 2): header at (156,36), the message `txt_message` 254 x 150 at
//!   (158,75) (XuiLabel: 12 pt (51,58,64)), rows `btn_standard_list` 287 x 28 at (139,327), (139,355), (139,383) linked up and down
//!   without wrapping, and the right panel `graphic_metapane` (RightPanelShader 287 x 350 at (426,61)). On Code the right panel holds
//!   the code in `Label_BodyWhite` (13 pt (235,235,235)) where RecoveryIntro.xur puts its `metaText` (443,74) 251 x 316, broken after
//!   its dashes so it never runs past the panel. On Done it holds the player's gamer card, ported from the FH2MP Guide's own
//!   (guide-xbox-one: guide/src/community.cpp `Guide::profile_side`, which lays it out as gamercard.xur does; see `gamer_card`).
//!
//! The words are Encore's (locales/en-US/encore.ftl), not the 360's offline-profile texts.

use std::sync::mpsc::{Receiver, Sender, channel};

use encore_core::i18n::{FluentValue, Strings};

use crate::account::{self, Done as AccountDone, Job, NameCheck};
use crate::art::{Al, Face, R, Surface, r, rgb};
use crate::guideui::{DIM, ease_guide};
use crate::hud::{self, Blade, Hud, RowVisual};
use crate::keyboard::{Keyboard, Names, Purpose};
use crate::pad::PadEvent;
use crate::theme::Theme;

/// What the flow is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    FirstRun,
    Rename,
    ShowCode,
}

/// What a keyboard in the flow is typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Gamertag,
    Recovery,
    Invite,
    Rename,
    /// One of the profile's texts (account::PROFILE_FIELDS).
    Profile(&'static str),
    /// A setting of this PC typed on the keyboard (SETTING_FIELDS: Linux's launch command), saved here, not on the server.
    Setting(&'static str),
}

/// The settings of this PC typed on the keyboard: (setting, its row's words, how long it may be). The launch command is the FH2MP
/// launcher's Settings > Command (dialogs.py), which had no limit; 300 is mine.
pub const SETTING_FIELDS: [(&str, &str, usize); 1] = [("custom_command", "row-launch-command", 300)];

/// A typed setting into the settings (the command as typed: the keyboard trims its ends).
fn set_setting(s: &mut encore_core::settings::Settings, key: &str, text: &str) {
    if key == "custom_command" {
        s.custom_command = text.to_string();
    }
}

/// A setting's value now, for the keyboard's line.
fn setting_value(s: &encore_core::settings::Settings, key: &str) -> String {
    match key {
        "custom_command" => s.custom_command.clone(),
        _ => String::new(),
    }
}

enum Scene {
    Choose,
    Keys(Box<Keyboard>, Field),
    /// The typed text is out (the keyboard waits behind it, for a refusal).
    Working(String, Box<Keyboard>, Field),
    Code,
    Done,
    /// Canvas A0's setup pages after the account (the Encore theme's first run; the FH2MP launcher's wizard.py pages): Azimuth, the
    /// game's folder, its parts set up, Linux's Proton, ready to play.
    Azimuth,
    GameFolder,
    SettingUp,
    Linux,
    Ready,
}

/// What a setup page asks of the dash (dash.rs `flow_requests`).
#[derive(Clone, Debug, PartialEq)]
pub enum SetupAsk {
    /// A System row by its key and words (screens::act_key): a folder or ZIP list over the page, Azimuth's download, Proton's list.
    Key(String, String),
    /// This folder as the game's (screens::use_folder).
    UseFolder(String),
    /// The game's setup read and its parts installed (details::load, details::install).
    Install,
    /// The game started, once the flow has closed.
    Play,
}

/// What the setup pages know of this PC: read again whenever the page is back on top, and told by the dash as its work ends.
#[derive(Default)]
struct Setup {
    /// azimuth.exe is in Azimuth's folder; its download or ZIP is going in.
    azimuth: bool,
    az_busy: bool,
    /// The game's folder as Azimuth has it, and the one the page offers (that one, or the first install found on this PC).
    game_dir: String,
    found: Option<String>,
    proton: String,
    prefix: String,
    report: Option<crate::details::Report>,
    progress: Option<(u64, u64)>,
    installing: bool,
    /// A row asked the dash for something: the next read may move on to the next page.
    asked: bool,
}

/// Linux's page is there only on Linux (wizard.py's Proton page).
const LINUX: bool = cfg!(target_os = "linux");

/// The name check waits this long after the last key (the FH2MP launcher's NameCheck: 400 ms).
const CHECK_AFTER: f32 = 0.4;

pub struct Flow {
    pub mode: Mode,
    dev: bool,
    hud: Hud,
    scene: Scene,
    rows: Vec<hud::Row>,
    focus: usize,
    /// frames into the focused row's Press
    press: Option<f32>,
    words: Words,
    names: Names,
    code: String,
    gamertag: String,
    gamerpic: u32,
    /// Under the code: what Copy or Save did.
    note: Option<String>,
    /// The flow began at a keyboard (Settings > Account): B there closes it.
    from_keys: bool,
    pending_gamertag: String,
    account_tx: Sender<AccountDone>,
    account_rx: Receiver<AccountDone>,
    check_tx: Sender<NameCheck>,
    check_rx: Receiver<NameCheck>,
    check_in: Option<f32>,
    pub sounds: Vec<String>,
    /// Text for the clipboard (Copy).
    pub copy: Option<String>,
    /// The account on this PC changed (made, restored or renamed): the dash takes up the settings again.
    pub changed: bool,
    /// A settings tile to open once the flow has closed (Customize Profile).
    pub next: Option<String>,
    /// Seconds since the flow opened, and since it began to close (None while open): the Guide's dim and open zoom follow them.
    opened_t: f32,
    closing_t: Option<f32>,
    /// It was last drawn as canvas A0's card (the Encore theme), whose rows the pointer then finds.
    drawn_a0: std::cell::Cell<bool>,
    /// The game the setup pages set up (the one selected in the settings).
    pub game: crate::details::Game,
    /// What a setup page asked the dash for, and what those pages know.
    pub setup_ask: Option<SetupAsk>,
    setup: Setup,
}

/// guide.cpp Guide::draw: what is behind the Guide is dimmed (guideui DIM) as it opens (0.26 s, eased), and it zooms from 0.92 to 1
/// over the same time.
const OPEN_SECONDS: f32 = 0.26;
const OPEN_ZOOM: f32 = 0.92;

/// Canvas A0: the card (640 wide from (320, 178), at least 120 high), its rows, the code's box, and how many pages the first run has.
const A0_CARD: R = r(320.0, 178.0, 640.0, 120.0);
const A0_ROW_H: f32 = 46.0;
/// The code's box: 16 above and under its lines of 24 px on 32.
const A0_CODE_PAD: f32 = 16.0;
const A0_CODE_LINE: f32 = 32.0;
const A0_STEPS: u32 = 6;

/// The flow's words, read once from the strings.
struct Words {
    sign_in: String,
    create: String,
    recover: String,
    gamertag: String,
    recovery_code: String,
    invite_code: String,
    invite_needed: String,
    creating: String,
    restoring: String,
    renaming: String,
    saving: String,
    explain: String,
    copy: String,
    save: String,
    saved_it: String,
    done: String,
    customize: String,
    set_up_azimuth: String,
    signed_in: String,
    copied: String,
    select: String,
    back: String,
    welcome: String,
    create_account: String,
    have_code: String,
    your_gamertag: String,
    recovery_title: String,
    your_code: String,
    use_az_folder: String,
    download_azimuth: String,
    azimuth_zip: String,
    support_azimuth: String,
    az_installing: String,
    found: String,
    choose_another: String,
    choose_folder: String,
    setting_up: String,
    cont: String,
    cancel: String,
    linux: String,
    proton: String,
    prefix: String,
    automatic: String,
    ready: String,
    to_dash: String,
    strings: Strings,
}

impl Words {
    fn new(s: &Strings) -> Words {
        let t = |id: &str| s.tr(id);
        Words {
            sign_in: t("signin-title"),
            create: t("row-create-profile"),
            recover: t("row-recover-profile"),
            gamertag: t("row-gamertag"),
            recovery_code: t("row-recovery-code"),
            invite_code: t("row-invite-code"),
            invite_needed: t("invite-needed"),
            creating: t("account-creating"),
            restoring: t("account-restoring"),
            renaming: t("account-renaming"),
            saving: t("account-saving"),
            explain: t("recovery-explain"),
            copy: t("row-copy"),
            save: t("row-save-code"),
            saved_it: t("row-saved-it"),
            done: t("row-done"),
            customize: t("row-customize-profile"),
            set_up_azimuth: t("row-set-up-azimuth"),
            signed_in: t("signed-in-title"),
            copied: t("copied"),
            select: t("button-select"),
            back: t("button-back"),
            welcome: t("setup-welcome"),
            create_account: t("setup-create-account"),
            have_code: t("setup-have-code"),
            your_gamertag: t("setup-your-gamertag"),
            recovery_title: t("setup-recovery-code"),
            your_code: t("setup-your-code"),
            use_az_folder: t("setup-use-azimuth-folder"),
            download_azimuth: t("row-download-azimuth"),
            azimuth_zip: t("row-azimuth-zip"),
            support_azimuth: t("row-support-azimuth"),
            az_installing: t("azimuth-installing"),
            found: t("setup-found"),
            choose_another: t("setup-choose-another"),
            choose_folder: t("setup-choose-folder"),
            setting_up: t("setup-setting-up"),
            cont: t("setup-continue"),
            cancel: t("button-cancel"),
            linux: t("setup-linux"),
            proton: t("row-proton-version"),
            prefix: t("row-proton-prefix"),
            automatic: t("value-automatic"),
            ready: t("setup-ready"),
            to_dash: t("setup-to-dash"),
            strings: Strings::new(s.locale),
        }
    }
}

/// The ids the flow reads, for the strings test.
#[cfg(test)]
pub const IDS: [&str; 46] = [
    "setup-use-azimuth-folder",
    "setup-found",
    "setup-choose-another",
    "setup-choose-folder",
    "setup-setting-up",
    "setup-continue",
    "setup-linux",
    "setup-ready",
    "setup-to-dash",
    "setup-play",
    "setup-welcome",
    "setup-create-account",
    "setup-have-code",
    "setup-your-gamertag",
    "setup-recovery-code",
    "setup-your-code",
    "setup-step",
    "signin-title",
    "row-create-profile",
    "row-recover-profile",
    "row-gamertag",
    "row-recovery-code",
    "row-invite-code",
    "invite-needed",
    "account-creating",
    "account-restoring",
    "account-renaming",
    "account-saving",
    "recovery-explain",
    "row-copy",
    "row-save-code",
    "row-saved-it",
    "row-done",
    "row-customize-profile",
    "row-set-up-azimuth",
    "signed-in-title",
    "signed-in-as",
    "name-available",
    "saved-to",
    "copied",
    "kb-left",
    "kb-right",
    "kb-accents",
    "kb-symbols",
    "kb-caps",
    "kb-done",
];

impl Flow {
    fn new(mode: Mode, dev: bool, strings: &Strings, scene: Scene, blade: Blade) -> Flow {
        let (atx, arx) = channel();
        let (ctx, crx) = channel();
        let mut hud = Hud::new();
        hud.go(blade);
        let s = crate::screens::settings_of(dev);
        let mut f = Flow {
            mode,
            dev,
            sounds: std::mem::take(&mut hud.sounds),
            hud,
            scene,
            rows: Vec::new(),
            focus: 0,
            press: None,
            words: Words::new(strings),
            names: Names::translated(&|id: &str| strings.tr(id)),
            code: String::new(),
            gamertag: s.gamertag,
            gamerpic: s.gamerpic,
            note: None,
            from_keys: false,
            pending_gamertag: String::new(),
            account_tx: atx,
            account_rx: arx,
            check_tx: ctx,
            check_rx: crx,
            check_in: None,
            copy: None,
            changed: false,
            next: None,
            opened_t: 0.0,
            closing_t: None,
            drawn_a0: std::cell::Cell::new(false),
            game: crate::details::Game::from_id(&s.selected_game),
            setup_ask: None,
            setup: Setup::default(),
        };
        f.rows = f.rows_for();
        f
    }

    /// No account on this PC: Create Profile, or recover one with its code.
    pub fn first_run(dev: bool, strings: &Strings) -> Flow {
        tracing::info!(target: "auth", reason = "no account key on this PC", "dash.first_run");
        Flow::new(Mode::FirstRun, dev, strings, Scene::Choose, Blade::Half)
    }

    /// The first run's keyboard straight away (Settings > Account's rows when there is no account): B closes it.
    pub fn first_run_at(dev: bool, strings: &Strings, field: Field) -> Flow {
        let mut f = Flow::new(Mode::FirstRun, dev, strings, Scene::Choose, Blade::Full);
        f.scene = Scene::Keys(Box::new(f.keyboard(field)), field);
        f.from_keys = true;
        f
    }

    /// A new gamertag for this PC's account, the current one in the line.
    pub fn rename(dev: bool, strings: &Strings) -> Flow {
        let mut f = Flow::new(Mode::Rename, dev, strings, Scene::Choose, Blade::Full);
        let kb = f.keyboard(Field::Rename).with_text(&f.gamertag.clone());
        f.scene = Scene::Keys(Box::new(kb), Field::Rename);
        f.from_keys = true;
        f
    }

    /// One of the profile's texts (motto, name, location, bio), the current one in the line, at most as long as the server takes.
    /// A setting of this PC (SETTING_FIELDS) on the keyboard, the current one in the line; Done saves it and closes.
    pub fn setting_text(dev: bool, strings: &Strings, key: &'static str) -> Flow {
        let mut f = Flow::new(Mode::Rename, dev, strings, Scene::Choose, Blade::Full);
        let now = setting_value(&crate::screens::settings_of(dev), key);
        let kb = f.keyboard(Field::Setting(key)).with_text(&now);
        f.scene = Scene::Keys(Box::new(kb), Field::Setting(key));
        f.from_keys = true;
        f
    }

    /// The typed setting saved; the settings under the flow are taken up again (`changed`) and it closes.
    fn save_setting(&mut self, key: &'static str, text: &str) {
        let config = encore_core::paths::config_dir(self.dev);
        let mut s = crate::screens::settings_of(self.dev);
        set_setting(&mut s, key, text);
        match s.save(&config) {
            Ok(()) => tracing::info!(target: "settings", setting = key, value = %text, "settings.changed"),
            Err(e) => tracing::warn!(target: "settings", setting = key, error = %e, "settings.not_saved"),
        }
        self.changed = true;
        self.close();
    }

    pub fn profile_text(dev: bool, strings: &Strings, field: &'static str) -> Flow {
        let mut f = Flow::new(Mode::Rename, dev, strings, Scene::Choose, Blade::Full);
        let kb = f.keyboard(Field::Profile(field)).with_text(&account::cached(field));
        f.scene = Scene::Keys(Box::new(kb), Field::Profile(field));
        f.from_keys = true;
        f
    }

    /// The recovery code with Copy, Save to Documents and Done.
    pub fn show_code(dev: bool, strings: &Strings, code: String) -> Flow {
        let mut f = Flow::new(Mode::ShowCode, dev, strings, Scene::Code, Blade::Full);
        f.code = code;
        f.rows = f.rows_for();
        f
    }

    /// A screenshot of a scene (`--screen`): `code` / `done` with the given code and gamertag, `keys`, `working`.
    pub fn sample(dev: bool, strings: &Strings, scene: &str, code: String) -> Flow {
        let mut f = Flow::first_run(dev, strings);
        f.code = code;
        if f.gamertag.is_empty() {
            f.gamertag = "Major Nelson".into();
        }
        match scene {
            "keyboard" => f.goto(Scene::Keys(Box::new(f.keyboard(Field::Gamertag)), Field::Gamertag)),
            "keyboard-typed" => {
                let mut k = f.keyboard(Field::Gamertag).with_text("Major Nelson");
                k.focus = 25; // d
                k.prompt = Some(
                    f.words
                        .strings
                        .tr_args("name-available", &[("gamertag", FluentValue::from("Major Nelson"))]),
                );
                f.goto(Scene::Keys(Box::new(k), Field::Gamertag));
            }
            "keyboard-error" => {
                let typed = f.code.clone();
                let mut k = f.keyboard(Field::Recovery).with_text(&typed);
                k.focus = k.keys().len() - 1; // Done
                k.refused("No account for that code.");
                f.goto(Scene::Keys(Box::new(k), Field::Recovery));
            }
            "working" => {
                let kb = Box::new(f.keyboard(Field::Gamertag));
                let w = f.words.creating.clone();
                f.goto(Scene::Working(w, kb, Field::Gamertag))
            }
            "code" => f.goto(Scene::Code),
            // canvas A0's setup pages, with a sample of what they know (no disk read, no install)
            "azimuth" => f.goto(Scene::Azimuth),
            "gamefolder" => {
                let dir = r"S:\Forza\Games\ForzaHorizon3".to_string();
                f.setup.found = Some(dir.clone());
                f.setup.game_dir = dir;
                f.goto(Scene::GameFolder);
            }
            "settingup" => {
                let l = |p: &str, have: &str, need: &str, ok: Option<bool>| (p.to_string(), have.to_string(), need.to_string(), ok);
                f.setup.report = Some(crate::details::Report {
                    lines: vec![
                        l("Azimuth", "1.0.4", "1.0.4", Some(true)),
                        l("FH3MP shim", "24", "25", Some(false)),
                        l("Forza Horizon 3", "1.0.125.0", "", Some(true)),
                    ],
                    reachable: true,
                    players: None,
                });
                f.setup.installing = true;
                f.setup.progress = Some((60, 100));
                f.goto(Scene::SettingUp);
            }
            "linux" => f.goto(Scene::Linux),
            "ready" => f.goto(Scene::Ready),
            "done" => f.goto(Scene::Done),
            _ => {}
        }
        f.hud = Hud::settled(f.hud.target());
        f.opened_t = OPEN_SECONDS;
        if let Scene::Keys(k, _) = &mut f.scene {
            k.settle();
        }
        f.sounds.clear();
        f
    }

    fn keyboard(&self, field: Field) -> Keyboard {
        let (title, purpose, upper) = match field {
            Field::Setting(key) => {
                let (_, id, max) = SETTING_FIELDS
                    .iter()
                    .find(|(k, _, _)| *k == key)
                    .copied()
                    .unwrap_or((key, "row-launch-command", 300));
                let mut k = Keyboard::new(self.words.strings.tr(id), Purpose::Text, false, self.names.clone()).with_max(max);
                k.gamerpic = self.gamerpic;
                return k;
            }
            Field::Gamertag | Field::Rename => (&self.words.gamertag, Purpose::Gamertag, false),
            Field::Recovery => (&self.words.recovery_code, Purpose::Text, true),
            Field::Invite => (&self.words.invite_code, Purpose::Text, false),
            Field::Profile(name) => {
                let (_, id, max) = account::PROFILE_FIELDS
                    .iter()
                    .find(|(f, _, _)| *f == name)
                    .copied()
                    .unwrap_or((name, "row-motto", 21));
                let mut k = Keyboard::new(self.words.strings.tr(id), Purpose::Text, false, self.names.clone()).with_max(max);
                k.gamerpic = self.gamerpic;
                return k;
            }
        };
        let mut k = Keyboard::new(title.clone(), purpose, upper, self.names.clone());
        k.gamerpic = self.gamerpic;
        k
    }

    fn rows_for(&self) -> Vec<hud::Row> {
        let w = &self.words;
        match &self.scene {
            Scene::Choose => vec![
                hud::Row::new("create", &w.create).icon("dash/ico_64x_AddFriends.png"),
                hud::Row::new("recover", &w.recover).icon("xam/ico_64x_friend.png"),
            ],
            Scene::Code => vec![
                hud::Row::new("copy", &w.copy),
                hud::Row::new("save", &w.save),
                if self.mode == Mode::FirstRun {
                    hud::Row::new("saved", &w.saved_it)
                } else {
                    hud::Row::new("done", &w.done)
                },
            ],
            // the FH2MP launcher's wizard goes on to Azimuth after the account (wizard.py _azimuth); here it is the next row
            Scene::Done => vec![
                hud::Row::new("customize", &w.customize),
                hud::Row::new("azimuth", &w.set_up_azimuth),
                hud::Row::new("done", &w.done),
            ],
            // canvas A0's setup pages (my wiring of the board's rows to System's own: the folder lists, the mirror's download, the
            // ZIP list, details.rs install)
            Scene::Azimuth => vec![
                hud::Row::new("az-folder", &w.use_az_folder),
                hud::Row::new("az-download", &w.download_azimuth),
                hud::Row::new("az-zip", &w.azimuth_zip),
                // Azimuth's author and Ko-fi, as the FH2MP launcher's setup credits them (wizard.py _acquire_page; not on the board)
                hud::Row::new("az-support", &w.support_azimuth),
            ],
            Scene::GameFolder => {
                let mut v = Vec::new();
                if let Some(f) = &self.setup.found {
                    v.push(hud::Row::new("gf-found", f.clone()));
                }
                let choose = if v.is_empty() { &w.choose_folder } else { &w.choose_another };
                v.push(hud::Row::new("gf-choose", choose));
                v
            }
            Scene::SettingUp => {
                let mut cont = hud::Row::new("su-continue", &w.cont);
                cont.enabled = !self.setup.installing;
                vec![hud::Row::new("su-cancel", &w.cancel), cont]
            }
            Scene::Linux => vec![
                hud::Row::new("lx-proton", &w.proton),
                hud::Row::new("lx-prefix", &w.prefix),
                hud::Row::new("lx-continue", &w.cont),
            ],
            Scene::Ready => vec![
                hud::Row::new(
                    "play",
                    self.words.strings.tr_args("setup-play", &[("game", FluentValue::from(self.game.name()))]),
                ),
                hud::Row::new("to-dash", &w.to_dash),
            ],
            _ => Vec::new(),
        }
    }

    /// A0's setup pages: whether this flow goes on to them after the account (the Encore theme's first run proper).
    fn sets_up(&self) -> bool {
        self.drawn_a0.get() && self.page()
    }

    /// The next setup page, with what entering it takes: the game's folder looked for, its parts installed.
    fn goto_setup(&mut self, s: Scene) {
        let installs = matches!(s, Scene::SettingUp);
        self.goto(s);
        if installs {
            self.setup.installing = true;
            self.setup.progress = None;
            self.ask(SetupAsk::Install);
        }
        self.setup_refresh();
    }

    fn ask(&mut self, a: SetupAsk) {
        self.setup_ask = Some(a);
        self.setup.asked = true;
    }

    /// What the setup pages know, read again (the dash calls it once the page is back on top): Azimuth's folder, the game's, Proton's;
    /// on the game's page an install found on this PC when Azimuth has none. A row that asked for something moves on once it is done:
    /// Azimuth there, the game's folder set.
    pub fn setup_refresh(&mut self) {
        let s = crate::screens::settings_of(self.dev);
        let t = self.game.title();
        let az = std::path::Path::new(&s.azimuth_dir);
        self.setup.azimuth = !s.azimuth_dir.is_empty() && az.join("azimuth.exe").is_file();
        self.setup.game_dir = encore_core::azimuth::Ini::read(az)
            .map(|i| encore_core::azimuth::title_folder(&i, t))
            .unwrap_or_default();
        self.setup.proton = s.proton;
        self.setup.prefix = s.prefix;
        if matches!(self.scene, Scene::GameFolder) {
            self.setup.found = if self.setup.game_dir.is_empty() {
                encore_core::azimuth::find_game_installs(t)
                    .into_iter()
                    .next()
                    .map(|(host, _)| host.display().to_string())
            } else {
                Some(self.setup.game_dir.clone())
            };
        }
        let asked = std::mem::take(&mut self.setup.asked);
        let focus = self.focus;
        match self.scene {
            Scene::Azimuth if asked && self.setup.azimuth && !self.setup.az_busy => self.goto_setup(Scene::GameFolder),
            Scene::GameFolder if asked && !self.setup.game_dir.is_empty() => self.goto_setup(Scene::SettingUp),
            _ => {
                self.rows = self.rows_for();
                self.focus = focus.min(self.rows.len().saturating_sub(1));
            }
        }
    }

    /// Azimuth's ZIP is going in (the dash closed the ZIP list back to the page).
    pub fn azimuth_going(&mut self) {
        self.setup.az_busy = true;
        self.setup.asked = true;
        let focus = self.focus;
        self.rows = self.rows_for();
        self.focus = focus;
    }

    /// Why the page could not do what was asked (a folder that is not the game's), under the card.
    pub fn setup_note(&mut self, why: String) {
        self.note = Some(why);
    }

    /// Azimuth's download or ZIP ended (dash.rs `azimuth_logic`): on to the game's folder, or why not under the card.
    pub fn azimuth_done(&mut self, r: Result<String, String>) {
        self.setup.az_busy = false;
        self.setup.asked = true;
        self.setup_refresh();
        if let Err(e) = r {
            self.note = Some(e);
        }
    }

    /// The game's setup as read (details::Msg::Status), how far its install is, and its end.
    pub fn setup_status(&mut self, report: crate::details::Report) {
        self.setup.report = Some(report);
    }

    pub fn setup_progress(&mut self, done: u64, total: u64) {
        self.setup.progress = Some((done, total));
    }

    pub fn setup_installed(&mut self, r: Result<Vec<String>, String>) {
        self.setup.installing = false;
        self.rows = self.rows_for();
        if matches!(self.scene, Scene::SettingUp) {
            // set up: Continue takes the focus from Cancel
            self.focus = self.rows.iter().position(|r| r.key == "su-continue").unwrap_or(0);
            self.note = r.err();
        }
    }

    /// The scene's blade (its OpenType).
    fn blade_of(s: &Scene) -> Blade {
        match s {
            Scene::Choose | Scene::Working(..) => Blade::Half,
            _ => Blade::Full,
        }
    }

    fn goto(&mut self, s: Scene) {
        if matches!(s, Scene::Keys(..)) {
            // the keyboard is the Guide's page: its own blade slides in (keyboard.rs); the HUD's waits behind it, at Full, unheard
            self.hud = Hud::settled(Blade::Full);
        } else {
            self.hud.go(Flow::blade_of(&s));
        }
        self.scene = s;
        self.rows = self.rows_for();
        self.focus = 0;
        self.press = None;
        self.note = None;
    }

    /// The HUD closes; the dash drops the flow once it has.
    fn close(&mut self) {
        self.hud.go(Blade::Closed);
        self.closing_t.get_or_insert(0.0);
    }

    pub fn closed(&self) -> bool {
        self.hud.shut()
    }

    /// A keyboard has the keys: the dash sends typed text here.
    pub fn typing(&self) -> bool {
        matches!(&self.scene, Scene::Keys(..)) && self.hud.target() != Blade::Closed
    }

    fn kb(&mut self) -> Option<&mut Keyboard> {
        match &mut self.scene {
            Scene::Keys(k, _) => Some(k),
            _ => None,
        }
    }

    pub fn type_text(&mut self, t: &str) {
        if let Some(k) = self.kb() {
            k.type_text(t);
        }
    }

    pub fn backspace(&mut self) {
        if let Some(k) = self.kb() {
            k.backspace();
        }
    }

    pub fn enter(&mut self) {
        if let Some(k) = self.kb() {
            k.enter();
        }
    }

    /// B: back a scene, or the flow closes; where going back would lose something (the work in flight, a code not yet saved) it is
    /// refused with the HUD's inactive sound.
    pub fn back(&mut self) {
        if self.hud.target() == Blade::Closed {
            return;
        }
        // canvas A0's Welcome has no way back (the first run is the page there is)
        let refuse = matches!(self.scene, Scene::Working(..))
            || (matches!(self.scene, Scene::Code) && self.mode == Mode::FirstRun)
            || (matches!(self.scene, Scene::Choose) && self.drawn_a0.get() && self.page())
            // A0's setup pages go back a page, but not to the account, nor away from parts going in
            || matches!(self.scene, Scene::Azimuth)
            || (matches!(self.scene, Scene::SettingUp) && self.setup.installing);
        if refuse {
            self.sounds.push(hud::INACTIVE_SELECT.into());
            return;
        }
        self.sounds.push(hud::BACK.into());
        match self.scene {
            Scene::Keys(..) if !self.from_keys && self.mode == Mode::FirstRun => self.goto(Scene::Choose),
            Scene::GameFolder => self.goto_setup(Scene::Azimuth),
            Scene::SettingUp => self.goto_setup(Scene::GameFolder),
            Scene::Linux => self.goto(Scene::SettingUp),
            Scene::Ready => self.goto(if LINUX { Scene::Linux } else { Scene::SettingUp }),
            _ => self.close(),
        }
        self.sounds.append(&mut self.hud.sounds);
    }

    pub fn pad(&mut self, e: PadEvent) {
        if self.hud.target() == Blade::Closed {
            return;
        }
        if let Some(k) = self.kb() {
            k.pad(e);
            return;
        }
        let n = self.rows.len();
        if n == 0 {
            return;
        }
        // UserList wraps; Congratulations' rows link up and down only
        let wraps = matches!(self.scene, Scene::Choose);
        match e {
            PadEvent::Up if self.focus > 0 => self.set_focus(self.focus - 1),
            PadEvent::Up if wraps => self.set_focus(n - 1),
            PadEvent::Down if self.focus + 1 < n => self.set_focus(self.focus + 1),
            PadEvent::Down if wraps => self.set_focus(0),
            PadEvent::A => self.press(),
            _ => {}
        }
    }

    fn set_focus(&mut self, i: usize) {
        if i != self.focus && i < self.rows.len() {
            self.focus = i;
            self.press = None;
            self.sounds.push(hud::row_focus_sound(self.rows[i].enabled).into());
        }
    }

    fn press(&mut self) {
        let Some(row) = self.rows.get(self.focus).cloned() else { return };
        self.sounds.push(hud::row_press_sound(row.enabled).into());
        if !row.enabled {
            return;
        }
        self.press = Some(0.0);
        match row.key.as_str() {
            "create" => self.goto(Scene::Keys(Box::new(self.keyboard(Field::Gamertag)), Field::Gamertag)),
            "recover" => self.goto(Scene::Keys(Box::new(self.keyboard(Field::Recovery)), Field::Recovery)),
            "copy" => {
                self.copy = Some(self.code.clone());
                self.note = Some(self.words.copied.clone());
            }
            "save" => {
                self.note = Some(match account::save_code(&self.code) {
                    Ok(p) => self
                        .words
                        .strings
                        .tr_args("saved-to", &[("path", FluentValue::from(p.display().to_string()))]),
                    Err(e) => e,
                });
            }
            "saved" => {
                let s = crate::screens::settings_of(self.dev);
                self.gamertag = s.gamertag;
                self.gamerpic = s.gamerpic;
                self.after_account();
            }
            "customize" => {
                self.next = Some("profile".into());
                self.close();
            }
            "azimuth" => {
                self.next = Some("azimuth".into());
                self.close();
            }
            // canvas A0's setup pages
            "az-folder" if self.setup.azimuth => self.goto_setup(Scene::GameFolder),
            "az-folder" => self.ask(SetupAsk::Key("azimuth".into(), self.words.use_az_folder.clone())),
            "az-download" if self.setup.az_busy => {}
            "az-download" => {
                self.setup.az_busy = true;
                self.ask(SetupAsk::Key("azimuth-download".into(), String::new()));
                self.rows = self.rows_for();
            }
            "az-zip" => self.ask(SetupAsk::Key("azimuth-zip".into(), self.words.azimuth_zip.clone())),
            "az-support" => self.ask(SetupAsk::Key("support-azimuth".into(), String::new())),
            "gf-found" => match self.setup.found.clone() {
                Some(f) if f == self.setup.game_dir => self.goto_setup(Scene::SettingUp),
                Some(f) => self.ask(SetupAsk::UseFolder(f)),
                None => {}
            },
            "gf-choose" => self.ask(SetupAsk::Key(format!("game-{}", self.game.id()), self.game.name().to_string())),
            "su-cancel" => self.close(),
            "su-continue" => self.goto(if LINUX { Scene::Linux } else { Scene::Ready }),
            "lx-proton" => self.ask(SetupAsk::Key("proton".into(), self.words.proton.clone())),
            "lx-prefix" => self.ask(SetupAsk::Key("prefix".into(), self.words.prefix.clone())),
            "lx-continue" => self.goto(Scene::Ready),
            "play" => {
                self.setup_ask = Some(SetupAsk::Play);
                self.close();
            }
            _ => self.close(),
        }
        self.sounds.append(&mut self.hud.sounds);
    }

    /// The account is made or back: canvas A0's setup pages from Azimuth on in the Encore theme's first run, else the signed-in card.
    fn after_account(&mut self) {
        if self.sets_up() {
            self.goto_setup(Scene::Azimuth);
        } else {
            self.goto(Scene::Done);
        }
    }

    /// The text a keyboard sent goes to the account thread.
    fn send(&mut self, text: String, field: Field) {
        let job = match field {
            Field::Recovery => Job::Restore { code: text },
            Field::Invite => Job::Register {
                gamertag: self.pending_gamertag.clone(),
                invite: text,
            },
            Field::Gamertag => {
                self.pending_gamertag = text.clone();
                Job::Register {
                    gamertag: text,
                    invite: String::new(),
                }
            }
            Field::Rename => Job::Rename { gamertag: text },
            Field::Profile(field) => Job::Profile { field, text },
            // saved by `save_setting` before anything is sent
            Field::Setting(_) => return,
        };
        account::start(job, self.dev, self.account_tx.clone(), || {});
    }

    fn account_answer(&mut self, done: AccountDone) {
        if !matches!(self.scene, Scene::Working(..)) {
            return;
        }
        let Scene::Working(_, kb, field) = std::mem::replace(&mut self.scene, Scene::Choose) else {
            return;
        };
        match done {
            AccountDone::Registered { code, gamertag } => {
                self.changed = true;
                self.code = code;
                self.gamertag = gamertag;
                self.goto(Scene::Code);
            }
            AccountDone::Restored { gamertag } => {
                self.changed = true;
                self.gamertag = gamertag;
                self.gamerpic = crate::screens::settings_of(self.dev).gamerpic;
                self.after_account();
            }
            AccountDone::Renamed { gamertag } => {
                self.changed = true;
                self.gamertag = gamertag;
                self.scene = Scene::Keys(kb, field);
                self.close();
            }
            // the flow sets no picture
            AccountDone::GamerpicSet | AccountDone::AvatarSet => {}
            AccountDone::ProfileSet { .. } => {
                self.changed = true;
                self.scene = Scene::Keys(kb, field);
                self.close();
            }
            AccountDone::NeedsInvite { .. } => {
                let mut k = self.keyboard(Field::Invite);
                k.prompt = Some(self.words.invite_needed.clone());
                self.goto(Scene::Keys(Box::new(k), Field::Invite));
            }
            AccountDone::Failed(why) => {
                let mut kb = kb;
                kb.refused(why);
                kb.returned();
                self.goto(Scene::Keys(kb, field));
                self.sounds.push(hud::INACTIVE_SELECT.into());
            }
        }
        self.sounds.append(&mut self.hud.sounds);
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let mut moving = self.hud.tick(dt) || self.opened_t < OPEN_SECONDS;
        self.opened_t = (self.opened_t + dt).min(OPEN_SECONDS);
        if let Some(t) = &mut self.closing_t {
            *t += dt;
        }
        self.sounds.append(&mut self.hud.sounds);
        if let Some(p) = &mut self.press {
            *p += dt * crate::art::FPS;
            if *p >= hud::PRESS_FRAMES {
                self.press = None;
            }
            moving = true;
        }
        // the keyboard: its sounds, a Done, and the name check while a gamertag is typed
        let mut sent = None;
        let mut edited = false;
        if let Scene::Keys(k, field) = &mut self.scene {
            moving |= k.tick(dt);
            self.sounds.append(&mut k.sounds);
            if std::mem::take(&mut k.submitted) {
                sent = Some((k.text().trim().to_string(), *field));
            }
            edited = k.take_edited() && matches!(field, Field::Gamertag | Field::Rename);
            if edited {
                k.prompt = None;
            }
        }
        if edited {
            self.check_in = Some(CHECK_AFTER);
        }
        // a setting of this PC is saved here and the flow closes; the rest goes to the account thread
        let sent = match sent {
            Some((text, Field::Setting(key))) => {
                self.save_setting(key, &text);
                None
            }
            other => other,
        };
        if let Some((text, field)) = sent {
            self.check_in = None;
            let words = match field {
                Field::Recovery => self.words.restoring.clone(),
                Field::Rename => self.words.renaming.clone(),
                Field::Profile(_) => self.words.saving.clone(),
                _ => self.words.creating.clone(),
            };
            if let Scene::Keys(k, f) = std::mem::replace(&mut self.scene, Scene::Choose) {
                self.goto(Scene::Working(words, k, f));
            }
            self.sounds.append(&mut self.hud.sounds);
            self.send(text, field);
        }
        if let Some(t) = &mut self.check_in {
            *t -= dt;
            moving = true;
            if *t <= 0.0 {
                self.check_in = None;
                let name = self.kb().map(|k| k.text().trim().to_string()).unwrap_or_default();
                if !name.is_empty() {
                    account::check_name(name, self.dev, self.check_tx.clone());
                }
            }
        }
        if let Ok((name, answer)) = self.check_rx.try_recv() {
            let free = self
                .words
                .strings
                .tr_args("name-available", &[("gamertag", FluentValue::from(name.clone()))]);
            if let Some(k) = self.kb()
                && !k.busy
                && k.text().trim() == name
                && let Some(a) = answer
            {
                k.prompt = Some(match a {
                    Ok(()) => free,
                    Err(why) => why,
                });
            }
        }
        if let Ok(done) = self.account_rx.try_recv() {
            self.account_answer(done);
        }
        // waiting on a thread: keep drawing so the answer is seen when it comes
        moving || matches!(self.scene, Scene::Working(..)) || self.check_in.is_some()
    }

    pub fn legend(&self) -> Vec<(char, String)> {
        let (sel, back) = (('A', self.words.select.clone()), ('B', self.words.back.clone()));
        match &self.scene {
            Scene::Keys(..) => Vec::new(),
            Scene::Working(..) => Vec::new(),
            Scene::Code if self.mode == Mode::FirstRun => vec![sel],
            Scene::Choose if self.drawn_a0.get() && self.page() => vec![sel],
            Scene::Azimuth => vec![sel],
            Scene::SettingUp if self.setup.installing => vec![sel],
            _ => vec![sel, back],
        }
    }

    /// The rows' places on the HUD canvas.
    fn row_rect(&self, i: usize) -> R {
        match self.scene {
            Scene::Choose => r(290.0, 163.0 + 46.0 * i as f32, 272.0, 46.0),
            _ => {
                let first = 383.0 - 28.0 * (self.rows.len() as f32 - 1.0);
                r(139.0, first + 28.0 * i as f32, 287.0, 28.0)
            }
        }
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if let Scene::Keys(k, _) = &self.scene {
            return k.hit(x, y);
        }
        if self.drawn_a0.get() {
            return (0..self.rows.len()).find(|&i| self.a0_row(i).contains(x, y));
        }
        let (hx, hy) = hud::to_hud(x, y);
        (0..self.rows.len()).find(|&i| self.row_rect(i).contains(hx, hy))
    }

    pub fn hover(&mut self, i: usize) {
        match self.kb() {
            Some(k) => k.hover(i),
            None => self.set_focus(i),
        }
    }

    pub fn click(&mut self, i: usize) {
        let focus = self.focus;
        match self.kb() {
            Some(k) => k.click(i),
            None if i == focus => self.press(),
            None => {}
        }
    }

    pub fn draw(&self, s: &Surface, th: &Theme, alpha: f32) {
        // the Guide's dim over everything behind it (guide.cpp Guide::draw), out again as the flow closes
        let open = ease_guide(self.opened_t / OPEN_SECONDS);
        let shut = self.closing_t.map_or(0.0, |t| ease_guide(t / OPEN_SECONDS));
        let dim = open * (1.0 - shut) * alpha;
        let a0 = th.encore && self.mode != Mode::Rename;
        self.drawn_a0.set(a0);
        if a0 && self.page() {
            // canvas A0: the first run is a page of its own, the dash's backdrop and vignette under it, its title over them
            let view = s.visible();
            s.gradient(view, &th.backdrop, -90.0, dim);
            s.radial(
                r(
                    view.x + view.w * (0.5 - 905.0 / 1280.0),
                    view.y + view.h * (396.0 - 560.0) / 720.0,
                    view.w * 1810.0 / 1280.0,
                    view.h * 1120.0 / 720.0,
                ),
                &[(0.0, [0, 0, 0, 0]), (0.5, [0, 0, 0, 0]), (1.0, [0, 0, 0, 97])],
                dim,
            );
            self.draw_a0_head(s, dim);
        }
        if a0 && !matches!(self.scene, Scene::Keys(..)) {
            if !self.page() {
                s.fill(s.visible(), [0, 0, 0, DIM], dim);
                self.draw_a0_head(s, dim);
            }
            return self.draw_a0(s, th, dim);
        }
        s.fill(s.visible(), [0, 0, 0, DIM], dim);
        if let Scene::Keys(k, _) = &self.scene {
            // the Guide's keyboard page, opening with the Guide's zoom
            let zoom = OPEN_ZOOM + (1.0 - OPEN_ZOOM) * open;
            k.draw(s, th, open * (1.0 - shut) * alpha, zoom);
            return;
        }
        let s = hud::surface(s);
        self.hud.draw(&s, th, alpha);
        let a = self.hud.content() * alpha;
        if a > 0.0 {
            match &self.scene {
                Scene::Choose => {
                    hud::head(&s, &self.words.sign_in, 243.0, 110.0, 153.0, a);
                    self.draw_rows(&s, th, RowVisual::SignIn, a);
                }
                Scene::Keys(..) => {}
                Scene::Working(text, _, _) => {
                    hud::paragraph(
                        &s,
                        text,
                        r(247.0, 266.0, 356.0, 70.0),
                        12.0,
                        hud::ink(th, [16, 18, 20, 153]),
                        [0; 4],
                        Al::Center,
                        a,
                    );
                }
                Scene::Code => self.draw_code(&s, th, a),
                Scene::Done => self.draw_done(&s, th, a),
                // A0's setup pages are the Encore theme's only
                _ => {}
            }
            hud::legend(&s, self.hud.legend_at(), &self.legend(), th.encore, a);
        }
    }

    // ---- the Encore theme: canvas A0 ("Initial Setup"), the same scenes as one centred card under a title

    /// The first run proper is a page of its own; the flows opened from Settings stand over the screen they came from.
    fn page(&self) -> bool {
        self.mode == Mode::FirstRun && !self.from_keys
    }

    /// The page's title and which of A0's six pages it is (None: no count, as Settings' flows and the signed-in card have none).
    fn a0_title(&self) -> (String, Option<u32>) {
        let w = &self.words;
        let first = self.mode == Mode::FirstRun;
        let field = match &self.scene {
            Scene::Keys(_, f) | Scene::Working(_, _, f) => Some(*f),
            _ => None,
        };
        match (&self.scene, field) {
            (Scene::Choose, _) => (w.welcome.clone(), Some(1)),
            (_, Some(Field::Recovery)) => (w.recovery_title.clone(), first.then_some(1)),
            (_, Some(_)) => (w.your_gamertag.clone(), first.then_some(1)),
            (Scene::Code, _) => (w.your_code.clone(), first.then_some(2)),
            (Scene::Azimuth, _) => (format!("Azimuth {}", encore_core::azimuth::VERSION), Some(3)),
            (Scene::GameFolder, _) => (self.game.name().to_string(), Some(4)),
            (Scene::SettingUp, _) => (w.setting_up.clone(), Some(5)),
            (Scene::Linux, _) => (w.linux.clone(), Some(5)),
            (Scene::Ready, _) => (w.ready.clone(), Some(6)),
            _ => (w.signed_in.clone(), None),
        }
    }

    /// A0's title (32 px light from (320, 118) on a 40 line) and its count at the card's right edge (18.67 px).
    fn draw_a0_head(&self, s: &Surface, op: f32) {
        let (title, step) = self.a0_title();
        let ink = rgb(235, 235, 235);
        s.text(
            &title,
            r(A0_CARD.x, 118.0, A0_CARD.w - 210.0, 40.0),
            24.0,
            Face::Light,
            ink,
            [15, 15, 15, 102],
            Al::Start,
            Al::Center,
            op,
        );
        if let Some(n) = step {
            let words = self
                .words
                .strings
                .tr_args("setup-step", &[("step", FluentValue::from(n)), ("total", FluentValue::from(A0_STEPS))]);
            s.text(
                &words,
                r(A0_CARD.x + A0_CARD.w - 200.0, 128.0, 200.0, 22.0),
                14.0,
                Face::Regular,
                ink,
                [0; 4],
                Al::End,
                Al::Center,
                op,
            );
        }
    }

    /// Where the rows start in the card: under the code's box (18 above it, 64 high, 6 under), under the signed-in line, or at the top.
    fn a0_rows_top(&self) -> f32 {
        match self.scene {
            Scene::Code => A0_CARD.y + 18.0 + self.a0_code_h() + 6.0,
            Scene::Done | Scene::Working(..) => A0_CARD.y + A0_ROW_H,
            Scene::SettingUp if !self.a0_parts().is_empty() => A0_CARD.y + 6.0 + A0_ROW_H * self.a0_parts().len() as f32 + 6.0,
            _ => A0_CARD.y,
        }
    }

    /// The code in lines that fit its box: a code of more than six groups breaks after the dash half way (the board's sample is one
    /// line; Encore's codes are longer).
    fn a0_code_lines(&self) -> Vec<String> {
        let groups: Vec<&str> = self.code.split('-').collect();
        if groups.len() <= 6 {
            return vec![self.code.clone()];
        }
        let half = groups.len().div_ceil(2);
        vec![format!("{}-", groups[..half].join("-")), groups[half..].join("-")]
    }

    fn a0_code_h(&self) -> f32 {
        2.0 * A0_CODE_PAD + A0_CODE_LINE * self.a0_code_lines().len() as f32
    }

    fn a0_row(&self, i: usize) -> R {
        r(A0_CARD.x, self.a0_rows_top() + A0_ROW_H * i as f32, A0_CARD.w, A0_ROW_H)
    }

    /// A row's words on A0 (its first page says it as the board does) and its picture at the row's right end (the console's own; my
    /// picks for the board's symbols).
    fn a0_label<'a>(&'a self, row: &'a hud::Row) -> &'a str {
        match row.key.as_str() {
            "create" => &self.words.create_account,
            "recover" => &self.words.have_code,
            _ => &row.label,
        }
    }

    fn a0_icon(&self, key: &str) -> &'static str {
        match key {
            "create" => "dash/ico_64x_AddFriends.png",
            "recover" => "ico_32x_lock.png",
            "copy" => "ico_64x_TransferCable.png",
            "save" | "az-zip" => "ico_32x_MU.png",
            "saved" | "azimuth" | "su-continue" | "lx-continue" => "ico_32x_next.png",
            "customize" => "ico_64x_friend.png",
            "done" | "to-dash" => "ico_32x_home.png",
            "az-folder" | "gf-choose" | "lx-prefix" => "ico_32x_Folder.png",
            "az-download" => "ico_32x_Download.png",
            "az-support" => "ico_32x_weblink.png",
            "gf-found" => "ico_32x_check.png",
            "su-cancel" => "ico_64x_cancel.png",
            "lx-proton" => "ico_32x_systemSet.png",
            "play" => "ico_96x_play.png",
            _ => "",
        }
    }

    /// What a setup row says at its right: Azimuth found, its download going, the game's folder found, Proton's choices.
    fn a0_meta(&self, key: &str) -> String {
        let (w, st) = (&self.words, &self.setup);
        let or_auto = |v: &str| if v.is_empty() { w.automatic.clone() } else { v.to_string() };
        match key {
            "az-folder" if st.azimuth => w.found.clone(),
            "az-download" if st.az_busy => w.az_installing.clone(),
            "gf-found" => w.found.clone(),
            "lx-proton" => or_auto(&st.proton),
            "lx-prefix" => or_auto(&st.prefix),
            _ => String::new(),
        }
    }

    /// The game's parts on the setting-up page: its setup as read (details.rs setup_rows), what is fine and what is not.
    fn a0_parts(&self) -> Vec<&crate::details::Line> {
        self.setup
            .report
            .as_ref()
            .map(|r| crate::details::setup_rows(&r.lines))
            .unwrap_or_default()
    }

    /// Board A0's progress list: each part 46 high from 6 into the card, its state's picture (done, going in, waiting), its name, its
    /// version in MUTED and a 120 x 8 bar (the accent on (183, 189, 193)): full when the part is fine, the install's share on the
    /// first part that is not while it goes in.
    fn draw_a0_parts(&self, s: &Surface, g: &crate::theme::Guide, op: f32) {
        let parts = self.a0_parts();
        let first_open = parts.iter().position(|l| l.3 == Some(false));
        for (i, l) in parts.iter().enumerate() {
            let a = r(A0_CARD.x, A0_CARD.y + 6.0 + A0_ROW_H * i as f32, A0_CARD.w, A0_ROW_H);
            let cy = a.y + a.h / 2.0;
            s.fill(r(a.x, a.y + a.h - 1.5, a.w, 1.5), g.n.line, op);
            let fine = l.3 != Some(false);
            let going = !fine && self.setup.installing && Some(i) == first_open;
            let pic = if fine {
                "ico_32x_check.png"
            } else if going {
                "ico_32x_Download.png"
            } else {
                ""
            };
            if !pic.is_empty() {
                let tint = if fine { rgb(255, 255, 255) } else { g.n.tab_text };
                s.image(pic, r(a.x + 18.0, cy - 12.0, 24.0, 24.0), tint, op);
            }
            crate::encore::text(s, 20.0, a.x + 18.0 + 28.0 + 12.0, cy, 300.0, Al::Start, g.n.tab_text, &l.0, op);
            let bar = r(a.x + a.w - 18.0 - 120.0, cy - 4.0, 120.0, 8.0);
            let version = if fine || l.2.is_empty() { &l.1 } else { &l.2 };
            crate::encore::text(s, 17.0, bar.x - 12.0, cy, 200.0, Al::End, g.n.muted, version, op);
            s.fill(bar, rgb(0xb7, 0xbd, 0xc1), op);
            let share = match (fine, going, self.setup.progress) {
                (true, _, _) => 1.0,
                (false, true, Some((d, t))) if t > 0 => (d as f32 / t as f32).clamp(0.0, 1.0),
                _ => 0.0,
            };
            if share > 0.0 {
                s.fill(r(bar.x, bar.y, bar.w * share, bar.h), g.accent, op);
            }
        }
    }

    /// The card (640 wide from (320, 178), PANE, its soft shadow), its rows 46 high (22 px words 18 in, a 1.5 rule in LINE under each,
    /// the accent's bar with INK on the focused one, the picture 26 across 14 from the right), the code's box on the code's page (white,
    /// 1.5 border, 24 px), and the keys under it all from (90, 655) as the Guide's rings. Mine (the board has neither): the working line
    /// and the signed-in line as the card's first line in MUTED, and what Copy or Save did and why the code matters under the card.
    fn draw_a0(&self, s: &Surface, th: &Theme, op: f32) {
        let g = &th.guide;
        let n = self.rows.len() as f32;
        let bottom = self.a0_rows_top() + A0_ROW_H * n;
        let card = r(A0_CARD.x, A0_CARD.y, A0_CARD.w, (bottom - A0_CARD.y).max(A0_CARD.h));
        crate::chrome::soft_shadow(s, card, 9.0, 0.22 * op);
        s.fill(card, g.n.pane, op);
        let (x, w) = (A0_CARD.x + 18.0, A0_CARD.w - 36.0);
        match &self.scene {
            Scene::Code => {
                let b = r(x, A0_CARD.y + 18.0, w, self.a0_code_h());
                s.fill(b, rgb(255, 255, 255), op);
                s.p.rect_stroke(
                    s.rect(b),
                    0.0,
                    eframe::egui::Stroke::new(1.5 * s.s, crate::art::colour(rgb(0x9a, 0xa1, 0xa6), op)),
                    eframe::egui::StrokeKind::Inside,
                );
                for (i, line) in self.a0_code_lines().iter().enumerate() {
                    let l = r(b.x, b.y + A0_CODE_PAD + A0_CODE_LINE * i as f32, b.w, A0_CODE_LINE);
                    s.text(line, l, 18.0, Face::Regular, rgb(0x1f, 0x24, 0x28), [0; 4], Al::Center, Al::Center, op);
                }
            }
            Scene::Working(text, _, _) => {
                crate::encore::text(s, 20.0, x, A0_CARD.y + A0_ROW_H / 2.0, w, Al::Start, g.n.muted, text, op);
            }
            Scene::Done => {
                let line = self
                    .words
                    .strings
                    .tr_args("signed-in-as", &[("gamertag", FluentValue::from(self.gamertag.clone()))]);
                crate::encore::text(s, 20.0, x, A0_CARD.y + A0_ROW_H / 2.0, w, Al::Start, g.n.muted, &line, op);
            }
            Scene::SettingUp => self.draw_a0_parts(s, g, op),
            _ => {}
        }
        for (i, row) in self.rows.iter().enumerate() {
            let a = self.a0_row(i);
            let lit = i == self.focus;
            if lit {
                s.fill(a, g.accent, op);
            }
            s.fill(r(a.x, a.y + a.h - 1.5, a.w, 1.5), g.n.line, op);
            let label = self.a0_label(row);
            let pic = self.a0_icon(&row.key);
            let ink = match (lit, row.enabled) {
                (true, _) => g.ink,
                (false, true) => g.n.tab_text,
                (false, false) => g.n.disabled,
            };
            let cy = a.y + a.h / 2.0;
            // the value at the right, before the picture's 30-unit box (17 px; MUTED, INK on the bar)
            let meta = self.a0_meta(&row.key);
            let right = a.x + a.w - 14.0 - 30.0 - 10.0;
            let mw = if meta.is_empty() {
                0.0
            } else {
                crate::encore::text(s, 17.0, right, cy, a.w * 0.45, Al::End, if lit { g.ink } else { g.n.muted }, &meta, op) + 12.0
            };
            crate::encore::text(s, 22.0, a.x + 18.0, cy, (right - mw - a.x - 18.0).max(0.0), Al::Start, ink, label, op);
            if !pic.is_empty() {
                // the green tick is a picture in its own colours (the pack has no white one); the others are glyphs in the row's ink
                let tint = if pic == "ico_32x_check.png" { rgb(255, 255, 255) } else { ink };
                s.image(pic, r(a.x + a.w - 14.0 - 28.0, cy - 13.0, 26.0, 26.0), tint, op);
            }
        }
        // under the card (mine): why the code matters, and what Copy or Save did
        let mut y = card.y + card.h + 16.0;
        if matches!(self.scene, Scene::Code) {
            let lines = crate::encore::para(s, 18.0, A0_CARD.x, y, A0_CARD.w, 3, g.n.muted, &self.words.explain, op);
            y += lines as f32 * 24.0 + 8.0;
        }
        if let Some(note) = &self.note {
            crate::encore::para(s, 18.0, A0_CARD.x, y, A0_CARD.w, 2, rgb(235, 235, 235), note, op);
        }
        let keys: Vec<(&str, String)> = self.legend().into_iter().map(|(k, t)| (if k == 'A' { "A" } else { "B" }, t)).collect();
        crate::encore::legend(s, g, &keys, 90.0, 655.0, op);
    }

    fn draw_rows(&self, s: &Surface, th: &Theme, v: RowVisual, alpha: f32) {
        for (i, row) in self.rows.iter().enumerate() {
            let a = self.row_rect(i);
            let focused = i == self.focus;
            let press = self.press.filter(|_| focused).map(|p| p / hud::PRESS_FRAMES);
            hud::draw_row(s, th, v, a.x, a.y, a.w, row, focused, press, alpha);
        }
    }

    fn message(&self, s: &Surface, th: &Theme, text: &str, alpha: f32) {
        hud::paragraph(
            s,
            text,
            r(158.0, 75.0, 254.0, 150.0),
            12.0,
            hud::ink(th, rgb(51, 58, 64)),
            [0; 4],
            Al::Start,
            alpha,
        );
    }

    fn draw_code(&self, s: &Surface, th: &Theme, alpha: f32) {
        hud::head(s, &self.words.recovery_code, 156.0, 36.0, 272.0, alpha);
        self.message(s, th, &self.words.explain, alpha);
        hud::shader(s, th, r(426.0, 61.0, 287.0, 350.0), alpha);
        let white = rgb(235, 235, 235);
        let lh = hud::line_height(s, 13.0);
        let lines = hud::paragraph(s, &self.code, r(443.0, 74.0, 251.0, 200.0), 13.0, white, [0; 4], Al::Start, alpha);
        if let Some(n) = &self.note {
            let y = 74.0 + (lines as f32 + 1.0) * lh;
            hud::paragraph(s, n, r(443.0, y, 251.0, 390.0 - y), 11.0, white, [0; 4], Al::Start, alpha);
        }
        self.draw_rows(s, th, RowVisual::Standard, alpha);
    }

    fn draw_done(&self, s: &Surface, th: &Theme, alpha: f32) {
        hud::head(s, &self.words.signed_in, 156.0, 36.0, 272.0, alpha);
        let line = self
            .words
            .strings
            .tr_args("signed-in-as", &[("gamertag", FluentValue::from(self.gamertag.clone()))]);
        self.message(s, th, &line, alpha);
        hud::shader(s, th, r(426.0, 61.0, 287.0, 350.0), alpha);
        gamer_card(s, th, 426.0, 61.0, &self.gamertag, self.gamerpic, alpha);
        self.draw_rows(s, th, RowVisual::Standard, alpha);
    }
}

/// The player's gamer card at the top of a description pane whose top-left corner is (x, y), ported from the FH2MP Guide's
/// `Guide::profile_side` (guide-xbox-one: guide/src/community.cpp, its Xbox 360 theme's colours in theme.cpp `XBOX360` and ui.h
/// `raised_fill`), which lays it out as gamercard.xur does: a band 103 high across the pane ((205,208,211) down to (185,189,194)), the
/// card 270 x 85 nine in from the band's corner in CARD (227,227,227), its title bar 24 high in the theme's accent ((0,138,0) in Xbox)
/// with the gamertag 9 in, 16 units high, in the accent's ink (235), and the gamer picture 61 square under the bar. The Guide's fact
/// rows (Club, Gamerscore, Name) are left out: Encore does not have them here.
fn gamer_card(s: &Surface, th: &Theme, x: f32, y: f32, gamertag: &str, gamerpic: u32, alpha: f32) {
    let (band, bar, pic) = (103.0, 24.0, 61.0);
    let raised = if th.x360 {
        vec![(0.0, rgb(205, 208, 211)), (1.0, rgb(185, 189, 194))]
    } else {
        th.form_panel.to_vec()
    };
    s.gradient(r(x, y, 287.0, band), &raised, -90.0, alpha);
    let (cx, cy) = (x + 9.0, y + 9.0);
    let card = if th.x360 { rgb(227, 227, 227) } else { th.form_panel[0].1 };
    s.fill(r(cx, cy, 270.0, 85.0), card, alpha);
    s.fill(r(cx, cy, 270.0, bar), th.form_bar, alpha);
    // 16 units high: 12 pt
    s.text(
        gamertag,
        r(cx + 9.0, cy, 270.0 - 18.0, bar),
        12.0,
        Face::Regular,
        th.form_ink_focus,
        [0; 4],
        Al::Start,
        Al::Center,
        alpha,
    );
    s.image(
        &crate::art::player_picture(gamerpic),
        r(cx, cy + bar, pic, pic),
        rgb(255, 255, 255),
        alpha,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Canvas A0's setup pages: Azimuth asks for System's own rows and has no way back; the game's folder found is used; while the
    /// parts go in there is no Continue nor Back, and once in Continue has the focus; Ready plays the game once the flow has closed.
    #[test]
    fn a0s_setup_pages_ask_the_dash_and_move_on() {
        let strings = Strings::new("en-US");
        let mut f = Flow::first_run(false, &strings);
        f.drawn_a0.set(true);
        f.goto(Scene::Azimuth);
        assert_eq!(
            f.rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
            ["az-folder", "az-download", "az-zip", "az-support"]
        );
        assert_eq!(f.legend().len(), 1, "Select alone");
        f.back();
        assert!(matches!(f.scene, Scene::Azimuth), "no way back to the account");
        f.setup.azimuth = false;
        f.press();
        assert!(
            matches!(&f.setup_ask, Some(SetupAsk::Key(k, _)) if k == "azimuth"),
            "a folder list over the page"
        );
        f.setup_ask = None;
        f.set_focus(1);
        f.press();
        assert!(matches!(&f.setup_ask, Some(SetupAsk::Key(k, _)) if k == "azimuth-download"));
        assert!(f.setup.az_busy);
        f.setup_ask = None;
        f.press();
        assert_eq!(f.setup_ask, None, "not twice while it goes in");

        f.setup.found = Some(r"D:\Games\ForzaHorizon3".into());
        f.setup.game_dir = String::new();
        f.goto(Scene::GameFolder);
        assert_eq!(f.rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["gf-found", "gf-choose"]);
        f.press();
        assert_eq!(f.setup_ask, Some(SetupAsk::UseFolder(r"D:\Games\ForzaHorizon3".into())));

        f.setup.installing = true;
        f.goto(Scene::SettingUp);
        assert!(!f.rows[1].enabled, "no Continue while the parts go in");
        assert_eq!(f.legend().len(), 1);
        f.setup_installed(Ok(vec![]));
        assert_eq!((f.focus, f.rows[1].enabled), (1, true));
        f.press();
        assert!(matches!(f.scene, Scene::Ready) || (LINUX && matches!(f.scene, Scene::Linux)));
        f.goto(Scene::Ready);
        assert_eq!(f.rows[0].label, "Play Forza Horizon 3".replace("Forza Horizon 3", f.game.name()));
        f.press();
        assert_eq!(f.setup_ask, Some(SetupAsk::Play));
        assert!(f.closing_t.is_some());
    }

    /// Canvas A0: drawn as the Encore theme's card, the pointer finds the rows 46 high from the card's top at y 178; the first page has
    /// no Back; a code of Encore's length breaks over two lines at a dash and the rows move down under its box.
    #[test]
    fn a0s_card_finds_its_rows_and_has_no_way_back_from_welcome() {
        let strings = Strings::new("en-US");
        let mut f = Flow::first_run(false, &strings);
        f.drawn_a0.set(true);
        assert_eq!(f.hit(400.0, 178.0 + 10.0), Some(0));
        assert_eq!(f.hit(400.0, 178.0 + 46.0 + 10.0), Some(1));
        assert_eq!(f.hit(300.0, 178.0 + 10.0), None, "left of the card");
        assert_eq!(f.legend().len(), 1, "Select alone");
        f.back();
        assert!(matches!(f.scene, Scene::Choose) && f.closing_t.is_none());
        f.code = "FH2R1-AAAAA-BBBBB-CCCCC-DDDDD-EEEEE-FFFFF-GGGGG".into();
        f.goto(Scene::Code);
        assert_eq!(f.a0_code_lines(), ["FH2R1-AAAAA-BBBBB-CCCCC-", "DDDDD-EEEEE-FFFFF-GGGGG"]);
        assert_eq!(f.hit(400.0, 178.0 + 18.0 + 96.0 + 6.0 + 10.0), Some(0), "Copy, under the box");
    }

    /// The launch command (dialogs.py Settings > Command) is a setting of this PC: what is typed is what is kept, and it opens on the
    /// one there is.
    #[test]
    fn the_launch_command_is_typed_into_the_settings() {
        let mut s = encore_core::settings::Settings::default();
        set_setting(&mut s, "custom_command", "gamescope -- wine {exe}");
        assert_eq!(s.custom_command, "gamescope -- wine {exe}");
        assert_eq!(setting_value(&s, "custom_command"), "gamescope -- wine {exe}");
        set_setting(&mut s, "custom_command", "");
        assert_eq!(s.custom_command, "", "an empty line clears it");
        assert_eq!(SETTING_FIELDS[0], ("custom_command", "row-launch-command", 300));
    }

    fn strings() -> Strings {
        Strings::new("en-US")
    }

    fn settle(f: &mut Flow) {
        for _ in 0..60 {
            f.tick(1.0 / 60.0);
        }
    }

    #[test]
    fn every_word_the_flow_reads_is_in_the_english_strings() {
        let english = encore_core::i18n::ids(encore_core::i18n::SOURCE);
        for id in IDS.iter().chain(["kb-space", "kb-backspace", "button-select", "button-back"].iter()) {
            assert!(english.contains_key(*id), "{id} is not in locales/en-US");
        }
    }

    /// The first run opens on the Half blade with the HUD's open sound and offers the two ways in.
    #[test]
    fn the_first_run_opens_on_create_or_recover() {
        let f = Flow::first_run(true, &strings());
        assert_eq!(f.sounds, [hud::OPEN]);
        assert_eq!(f.hud.target(), Blade::Half);
        let keys: Vec<&str> = f.rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["create", "recover"]);
    }

    #[test]
    fn create_opens_the_keyboard_on_the_full_blade_and_b_comes_back() {
        let mut f = Flow::first_run(true, &strings());
        settle(&mut f);
        f.sounds.clear();
        f.pad(PadEvent::A);
        assert!(f.typing());
        assert_eq!(f.hud.target(), Blade::Full);
        assert_eq!(f.sounds, [hud::SELECT], "the Guide's push: the row's select, no HUD sound");
        settle(&mut f);
        assert_eq!(
            f.sounds,
            [hud::SELECT],
            "the keyboard is the Guide's page: the HUD's blade does not play under it"
        );
        f.back();
        assert!(!f.typing());
        assert_eq!(f.hud.target(), Blade::Half);
        assert_eq!(f.sounds.iter().filter(|s| *s == hud::BACK).count(), 1);
    }

    #[test]
    fn the_choice_list_wraps_as_userlist_does() {
        let mut f = Flow::first_run(true, &strings());
        f.pad(PadEvent::Up);
        assert_eq!(f.focus, 1);
        f.pad(PadEvent::Down);
        assert_eq!(f.focus, 0);
    }

    /// A new account's code: Copy and Save, and the flow cannot be left by B until "I've Saved It".
    #[test]
    fn a_new_accounts_code_must_be_acknowledged_before_leaving() {
        let mut f = Flow::sample(true, &strings(), "code", "FH2R1-ABCDE".into());
        let keys: Vec<&str> = f.rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["copy", "save", "saved"]);
        f.back();
        assert_eq!(f.sounds, [hud::INACTIVE_SELECT]);
        assert!(!f.closed() && f.hud.target() == Blade::Full);
        f.pad(PadEvent::A);
        assert_eq!(f.copy.as_deref(), Some("FH2R1-ABCDE"));
        assert_eq!(f.note.as_deref(), Some("Copied"));
        f.pad(PadEvent::Down);
        f.pad(PadEvent::Down);
        f.pad(PadEvent::Down);
        assert_eq!(f.focus, 2, "Congratulations' rows do not wrap");
        f.pad(PadEvent::A);
        assert!(matches!(f.scene, Scene::Done));
        // signed in, the FH2MP launcher's setup goes on to Azimuth (wizard.py _azimuth): Set Up Azimuth opens its list in Settings
        let keys: Vec<&str> = f.rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["customize", "azimuth", "done"]);
        f.pad(PadEvent::Down);
        f.pad(PadEvent::A);
        assert_eq!(f.next.as_deref(), Some("azimuth"));
        assert_eq!(f.hud.target(), Blade::Closed);
    }

    #[test]
    fn showing_the_code_from_settings_ends_with_done_and_b_closes() {
        let mut f = Flow::show_code(true, &strings(), "FH2R1-ABCDE".into());
        assert_eq!(f.rows.last().map(|r| r.key.as_str()), Some("done"));
        settle(&mut f);
        f.sounds.clear();
        f.back();
        assert_eq!(f.sounds, [hud::BACK, hud::CLOSE]);
        settle(&mut f);
        assert!(f.closed());
    }

    /// A refusal goes back to the keyboard it came from, where its prompt is, with the text kept.
    #[test]
    fn a_refused_name_goes_back_to_the_keyboard_with_why() {
        let mut f = Flow::first_run(true, &strings());
        f.pad(PadEvent::A);
        f.type_text("Major Nelson");
        // as the dash does when Done is pressed: the text goes out (here the answer is given by hand)
        if let Some(k) = f.kb() {
            k.submit();
        }
        if let Scene::Keys(k, fl) = std::mem::replace(&mut f.scene, Scene::Choose) {
            f.goto(Scene::Working("Creating account…".into(), k, fl));
        }
        assert_eq!(f.hud.target(), Blade::Half);
        f.account_answer(AccountDone::Failed("That gamertag is taken.".into()));
        let Scene::Keys(k, Field::Gamertag) = &f.scene else {
            panic!("not back at the keyboard")
        };
        assert_eq!(k.prompt.as_deref(), Some("That gamertag is taken."));
        assert_eq!(k.text(), "Major Nelson");
        assert!(!k.busy);
    }

    #[test]
    fn a_restored_account_skips_the_code_and_lands_signed_in() {
        let mut f = Flow::first_run(true, &strings());
        let kb = Box::new(f.keyboard(Field::Recovery));
        f.goto(Scene::Working("Signing in…".into(), kb, Field::Recovery));
        f.account_answer(AccountDone::Restored { gamertag: "Maplefox".into() });
        assert!(matches!(f.scene, Scene::Done));
        assert!(f.changed);
        assert_eq!(f.gamertag, "Maplefox");
    }

    #[test]
    fn a_server_that_wants_an_invite_asks_for_it_on_the_keyboard() {
        let mut f = Flow::first_run(true, &strings());
        let kb = Box::new(f.keyboard(Field::Gamertag));
        f.goto(Scene::Working("".into(), kb, Field::Gamertag));
        f.account_answer(AccountDone::NeedsInvite { gamertag: "X".into() });
        let Scene::Keys(k, Field::Invite) = &f.scene else {
            panic!("no invite keyboard")
        };
        assert_eq!(k.prompt.as_deref(), Some("This server takes new accounts with an invite code."));
    }

    #[test]
    fn rows_hit_where_they_are_drawn() {
        let f = Flow::sample(true, &strings(), "code", String::new());
        // Congratulations: Done at (139,383) 287 x 28 on the HUD canvas
        let (x, y) = (hud::X0 + 150.0 * hud::K, 390.0 * hud::K);
        assert_eq!(f.hit(x, y), Some(2));
        assert_eq!(f.hit(hud::X0 + 150.0 * hud::K, 330.0 * hud::K), Some(0));
    }
}

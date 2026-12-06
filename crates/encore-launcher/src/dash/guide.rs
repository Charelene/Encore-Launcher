//! The Guide in the dash: the in-game Guide's own code (crates/encore-guide: guide/src compiled into Encore), over whatever the dash
//! shows, as the 360's Guide was one module (hud.xex) over whatever ran, the dashboard included (17559 firmware: GuideMain.xur's Y is
//! "Xbox Home", Friends and chat are Guide.Friends.xex and Guide.ChatAndMessenger.xex, not dash.xex). Start held for 1.5 s (a ring
//! fills in the window's corner meanwhile, guide/src/hold_ring.h) or Home opens and closes it; while it is open it takes the pad and the
//! keys. It asks with the session the dash signed in with (encore_core::session, so it never signs in itself) and talks over the chat
//! link the dash serves, except while a game Encore started runs, whose own Guide has the link then.
//!
//! On every platform: the launcher has no Friends, Messages, Lobbies or players' cards of its own: the Lobbies tiles open the Guide on its
//! Lobbies page (guide/src/lobbies.cpp), a tab per game. Forza Horizon 2's are the Guide's own to read (the FH2MP server); Forza Horizon
//! 3's the dash reads from the FH3MP server (socialnet.rs) while their tab is on screen and hands to the Guide, and holds and lets go
//! their seats when the Guide asks. The dash's own Lobbies screen (lobbies.rs) stays only for where the Guide did not start.

use super::Dash;
use crate::pad::PadEvent;
use eframe::egui;

/// What the dash opens the Guide on. Each is the Guide's only page while the dash has it open (as a gamercard is the game's): B closes
/// the Guide and the pad is the dash's again; a screen opened from the page goes back to it first. The Guide's menu is what Start held
/// opens, not what B on one of these shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Open {
    Friends,
    Messages,
    /// A player's card (a lobby's player), as the 360's gamer card was the Guide's.
    Profile(u64),
    /// Lobbies, a tab per game, on this game's (the Lobbies tiles).
    Lobbies(crate::details::Game),
}

pub(super) struct Host {
    guide: encore_guide::Guide,
    session: Option<encore_guide::Session>,
    link: Option<(u16, [u8; 32])>,
    /// art::PICTURE_VERSION and the stock picture chosen when the player's picture was last handed over (None: never).
    picture: Option<(u32, u32)>,
    /// The Guide theme it wears (a key of the Guide's) and how it is laid out: the dash's Theme and Color (encore_core::guide_look).
    theme: String,
    /// None: to be given again (a choice on the Guide may have left it out of step with what was last given).
    layout: Option<encore_guide::Layout>,
    /// The games last given to the Guide's Games page (None: never) and whether the Guide was open then.
    games: Option<Vec<encore_guide::GameEntry>>,
    was_open: bool,
    /// Where the Guide was last painted (the window, in points), for the mouse.
    rect: Option<egui::Rect>,
    /// The mouse wheel's travel not yet a notch (points).
    wheel: f32,
    /// The players online last handed over (None: never).
    online: Option<[Option<i64>; 2]>,
}

/// The Guide's layout for the dash's Theme (`360`, `xb1`, `encore`).
fn layout_of(dash: &str) -> encore_guide::Layout {
    use encore_guide::Layout;
    match encore_core::guide_look::layout(dash) {
        0 => Layout::X360,
        1 => Layout::XboxOne,
        _ => Layout::Encore,
    }
}

/// `dash` and `colour`: the dash's Theme and Color (its settings, or `--dash` and `--theme`), which the Guide over the dash wears as its
/// layout and theme, whatever the game's Guide chose (the dash's settings come first; Play writes them into the game's Guide's files).
/// The Guide's other files (notifications, voice) are where the game's Guide keeps them, in Azimuth's data\bin, so a choice made in
/// either Guide is the other's too; with no Azimuth yet, in Encore's settings folder.
pub(super) fn start(dev: bool, s: &encore_core::settings::Settings, dash: &str, colour: &str) -> Option<Host> {
    let azimuth = std::path::Path::new(&s.azimuth_dir);
    let dir = if azimuth.join("azimuth.exe").is_file() {
        azimuth.to_path_buf()
    } else {
        encore_core::paths::config_dir(dev)
    };
    // Windows: the game's Guide's own faces, from Windows; elsewhere the dash's (faces.rs: the player's Segoe UI, else Selawik)
    let fonts = if cfg!(windows) {
        encore_guide::Fonts::default()
    } else {
        let face = |f: &str| crate::faces::face(f).map(|(b, _)| b);
        encore_guide::Fonts {
            text: face("segoeui.ttf"),
            bold: face("segoeuib.ttf"),
            one: face("seguisb.ttf"),
            ..Default::default()
        }
    };
    let (theme, layout) = (encore_core::guide_look::theme(dash, colour), layout_of(dash));
    let mut guide = encore_guide::Guide::start_with_fonts(
        encore_guide::Config {
            dir,
            gamertag: s.gamertag.clone(),
            log: |line| tracing::info!(target: "guide", "{line}"),
        },
        fonts,
    )?;
    guide.set_layout(layout);
    guide.set_theme(&theme);
    tracing::info!(target: "guide", theme = %theme, layout = ?layout, "guide.started");
    Some(Host {
        guide,
        session: None,
        link: None,
        picture: None,
        theme,
        layout: Some(layout),
        rect: None,
        wheel: 0.0,
        online: None,
        games: None,
        was_open: false,
    })
}

/// The games the Guide's Games page lists (Achievements opens the page of them): the six titles of the launcher's My Games, in its order,
/// each with its package's logo, `<game folder>\Mount\Logo.png` (the extracted Xbox One package's own), when the Azimuth folder's
/// azimuth.ini names a game folder that holds the package (the one Play starts it from). The titles the launcher cannot run (and Forza
/// Horizon 2 while details::FH2_ON is off) have no package to look in: listed, not installed, no logo.
fn games_now(dev: bool) -> Vec<encore_guide::GameEntry> {
    games_in(&crate::screens::settings_of(dev), dev)
}

/// `games_now` for these settings.
fn games_in(s: &encore_core::settings::Settings, dev: bool) -> Vec<encore_guide::GameEntry> {
    use crate::details::Game;
    use encore_core::azimuth;
    crate::games::titles()
        .into_iter()
        .map(|t| {
            let package = t.game.and_then(|g| {
                let folder = match g {
                    Game::Fh2 => std::path::PathBuf::from(&s.azimuth_dir),
                    Game::Fh3 => encore_fh3::play::Fh3::new(s.clone(), dev, Default::default(), Default::default()).folder(),
                };
                let ini = azimuth::Ini::read(&folder).ok()?;
                let wanted = azimuth::title_folder(&ini, g.title());
                (!wanted.is_empty())
                    .then(|| azimuth::game_dir(&wanted))
                    .filter(|d| azimuth::is_game_dir(g.title(), d))
            });
            encore_guide::GameEntry {
                id: t.art.into(),
                name: t.name.into(),
                installed: package.is_some(),
                logo: package.and_then(|d| std::fs::read(d.join("Mount").join("Logo.png")).ok()),
            }
        })
        .collect()
}

/// How far the mouse wheel turns for one row (points), as the dash's lists have it (dash.rs).
const WHEEL_NOTCH: f32 = 50.0;

/// The Guide's pad event for the dash's: the right stick has none (the Guide turns no carousel).
fn pad_of(e: PadEvent) -> Option<encore_guide::Pad> {
    use encore_guide::Pad;
    Some(match e {
        PadEvent::Toggle => Pad::Toggle,
        PadEvent::Up => Pad::Up,
        PadEvent::Down => Pad::Down,
        PadEvent::Left => Pad::Left,
        PadEvent::Right => Pad::Right,
        PadEvent::A => Pad::A,
        PadEvent::B => Pad::B,
        PadEvent::X => Pad::X,
        PadEvent::Y => Pad::Y,
        PadEvent::Lb => Pad::Lb,
        PadEvent::Rb => Pad::Rb,
        PadEvent::Start => Pad::Start,
        PadEvent::Lt => Pad::Lt,
        PadEvent::Rt => Pad::Rt,
        PadEvent::Ls => Pad::L3,
        PadEvent::RsLeft | PadEvent::RsRight => return None,
    })
}

/// A PC's keys while the Guide is open, as the game's Guide takes them (overlay.cpp's window procedure): typing, the keys go into the
/// keyboard's line (Backspace, Enter as Done, Escape as B, Left and Right as LB and RB, the caret); else the arrows, Enter and Space as
/// A, Escape and Backspace as B. The dash's own X, Y and shoulder keys too, as the rest of the dash has them.
fn keys(i: &egui::InputState, typing: bool) -> (Vec<PadEvent>, Vec<char>) {
    use egui::Key;
    let (mut pads, mut chars) = (Vec::new(), Vec::new());
    if typing {
        for ev in &i.events {
            match ev {
                egui::Event::Text(t) | egui::Event::Paste(t) => chars.extend(t.chars().filter(|c| !c.is_control())),
                egui::Event::Key { key, pressed: true, .. } => match key {
                    Key::Backspace => chars.push('\u{8}'),
                    Key::Enter => chars.push('\r'),
                    Key::Escape => pads.push(PadEvent::B),
                    Key::ArrowLeft => pads.push(PadEvent::Lb),
                    Key::ArrowRight => pads.push(PadEvent::Rb),
                    _ => {}
                },
                _ => {}
            }
        }
        return (pads, chars);
    }
    for (k, e) in [
        (Key::ArrowUp, PadEvent::Up),
        (Key::ArrowDown, PadEvent::Down),
        (Key::ArrowLeft, PadEvent::Left),
        (Key::ArrowRight, PadEvent::Right),
        (Key::Enter, PadEvent::A),
        (Key::Space, PadEvent::A),
        (Key::Escape, PadEvent::B),
        (Key::Backspace, PadEvent::B),
        (Key::X, PadEvent::X),
        (Key::Y, PadEvent::Y),
        (Key::PageUp, PadEvent::Lb),
        (Key::PageDown, PadEvent::Rb),
        (Key::Q, PadEvent::Lb),
        (Key::E, PadEvent::Rb),
    ] {
        if i.key_pressed(k) && !(k == Key::Enter && i.modifiers.alt) {
            pads.push(e);
        }
    }
    if i.pointer.secondary_clicked() || i.pointer.button_clicked(egui::PointerButton::Extra1) {
        pads.push(PadEvent::B);
    }
    (pads, chars)
}

impl Dash {
    /// The dash's Theme or Color changed: the Guide is laid out and coloured as the dash is, in every layout and colour.
    pub(super) fn guide_look(&mut self, dash: &str, colour: &str) {
        if let Some(h) = &mut self.guide {
            let (theme, layout) = (encore_core::guide_look::theme(dash, colour), layout_of(dash));
            if h.layout != Some(layout) {
                h.layout = Some(layout);
                h.guide.set_layout(layout);
            }
            if theme != h.theme {
                h.guide.set_theme(&theme);
                h.theme = theme;
            }
        }
    }

    /// A look chosen on the Guide (its Theme page, or Settings > System) is the dash's setting: saved, then worn by both.
    fn guide_chose(&mut self, what: &str, f: impl FnOnce(&mut encore_core::settings::Settings)) {
        // the Guide has already put on what was chosen, which may not be what the dash's settings map to (Xbox over the dash's Xbox 360
        // Theme is its light `xbox360`): give both again
        if let Some(h) = &mut self.guide {
            h.theme.clear();
            h.layout = None;
        }
        match encore_core::settings::Settings::edit(&encore_core::paths::config_dir(self.dev), self.dev, f) {
            Ok(s) => tracing::info!(target: "settings", setting = what, dash = %s.dash, theme = %s.theme, by = "guide", "settings.changed"),
            Err(e) => tracing::warn!(target: "settings", error = %e, "settings.not_saved"),
        }
        self.apply_settings();
    }

    /// Opens the Guide on Friends, Messages, Lobbies or a player's card (B on that page closes it again). -> false when the Guide did
    /// not start.
    pub(super) fn guide_open(&mut self, what: Open) -> bool {
        if let Some(h) = &mut self.guide {
            match what {
                Open::Friends => h.guide.open_friends(),
                Open::Messages => h.guide.open_messages(),
                Open::Profile(x) => h.guide.open_profile(x),
                Open::Lobbies(g) => h.guide.open_lobbies(g == crate::details::Game::Fh3),
            }
            tracing::info!(target: "guide", what = ?what, "guide.opened_by_dash");
            return true;
        }
        false
    }

    /// The pad's and the keys' events for the Guide: Start held opens or closes it over anything; while it is open everything goes
    /// to it and nothing to the dash under it. -> whether the Guide took the input.
    /// Whether the Guide is open over the dash (the avatar editor takes no input then).
    pub(super) fn guide_is_open(&self) -> bool {
        self.guide.as_ref().is_some_and(|h| h.guide.is_open())
    }

    pub(super) fn guide_input(&mut self, ctx: &egui::Context, events: &mut Vec<PadEvent>) -> bool {
        if let Some(h) = &mut self.guide {
            let toggles = events.iter().filter(|e| **e == PadEvent::Toggle).count();
            events.retain(|e| *e != PadEvent::Toggle);
            for _ in 0..toggles {
                h.guide.toggle();
            }
            if !h.guide.is_open() {
                return toggles > 0;
            }
            let (keyed, chars) = ctx.input(|i| keys(i, h.guide.typing()));
            for e in events.drain(..).chain(keyed) {
                if let Some(p) = pad_of(e) {
                    h.guide.pad(p);
                }
            }
            for c in chars {
                h.guide.type_char(c);
            }
            // the mouse, as the design canvas has it: a row under the pointer takes the focus, a left click chooses what is under it
            // (a row, a blade's tab, a legend's button), the wheel moves the focus a row a notch
            if let Some(rect) = h.rect {
                let (pos, moved, click, scroll) = ctx.input(|i| {
                    // the wheel as the dash reads it (dash.rs): a line is a notch, up is positive here
                    let scroll: f32 = i
                        .raw
                        .events
                        .iter()
                        .map(|ev| match ev {
                            egui::Event::MouseWheel { unit, delta, .. } => {
                                delta.y
                                    * match unit {
                                        egui::MouseWheelUnit::Line => WHEEL_NOTCH,
                                        egui::MouseWheelUnit::Page => WHEEL_NOTCH * 3.0,
                                        egui::MouseWheelUnit::Point => 1.0,
                                    }
                            }
                            _ => 0.0,
                        })
                        .sum();
                    (
                        i.pointer.latest_pos(),
                        i.pointer.delta() != egui::Vec2::ZERO,
                        i.pointer.primary_clicked(),
                        scroll,
                    )
                });
                h.wheel += scroll;
                let notches = (h.wheel / WHEEL_NOTCH).trunc();
                h.wheel -= notches * WHEEL_NOTCH;
                if let Some(pos) = pos
                    && (moved || click || notches != 0.0)
                {
                    h.guide.pointer(ctx, rect, pos, moved, click, notches as i32);
                }
            }
            return true;
        }
        false
    }

    /// Each frame: the session and the chat link the Guide uses follow the dash's, the player's picture follows a change, and what the
    /// Guide asked of the dash is done (Play for a place held in someone's game, a toast's sound).
    pub(super) fn guide_logic(&mut self, ctx: &egui::Context) {
        {
            let Some(h) = &mut self.guide else { return };
            // the games of the Games page: asked of the disk when the Guide opens (the folders do not move meanwhile), and given again only
            // when they differ
            let open = h.guide.is_open();
            if h.games.is_none() || (open && !h.was_open) {
                let games = games_now(self.dev);
                if h.games.as_ref() != Some(&games) {
                    h.guide.set_games(&games);
                    h.games = Some(games);
                }
            }
            h.was_open = open;
            // Start held toward the Guide's hold: the hold ring (pad.rs keeps it None while the dash is behind the game)
            h.guide.set_hold(ctx, crate::pad::held(), crate::window::BUTTON_HEIGHT);
            let base = encore_core::api::Api::current().base().to_string();
            let session = encore_core::session::global().kept(&base).and_then(|r| {
                let token = encore_core::session::token_of(&r);
                let a = &r["account"];
                (!token.is_empty()).then(|| encore_guide::Session {
                    server: base.clone(),
                    xuid: a["xuid"].as_u64().unwrap_or(0),
                    token: token.to_string(),
                    gamertag: a["gamertag"].as_str().unwrap_or("").to_string(),
                })
            });
            if session != h.session {
                tracing::info!(target: "guide", signed_in = session.is_some(), "guide.session");
                h.guide.set_session(session.as_ref());
                h.session = session;
            }
            // the game's own Guide has the link while a game Encore started runs (one Guide at a time, chatlink.rs)
            let link = (!encore_core::session::global().game_running())
                .then(|| self.community.net.as_ref().and_then(|n| n.chat_link()))
                .flatten()
                .map(|d| (d.port, d.secret));
            if link != h.link {
                tracing::info!(target: "guide", linked = link.is_some(), "guide.chat_link");
                h.guide.set_chat_link(link);
                h.link = link;
            }
            // the player's picture as the dash shows it: their own, else the stock one chosen (the game's Guide reads Azimuth's
            // data\player.png, which Play writes from the same)
            let v = (crate::art::PICTURE_VERSION.load(std::sync::atomic::Ordering::Relaxed), self.gamerpic);
            if h.picture != Some(v) {
                h.picture = Some(v);
                let own = crate::art::OWN_PICTURE
                    .load(std::sync::atomic::Ordering::Relaxed)
                    .then(|| crate::art::OWN_PICTURE_PATH.get().and_then(|p| std::fs::read(p).ok()))
                    .flatten();
                let png = own.or_else(|| self.art.picture_bytes(&crate::art::stock_picture(self.gamerpic)));
                h.guide.set_gamerpic(png.as_deref());
            }
            // the players online, as Home's captions say them (notices.rs), for the Lobbies page's tabs
            if h.online != Some(self.flow.info.online) {
                h.online = Some(self.flow.info.online);
                h.guide.set_online(self.flow.info.online);
            }
            // Forza Horizon 3's lobbies are read while their tab is on screen (and the community more often, as the Lobbies screen has it)
            let fh3 = h.guide.wants_fh3_lobbies();
            if fh3 != self.community.guide_fh3 {
                self.community.guide_fh3 = fh3;
                let screen = self.stack.iter().any(|s| matches!(s, crate::screen::Screen::Lobbies(_)));
                if let (Some(net), false) = (&self.community.net, screen) {
                    net.send(crate::socialnet::Cmd::Open(fh3));
                    net.send(crate::socialnet::Cmd::WatchLobbies(fh3.then_some(crate::details::Game::Fh3)));
                }
            }
            let commands = h.guide.take_commands();
            for c in commands {
                match c {
                    encore_guide::DashCommand::Resume => {}
                    encore_guide::DashCommand::JoinGame { fh3, gamertag, kind, .. } => {
                        tracing::info!(target: "guide", host = %gamertag, kind = %kind, fh3, "guide.join_game");
                        let g = if fh3 { crate::details::Game::Fh3 } else { crate::details::Game::Fh2 };
                        self.start_play_from_lobby(g, ctx);
                    }
                    // a seat in Forza Horizon 3's lobbies: the FH3MP server's, which the dash talks to; its answer goes back to the Guide
                    encore_guide::DashCommand::Fh3Lobby(ask) => {
                        use crate::socialnet::Cmd;
                        let fh3 = crate::details::Game::Fh3;
                        let (cmd, mark) = match ask {
                            encore_guide::Fh3LobbyAsk::Hold(id) => (Cmd::HoldLobby(fh3, id), (false, false)),
                            encore_guide::Fh3LobbyAsk::HoldNew(kind) => (Cmd::HoldNew(fh3, kind), (false, true)),
                            encore_guide::Fh3LobbyAsk::Cancel => (Cmd::CancelHold(fh3), (true, false)),
                        };
                        match &self.community.net {
                            Some(net) => {
                                self.community.guide_ask = Some(mark);
                                net.send(cmd);
                            }
                            None => self.guide_fh3_done(Err("Can't reach the server."), mark.0, mark.1),
                        }
                    }
                    // a theme chosen on the Guide's Theme page is the dash's colour (Preferences > Type and Color); its Xbox 360 is the
                    // Xbox 360 theme's Xbox, so the dash takes that Theme too
                    encore_guide::DashCommand::Theme(key) => {
                        let colour = encore_core::guide_look::colour(&key);
                        let x360 = key == "xbox360";
                        self.guide_chose("theme", |s| {
                            s.theme = colour;
                            if x360 {
                                s.dash = "360".into();
                            }
                        });
                    }
                    // a layout chosen on the Guide's Settings > System is the dash's Theme (Preferences > Theme)
                    encore_guide::DashCommand::Layout(l) => {
                        let dash = encore_core::guide_look::dash_of_layout(l as u8);
                        self.guide_chose("dash", |s| s.dash = dash.into());
                    }
                    encore_guide::DashCommand::GuideSound(name) => self.sounds.play(name),
                    encore_guide::DashCommand::Sound(t) => self.sounds.play(match t {
                        encore_guide::Tone::Toast => "ach/normal",
                        encore_guide::Tone::Rare => "ach/rare",
                        encore_guide::Tone::Mythic => "ach/mythic",
                    }),
                }
            }
        }
    }
}

impl Dash {
    /// Forza Horizon 3's lobbies as the FH3MP server listed them, or why they could not be read, for the Guide's Lobbies.
    pub(super) fn guide_fh3_lobbies(&mut self, l: Result<&encore_core::lobbies::Lobbies, &str>) {
        if let Some(h) = &mut self.guide {
            match l {
                Ok(l) => h.guide.set_fh3_lobbies(Ok(&lobbies_json(l))),
                Err(why) => h.guide.set_fh3_lobbies(Err(why)),
            }
        }
    }

    /// The answer to a seat of Forza Horizon 3's the Guide asked for.
    pub(super) fn guide_fh3_done(&mut self, r: Result<(), &str>, cancel: bool, new_lobby: bool) {
        if let Some(h) = &mut self.guide {
            h.guide.fh3_lobby_done(r, cancel, new_lobby);
        }
    }
}

/// The lobbies in the FH3MP server's own JSON (`/fh3mp/v1/lobbies`), which the Guide reads as it reads the FH2MP server's.
fn lobbies_json(l: &encore_core::lobbies::Lobbies) -> String {
    let rooms: Vec<serde_json::Value> = l
        .rooms
        .iter()
        .map(|r| {
            serde_json::json!({
                "id": r.id, "kind": r.kind, "map": r.map, "status": r.status, "event": r.event, "events": r.events,
                "players": r.players, "held": r.held, "occupied": r.occupied, "capacity": r.capacity, "pending": r.pending,
                "members": r.members.iter().map(|m| serde_json::json!({"xuid": m.xuid.to_string(), "gamertag": m.gamertag})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let hold = l.hold.as_ref().map_or(
        serde_json::Value::Null,
        |h| serde_json::json!({"id": h.id, "kind": h.kind, "map": h.map, "new": h.new, "expiresAt": h.expires_at}),
    );
    serde_json::json!({"lobbies": rooms, "reservation": hold, "time": l.time}).to_string()
}

/// The Guide over everything the dash drew (its boxes and notifications too), as the game's Guide is over the game: every frame, open
/// or not, since its notifications come while it is closed. A function of the Guide alone, so the dash can call it while its surface
/// still borrows the rest of it.
pub(super) fn paint(host: &mut Option<Host>, ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect) {
    if let Some(h) = host {
        h.rect = Some(rect);
        h.guide.paint(ctx, painter, rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_is_laid_out_as_the_dashs_theme() {
        use encore_guide::Layout;
        assert_eq!(layout_of("360"), Layout::X360);
        assert_eq!(layout_of("xb1"), Layout::XboxOne);
        assert_eq!(layout_of("encore"), Layout::Encore);
    }

    /// The Games page lists the launcher's six titles in its order, with the package's logo (`Mount\Logo.png`) of the one azimuth.ini
    /// names a folder for (Forza Horizon 2 here), Forza Horizon 3, which it does not, and the four the launcher cannot run listed without.
    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn the_games_page_lists_the_six_titles_with_their_package_logos() {
        let dir = std::env::temp_dir().join(format!("encore-guide-games-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (az, game) = (dir.join("azimuth"), dir.join("ForzaHorizon2"));
        std::fs::create_dir_all(game.join("Mount")).unwrap();
        std::fs::write(game.join("Mount").join(encore_fh2::TITLE.exe), b"MZ").unwrap();
        std::fs::write(game.join("Mount").join("Logo.png"), b"the logo").unwrap();
        encore_core::azimuth::configure_game(&az, &encore_fh2::TITLE, &game.display().to_string(), false).unwrap();
        let mut s = encore_core::settings::Settings::default();
        s.azimuth_dir = az.display().to_string();

        let games = games_in(&s, true);
        let ids: Vec<&str> = games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["fh2", "fh3", "fh", "fm4", "fm5", "fm6"]);
        let names: Vec<&str> = games.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Forza Horizon 2",
                "Forza Horizon 3",
                "Forza Horizon",
                "Forza Motorsport 4",
                "Forza Motorsport 5",
                "Forza Motorsport 6"
            ]
        );
        // Forza Horizon 2 is the launcher's only while details::FH2_ON: off, it is listed like the titles it cannot run
        let fh2_runs = crate::details::fh2_on();
        assert_eq!(games[0].installed, fh2_runs);
        assert_eq!(games[0].logo, fh2_runs.then(|| b"the logo".to_vec()));
        assert!(games[1..].iter().all(|g| !g.installed && g.logo.is_none()), "{games:?}");

        // a package with no Logo.png: still installed, no logo
        std::fs::remove_file(game.join("Mount").join("Logo.png")).unwrap();
        let games = games_in(&s, true);
        assert!(games[0].installed == fh2_runs && games[0].logo.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Which sound each gesture plays, as XB360_DASH (Trinculo54/XB360_DASH) plays it. Its sounds are events (`SoundCue`, src/AudioEngine.h:41-60)
//! that its Navigator queues on input (src/Navigator.cpp) and main.cpp drains once a frame; which wav an event plays is per kind of screen,
//! because the 360's control templates name different sounds for the same gesture (src/AudioEngine.h:16-40):
//!
//! - `Kind::Tiles`: every hub tile template (HubSlotContainer, btn_LiveTile, SmallLibrarySlot, MarketplaceSlot, PinSlotSquare) and the
//!   page selector (HubScene_Twist, HubScene_TwistButton) play dash.xsb cues: the hub, My Games' cases, Game Details' live tiles.
//! - `Kind::List`: btn_1line_icon_1text, the settings lists' template, plays sharedres files: the settings lists, Game Details' rows.
//!
//! XB360_DASH's own sounds.txt (the file that binds events to wavs) is not in its repository; the bindings below are the ones its
//! AudioEngine.h and Navigator.cpp comments name. The page swipe is the dash bank's snd_channelup (right) and snd_channeldown (left)
//! (Variables.xur SoundChannelUp / SoundChannelDown), picked by the user against a 360 recording.

/// XB360_DASH's SoundCue events that Encore's screens can raise (src/AudioEngine.h:41-52). `Legend` is the legend's X / Y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// once, as the hub arrives (main.cpp:137-143)
    FirstStart,
    /// focus landing on an item
    Focus,
    /// ...on a disabled one
    FocusInactive,
    /// focus landing on the page selector from a tile
    TwistFocus,
    /// the surface sliding a page left: along the selector, LB, or walking off a page's left edge
    TwistLeft,
    /// ...right
    TwistRight,
    /// A
    Select,
    /// A on a disabled item
    SelectInactive,
    /// B that leaves a screen
    Back,
    /// X / Y on a legend
    Legend,
    /// LB / RB stepping along My Games' row: left (down) and right (up)
    ChannelDown,
    ChannelUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tiles,
    List,
}

/// The pack file (`<source>/<name>`) `cue` plays on a `kind` screen; None = silent.
pub fn file(kind: Kind, cue: Cue) -> Option<&'static str> {
    use Cue::*;
    Some(match (kind, cue) {
        // _HubSceneHomepage/HostScene -> control_kinect (AudioEngine.h:28-29)
        (Kind::Tiles, FirstStart) => "cue/control_kinect",
        (Kind::List, FirstStart) => return None,
        // hub tiles: focus -> slot_roll_on, disabled focus -> btn_InactiveFocus (AudioEngine.h:16-19)
        (Kind::Tiles, Focus) => "cue/slot_roll_on",
        (Kind::Tiles, FocusInactive) => "cue/btn_InactiveFocus",
        // btn_1line_icon_1text: focus -> sharedres://btn_Focus.xma (AudioEngine.h:23-24); a disabled row's focus plays
        // sharedres://btn_InactiveFocus.xma (the user's choice 2026-11-16: XB360_DASH's binding for it is in its unpublished sounds.txt)
        (Kind::List, Focus) => "xam/btn_Focus",
        (Kind::List, FocusInactive) => "xam/btn_InactiveFocus",
        // HubScene_Twist, HubScene_TwistButton -> roll_on (AudioEngine.h:21-22, Navigator.cpp:822-826)
        (Kind::Tiles, TwistFocus) => "cue/roll_on",
        (Kind::List, TwistFocus) => return None,
        // the page swipe: the user matched it to a 360 recording (channel up right, channel down left; Variables.xur SoundChannelUp /
        // SoundChannelDown), where XB360_DASH plays its page sound (Navigator.cpp:816-821, 831-851, 972-975)
        (_, TwistLeft) => "cue/snd_channeldown",
        (_, TwistRight) => "cue/snd_channelup",
        // hub tiles: select -> snd_buttonselect, disabled select -> btn_InactiveSelect (AudioEngine.h:16-20)
        (Kind::Tiles, Select) => "cue/snd_buttonselect",
        (Kind::Tiles, SelectInactive) => "cue/btn_InactiveSelect",
        // btn_1line_icon_1text: select -> sharedres://btn_Select.xma, disabled select -> sharedres://btn_InactiveSelect.xma (AudioEngine.h:23-26)
        (Kind::List, Select) => "xam/btn_Select",
        (Kind::List, SelectInactive) => "xam/btn_InactiveSelect",
        // legend_B -> snd_buttonback; legend_A / X / Y -> snd_buttonselect (AudioEngine.h:27; Variables.xur SoundButtonBack / SoundButtonSelect)
        (_, Back) => "cue/snd_buttonback",
        (_, Legend) => "cue/snd_buttonselect",
        // user, matched to a 360 recording; Variables.xur SoundChannelUp / SoundChannelDown
        (_, ChannelDown) => "cue/snd_channeldown",
        (_, ChannelUp) => "cue/snd_channelup",
    })
}

/// `file` on the hub's kind of screen.
pub fn tiles(cue: Cue) -> &'static str {
    file(Kind::Tiles, cue).unwrap_or("")
}

/// LB / RB on My Games: the channel sound, rightwards (`true`) up, leftwards down.
pub fn channel(right: bool) -> &'static str {
    tiles(if right { Cue::ChannelUp } else { Cue::ChannelDown })
}

/// The page sound: the surface slid a page right (`true`) or left.
pub fn page(right: bool) -> &'static str {
    tiles(if right { Cue::TwistRight } else { Cue::TwistLeft })
}

/// Every file `file` names, for loading them up front (AudioEngine.cpp:229-241 decodes every cue at start).
pub fn all() -> Vec<&'static str> {
    use Cue::*;
    let mut out: Vec<&'static str> = Vec::new();
    for kind in [Kind::Tiles, Kind::List] {
        for cue in [
            FirstStart,
            Focus,
            FocusInactive,
            TwistFocus,
            TwistLeft,
            TwistRight,
            Select,
            SelectInactive,
            Back,
            Legend,
            ChannelDown,
            ChannelUp,
        ] {
            if let Some(f) = file(kind, cue)
                && !out.contains(&f)
            {
                out.push(f);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{list_row as lr, live_tile as lt};

    #[test]
    fn each_gesture_plays_xb360_dash_s_sound() {
        use Cue::*;
        let t = |c| file(Kind::Tiles, c);
        let l = |c| file(Kind::List, c);
        assert_eq!(t(FirstStart), Some("cue/control_kinect"));
        assert_eq!(t(Focus), Some("cue/slot_roll_on"));
        assert_eq!(t(FocusInactive), Some("cue/btn_InactiveFocus"));
        assert_eq!(t(TwistFocus), Some("cue/roll_on"));
        assert_eq!(t(TwistLeft), Some("cue/snd_channeldown"));
        assert_eq!(t(TwistRight), Some("cue/snd_channelup"));
        assert_eq!(t(Select), Some("cue/snd_buttonselect"));
        assert_eq!(t(SelectInactive), Some("cue/btn_InactiveSelect"));
        assert_eq!(t(Back), Some("cue/snd_buttonback"));
        assert_eq!(t(Legend), Some("cue/snd_buttonselect"));
        assert_eq!(l(FirstStart), None);
        assert_eq!(l(Focus), Some("xam/btn_Focus"));
        assert_eq!(l(FocusInactive), Some("xam/btn_InactiveFocus"));
        assert_eq!(l(TwistFocus), None);
        assert_eq!(l(TwistLeft), Some("cue/snd_channeldown"));
        assert_eq!(l(TwistRight), Some("cue/snd_channelup"));
        assert_eq!(l(Select), Some("xam/btn_Select"));
        assert_eq!(l(SelectInactive), Some("xam/btn_InactiveSelect"));
        assert_eq!(l(Back), Some("cue/snd_buttonback"));
        assert_eq!(l(Legend), Some("cue/snd_buttonselect"));
        assert_eq!(t(ChannelUp), Some("cue/snd_channelup"));
        assert_eq!(t(ChannelDown), Some("cue/snd_channeldown"));
    }

    /// The segment tables in timeline.rs name the same files as this table.
    #[test]
    fn the_templates_segments_agree() {
        let cue = |s| lt::cue(s).map(|c| format!("cue/{c}"));
        assert_eq!(cue(lt::FOCUS).as_deref(), file(Kind::Tiles, Cue::Focus));
        assert_eq!(cue(lt::FOCUS_DISABLE).as_deref(), file(Kind::Tiles, Cue::FocusInactive));
        assert_eq!(cue(lt::PRESS).as_deref(), file(Kind::Tiles, Cue::Select));
        assert_eq!(cue(lt::PRESS_DISABLE).as_deref(), file(Kind::Tiles, Cue::SelectInactive));
        assert_eq!(lr::sound(lr::FOCUS), file(Kind::List, Cue::Focus));
        assert_eq!(lr::sound(lr::FOCUS_DISABLE), file(Kind::List, Cue::FocusInactive));
        assert_eq!(lr::sound(lr::PRESS), file(Kind::List, Cue::Select));
        assert_eq!(lr::sound(lr::PRESS_DISABLE), file(Kind::List, Cue::SelectInactive));
    }

    #[test]
    fn all_lists_each_file_once() {
        let a = all();
        assert_eq!(a.len(), 13);
        assert!(a.contains(&"cue/snd_channeldown") && a.contains(&"xam/btn_InactiveSelect"));
    }
}

#[cfg(test)]
mod hub_tests {
    use crate::hub::{Dir, Hub, Item, pages};

    fn after(h: &mut Hub, f: impl FnOnce(&mut Hub)) -> Vec<String> {
        h.sounds.clear();
        f(h);
        std::mem::take(&mut h.sounds)
    }

    #[test]
    fn the_hub_plays_xb360_dash_s_sounds() {
        let mut h = Hub::new(pages(false));
        assert_eq!(h.sounds, vec!["cue/control_kinect"], "FirstStart as the hub arrives");
        // the hub takes no input while it arrives (XB360_DASH): past it
        h.skip_intro();
        // an item on the same page (Play Game to its panel): the focus sound; onto a tile that does nothing yet: InactiveFocus
        assert_eq!(after(&mut h, |h| h.go(Dir::Right)), vec!["cue/slot_roll_on"]);
        h.set_focus(Item::Tile(0, 1));
        assert_eq!(
            after(&mut h, |h| h.go(Dir::Down)),
            vec!["cue/btn_InactiveFocus"],
            "News has no headlines yet"
        );
        // off the page's edge: the focus sound and the page sound (Friends opens its page: its focus sound is slot_roll_on)
        h.set_focus(Item::Panel(0));
        assert_eq!(after(&mut h, |h| h.go(Dir::Right)), vec!["cue/slot_roll_on", "cue/snd_channelup"]);
        assert_eq!(h.focus.page(), 1);
        // LB / RB: the page sound alone
        assert_eq!(after(&mut h, |h| h.shoulder(true)), vec!["cue/snd_channelup"]);
        assert_eq!(after(&mut h, |h| h.shoulder(false)), vec!["cue/snd_channeldown"]);
        // onto the selector, along it, and A on it
        h.set_focus(Item::Tile(1, 0));
        assert_eq!(after(&mut h, |h| h.go(Dir::Up)), vec!["cue/roll_on"]);
        assert_eq!(after(&mut h, |h| h.go(Dir::Right)), vec!["cue/snd_channelup"]);
        assert_eq!(after(&mut h, |h| h.go(Dir::Left)), vec!["cue/snd_channeldown"]);
        assert_eq!(after(&mut h, |h| h.shoulder(false)), vec!["cue/snd_channeldown"]);
        assert_eq!(after(&mut h, |h| h.press()), vec!["cue/snd_buttonselect"]);
        // at the first page LB goes nowhere and is silent
        h.set_focus(Item::Tile(0, 0));
        assert_eq!(after(&mut h, |h| h.shoulder(false)), Vec::<String>::new());
    }
}

#[cfg(test)]
mod list_tests {
    use crate::form::{Form, Row};

    #[test]
    fn a_settings_list_plays_btn_1line_icon_1text_s_files() {
        let rows = vec![Row::new("a", "A"), Row::new("b", "B").enabled(false), Row::new("c", "C")];
        let mut f = Form::new("t", "T", rows, "Current Setting", 0);
        f.sounds.clear();
        f.step(true);
        assert_eq!(f.sounds, vec!["xam/btn_InactiveFocus"]);
        f.press();
        assert_eq!(f.sounds.last().map(String::as_str), Some("xam/btn_InactiveSelect"));
        f.step(true);
        f.press();
        assert_eq!(f.sounds.last().map(String::as_str), Some("xam/btn_Select"));
    }
}

#[cfg(test)]
mod games_tests {
    use crate::games::Games;
    use crate::pad::PadEvent;

    #[test]
    fn my_games_shoulders_play_the_channel_sounds() {
        let mut g = Games::new(vec![String::new(); 6], 0, String::new(), vec![String::new(); 6]);
        g.sounds.clear();
        // nothing further left: no step, no sound
        g.pad(PadEvent::Lb);
        assert_eq!((g.focus, g.sounds.len()), (0, 0));
        g.pad(PadEvent::Rb);
        assert_eq!((g.focus, std::mem::take(&mut g.sounds)), (1, vec!["cue/snd_channelup".to_string()]));
        g.pad(PadEvent::Lb);
        assert_eq!((g.focus, std::mem::take(&mut g.sounds)), (0, vec!["cue/snd_channeldown".to_string()]));
        // the d-pad keeps the focus sound
        g.pad(PadEvent::Right);
        assert_eq!(g.sounds.len(), 1);
        assert_ne!(g.sounds[0], "cue/snd_channelup");
        for _ in 0..4 {
            g.pad(PadEvent::Right);
        }
        assert_eq!(g.focus, 5);
        g.sounds.clear();
        g.pad(PadEvent::Rb);
        assert_eq!((g.focus, g.sounds.len()), (5, 0), "nothing further right");
    }
}

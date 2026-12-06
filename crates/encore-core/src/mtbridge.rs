//! The chat session (chat.rs, MTProto on the service's schema) under the screens built on the REST community (community.rs), board item
//! "MTProto chat P2" in Encore: while the session is signed in, what it knows (this player's card, friends and their presence, requests,
//! the club and its messages) is laid over the community's last read, which keeps what the session does not carry yet (direct messages
//! until end-to-end DMs in P3, the players in the game, lobby counts, profile texts, last seen).

use fh2mp_mtproto::tl::{enums, types};

use crate::chat::{self, State, Status};
use crate::community::{Card, Chat, Club, Message, Presence, Snapshot};

/// The club chat's id on the screens (community.rs: the conversation `club`).
pub const CLUB_CHAT: &str = "club";

/// The session is signed in: its lists are the ones to show.
pub fn online(st: &State) -> bool {
    matches!(st.status, Status::Online { .. })
}

/// A contact as the community's card, over the card the community last sent for that player (`rest`): the session's name, level, picture
/// version, presence and club; the rest (profile texts, gamerscore, the lobby's details) as the community had them. A player who is not
/// playing has no lobby; one online has no "last seen".
pub fn card(c: &types::Contact, rest: Option<&Card>) -> Card {
    let u = chat::user(c);
    let mut k = rest.cloned().unwrap_or_default();
    k.xuid = u.id as u64;
    k.gamertag = u.gamertag.clone();
    k.level = i64::from(c.level);
    k.gamerpic_version = c.gamerpic_version as f64;
    k.state = match &c.presence {
        enums::Presence::Offline => Presence::Offline,
        enums::Presence::Online => Presence::Online,
        enums::Presence::Playing(_) => Presence::Playing,
    };
    match &c.presence {
        enums::Presence::Playing(p) if !p.lobby_kind.is_empty() => {
            let mut l = k.lobby.take().unwrap_or_default();
            l.kind = crate::fh2mp_lobbies::kind_and_map(&p.lobby_kind).0;
            k.lobby = Some(l);
        }
        enums::Presence::Playing(_) => {}
        _ => k.lobby = None,
    }
    if k.state != Presence::Offline {
        k.last_seen_ago = None;
    }
    k.club = c.club.as_ref().map(|enums::Club::Club(cl)| Club {
        id: cl.id,
        tag: cl.tag.clone(),
        name: cl.name.clone(),
        role: cl.role.clone(),
        members: i64::from(cl.members),
    });
    k
}

/// The community's last read (`rest`; an empty one before the first) with the session's lists over it, when the session is signed in.
/// The club's conversation takes the session's last message, unread count and last incoming id once its history has loaded; it comes
/// first when the community did not list it.
pub fn overlay(rest: &Snapshot, st: &State) -> Snapshot {
    let mut s = rest.clone();
    if !online(st) {
        return s;
    }
    let known = |x: i64| -> Option<&Card> {
        std::iter::once(&rest.me)
            .chain(&rest.friends)
            .chain(&rest.incoming)
            .chain(&rest.outgoing)
            .find(|c| c.xuid == x as u64)
    };
    let cards = |v: &[types::Contact]| -> Vec<Card> { v.iter().map(|c| card(c, known(chat::user(c).id))).collect() };
    if let Some(me) = &st.me {
        s.me = card(me, known(chat::user(me).id));
    }
    s.friends = cards(&st.friends);
    s.incoming = cards(&st.incoming);
    s.outgoing = cards(&st.outgoing);
    if let Some(c) = st.club.as_ref().filter(|c| c.loaded) {
        let me = st.my_xuid();
        let entry = Chat {
            id: CLUB_CHAT.into(),
            title: format!("[{}] {}", c.tag, c.name),
            last: c.messages.last().map(|m| m.text.clone()).unwrap_or_default(),
            unread: st.unread() as i64,
            last_incoming: c.messages.iter().rev().find(|m| chat::sender(m).id != me).map_or(0, |m| m.id),
        };
        match s.chats.iter_mut().find(|x| x.id == CLUB_CHAT) {
            Some(x) => *x = entry,
            None => s.chats.insert(0, entry),
        }
    }
    // the end-to-end conversations take the community's entry of the same friend (its plaintext DMs expire on the server in 7 days);
    // a friend without one keeps the community's
    if dms_on(st) {
        for e in dm_chats(st) {
            match s.chats.iter_mut().find(|x| x.id == e.id) {
                Some(x) => *x = e,
                None => s.chats.push(e),
            }
        }
    }
    s
}

/// The session is signed in and this install's chat device is the account's: DMs can be end-to-end.
pub fn dms_on(st: &State) -> bool {
    online(st) && st.dm_device == chat::DeviceState::Registered
}

/// The friend whose DM conversation `chat` names (their xuid in decimal), when it runs end to end: DMs are on and the friend's secret chat
/// is not known to be impossible (no chat device yet: then the community's plaintext DMs go on).
pub fn dm_user(st: &State, chat: &str) -> Option<i64> {
    let user: i64 = chat.parse().ok().filter(|&u| u > 0)?;
    let possible = st.dm(user).is_none_or(|d| !matches!(d.link, chat::DmLink::Unavailable(_)));
    (dms_on(st) && possible).then_some(user)
}

/// The club's messages as the community's, oldest first, once its history has loaded.
pub fn club_messages(st: &State) -> Option<Vec<Message>> {
    let c = st.club.as_ref().filter(|c| c.loaded)?;
    Some(
        c.messages
            .iter()
            .map(|m| {
                let u = chat::sender(m);
                Message {
                    id: m.id,
                    sender: u.id as u64,
                    gamertag: u.gamertag.clone(),
                    body: m.text.clone(),
                    created: f64::from(m.date),
                }
            })
            .collect(),
    )
}

/// The end-to-end DM conversations the session keeps on this PC (board item "MTProto chat P3"), as the community's: `id` = the friend's
/// xuid in decimal, as the community names a DM, most recent first. `overlay` leaves the community's DMs as they are; the screens choose.
pub fn dm_chats(st: &State) -> Vec<Chat> {
    st.dms
        .iter()
        .filter_map(|d| {
            let last = d.last.as_ref()?;
            let last_incoming = d
                .messages
                .iter()
                .rev()
                .find(|m| !m.outgoing)
                .map(|m| m.id)
                .or((!last.outgoing).then_some(last.id))
                .unwrap_or(0);
            Some(Chat {
                id: d.user.to_string(),
                title: d.gamertag.clone(),
                last: last.text.clone(),
                unread: d.unread,
                last_incoming,
            })
        })
        .collect()
}

/// A DM conversation's messages as the community's, oldest first, once it was opened (`chat::Cmd::OpenDm`).
pub fn dm_messages(st: &State, user: i64) -> Option<Vec<Message>> {
    let d = st.dm(user).filter(|d| d.loaded)?;
    let me = st.my_xuid();
    let my_tag = st.me.as_ref().map(|c| chat::user(c).gamertag.clone()).unwrap_or_default();
    Some(
        d.messages
            .iter()
            .map(|m| Message {
                id: m.id,
                sender: if m.outgoing { me as u64 } else { user as u64 },
                gamertag: if m.outgoing { my_tag.clone() } else { d.gamertag.clone() },
                body: m.text.clone(),
                created: f64::from(m.date),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Club as ChatClub;
    use crate::community::Lobby;

    fn user(id: i64, tag: &str) -> enums::User {
        enums::User::User(types::User { id, gamertag: tag.into() })
    }

    fn contact(id: i64, tag: &str, presence: enums::Presence) -> types::Contact {
        types::Contact {
            user: user(id, tag),
            level: 12,
            gamerpic_version: 3,
            presence,
            club: Some(enums::Club::Club(types::Club {
                id: 5,
                tag: "FOX".into(),
                name: "Foxes".into(),
                role: "member".into(),
                members: 4,
            })),
        }
    }

    fn post(id: i64, from: i64, text: &str) -> types::ClubMessage {
        types::ClubMessage {
            id,
            club_id: 5,
            sender: user(from, if from == 1 { "Me" } else { "Pixelwolf" }),
            text: text.into(),
            date: 1_700_000_000,
        }
    }

    fn signed_in() -> State {
        State {
            status: Status::Online {
                xuid: 1,
                gamertag: "Me".into(),
            },
            me: Some(contact(1, "Me", enums::Presence::Online)),
            friends: vec![contact(
                2,
                "Pixelwolf",
                enums::Presence::Playing(types::PresencePlaying {
                    lobby_kind: "roadtrip".into(),
                }),
            )],
            incoming: vec![contact(3, "Ridgeline", enums::Presence::Offline)],
            outgoing: vec![],
            club: Some(ChatClub {
                id: 5,
                tag: "FOX".into(),
                name: "Foxes".into(),
                members: 4,
                messages: vec![post(10, 2, "ready?"), post(11, 1, "yes")],
                loaded: true,
                read_max: 9,
            }),
            ..State::default()
        }
    }

    /// The session's friend keeps what only the community had (a motto, the lobby's id), takes the session's presence and lobby kind,
    /// and loses "last seen" while playing; the club's conversation is the session's; DMs and the players in the game stay the
    /// community's.
    #[test]
    fn the_sessions_lists_lie_over_the_communitys_read() {
        let rest = Snapshot {
            friends: vec![Card {
                xuid: 2,
                gamertag: "Pixelwolf".into(),
                motto: "drift or die".into(),
                last_seen_ago: Some(300),
                lobby: Some(Lobby {
                    id: "L7".into(),
                    ..Lobby::default()
                }),
                ..Card::default()
            }],
            chats: vec![Chat {
                id: "2".into(),
                title: "Pixelwolf".into(),
                last: "dm".into(),
                unread: 1,
                last_incoming: 4,
            }],
            players: vec![Card { xuid: 9, ..Card::default() }],
            ..Snapshot::default()
        };
        let s = overlay(&rest, &signed_in());
        let f = &s.friends[0];
        assert_eq!(
            (f.state, f.motto.as_str(), f.last_seen_ago, f.level),
            (Presence::Playing, "drift or die", None, 12)
        );
        assert_eq!(f.lobby.as_ref().map(|l| (l.id.as_str(), l.kind.as_str())), Some(("L7", "roadtrip")));
        assert_eq!(f.club.as_ref().map(|c| c.tag.as_str()), Some("FOX"));
        assert_eq!(s.incoming[0].gamertag, "Ridgeline");
        assert_eq!(s.me.xuid, 1);
        assert_eq!(
            s.chats[0],
            Chat {
                id: "club".into(),
                title: "[FOX] Foxes".into(),
                last: "yes".into(),
                unread: 1,
                last_incoming: 10,
            }
        );
        assert_eq!(s.chats[1].id, "2", "the DM stays the community's");
        assert_eq!(s.players.len(), 1);
        let m = club_messages(&signed_in()).unwrap();
        assert_eq!((m[0].sender, m[0].gamertag.as_str(), m[0].body.as_str()), (2, "Pixelwolf", "ready?"));
    }

    /// With this PC's chat device registered, a friend's end-to-end conversation takes the community's entry of the same id and the
    /// friend's DMs route end to end; a friend whose secret chat cannot be made keeps the community's plaintext DMs; nothing routes end to
    /// end before the device is registered.
    #[test]
    fn end_to_end_dms_take_the_communitys_place_where_they_can() {
        use crate::chat::{DeviceState, Dm, DmLink, DmMessage, MsgState};
        let last = DmMessage {
            id: 7,
            random_id: 1,
            outgoing: false,
            text: "sealed hi".into(),
            date: 1,
            state: MsgState::Unread,
        };
        let mut st = signed_in();
        st.dm_device = DeviceState::Registered;
        st.dms = vec![
            Dm {
                user: 2,
                gamertag: "Pixelwolf".into(),
                link: DmLink::Ready,
                last: Some(last),
                unread: 1,
                ..Dm::default()
            },
            Dm {
                user: 3,
                gamertag: "Ridgeline".into(),
                link: DmLink::Unavailable("no chat device".into()),
                ..Dm::default()
            },
        ];
        let rest = Snapshot {
            chats: vec![Chat {
                id: "2".into(),
                last: "plaintext".into(),
                ..Chat::default()
            }],
            ..Snapshot::default()
        };
        let s = overlay(&rest, &st);
        let dm = s.chats.iter().find(|c| c.id == "2").unwrap();
        assert_eq!((dm.last.as_str(), dm.unread, dm.last_incoming), ("sealed hi", 1, 7));
        assert_eq!(s.chats.iter().filter(|c| c.id == "2").count(), 1);
        assert_eq!(dm_user(&st, "2"), Some(2));
        assert_eq!(dm_user(&st, "9"), Some(9), "a friend not tried yet goes end to end first");
        assert_eq!(dm_user(&st, "3"), None, "no secret chat possible: the community's DMs");
        assert_eq!(dm_user(&st, CLUB_CHAT), None);
        st.dm_device = DeviceState::Unknown;
        assert_eq!(dm_user(&st, "2"), None);
        assert_eq!(overlay(&rest, &st).chats.iter().find(|c| c.id == "2").unwrap().last, "plaintext");
    }

    /// Before the session signs in, the community's read is shown as it came.
    #[test]
    fn a_session_not_signed_in_changes_nothing() {
        let rest = Snapshot {
            friends: vec![Card { xuid: 2, ..Card::default() }],
            ..Snapshot::default()
        };
        let mut st = signed_in();
        st.status = Status::Connecting;
        assert_eq!(overlay(&rest, &st), rest);
    }

    /// The session's DMs as the community's conversations and messages, through `State::apply` as the service feeds it; a fresh one is
    /// shown once and the conversation goes to the top.
    #[test]
    fn the_sessions_dms_in_the_communitys_shapes() {
        use crate::chat::{ChatEvent, DmEvent, DmMessage, MsgState, Shown};
        use crate::dm::DmSummary;
        let mut st = signed_in();
        let msg = |id, outgoing, text: &str, state| DmMessage {
            id,
            random_id: id * 10,
            outgoing,
            text: text.into(),
            date: 1_700_000_000,
            state,
        };
        let mut cmds = vec![];
        st.apply(
            ChatEvent::Dm(DmEvent::List(vec![DmSummary {
                user: 3,
                gamertag: String::new(),
                last: msg(1, true, "hi", MsgState::Read),
                unread: 0,
            }])),
            &mut cmds,
        );
        assert_eq!(dm_messages(&st, 2), None, "not opened");
        st.apply(
            ChatEvent::Dm(DmEvent::History {
                user: 2,
                messages: vec![msg(2, true, "ready?", MsgState::Read)],
            }),
            &mut cmds,
        );
        let shown = st.apply(
            ChatEvent::Dm(DmEvent::Message {
                user: 2,
                message: msg(3, false, "yes", MsgState::Unread),
                fresh: true,
            }),
            &mut cmds,
        );
        assert_eq!(shown, Some(Shown::DmPost { user: 2 }));
        let chats = dm_chats(&st);
        assert_eq!(chats.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["2", "3"]);
        assert_eq!(
            chats[0],
            Chat {
                id: "2".into(),
                title: "Pixelwolf".into(),
                last: "yes".into(),
                unread: 1,
                last_incoming: 3,
            }
        );
        assert_eq!(chats[1].title, "Ridgeline", "the gamertag from the requests");
        let m = dm_messages(&st, 2).unwrap();
        assert_eq!(
            m.iter().map(|m| (m.sender, m.gamertag.as_str(), m.body.as_str())).collect::<Vec<_>>(),
            vec![(1, "Me", "ready?"), (2, "Pixelwolf", "yes")]
        );
        assert_eq!(st.dm_unread(), 1);
    }
}

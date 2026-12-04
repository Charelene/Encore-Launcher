//! The FH2MP server's community API (`/v1/community`, FH2MP native/internal/lsp/community.go), as the FH2MP launcher (ui/community.py)
//! and the in-game Guide (guide/src/net.cpp) use it: the player's friends with their presence, friend requests both ways, any player's
//! card, the conversations (a friend's, the club's) and their messages, the club's invite. Every call is signed in with the account's
//! token; the answers are read as leniently as the Guide reads them (a field a server does not send is empty, never an error).

use serde_json::{Value, json};

use crate::api::{Api, ApiError};

/// What a player is doing as their friends see it (community.go presence).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Presence {
    #[default]
    Offline,
    Online,
    Playing,
}

/// A player's car club (community.go card: `club`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Club {
    pub id: i64,
    pub tag: String,
    pub name: String,
    /// "leader", "coleader" or "member".
    pub role: String,
    pub members: i64,
}

/// The lobby a player is in (community.go card: `lobby`, a hub lobby without its member list).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Lobby {
    pub id: String,
    /// "freeroam" or "roadtrip".
    pub kind: String,
    pub status: String,
    pub players: i64,
    pub capacity: i64,
    /// A private game (invite only): its players are a party.
    pub private: bool,
    /// That private game's leader, 0 when the server does not say.
    pub leader: u64,
}

/// A player's card (community.go card; net.cpp `card`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Card {
    pub xuid: u64,
    pub gamertag: String,
    pub level: i64,
    /// Goes up with every new gamer picture (`/v1/gamerpic/<xuid>.png`); 0 = none set.
    pub gamerpic_version: f64,
    /// Goes up with every saved avatar (`/v1/avatar/<xuid>`, its body picture `/v1/avatar/<xuid>.png`); 0 = none.
    pub avatar_version: f64,
    pub state: Presence,
    pub club: Option<Club>,
    pub lobby: Option<Lobby>,
    /// Seconds since an offline player was last here, when the server says.
    pub last_seen_ago: Option<i64>,
    pub motto: String,
    pub name: String,
    pub location: String,
    pub bio: String,
    /// The Guide theme they picked ("" = Xbox).
    pub theme: String,
    /// From the achievements their Guide reported, when it did.
    pub gamerscore: Option<i64>,
    /// What they are doing in a game, when the server knows (crate::activity; servers before issue 539 send none).
    pub activity: Option<crate::activity::Activity>,
}

fn s(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn xuid_of(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n.as_u64().unwrap_or(0),
        // a decimal string, or a hex one with or without 0x (a private lobby's leader is hex: net.cpp)
        Value::String(t) => {
            let t = t.trim();
            t.strip_prefix("0x")
                .map(|h| u64::from_str_radix(h, 16).unwrap_or(0))
                .or_else(|| t.parse().ok())
                .unwrap_or(0)
        }
        _ => 0,
    }
}

impl Card {
    pub fn from_json(c: &Value) -> Card {
        let club = match &c["club"] {
            Value::Object(_) => Some(Club {
                id: c["club"]["id"].as_i64().unwrap_or(0),
                tag: s(&c["club"]["tag"]),
                name: s(&c["club"]["name"]),
                role: s(&c["club"]["role"]),
                members: c["club"]["members"].as_i64().unwrap_or(0),
            }),
            _ => None,
        };
        let lobby = match &c["lobby"] {
            l @ Value::Object(_) => Some(Lobby {
                id: s(&l["id"]),
                // a Storm Island lobby is Free Roam or Road Trip on the island (fh2mp_lobbies kind_and_map): the card says the mode
                // (dash/flow.rs), as the Guide's does
                kind: crate::fh2mp_lobbies::kind_and_map(&s(&l["kind"])).0,
                status: s(&l["status"]),
                players: l["players"].as_i64().unwrap_or(0),
                capacity: l["capacity"].as_i64().unwrap_or(0),
                private: l["private"].as_bool().unwrap_or(false),
                leader: u64::from_str_radix(s(&l["leader"]).trim_start_matches("0x"), 16).unwrap_or(0),
            }),
            _ => None,
        };
        Card {
            xuid: xuid_of(&c["xuid"]),
            gamertag: s(&c["gamertag"]),
            level: c["level"].as_i64().unwrap_or(0),
            gamerpic_version: c["gamerpicVersion"].as_f64().unwrap_or(0.0),
            avatar_version: c["avatarVersion"].as_f64().unwrap_or(0.0),
            state: match c["state"].as_str() {
                Some("playing") => Presence::Playing,
                Some("online") => Presence::Online,
                _ => Presence::Offline,
            },
            club,
            lobby,
            last_seen_ago: c["lastSeenAgo"].as_i64(),
            motto: s(&c["motto"]),
            name: s(&c["name"]),
            location: s(&c["location"]),
            bio: s(&c["bio"]),
            theme: s(&c["theme"]),
            gamerscore: c["gamerscore"].as_i64(),
            activity: crate::activity::Activity::from_json(&c["activity"]),
        }
    }

    /// The club's tag as names show it beside a gamertag ("" without a club; a club without a tag shows its name, as net.cpp does).
    pub fn club_tag(&self) -> &str {
        match &self.club {
            Some(c) if !c.tag.is_empty() => &c.tag,
            Some(c) => &c.name,
            None => "",
        }
    }
}

/// A conversation (community.go channels): a friend's (`id` = their xuid in decimal) or the club's (`id` = "club").
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Chat {
    pub id: String,
    /// The friend's gamertag, or "[TAG] Club name".
    pub title: String,
    /// The last message's text.
    pub last: String,
    pub unread: i64,
    /// The id of the last message someone else sent, 0 when nobody did.
    pub last_incoming: i64,
}

impl Chat {
    pub fn is_club(&self) -> bool {
        self.id == "club"
    }
}

/// One message of a conversation (community.go messages).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Message {
    pub id: i64,
    pub sender: u64,
    pub gamertag: String,
    pub body: String,
    /// Server time, seconds since 1970.
    pub created: f64,
}

/// GET /v1/community: the player's own card, friends, requests in and out, conversations, the players in their game, the lobby counts.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Snapshot {
    pub me: Card,
    pub friends: Vec<Card>,
    /// Friend requests waiting for this player.
    pub incoming: Vec<Card>,
    /// Friend requests this player sent.
    pub outgoing: Vec<Card>,
    pub chats: Vec<Chat>,
    /// The players in this player's game now, without this player (absent from servers before 2026-11-12: empty).
    pub players: Vec<Card>,
    /// Lobbies open now: (Free Roam, Road Trip), Storm Island's counted with the mainland's ("islandfreeroam", "islandroadtrip"); None
    /// when the game server did not answer.
    pub lobby_counts: Option<(i64, i64)>,
}

impl Snapshot {
    pub fn from_json(v: &Value) -> Snapshot {
        let cards = |k: &str| v[k].as_array().map(|a| a.iter().map(Card::from_json).collect()).unwrap_or_default();
        let chats = v["chats"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|c| Chat {
                        id: s(&c["id"]),
                        title: s(&c["title"]),
                        last: s(&c["last"]),
                        unread: c["unread"].as_i64().unwrap_or(0),
                        last_incoming: c["lastIncomingId"].as_i64().unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let lc = &v["lobbyCounts"];
        Snapshot {
            me: Card::from_json(&v["me"]),
            friends: cards("friends"),
            incoming: cards("incoming"),
            outgoing: cards("outgoing"),
            chats,
            players: cards("players"),
            lobby_counts: lc.is_object().then(|| {
                let n = |k: &str| lc[k].as_i64().unwrap_or(0);
                (n("freeroam") + n("islandfreeroam"), n("roadtrip") + n("islandroadtrip"))
            }),
        }
    }

    /// Friends in the old launcher's order (ui/community.py 292-412): playing, then online, then offline, each by gamertag.
    pub fn sorted_friends(&self) -> Vec<&Card> {
        let mut f: Vec<&Card> = self.friends.iter().collect();
        f.sort_by(|a, b| {
            b.state
                .cmp(&a.state)
                .then_with(|| a.gamertag.to_lowercase().cmp(&b.gamertag.to_lowercase()))
        });
        f
    }

    /// Unread messages in every conversation.
    pub fn unread(&self) -> i64 {
        self.chats.iter().map(|c| c.unread).sum()
    }

    /// Friends playing or online.
    pub fn online(&self) -> usize {
        self.friends.iter().filter(|f| f.state != Presence::Offline).count()
    }
}

/// What a looked-up player is to this one (community.go player).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Friend,
    /// They asked this player.
    Incoming,
    /// This player asked them.
    Outgoing,
    None,
    Me,
}

/// The community API with a sign-in.
pub struct Community {
    api: Api,
    token: String,
}

impl Community {
    pub fn new(api: Api, token: impl Into<String>) -> Community {
        Community { api, token: token.into() }
    }

    /// The session token (the FH3MP server takes the same one for its lobbies).
    pub fn token(&self) -> &str {
        &self.token
    }

    /// The FH2MP server's lobbies (fh2mp_lobbies.rs), on this server and signed in as this community is.
    pub fn lobbies(&self) -> crate::fh2mp_lobbies::Fh2mpLobbyApi {
        crate::fh2mp_lobbies::Fh2mpLobbyApi::new(self.api.clone(), self.token.clone())
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, ApiError> {
        self.api.community(&self.token, path, method, body)
    }

    /// GET /v1/community.
    pub fn snapshot(&self) -> Result<Snapshot, ApiError> {
        self.call("GET", "", None).map(|v| Snapshot::from_json(&v))
    }

    /// A friend request to `player`: a gamertag, a player ID (0x...) or an xuid in decimal (community.go resolve). A request the other
    /// player had already sent makes the two friends.
    pub fn add_friend(&self, player: &str) -> Result<(), ApiError> {
        self.call("POST", "/friends", Some(&json!({"player": player.trim()}))).map(|_| ())
    }

    /// Accepts the request `xuid` sent.
    pub fn accept_friend(&self, xuid: u64) -> Result<(), ApiError> {
        self.call("POST", &format!("/friends/{xuid}/accept"), Some(&json!({}))).map(|_| ())
    }

    /// Declines the request `xuid` sent, or cancels the one this player sent them.
    pub fn decline_friend(&self, xuid: u64) -> Result<(), ApiError> {
        self.call("DELETE", &format!("/friends/{xuid}/request"), None).map(|_| ())
    }

    pub fn remove_friend(&self, xuid: u64) -> Result<(), ApiError> {
        self.call("DELETE", &format!("/friends/{xuid}"), None).map(|_| ())
    }

    /// Any player's card and what they are to this player.
    pub fn player(&self, xuid: u64) -> Result<(Card, Relation), ApiError> {
        let v = self.call("GET", &format!("/player/{xuid}"), None)?;
        let rel = match v["relation"].as_str() {
            Some("friend") => Relation::Friend,
            Some("incoming") => Relation::Incoming,
            Some("outgoing") => Relation::Outgoing,
            Some("self") => Relation::Me,
            _ => Relation::None,
        };
        Ok((Card::from_json(&v["player"]), rel))
    }

    /// The messages of conversation `chat` (a friend's xuid, or "club"), oldest first: the newest 100, or with `after` the ones after that
    /// id. The server keeps a week of them.
    pub fn messages(&self, chat: &str, after: i64) -> Result<Vec<Message>, ApiError> {
        let q = if after > 0 { format!("?after={after}") } else { String::new() };
        let v = self.call("GET", &format!("/chat/{chat}{q}"), None)?;
        Ok(v["messages"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|m| Message {
                        id: m["id"].as_i64().unwrap_or(0),
                        sender: xuid_of(&m["sender"]),
                        gamertag: s(&m["gamertag"]),
                        body: s(&m["body"]),
                        created: m["created"].as_f64().unwrap_or(0.0),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Sends `text` (1 to 2000 characters, community.go checkMessage) to conversation `chat`.
    pub fn send(&self, chat: &str, text: &str) -> Result<(), ApiError> {
        self.call("POST", &format!("/chat/{chat}"), Some(&json!({"text": text}))).map(|_| ())
    }

    /// Everything in conversation `chat` up to message `last_id` is read.
    pub fn mark_read(&self, chat: &str, last_id: i64) -> Result<(), ApiError> {
        self.call("PATCH", &format!("/chat/{chat}"), Some(&json!({"lastId": last_id})))
            .map(|_| ())
    }

    /// The friends added most recently who are in no club yet (at most five): the club invite's shortcuts.
    pub fn club_suggestions(&self) -> Result<Vec<Card>, ApiError> {
        let v = self.call("GET", "/club/suggestions", None)?;
        Ok(v["players"]
            .as_array()
            .map(|a| a.iter().map(Card::from_json).collect())
            .unwrap_or_default())
    }

    /// Invites `player` (a gamertag, a player ID or an xuid) into this player's club (its leader and co-leaders only).
    pub fn club_invite(&self, player: &str) -> Result<(), ApiError> {
        self.call("POST", "/club/invite", Some(&json!({"player": player.trim()}))).map(|_| ())
    }

    /// A player's picture as the others see it (`/v1/gamerpic/<xuid>.png`; not a PNG when they have none).
    pub fn picture(&self, xuid: u64) -> Result<Vec<u8>, ApiError> {
        self.api.gamerpic(xuid)
    }
}

/// May this player invite into their club (ui/community.py 241-246: the leader and co-leaders).
pub fn can_invite_to_club(me: &Card) -> bool {
    me.club.as_ref().is_some_and(|c| c.role == "leader" || c.role == "coleader")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// A card as community.go card writes it: a club object, a lobby without its members, the four texts, last seen for one offline.
    fn card_json(xuid: u64, tag: &str, state: &str) -> Value {
        json!({"xuid": xuid, "gamertag": tag, "level": 12, "gamerpicVersion": 3, "avatarVersion": 7.5, "state": state,
            "club": {"id": 7, "tag": "FOX", "name": "Fox Racing", "role": "coleader", "members": 4},
            "lobby": null, "theme": "fh2mp", "motto": "go", "name": "", "location": "", "bio": "", "lastSeenAgo": 3600})
    }

    #[test]
    fn a_card_reads_as_the_guide_reads_it() {
        let mut v = card_json(0x0009_0000_0000_0001, "Maplefox", "playing");
        v["lobby"] =
            json!({"id": "l1", "kind": "freeroam", "status": "open", "players": 5, "capacity": 12, "private": true, "leader": "9000000000002"});
        v["gamerscore"] = json!(450);
        let c = Card::from_json(&v);
        assert_eq!(
            (c.xuid, c.gamertag.as_str(), c.level, c.state),
            (0x0009_0000_0000_0001, "Maplefox", 12, Presence::Playing)
        );
        assert_eq!(c.club_tag(), "FOX");
        assert!(can_invite_to_club(&c), "a co-leader invites");
        let l = c.lobby.unwrap();
        assert_eq!(
            (l.kind.as_str(), l.players, l.capacity, l.private, l.leader),
            ("freeroam", 5, 12, true, 0x0009_0000_0000_0002)
        );
        // a friend in a Storm Island Road Trip: the card says Road Trip, as the Guide's card does (guide/src/lobbykind.h)
        let mut isle = v.clone();
        isle["lobby"]["kind"] = json!("islandroadtrip");
        assert_eq!(Card::from_json(&isle).lobby.unwrap().kind, "roadtrip");
        assert_eq!((c.gamerscore, c.last_seen_ago, c.gamerpic_version), (Some(450), Some(3600), 3.0));
        assert_eq!(c.avatar_version, 7.5);
        // a card from an older server: no club, no texts, no presence word
        let old = Card::from_json(&json!({"xuid": 5, "gamertag": "Old"}));
        assert_eq!(
            (old.state, old.club_tag(), old.gamerscore, old.lobby.is_none()),
            (Presence::Offline, "", None, true)
        );
        assert!(!can_invite_to_club(&old));
    }

    #[test]
    fn the_snapshot_sorts_friends_as_the_old_launcher_and_counts_what_is_new() {
        let v = json!({
            "me": card_json(1, "Me", "online"),
            "friends": [card_json(2, "zed", "offline"), card_json(3, "Amy", "online"), card_json(4, "bob", "playing"), card_json(5, "al", "offline")],
            "incoming": [card_json(6, "Asker", "online")], "outgoing": [],
            "chats": [{"id": "club", "title": "[FOX] Fox Racing", "last": "hi", "unread": 2, "lastIncomingId": 40},
                      {"id": "3", "title": "Amy", "last": "yo", "unread": 1, "lastIncomingId": 41}],
            "lobbyCounts": {"freeroam": 2, "roadtrip": 1}, "reservation": null
        });
        let s = Snapshot::from_json(&v);
        let order: Vec<&str> = s.sorted_friends().iter().map(|c| c.gamertag.as_str()).collect();
        assert_eq!(order, ["bob", "Amy", "al", "zed"], "playing, online, offline; each by gamertag");
        assert_eq!((s.unread(), s.online(), s.incoming.len()), (3, 2, 1));
        assert!(s.chats[0].is_club());
        assert_eq!(s.chats[1].last_incoming, 41);
        assert_eq!(s.lobby_counts, Some((2, 1)));
        assert!(s.players.is_empty(), "a server before 2026-11-12 sends no players");
        // a server with Storm Island online counts the island's lobbies apart; they are Free Roam and Road Trip lobbies all the same
        let mut v = v;
        v["lobbyCounts"] = json!({"freeroam": 2, "roadtrip": 1, "islandfreeroam": 3, "islandroadtrip": 1});
        assert_eq!(Snapshot::from_json(&v).lobby_counts, Some((5, 2)));
    }

    /// One HTTP exchange of the fake server: (method, path, body).
    type Seen = (String, String, String);

    /// A server on this PC that answers each request with the next of `answers` and reports what it was asked.
    fn server(answers: Vec<&'static str>) -> (String, mpsc::Receiver<Seen>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for a in answers {
                let Ok((mut c, _)) = l.accept() else { return };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let mut p = line.split_whitespace();
                let (m, path) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string());
                let _ = tx.send((m, path, String::from_utf8_lossy(&body).into_owned()));
                let _ = write!(
                    c,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{a}",
                    a.len()
                );
            }
        });
        (base, rx)
    }

    /// Each action asks the route and body community.go answers (the same the Guide's net.cpp sends).
    #[test]
    fn each_action_asks_the_servers_route() {
        let ok = r#"{"ok":true}"#;
        let (base, rx) = server(vec![
            ok,
            ok,
            ok,
            ok,
            r#"{"player":{"xuid":9,"gamertag":"Nine","state":"online"},"relation":"incoming"}"#,
            r#"{"messages":[{"id":40,"sender":3,"gamertag":"Amy","body":"hi","created":1763400000.5}]}"#,
            ok,
            ok,
            r#"{"players":[{"xuid":11,"gamertag":"Eleven"}]}"#,
            ok,
        ]);
        let c = Community::new(Api::new(&base, false).unwrap(), "tok");
        c.add_friend(" Maplefox ").unwrap();
        c.accept_friend(6).unwrap();
        c.decline_friend(7).unwrap();
        c.remove_friend(8).unwrap();
        let (card, rel) = c.player(9).unwrap();
        assert_eq!((card.gamertag.as_str(), card.state, rel), ("Nine", Presence::Online, Relation::Incoming));
        let m = c.messages("3", 0).unwrap();
        assert_eq!((m[0].id, m[0].sender, m[0].body.as_str()), (40, 3, "hi"));
        c.send("club", "hello").unwrap();
        c.mark_read("3", 40).unwrap();
        assert_eq!(c.club_suggestions().unwrap()[0].gamertag, "Eleven");
        c.club_invite("0x9000000000002").unwrap();
        let seen: Vec<Seen> = rx.try_iter().collect();
        let want = [
            ("POST", "/v1/community/friends", r#"{"player":"Maplefox"}"#),
            ("POST", "/v1/community/friends/6/accept", "{}"),
            ("DELETE", "/v1/community/friends/7/request", ""),
            ("DELETE", "/v1/community/friends/8", ""),
            ("GET", "/v1/community/player/9", ""),
            ("GET", "/v1/community/chat/3", ""),
            ("POST", "/v1/community/chat/club", r#"{"text":"hello"}"#),
            ("PATCH", "/v1/community/chat/3", r#"{"lastId":40}"#),
            ("GET", "/v1/community/club/suggestions", ""),
            ("POST", "/v1/community/club/invite", r#"{"player":"0x9000000000002"}"#),
        ];
        assert_eq!(seen.len(), want.len());
        for (s, w) in seen.iter().zip(want) {
            assert_eq!((s.0.as_str(), s.1.as_str(), s.2.as_str()), w);
        }
    }
}

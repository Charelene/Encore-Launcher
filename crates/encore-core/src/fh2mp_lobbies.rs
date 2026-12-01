//! The FH2MP server's lobbies for launchers (`/v1/community/lobbies`, `/v1/community/reservation`; FH2MP native/internal/lsp/community.go
//! lobbies and handleCommunity, xbl/lobbies.go Reserve and LauncherRows, game/hub.go lobbyStatus): the Online Free Roam and Online Road
//! Trip lobbies of Forza Horizon 2, the players in each with their cards, and a seat held for this player for five minutes
//! (xbl.HoldSeconds), as the FH2MP launcher's lobby browser uses them (launcher/fh2mp_launcher/ui/community.py LobbiesDialog,
//! ReservationDialog, core.py community). A hold only steers this player's next matchmaking request of its kind in the game; it never
//! moves a game that is playing, and Play starts the game as always ("Press PLAY, then enter Online Free Roam").
//!
//! The answers are read into lobbies.rs's types. Where they differ from the FH3MP server's:
//! - the token travels as `Authorization: Bearer`, the FH2MP API's way, not in `X-FH2MP-Token`;
//! - a lobby has no `map`, `lobbyType` or `pending`; it has `status`, the game server's words for what it is doing ("Free roaming", a
//!   Road Trip's stage), and a Road Trip has `event` of `events`;
//! - each player is their whole card (community.go profile, `xuid` a number), not `{"xuid": "<decimal>", "gamertag"}`;
//! - this player's own new lobby is a row the server adds for a hold made for a new lobby (status "Waiting for your matchmaking
//!   request"), and such a hold has no `session` (the lobby's session in the directory, which the Guide hands to the game); the FH3MP
//!   server says `pending` and `new`;
//! - letting the seat go answers `{"ok": true}`.
//!
//! Refusals (community.go lobbies, xbl Reserve): 503 `unavailable` ("The game server did not answer. Try again shortly."), 400 `bad_mode`
//! ("Choose Free Roam or Road Trip."), 409 `lobby_gone` ("This lobby is no longer available."), `lobby_unavailable` ("This lobby is
//! unavailable for your player pool."), `lobby_full` ("This lobby is full."), 400 `bad_request`. Their message is what the player reads
//! (core.py friendly), through api::friendly.

use serde_json::{Value, json};

use crate::api::{Api, ApiError};
use crate::community::Card;
use crate::lobbies::{Hold, Lobbies, LobbyServer, Member, Room};

/// The map of Storm Island's lobbies.
pub const MAP_STORM_ISLAND: &str = "stormisland";

/// A lobby kind of the FH2MP server -> (kind, map), as FH3's lobbies have them. Storm Island's lobbies are Free Roam and Road Trip lobbies
/// of their own (lobby types 5 and 4; FH2MP xbl/lobbies.go LobbyKind "islandfreeroam", "islandroadtrip"), shown as those modes on the
/// island's map, as FH3's expansions are; the mainland's have no map ("").
pub fn kind_and_map(kind: &str) -> (String, String) {
    match kind.strip_prefix("island") {
        Some(mode) => (mode.to_string(), MAP_STORM_ISLAND.to_string()),
        None => (kind.to_string(), String::new()),
    }
}

/// A seat held (community.go publicHold), in `/v1/community`, `/v1/community/lobbies` and a reservation's answer: its lobby, kind and
/// end. One without a `session` is for a new lobby (an xbl.Hold without a lobby key).
pub fn hold_from_json(v: &Value) -> Option<Hold> {
    let id = v["id"].as_str()?.to_string();
    let (kind, map) = kind_and_map(v["kind"].as_str().unwrap_or(""));
    Some(Hold {
        id,
        kind,
        map,
        new: !v["session"].is_object(),
        expires_at: v["expiresAt"].as_i64().or_else(|| v["expiresAt"].as_f64().map(|t| t as i64)).unwrap_or(0),
    })
}

/// GET /v1/community/lobbies's answer (community.go lobbies): the lobbies that fit this player's pool, each with the seats held for
/// launchers and its occupancy, then this player's own new lobby; the seat this player holds; the server's clock.
pub fn lobbies_from_json(v: &Value) -> Lobbies {
    let hold = hold_from_json(&v["reservation"]);
    let rooms = v["lobbies"]
        .as_array()
        .map(|a| a.iter().filter_map(|r| room(r, hold.as_ref())).collect())
        .unwrap_or_default();
    Lobbies {
        rooms,
        hold,
        time: v["time"].as_i64().unwrap_or(0),
    }
}

fn room(r: &Value, hold: Option<&Hold>) -> Option<Room> {
    let id = r["id"].as_str()?.to_string();
    let players = r["players"].as_i64().unwrap_or(0);
    let members = r["members"]
        .as_array()
        .map(|m| {
            m.iter()
                .filter(|p| p.is_object())
                .map(|p| {
                    let card = Card::from_json(p);
                    Member {
                        xuid: card.xuid,
                        gamertag: card.gamertag.clone(),
                        card: Some(card),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let (kind, map) = kind_and_map(r["kind"].as_str().unwrap_or(""));
    Some(Room {
        pending: hold.is_some_and(|h| h.new && h.id == id),
        id,
        kind,
        map,
        status: r["status"].as_str().unwrap_or("").to_string(),
        event: r["event"].as_i64().unwrap_or(0),
        events: r["events"].as_i64().unwrap_or(0),
        players,
        held: r["held"].as_i64().unwrap_or(0),
        // ui/community.py occupancy: what the server compares with the capacity, the players when it does not say
        occupied: r["occupied"].as_i64().unwrap_or(players),
        capacity: r["capacity"].as_i64().unwrap_or(0),
        members,
    })
}

/// The FH2MP server's lobbies with a sign-in.
pub struct Fh2mpLobbyApi {
    api: Api,
    token: String,
}

impl Fh2mpLobbyApi {
    /// `api` is the FH2MP server's (the community's), `token` the account's session.
    pub fn new(api: Api, token: impl Into<String>) -> Fh2mpLobbyApi {
        Fh2mpLobbyApi { api, token: token.into() }
    }

    /// POST /v1/community/reservation.
    fn reserve(&self, body: &Value) -> Result<Option<Hold>, ApiError> {
        let v = self.api.community(&self.token, "/reservation", "POST", Some(body))?;
        Ok(hold_from_json(&v["reservation"]))
    }
}

impl LobbyServer for Fh2mpLobbyApi {
    /// GET /v1/community/lobbies.
    fn list(&self) -> Result<Lobbies, ApiError> {
        self.api.community(&self.token, "/lobbies", "GET", None).map(|v| lobbies_from_json(&v))
    }

    fn hold_lobby(&self, id: &str) -> Result<Option<Hold>, ApiError> {
        self.reserve(&json!({"lobby": id}))
    }

    fn hold_new(&self, kind: &str) -> Result<Option<Hold>, ApiError> {
        self.reserve(&json!({"kind": kind}))
    }

    /// DELETE /v1/community/reservation.
    fn cancel(&self) -> Result<(), ApiError> {
        self.api.community(&self.token, "/reservation", "DELETE", None).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::friendly;
    use crate::community::Presence;
    use crate::lobbies::HOLD_SECONDS;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// A player's card as community.go card writes it into a lobby's `members`.
    fn card(xuid: u64, tag: &str, level: i64) -> Value {
        json!({"xuid": xuid, "gamertag": tag, "level": level, "gamerpicVersion": 1_763_400_000.25, "state": "playing", "club": null,
            "lobby": {"id": "fbece95a-1c2d-4e5f-8a9b-0c1d2e3f4a5b", "kind": "freeroam", "status": "Free roaming", "players": 2, "capacity": 12},
            "theme": "", "motto": "", "name": "", "location": "", "bio": ""})
    }

    /// The answer community.go lobbies builds: the hub's rows (game/hub.go lobbyStatus: id, kind, players, capacity, status, a Road
    /// Trip's event of 4) with xbl LauncherRows' held and occupied and the players' cards for their memberXuids, then the row LauncherRows
    /// adds for this player's hold of a new lobby, the hold without a session (publicHold), and the server's clock.
    fn answer() -> Value {
        json!({
            "lobbies": [
                {"id": "fbece95a-1c2d-4e5f-8a9b-0c1d2e3f4a5b", "kind": "freeroam", "players": 2, "capacity": 12, "status": "Free roaming",
                 "held": 1, "occupied": 3, "members": [card(0x0009_0000_0000_0003, "Maplefox21378", 31), card(0x0009_0000_0000_0002, "Pixelwolf21378", 12)]},
                {"id": "77aa3c10-0000-4000-8000-000000000001", "kind": "roadtrip", "players": 12, "capacity": 12, "status": "Voting for a destination",
                 "event": 2, "events": 4, "held": 0, "occupied": 12, "members": []},
                {"id": "00000000-0000-4000-8000-000000000009", "kind": "roadtrip", "players": 0, "held": 1, "occupied": 1, "capacity": 12,
                 "status": "Waiting for your matchmaking request", "members": []}
            ],
            "reservation": {"id": "00000000-0000-4000-8000-000000000009", "kind": "roadtrip", "expiresAt": 1_700_000_300},
            "time": 1_700_000_000
        })
    }

    #[test]
    fn the_servers_list_is_read_with_each_players_card() {
        let l = lobbies_from_json(&answer());
        assert_eq!(l.rooms.len(), 3);
        let a = &l.rooms[0];
        assert_eq!(
            (a.kind.as_str(), a.status.as_str(), a.players, a.held, a.occupied, a.capacity),
            ("freeroam", "Free roaming", 2, 1, 3, 12)
        );
        assert_eq!(
            (a.map.as_str(), a.event, a.events, a.pending),
            ("", 0, 0, false),
            "no maps, no events in Free Roam"
        );
        assert!(!a.full());
        let who: Vec<(u64, &str)> = a.members.iter().map(|m| (m.xuid, m.gamertag.as_str())).collect();
        assert_eq!(who, [(0x0009_0000_0000_0003, "Maplefox21378"), (0x0009_0000_0000_0002, "Pixelwolf21378")]);
        let c = a.members[0].card.as_ref().expect("the server sends each player's card");
        assert_eq!((c.level, c.state, c.gamerpic_version), (31, Presence::Playing, 1_763_400_000.25));
        let trip = &l.rooms[1];
        assert_eq!((trip.status.as_str(), trip.event, trip.events), ("Voting for a destination", 2, 4));
        assert!(trip.full(), "12 of 12");
        assert_eq!(l.time, 1_700_000_000);
    }

    /// LauncherRows' row for this player's hold of a new lobby is their own new lobby; the hold, without a session, is for a new lobby.
    #[test]
    fn this_players_new_lobby_is_the_row_of_their_hold() {
        let l = lobbies_from_json(&answer());
        let mine = l.room("00000000-0000-4000-8000-000000000009").unwrap();
        assert!(mine.pending && mine.members.is_empty());
        assert_eq!((mine.players, mine.occupied), (0, 1), "the held seat is its one occupant");
        let h = l.hold.unwrap();
        assert_eq!(
            (h.id.as_str(), h.kind.as_str(), h.new),
            ("00000000-0000-4000-8000-000000000009", "roadtrip", true)
        );
        // a seat held in a listed lobby carries that lobby's session: not new, and the lobby stays one of the server's
        let mut v = answer();
        v["reservation"] = json!({"id": "fbece95a-1c2d-4e5f-8a9b-0c1d2e3f4a5b", "kind": "freeroam", "expiresAt": 1_700_000_300,
            "session": {"scid": "0d3b0100-0000-0000-0000-00004d4b2a10", "templateName": "Lobby", "name": "fbece95a-1c2d-4e5f-8a9b-0c1d2e3f4a5b"}});
        let l = lobbies_from_json(&v);
        assert!(!l.hold.as_ref().unwrap().new);
        assert!(l.rooms.iter().all(|r| !r.pending));
    }

    /// Storm Island's lobbies ("islandfreeroam", "islandroadtrip") are Free Roam and Road Trip lobbies on the island's map, as FH3's
    /// expansions are lobbies on theirs; a seat held in one is too. The mainland's have no map.
    #[test]
    fn storm_islands_lobbies_are_free_roam_and_road_trip_on_its_map() {
        let v = json!({"lobbies": [
                {"id": "isle-roam", "kind": "islandfreeroam", "players": 2, "capacity": 12, "status": "Free roaming on Storm Island"},
                {"id": "isle-trip", "kind": "islandroadtrip", "players": 1, "capacity": 12, "status": "Voting for a championship"},
                {"id": "main-roam", "kind": "freeroam", "players": 3, "capacity": 12, "status": "Free roaming"}],
            "reservation": {"id": "isle-trip", "kind": "islandroadtrip", "expiresAt": 1_700_000_300,
                "session": {"scid": "0d3b0100-0000-0000-0000-00004d4b2a10", "templateName": "Lobby", "name": "isle-trip"}},
            "time": 1_700_000_000});
        let l = lobbies_from_json(&v);
        let kinds: Vec<(&str, &str)> = l.rooms.iter().map(|r| (r.kind.as_str(), r.map.as_str())).collect();
        assert_eq!(kinds, [("freeroam", MAP_STORM_ISLAND), ("roadtrip", MAP_STORM_ISLAND), ("freeroam", "")]);
        let h = l.hold.unwrap();
        assert_eq!((h.kind.as_str(), h.map.as_str()), ("roadtrip", MAP_STORM_ISLAND));
    }

    #[test]
    fn the_hold_counts_down_five_minutes_on_the_servers_clock() {
        let l = lobbies_from_json(&answer());
        let h = l.hold.unwrap();
        assert_eq!(h.remaining(l.time), HOLD_SECONDS, "xbl.HoldSeconds");
        assert_eq!(h.remaining(l.time + 28), 272);
        assert_eq!(h.remaining(l.time + 301), 0);
    }

    #[test]
    fn no_hold_and_odd_answers_are_read_leniently() {
        let l = lobbies_from_json(&json!({"lobbies": [], "reservation": null, "time": 5}));
        assert!(l.rooms.is_empty() && l.hold.is_none());
        assert_eq!(lobbies_from_json(&json!({})), Lobbies::default());
        // a row without an id is left out; one without occupied counts its players (ui/community.py occupancy); a member that is no card
        // is left out
        let l = lobbies_from_json(&json!({"lobbies": [{"kind": "freeroam"}, 3,
            {"id": "x", "kind": "freeroam", "players": 4, "capacity": 12, "members": [card(5, "Five", 1), "9000000000005"]}]}));
        assert_eq!(l.rooms.len(), 1);
        assert_eq!((l.rooms[0].occupied, l.rooms[0].members.len()), (4, 1));
    }

    /// One HTTP exchange of the fake server: (method, path, body, Authorization, X-FH2MP-Token).
    type Seen = (String, String, String, String, String);

    /// A server on this PC that answers each request with the next of `answers` (status, body) and reports what it was asked.
    fn server(answers: Vec<(u16, &'static str)>) -> (String, mpsc::Receiver<Seen>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (status, a) in answers {
                let Ok((mut c, _)) = l.accept() else { return };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let (mut len, mut auth, mut token) = (0usize, String::new(), String::new());
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    let (k, v) = h.split_once(':').map_or((h.as_str(), ""), |(k, v)| (k, v.trim()));
                    match k.to_ascii_lowercase().as_str() {
                        "content-length" => len = v.parse().unwrap_or(0),
                        "authorization" => auth = v.to_string(),
                        "x-fh2mp-token" => token = v.to_string(),
                        _ => {}
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let mut p = line.split_whitespace();
                let (m, path) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string());
                let _ = tx.send((m, path, String::from_utf8_lossy(&body).into_owned(), auth, token));
                let _ = write!(
                    c,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{a}",
                    a.len()
                );
            }
        });
        (base, rx)
    }

    /// Each call asks the route and body community.go answers, as ui/community.py sends them, with the token as a bearer.
    #[test]
    fn each_call_asks_the_servers_route_signed_in_as_a_bearer() {
        let list = r#"{"lobbies":[{"id":"fbece95a","kind":"freeroam","players":1,"occupied":1,"capacity":12,"held":0,"status":"Free roaming","members":[]}],"reservation":null,"time":1700000000}"#;
        let held = r#"{"reservation":{"id":"fbece95a","kind":"freeroam","expiresAt":1700000300,"session":{"scid":"s","templateName":"Lobby","name":"fbece95a"}}}"#;
        let fresh = r#"{"reservation":{"id":"00000000-0000-4000-8000-000000000001","kind":"roadtrip","expiresAt":1700000300}}"#;
        let (base, rx) = server(vec![(200, list), (200, held), (200, fresh), (200, r#"{"ok":true}"#)]);
        // as the launcher's community thread has it: on the community's server, signed in as the community is
        let l = crate::community::Community::new(Api::new(&base, false).unwrap(), "fh2.tok").lobbies();
        assert_eq!(l.list().unwrap().rooms[0].status, "Free roaming");
        let h = l.hold_lobby("fbece95a").unwrap().unwrap();
        assert_eq!((h.id.as_str(), h.new, h.expires_at), ("fbece95a", false, 1_700_000_300));
        let n = l.hold_new("roadtrip").unwrap().unwrap();
        assert_eq!((n.kind.as_str(), n.new), ("roadtrip", true));
        l.cancel().unwrap();
        let seen: Vec<Seen> = rx.try_iter().collect();
        let want = [
            ("GET", "/v1/community/lobbies", ""),
            ("POST", "/v1/community/reservation", r#"{"lobby":"fbece95a"}"#),
            ("POST", "/v1/community/reservation", r#"{"kind":"roadtrip"}"#),
            ("DELETE", "/v1/community/reservation", ""),
        ];
        assert_eq!(seen.len(), want.len());
        for (s, w) in seen.iter().zip(want) {
            assert_eq!((s.0.as_str(), s.1.as_str(), s.2.as_str()), w);
            assert_eq!(
                (s.3.as_str(), s.4.as_str()),
                ("Bearer fh2.tok", ""),
                "the FH2MP API's bearer, not X-FH2MP-Token"
            );
        }
    }

    /// The server's refusals reach the player in its words (core.py friendly: the message).
    #[test]
    fn refusals_are_the_servers_words() {
        let (base, _rx) = server(vec![
            (409, r#"{"error":"lobby_full","message":"This lobby is full."}"#),
            (409, r#"{"error":"lobby_gone","message":"This lobby is no longer available."}"#),
            (400, r#"{"error":"bad_mode","message":"Choose Free Roam or Road Trip."}"#),
            (
                503,
                r#"{"error":"unavailable","message":"The game server did not answer. Try again shortly."}"#,
            ),
        ]);
        let l = Fh2mpLobbyApi::new(Api::new(&base, false).unwrap(), "fh2.tok");
        let e = l.hold_lobby("fbece95a").unwrap_err();
        assert_eq!((e.status(), e.code(), friendly(&e).as_str()), (409, "lobby_full", "This lobby is full."));
        assert_eq!(friendly(&l.hold_lobby("gone").unwrap_err()), "This lobby is no longer available.");
        assert_eq!(friendly(&l.hold_new("carmeet").unwrap_err()), "Choose Free Roam or Road Trip.");
        assert_eq!(friendly(&l.list().unwrap_err()), "The game server did not answer. Try again shortly.");
    }
}

//! The FH3MP server's lobbies for launchers (`/fh3mp/v1/lobbies`, `/fh3mp/v1/reservation`; FH3MP server/internal/lsp/lobbies.go and
//! mpsd/lobbies.go): the Free Roam and Online Adventure sessions of Forza Horizon 3 and a seat held for this player for five minutes.
//! It is the FH3 counterpart of the FH2MP launcher's lobby browser (launcher/fh2mp_launcher/ui/community.py LobbiesDialog,
//! ReservationDialog), and the FH2MP server's `/v1/community/lobbies` and `/reservation` it was ported from.
//!
//! A hold only steers this player's next search of its kind on its map in the game; it never moves a game that is playing. The server
//! says it serves these routes with `"lobbies": true` in its status. Calls travel with the account's token in `X-FH2MP-Token`.
//!
//! The types here are shared with the FH2MP server's lobbies of Forza Horizon 2 (fh2mp_lobbies.rs), and `LobbyServer` is what both
//! servers answer.

use serde_json::{Value, json};

use crate::api::{Api, ApiError};
use crate::community::Card;

/// The header the FH3MP server reads the account's session token from.
pub const TOKEN_HEADER: &str = "X-FH2MP-Token";

/// How long a hold lasts (FH3MP mpsd HoldSeconds).
pub const HOLD_SECONDS: i64 = 300;

/// Whether the server's status (`/fh3mp/v1/status`) says it serves lobbies.
pub fn offered(status: &Value) -> bool {
    status["lobbies"].as_bool().unwrap_or(false)
}

/// A player in a lobby.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Member {
    pub xuid: u64,
    pub gamertag: String,
    /// Their card as the FH2MP server sends it with each player (community.go profile); None from the FH3MP server, which sends the
    /// xuid and gamertag only.
    pub card: Option<Card>,
}

/// One lobby of the list.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Room {
    pub id: String,
    /// "freeroam" or "roadtrip" (Forza Horizon 3's Online Adventure, Forza Horizon 2's Online Road Trip).
    pub kind: String,
    /// "mainland", "blizzard" (Blizzard Mountain) or "hotwheels" (Hot Wheels); "" for this player's own new lobby, which takes the map of
    /// its next search, and on the FH2MP server, which has no maps.
    pub map: String,
    /// What the lobby is doing in the FH2MP server's words ("Free roaming", a Road Trip's stage such as "Voting for a destination"); ""
    /// from the FH3MP server.
    pub status: String,
    /// A Road Trip's event and how many it has (the FH2MP server: event 1 to 4 of 4); 0 when the server does not say.
    pub event: i64,
    pub events: i64,
    pub players: i64,
    /// Seats held for launchers.
    pub held: i64,
    /// Players, players on their way in and held seats: what the server compares with the capacity.
    pub occupied: i64,
    pub capacity: i64,
    pub members: Vec<Member>,
    /// This player's own new lobby, made at its next search.
    pub pending: bool,
}

impl Room {
    pub fn full(&self) -> bool {
        self.capacity > 0 && self.occupied >= self.capacity
    }
}

/// The seat this player holds.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Hold {
    pub id: String,
    pub kind: String,
    pub map: String,
    /// A new lobby, made at the next search.
    pub new: bool,
    /// When it ends (unix seconds).
    pub expires_at: i64,
}

impl Hold {
    fn from_json(v: &Value) -> Option<Hold> {
        let id = v["id"].as_str()?.to_string();
        Some(Hold {
            id,
            kind: v["kind"].as_str().unwrap_or("").to_string(),
            map: v["map"].as_str().unwrap_or("").to_string(),
            new: v["new"].as_bool().unwrap_or(false),
            expires_at: v["expiresAt"].as_i64().unwrap_or(0),
        })
    }

    /// Seconds left at `now`.
    pub fn remaining(&self, now: i64) -> i64 {
        (self.expires_at - now).max(0)
    }
}

/// The server's list.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Lobbies {
    pub rooms: Vec<Room>,
    pub hold: Option<Hold>,
    /// The server's clock when it answered (unix seconds), so a countdown does not depend on this PC's.
    pub time: i64,
}

impl Lobbies {
    pub fn from_json(v: &Value) -> Lobbies {
        let rooms = v["lobbies"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| {
                        let id = r["id"].as_str()?.to_string();
                        Some(Room {
                            id,
                            kind: r["kind"].as_str().unwrap_or("").to_string(),
                            map: r["map"].as_str().unwrap_or("").to_string(),
                            players: r["players"].as_i64().unwrap_or(0),
                            held: r["held"].as_i64().unwrap_or(0),
                            occupied: r["occupied"].as_i64().unwrap_or(0),
                            capacity: r["capacity"].as_i64().unwrap_or(0),
                            members: r["members"]
                                .as_array()
                                .map(|m| {
                                    m.iter()
                                        .map(|p| Member {
                                            xuid: p["xuid"]
                                                .as_str()
                                                .and_then(|s| s.parse().ok())
                                                .or_else(|| p["xuid"].as_u64())
                                                .unwrap_or(0),
                                            gamertag: p["gamertag"].as_str().unwrap_or("").to_string(),
                                            card: None,
                                        })
                                        .collect()
                                })
                                .unwrap_or_default(),
                            pending: r["pending"].as_bool().unwrap_or(false),
                            ..Default::default()
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Lobbies {
            rooms,
            hold: Hold::from_json(&v["reservation"]),
            time: v["time"].as_i64().unwrap_or(0),
        }
    }

    pub fn room(&self, id: &str) -> Option<&Room> {
        self.rooms.iter().find(|r| r.id == id)
    }
}

/// What a lobby server does for a signed-in player: the FH3MP server's (`LobbyApi`) and the FH2MP server's (fh2mp_lobbies::Fh2mpLobbyApi).
pub trait LobbyServer {
    /// The lobbies this player may join, and the seat they hold.
    fn list(&self) -> Result<Lobbies, ApiError>;
    /// Holds a seat in the lobby `id`; replaces this player's earlier hold.
    fn hold_lobby(&self, id: &str) -> Result<Option<Hold>, ApiError>;
    /// Holds a seat in a new lobby of `kind` ("freeroam" or "roadtrip").
    fn hold_new(&self, kind: &str) -> Result<Option<Hold>, ApiError>;
    /// Lets the seat go.
    fn cancel(&self) -> Result<(), ApiError>;
}

/// The lobbies API with a sign-in.
pub struct LobbyApi {
    api: Api,
    token: String,
}

impl LobbyApi {
    /// `api` is the FH3MP server's.
    pub fn new(api: Api, token: impl Into<String>) -> LobbyApi {
        LobbyApi {
            api: api.with_token_header(TOKEN_HEADER),
            token: token.into(),
        }
    }

    fn reserve(&self, body: &Value) -> Result<Option<Hold>, ApiError> {
        let v = self.api.signed(&self.token, "POST", "/fh3mp/v1/reservation", Some(body))?;
        Ok(Hold::from_json(&v["reservation"]))
    }
}

impl LobbyServer for LobbyApi {
    /// GET /fh3mp/v1/lobbies.
    fn list(&self) -> Result<Lobbies, ApiError> {
        self.api
            .signed(&self.token, "GET", "/fh3mp/v1/lobbies", None)
            .map(|v| Lobbies::from_json(&v))
    }

    fn hold_lobby(&self, id: &str) -> Result<Option<Hold>, ApiError> {
        self.reserve(&json!({"lobby": id}))
    }

    fn hold_new(&self, kind: &str) -> Result<Option<Hold>, ApiError> {
        self.reserve(&json!({"kind": kind}))
    }

    fn cancel(&self) -> Result<(), ApiError> {
        self.api.signed(&self.token, "DELETE", "/fh3mp/v1/reservation", None).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answer FH3MP's server/internal/lsp/lobbies_test.go checks, with a lobby, a full one and the player's own pending one.
    fn answer() -> Value {
        json!({
            "lobbies": [
                {"id": "0f0e0d0c-aaaa", "kind": "freeroam", "map": "mainland", "lobbyType": 2, "players": 2, "held": 1, "occupied": 3, "capacity": 12,
                 "members": [{"xuid": "9000012345678", "gamertag": "Maplefox21378"}, {"xuid": "1001", "gamertag": ""}], "pending": false},
                {"id": "0f0e0d0c-bbbb", "kind": "roadtrip", "map": "hotwheels", "lobbyType": 9, "players": 12, "held": 0, "occupied": 12, "capacity": 12,
                 "members": [], "pending": false},
                {"id": "11111111-new", "kind": "freeroam", "map": "", "lobbyType": 0, "players": 0, "held": 1, "occupied": 1, "capacity": 12,
                 "members": [], "pending": true}
            ],
            "reservation": {"id": "11111111-new", "kind": "freeroam", "map": "", "new": true, "expiresAt": 1_700_000_300},
            "time": 1_700_000_000
        })
    }

    #[test]
    fn the_servers_list_is_read() {
        let l = Lobbies::from_json(&answer());
        assert_eq!(l.rooms.len(), 3);
        let a = l.room("0f0e0d0c-aaaa").unwrap();
        assert_eq!(
            (a.kind.as_str(), a.map.as_str(), a.players, a.held, a.occupied, a.capacity),
            ("freeroam", "mainland", 2, 1, 3, 12)
        );
        assert_eq!(
            a.members,
            vec![
                Member {
                    xuid: 9_000_012_345_678,
                    gamertag: "Maplefox21378".into(),
                    card: None
                },
                Member {
                    xuid: 1001,
                    gamertag: String::new(),
                    card: None
                }
            ]
        );
        assert_eq!((a.status.as_str(), a.event, a.events), ("", 0, 0), "the FH3MP server says no status");
        assert!(!a.full() && !a.pending);
        assert!(l.room("0f0e0d0c-bbbb").unwrap().full());
        assert!(l.room("11111111-new").unwrap().pending);
        assert_eq!(l.time, 1_700_000_000);
    }

    #[test]
    fn the_hold_counts_down_on_the_servers_clock() {
        let l = Lobbies::from_json(&answer());
        let h = l.hold.unwrap();
        assert_eq!((h.id.as_str(), h.kind.as_str(), h.new), ("11111111-new", "freeroam", true));
        assert_eq!(h.remaining(l.time), HOLD_SECONDS);
        assert_eq!(h.remaining(l.time + 272), 28);
        assert_eq!(h.remaining(l.time + 400), 0);
    }

    #[test]
    fn no_hold_and_an_odd_answer_are_read_leniently() {
        let l = Lobbies::from_json(&json!({"lobbies": [], "reservation": null, "time": 5}));
        assert!(l.rooms.is_empty() && l.hold.is_none());
        // a server that sends nothing useful: nothing listed, no panic
        assert_eq!(Lobbies::from_json(&json!({})), Lobbies::default());
        assert_eq!(Lobbies::from_json(&json!({"lobbies": [{"kind": "freeroam"}, 3]})).rooms.len(), 0);
    }

    #[test]
    fn the_status_says_whether_lobbies_are_served() {
        assert!(offered(&json!({"service": "fh3mp", "lobbies": true})));
        assert!(!offered(&json!({"service": "fh3mp", "lobbies": false})));
        assert!(!offered(&json!({"service": "fh3mp"}))); // a server from before the routes
    }
}

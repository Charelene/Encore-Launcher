// The Guide's link to the FH2MP server: the same /v1/community API the launcher uses, with the session the launcher (or a rig's
// dev_client.py) wrote for the game: data/bin/fh2mp-session.txt (xuid, token) and data/bin/fh2mp-lsp.txt (server URL). One worker thread
// does all requests; the render thread only takes copies and results. While Encore's chat link is up (chatlink.h) the conversations, the
// messages, sending, marking read and the new-message toasts are Encore's instead; everything else stays here.
#pragma once

#include <map>
#include <cstdint>
#include <string>
#include <vector>

#include "achievements.h"

// A player's card as the server gives it (a friend, or anyone else the Guide shows).
struct Friend {
    enum State { Offline, Online, Playing };
    uint64_t xuid = 0;
    std::string tag, club, lobby_id, lobby_kind, lobby_status;
    std::string act_game, act_action, act_place;  // what they are doing in a game (card `activity`), empty when the server does not say
    int lobby_players = 0, lobby_capacity = 0;
    bool lobby_private = false;               // their game is a private one (invite only): its players are a party
    uint64_t lobby_leader = 0;                // that private game's leader, 0 when the server does not say
    int level = 0;
    State state = Offline;
    double pic_version = 0;
    int last_seen = -1;                       // seconds since they were last online, -1 when the server does not say
    std::string motto, name, location, bio;   // profile texts, empty when the server has none
    bool has_profile = false;                 // the server keeps profile texts (it sent them with this card)
    std::string relation;                     // a looked-up player: "friend", "incoming", "outgoing", "none" or "self"
    int gamerscore = -1;                      // from their unlocked achievements, -1 when the server does not say
    std::string theme;                        // the Guide theme they picked ("" = Xbox), their gamercard's title bar shows it
};

struct ReceivedInvite {
    int64_t id = 0;
    Friend from;
    std::string text, kind;
    int age = 0, expires_in = 0;  // seconds, when the list was read
};

// A conversation in the launcher's chat with one friend: its last line and how many are unread.
struct ChatThread {
    std::string id, title, last;  // id: the friend's xuid in decimal (or "club")
    int unread = 0;
    int64_t last_incoming = 0;    // id of the last message the friend sent, 0 when they never wrote
};

// One message a friend sent (a line of the launcher's chat), as the Message Center lists it.
struct TextMessage {
    int64_t id = 0;
    uint64_t from = 0;
    std::string tag, body, chat;  // chat: the conversation's id
    double created = 0;           // server time, seconds since 1970
    bool unread = false;
};

// One of Forza Horizon 2's online lobbies as the server lists them for launchers (/v1/community/lobbies: FH2MP lsp/community.go lobbies):
// its kind ("freeroam" or "roadtrip"), what it is doing in the game server's words, a Road Trip's event of 4, how full it is (players,
// seats held for launchers, both against the capacity) and its players' cards. pending: this player's own new lobby, the row the server
// adds for a seat held for a new lobby.
struct LobbyRoom {
    std::string id, kind, status;
    std::string map;  // Forza Horizon 3's: "mainland", "blizzard", "hotwheels" (the FH3MP server's lobbies, which Encore's dash gives)
    int event = 0, events = 0, players = 0, held = 0, occupied = 0, capacity = 0;
    bool pending = false;
    std::vector<Friend> members;
    bool full() const { return capacity > 0 && occupied >= capacity; }
};

// The seat this player holds (for five minutes): in a lobby, or for a new lobby of a kind (no session to join then).
struct LobbyHold {
    std::string id, kind;
    bool new_lobby = false;
    int64_t expires_at = 0;  // server time, seconds since 1970
};

// One game's lobbies as last read: loaded once the server answered (else error says why not), the seat held, the server's clock at
// that answer and the Guide's (tick_ms) when it came, for the held seat's countdown.
struct LobbySet {
    std::vector<LobbyRoom> rooms;
    bool loaded = false, has_hold = false;
    std::string error;
    LobbyHold hold;
    int64_t time = 0;
    uint64_t tick = 0;
};

struct Social {
    bool session = false;  // a session file was found
    bool loaded = false;   // the server answered at least once
    std::string error;     // why the last refresh failed, empty when it worked
    std::string signed_out;  // without a session: why, for the player (session_gate.h SESSION_RESTART); empty: just not signed in
    Friend me;
    std::vector<Friend> friends;
    std::vector<ReceivedInvite> invites;
    std::vector<Friend> requests;  // friend requests waiting for this player
    std::vector<Friend> outgoing;  // friend requests this player sent
    std::vector<ChatThread> chats;
    std::vector<TextMessage> texts;  // friends' messages, newest first, without the ones deleted here
    std::vector<Friend> others;      // players looked up by xuid (the game asked for their gamercard)
    std::vector<Friend> players;     // the players in this player's game right now, without this player (the Players tab)
    std::map<uint64_t, AchUnlocks> ach_of;  // other players' achievements as the server gave them (Compare Games)
    LobbySet lobbies;  // Forza Horizon 2's, read while the Lobbies page is open (net_watch_lobbies)
    uint64_t version = 0;  // goes up with every change
};

// What a page says where friends, messages or lobbies would be without a session.
inline const char* signed_out_text(const Social& s) { return s.signed_out.empty() ? "Not signed in" : s.signed_out.c_str(); }

// Actions (Invite .. Join) and what the worker noticed on its own (Received: a game invite; GotRequest: a friend request; GotText: a
// message; Online: a friend came online), or Encore told over the chat link (chatlink.h: GotText, GotPost: a club post, NewPc: a friend
// on a new PC).
enum class NetOp { Invite, Accept, Decline, FriendRequest, AcceptFriend, DeclineFriend, RemoveFriend, SendText, ReadChat, Join, SetProfile, Lookup, Achievements, Received, GotRequest, GotText, Online, GotPost, NewPc, Hold, CancelHold };

// What came of an action, or what arrived.
struct NetResult {
    NetOp op;
    bool ok = false;
    std::string message;  // the server's words when it refused, or ours when it could not be reached
    std::string code;     // the server's error code ("player_not_found", "lobby_gone", ...), empty when it gave none
    std::string kind;     // Accept and Join: the kind of the lobby the seat is held in ("freeroam", "roadtrip")
    std::string scid, tmpl, session;  // Accept, Join and Hold: the lobby's session in the session directory (what the game joins)
    bool new_lobby = false;           // Hold: the seat is for a new lobby (no session to join: the game's own search makes it)
    uint64_t xuid = 0;    // the other player
    std::string name;
    int64_t id = 0;
};

// A player's picture (/v1/gamerpic/<xuid>.png) decoded to RGBA, for the render thread to upload.
struct PicReady {
    uint64_t xuid = 0;
    std::vector<unsigned char> rgba;
    int w = 0, h = 0;
};

// One request to the server, made on the worker's thread: method ("GET", "POST", "PATCH", "DELETE"); base: the server's URL as the
// session names it; path: /v1/...; token: the session's, sent as "Authorization: Bearer"; body: JSON (empty: none, and no
// Content-Type). The HTTP status, with out the answer's body whatever the status; 0 when no answer came, with err saying why.
typedef int (*NetHttp)(const char* method, const std::string& base, const std::string& path, const std::string& token,
                       const std::string& body, std::string* out, std::string* err);

// The game's Guide (overlay.cpp, Windows): the session from the files the launcher wrote into data\bin, asked over WinHTTP.
void net_start(const GuidePath& azimuth_dir, void (*log)(const char*));
// Encore's dash runs the Guide in its own process (dash_host.cpp): the session and the chat link are the dash's to give, not files,
// and http is the dash's own HTTP client (null: WinHTTP on Windows, nothing elsewhere). net_start_given starts the worker and the chat
// link's thread with neither; dir: the folder whose data\bin keeps the Guide's own files.
void net_start_given(const GuidePath& dir, NetHttp http, void (*log)(const char*));
// The dash's session (its server URL, the player, the token), or none (on false: signed out; the worker asks nothing until one is
// given). A new one replaces the old at once (Play signs in afresh and the old token stops working).
void net_set_session(bool on, const std::string& base, uint64_t xuid, const std::string& token);
// The dash's chat link (Encore's port and this run's secret), or none (a game Encore started holds the link: the dash's Guide lets go of
// it and does not try again until it is given back).
void net_set_chat_link(bool on, unsigned port, const uint8_t secret[32]);
Social net_social();
void net_guide_open(bool open);  // refreshes at once on open, and every 5 s while open (every 30 s and invites every 10 s while closed)
void net_invite(uint64_t xuid, const std::string& name, const std::string& text);
void net_accept(int64_t id, uint64_t from, const std::string& name);
void net_decline(int64_t id, uint64_t from, const std::string& name);
void net_friend_request(const std::string& player, uint64_t xuid);  // player: a gamertag, or empty to ask by xuid
void net_accept_friend(uint64_t xuid, const std::string& name);
void net_decline_friend(uint64_t xuid, const std::string& name);    // declines theirs, or cancels this player's own
void net_remove_friend(uint64_t xuid, const std::string& name);
void net_send_text(uint64_t xuid, const std::string& name, const std::string& text);
void net_read_chat(const std::string& chat, int64_t last_id);
void net_hide_text(int64_t id);  // a message deleted in the Message Center: the chat keeps it, the Guide stops listing it
void net_join(uint64_t xuid, const std::string& name, const std::string& lobby, const std::string& kind);
// The Lobbies page is open (or not): the lobbies are read with every refresh while it is, and at once when it opens.
void net_watch_lobbies(bool on);
// A seat held in a lobby (lobby: its id) or for a new lobby of a kind (lobby empty, kind "freeroam" or "roadtrip"); the seat let go.
void net_hold(const std::string& lobby, const std::string& kind);
void net_cancel_hold();
// A lobby list's JSON (the FH2MP server's /v1/community/lobbies, or the FH3MP server's lobbies as Encore's dash gives them) into out.
bool lobbies_parse(const std::string& body, LobbySet* out);
void net_set_profile(const std::string& field, const std::string& text);
// The share of FH2MP's players who have an achievement, as the server last said (its answer to this player's achievements report), when it
// is rare: under the server's line (Xbox Live's: 10%) with enough players for a share to mean something. -1: not rare, or not known yet.
float net_ach_rare_percent(const std::string& id);  // field: "motto", "name", "location" or "bio"
void net_lookup(uint64_t xuid);  // any player's card, into Social::others
void net_achievements(uint64_t xuid, const std::string& name);  // a player's unlocked achievements, into Social::ach_of
// This player's unlocked achievements (the Achievements mod's file): told to the server when they changed, again until it took them.
void net_report_achievements(const AchUnlocks& u);
bool net_take_result(NetResult* out);
bool net_take_pic(PicReady* out);

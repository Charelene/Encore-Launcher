// The Guide in Encore's dash (dash_host.cpp): a C interface for crates/encore-guide, which paints what the Guide draws in Encore's
// window. Every call comes from the dash's one UI thread.
#pragma once

#include <stddef.h>
#include <stdint.h>
#include <wchar.h>

#ifdef __cplusplus
extern "C" {
#endif

// A path as the system names files: UTF-16 on Windows, bytes on Linux; NUL-terminated.
#ifdef _WIN32
typedef wchar_t GhPathChar;
#else
typedef char GhPathChar;
#endif

// One request to the server for the Guide's network worker, made by Encore's own HTTP client on the worker's thread (one at a time):
// method ("GET", "POST", "PATCH", "DELETE"), base (the server's URL as the session names it) and path (/v1/...), the session's token
// (sent as "Authorization: Bearer"), a JSON body (len 0: none, and no Content-Type). The answer's body goes to put(out, ...) (any number
// of calls) whatever its status, and the status is returned; 0 when no answer came, with why in err (NUL-terminated, err_cap bytes).
typedef int (*GhHttp)(const char* method, const char* base, const char* path, const char* token, const uint8_t* body, size_t body_len,
                      void* out, void (*put)(void* out, const uint8_t* data, size_t len), char* err, size_t err_cap);

// A face's TrueType bytes, read during guide_host_start (len 0: not given).
typedef struct GhFont {
    const uint8_t* data;
    size_t len;
} GhFont;

typedef struct GhConfig {
    const GhPathChar* dir;  // the folder whose data\bin keeps the Guide's own files (theme, layout, notifications, voice, deleted messages)
    const char* gamertag;   // the player's name until the server's profile says it
    void (*log)(const char* line);
    GhHttp http;  // NULL: WinHTTP on Windows (as the game's Guide), no requests elsewhere
    // The faces the Guide's words are drawn in (assets.cpp load_fonts_given). With no text face: on Windows the game's Guide's own
    // (Segoe UI from Windows, Game Bar's for the Xbox One toast), elsewhere Dear ImGui's default.
    GhFont text, bold, one, one_bold, one_icons;
} GhConfig;

// A game the launcher knows, for the Guide's Games page (Achievements, over the dash): id ("fh2", "fh3", "fh", "fm4", "fm5", "fm6"), name,
// and whether its package is on this PC (guide_host_set_game_logo then has its logo).
typedef struct GhGame {
    char id[16];
    char name[64];
    int installed;
} GhGame;

// Textures are Encore's: the Guide hands it pixels and keeps the id it gets back (never 0). Pixels are RGBA, 8 bits each, straight
// alpha, rows of w * 4 bytes. Only called from inside guide_host_frame.
typedef struct GhTextures {
    void* user;
    uint64_t (*create)(void* user, int w, int h, const uint8_t* rgba);
    void (*update)(void* user, uint64_t id, int x, int y, int w, int h, const uint8_t* rgba);
    void (*destroy)(void* user, uint64_t id);
} GhTextures;

// What one frame draws, as Dear ImGui made it: positions in pixels of the w x h area, colour RGBA straight (red in the low byte, as
// IM_COL32); each command draws indices [first, first + count) with its texture, clipped to its rectangle (pixels).
typedef struct GhVert {
    float x, y, u, v;
    uint32_t col;
} GhVert;
typedef struct GhCmd {
    uint64_t tex;
    float clip_x0, clip_y0, clip_x1, clip_y1;
    uint32_t first, count;
} GhCmd;
typedef struct GhFrame {
    const GhVert* verts;
    uint32_t nverts;
    const uint32_t* idx;
    uint32_t nidx;
    const GhCmd* cmds;
    uint32_t ncmds;
} GhFrame;

// What the Guide asks of the dash: Resume, the game's row on the Guide's first blade (the Guide has closed); JoinGame, a place held in
// a player's game (an accepted invite or Join Session In Progress: the dash starts Play); Sound, a toast's sound (tier: 0 a toast,
// 1 a rare achievement, 2 the mythic one) or the Guide's own (tier: 10 + its Sfx, sfx.h: opening, closing, a blade, focus, select, back).
// Theme: a theme chosen on the Guide's Theme page (name: its key), which is the dash's colour.
// JoinGame's tier is the game the seat is in (0 Forza Horizon 2, 1 Forza Horizon 3). Lobby: a seat in Forza Horizon 3's lobbies,
// which the dash asks of the FH3MP server (tier 0: hold one, in the lobby session names or, with session empty, a new lobby of kind_of;
// 1: let it go), answering with guide_host_fh3_lobby_done.
// Layout: a layout chosen on the Guide's Settings > System (tier: 0 Xbox 360, 1 Xbox One, 2 Encore), which is the dash's Theme.
enum { GH_RESUME = 1, GH_JOIN_GAME = 2, GH_SOUND = 3, GH_THEME = 4, GH_LOBBY = 5, GH_LAYOUT = 6 };
typedef struct GhCommand {
    int kind;
    int tier;
    uint64_t xuid;      // JoinGame: the player whose game it is
    char name[64];      // JoinGame: their gamertag
    char kind_of[64];   // JoinGame: the lobby's kind (the session's template)
    char session[256];  // JoinGame: the session's name
    char scid[128];     // JoinGame: its service configuration
} GhCommand;

// Once per process: the fonts, the theme and the Guide's settings from dir, the network worker and the chat link's thread (with no
// session and no link until given). 0 when it had already started.
int guide_host_start(const GhConfig* cfg);
void guide_host_set_session(int on, const char* server, uint64_t xuid, const char* token, const char* gamertag);
// The chat link Encore serves (secret: 32 bytes), or none while a game Encore started holds it.
void guide_host_set_chat_link(int on, unsigned port, const uint8_t* secret);
// The Guide's theme (a theme.cpp key): the dash's colour, which the Guide over the dash wears whatever the game's Guide has chosen.
void guide_host_set_theme(const char* key);
// How the Guide is laid out (0 the Xbox 360's blades, 1 the Xbox One's panel, 2 the Encore look): the dash's Theme, which the Guide over
// the dash follows whatever the game's Guide has chosen.
void guide_host_set_layout(int layout);
// The player's own picture as a PNG (len 0: none); made a texture at the next frame.
void guide_host_set_gamerpic(const uint8_t* png, size_t len);
// PadEvent (guide.h): 0 Toggle .. 14 Start. While closed only Toggle opens it.
void guide_host_pad(int event);
void guide_host_char(uint32_t codepoint);
void guide_host_toggle(void);
// Opens on Community's tab (CommunityTab: 0 Party, 1 Friends, 2 Messages, 3 Players). It is the Guide's only page: B closes the Guide.
void guide_host_open_community(int tab);
// Opens on Lobbies (the dash's Lobbies tiles), on a game's tab: 0 Forza Horizon 2, 1 Forza Horizon 3. Its only page: B closes the Guide.
void guide_host_open_lobbies(int game);
// Forza Horizon 3's lobbies as the FH3MP server listed them (its /fh3mp/v1/lobbies JSON), or why they could not be read (json NULL):
// the Lobbies page then has a tab per game.
void guide_host_set_fh3_lobbies(const char* json, const char* error);
// Players online by game (Forza Horizon 2, Forza Horizon 3), -1 unknown: the Lobbies page's tabs say them.
void guide_host_set_online(long long fh2, long long fh3);
// Forza Horizon 3's tab is on screen: the dash reads its lobbies while it is.
int guide_host_wants_fh3_lobbies(void);
// The end of a GH_LOBBY command: ok, or the server's words; cancel, it was a seat let go; new_lobby, the seat held is in a new lobby.
void guide_host_fh3_lobby_done(int ok, const char* message, int cancel, int new_lobby);
// The games the launcher knows (given again when they change): the Games blade's Achievements row then leads to the Games page. None: the
// row is greyed.
void guide_host_set_games(const GhGame* games, int n);
// A game's logo (<game folder>\Mount\Logo.png) as the PNG's bytes, drawn at the next frame as the icon on its row; none (png NULL or len 0)
// for a game whose package has none, which gets its initials in a tile. The bytes are copied (a PNG that does not decode is none).
void guide_host_set_game_logo(const char* id, const uint8_t* png, size_t len);
// Opens on a player's card alone (B closes the Guide); someone the friend list does not have is asked of the server.
void guide_host_open_profile(uint64_t xuid);
// The mouse over the frame last drawn (x, y: its pixels): moved, a left click, the wheel's notches (up > 0). Only while open.
void guide_host_pointer(float x, float y, int moved, int click, int wheel);
int guide_host_is_open(void);
int guide_host_typing(void);
// Something is on screen or about to be (the Guide, a toast).
int guide_host_busy(void);
// Takes what the server sent and answers what the Guide asked, then draws a frame of w x h pixels when something is on screen. 1:
// out holds the frame (valid until the next call), 0: nothing to draw.
int guide_host_frame(float w, float h, const GhTextures* tex, GhFrame* out);
// The next thing the Guide asks of the dash; 0 when there is none.
int guide_host_take_command(GhCommand* out);
// Start held toward the Guide's hold, in seconds (below 0: not held): the hold ring (hold_ring.h) fills in the window's top right corner
// at the next frames, under top pixels kept clear (the window's buttons); guide_host_hold_busy: the ring is on screen or fading.
void guide_host_set_hold(float held, float top);
int guide_host_hold_busy(void);

#ifdef __cplusplus
}
#endif

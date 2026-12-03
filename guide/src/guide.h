// The in-game Guide (FH2MPGuide.dll): shared declarations between the overlay (overlay.cpp: hooks, Direct3D 12, input) and the Guide
// itself (guide.cpp, community.cpp, messages.cpp). The look is the design canvas https://claude.ai/artifact/GYsZgmPY8hSP7A4iGQaAyH; what
// each screen offers, in which order and when, is the Xbox 360's (the spec: Notion "Xbox 360 Live UX spec for the Guide").
#pragma once

#include <cstdint>
#include <deque>
#include <set>
#include <string>
#include <unordered_map>
#include <vector>

#include "achievements.h"
#include "imgui.h"
#include "net.h"
#include "sfx.h"
#include "theme.h"

enum class PadEvent { Toggle, Up, Down, Left, Right, A, B, X, Y, Lb, Rb, Lt, Rt, L3, Start, OpenInvite };

// XInput button bits.
namespace padbits {
constexpr uint16_t Up = 0x0001, Down = 0x0002, Left = 0x0004, Right = 0x0008, Start = 0x0010, L3 = 0x0040, Lb = 0x0100, Rb = 0x0200,
                   A = 0x1000, B = 0x2000, X = 0x4000, Y = 0x8000;
}

// Readings (buttons, triggers, left stick, time) into events: Start (the Menu button) held for HOLD_MS toggles the Guide, everywhere
// (the user, 2026-11-27: the Guide button is gone, it caused too many issues; Steam keeps it in Gaming Mode, Game Bar wants it on
// Windows, a Steam Deck has none). A short Start is Start when it is let go, so that a hold never reaches the game first (the overlay
// keeps it from the game while it is held: overlay.cpp hold_start_back). Navigation only while open, a held direction repeats after
// 400 ms then every 80 ms.
struct PadReader {
    static constexpr uint64_t HOLD_MS = 1500, REPEAT_DELAY_MS = 400, REPEAT_EVERY_MS = 80;  // HOLD_MS was 2500 (the user, 2026-12-01: shorter)
    uint16_t prev = 0;
    bool prev_lt = false, prev_rt = false;
    bool was_open = false, dir_blocked = false;
    bool start_down = false, start_fired = false;
    uint64_t start_since = 0;
    int dir = -1;  // PadEvent of the held direction, or -1
    uint64_t next_at = 0;
    // Appends the events of one reading to out (at most 16); returns how many. lt, rt: the triggers, 0..255.
    int feed(uint16_t buttons, uint8_t lt, uint8_t rt, int16_t lx, int16_t ly, uint64_t now_ms, bool open, PadEvent* out);
    // How long Start has been held toward the hold at now_ms (for the hold ring, hold_ring.h), or -1 when it is not.
    int64_t held(uint64_t now_ms) const { return start_down && !start_fired ? int64_t(now_ms - start_since) : -1; }
};

// A font's hhea ascender and descender in em. The fonts are loaded so that a size of N draws N-pixel em glyphs, as CSS's font-size does
// (Dear ImGui by default makes ascender minus descender N pixels, which drew Segoe UI a quarter smaller than the canvas).
struct FontMetrics {
    float asc = 0.8f, desc = 0.2f;
    float cap = 0.7f;  // capital letter height (OS/2 sCapHeight), for centring a word on an icon by its letters
};

// A picture that holds an animation's frames in a grid, row by row.
struct SpriteSheet {
    ImTextureID tex = 0;
    int cols = 0, rows = 0, frames = 0;
};

enum class AchTier { Normal, Rare, Mythic };
namespace one {
struct Panel;  // one.h
}

// The Xbox app's art for achievement toasts, read from the player's own install of that app when there is one (achievements.cpp,
// ach_art_set; a texture of 0 is not there and the toast is drawn without it). By tier: the trophy, the rare diamond, the mythic star.
struct AchToastArt {
    SpriteSheet intro[3], idle[3], outro[3];
    SpriteSheet intro_hi, idle_hi, outro_hi;  // the mythic star's highlight layer
    SpriteSheet aurora;                       // the haze around the mythic toast
    ImTextureID gleam = 0, sparkle = 0, ripple = 0, glow_a = 0, glow_b = 0, pulse = 0;
};
// Puts a loaded picture where it belongs, by its file name; and the file names: where 0 = the Xbox app's SocialPublicAssets\Notifications,
// 1 = Game Bar's Assets (null ended).
void ach_art_set(AchToastArt* art, const char* file, ImTextureID tex);
const char* const* ach_art_files(int where);
// How long an achievement toast of a tier is on screen.
float ach_toast_seconds(AchTier tier, int style = 0);  // style: 0 the Guide's toast, 1 the Xbox 360's notification, 2 the Xbox One's toast

// Fonts and textures the Guide draws with (made by the overlay once Direct3D is ready).
struct GuideAssets {
    ImFont* text = nullptr;       // Segoe UI, or ImGui's own font when Windows has none
    ImFont* text_bold = nullptr;  // Segoe UI Bold (toast titles), or the same as text
    ImFont* text_one = nullptr;   // the Xbox One toast's words: Game Bar's Segoe Sans Text where it is installed, else Segoe UI Semibold
    ImFont* text_one_bold = nullptr;  // its bold, for the Xbox One guide's names: Game Bar's, else Segoe UI Bold
    ImFont* icons = nullptr;      // Material Icons (filled)
    ImFont* icons_one = nullptr;  // the Xbox One guide's icons: Game Bar's Xbox Fluent font where it is installed, else none (the Material ones)
    FontMetrics text_m, bold_m, one_m, one_bold_m, icons_m, icons_one_m;
    ImTextureID gamerpic = 0;     // the player's picture (Azimuth's data/player.png), 0 when there is none
    std::unordered_map<uint64_t, ImTextureID> pics;  // other players' pictures by xuid, as they arrive from the server
    AchToastArt ach;              // the achievement toast's art, when the player has the Xbox app

    // The games' logos by game id (the package's Mount\Logo.png, which Encore's dash turns into textures: dash_host.cpp)
    std::unordered_map<std::string, ImTextureID> logos;

    ImTextureID pic(uint64_t xuid) const {
        auto it = pics.find(xuid);
        return it == pics.end() ? 0 : it->second;
    }
    ImTextureID logo(const std::string& id) const {
        auto it = logos.find(id);
        return it == logos.end() ? 0 : it->second;
    }
};

// A game the launcher knows (Guide::set_games), for the Games page over the dash. id: "fh2", "fh3", "fh", "fm4", "fm5", "fm6" (the key
// of GuideAssets::logos); installed: its package is on this PC (the logo is its Mount\Logo.png).
struct GameEntry {
    std::string id, name;
    bool installed = false;
};

// Loads Segoe UI, Segoe UI Bold and the embedded Material Icons into ImGui's atlas with CSS sizing (assets.cpp). Needs an ImGui context.
// Windows only: the game's Guide.
void load_fonts(GuideAssets& a);

// The faces a host gives the Guide (Encore's dash: the dash's own), TrueType bytes read during load_fonts_given; size 0: not given.
struct FontBytes {
    const unsigned char* data = nullptr;
    size_t size = 0;
};
struct GuideFonts {
    FontBytes text;       // the words (Segoe UI's place); none: ImGui's own font
    FontBytes bold;       // titles, the keyboard's keys; none: text
    FontBytes one;        // the Xbox One toast's words; none: text
    FontBytes one_bold;   // the Xbox One guide's names; none: bold
    FontBytes one_icons;  // the Xbox One guide's icons (Game Bar's Xbox Fluent); none: the Material ones
};
// The same as load_fonts with the given faces in place of Windows' and Game Bar's, and the embedded Material Icons.
void load_fonts_given(GuideAssets& a, const GuideFonts& f);

// The canvas' toast kinds (artboard 7): the square's colour, the title's colour, and whether a player's picture glides in (invites only).
enum class ToastKind { Invite, Info, Saving, Warning };

enum class GuideAction {
    None, Resume, Invite, AcceptInvite, DeclineInvite, FriendRequest, AcceptFriend, DeclineFriend, RemoveFriend, SendText, ReadChat,
    HideText, Join, SetProfile, JoinGame, Lookup, Achievements, SetTheme, SetVoice, SetNotify, SetLayout, HoldLobby, CancelHold
};

// What the overlay must ask of the server after an event.
struct GuideRequest {
    GuideAction action = GuideAction::None;
    uint64_t xuid = 0;
    int64_t id = 0;
    std::string name;  // the other player (the chat's id for ReadChat; the gamertag asked for, for FriendRequest; the field for SetProfile)
    std::string text;  // Invite, SendText, SetProfile: the words; Join, HoldLobby: the lobby's id (HoldLobby: empty for a new lobby)
    std::string kind;  // Join: the lobby's kind; JoinGame: the session's template; HoldLobby: a new lobby's kind
    std::string scid;  // JoinGame: the session's service configuration (text holds the session's name, name whose game it is)
};

// One entry of the Messages tab: a game invite, a friend request, or a message a friend sent.
struct MessageItem {
    enum Kind { GameInvite, FriendRequest, Text } kind = Text;
    Friend from;
    int64_t id = 0;  // the invite's id, or the message's id
    std::string text, chat;
    int age = -1, expires_in = -1;  // seconds when known
    bool unread = false;
};

// What a player is to this one; it picks the option list of their profile (the 360's four lists).
enum class Relation { Friend, Stranger, RequestReceived, RequestSent };

// One entry of an option list. Entries that do not apply are not in the list; one that cannot work right now is in it, greyed, and the
// focus passes over it (the 360's rule).
struct Opt {
    std::string label;
    int cmd = 0;
    bool enabled = true;
    uint32_t icon = 0;
};

enum class Page { Home, Community, Profile, EditProfile, Message, CreateNew, Recipients, Compose, Keyboard, Achievements, Compare, AchDetail, Theme, Voice, Notifications,
                  Lobbies, Lobby, Games };
enum CommunityTab { TabParty = 0, TabFriends = 1, TabMessages = 2, TabPlayers = 3 };
// What a message box was shown for: just to tell (OK), or the question before a written message is dropped.
// BoxThenClose: told from a closed Guide (the game's own Invite Friends), so OK closes it again.
// BoxExitSession: the 360's question before a join takes the player out of the game they are in.
// BoxNewLobby: Y on the Lobbies page, the kind of a new lobby (Online Free Roam, Online Road Trip, Cancel).
enum BoxTag { BoxInfo = 0, BoxDiscard = 1, BoxThenClose = 2, BoxExitSession = 3, BoxNewLobby = 4 };

class Guide {
public:
    bool open = false;
    std::string gamertag = "FH2MP";
    // The game itself joins a session it is handed (join.cpp found the game's code): an accepted invite then needs no words. When false
    // the seat is held and a message box tells the player to go online by hand.
    bool game_joins = false;
    // The Guide runs over Encore's dash, not in the game: a seat held in a lobby is taken by starting the game (PlayGame), not by
    // handing a running game the session. The pages the dash opens it on (open_community, open_lobbies, open_profile_for_game) are its
    // only page then: B closes the Guide, back to the dash, and the Guide's menu is what Start held opens.
    bool over_dash = false;
    // Over the dash: the games the launcher knows, for the Games page (Achievements: A opens a game's achievements). Their logos are
    // GuideAssets::logos'. The Achievements row on the Games blade is greyed without them.
    void set_games(const std::vector<GameEntry>& games);

    void toggle(double now);
    // The game's own Invite Friends: the Guide opens on a game invite's recipients; sending it closes the Guide again.
    // The game's own Invite Friends: a game invite's recipients. The game offers it only in a session of its own, so nothing is refused
    // here from the Guide's picture of the player's game, which can be half a minute old (win1 2026-11-11: refused twice right after a
    // private Free Roam started); the server refuses at Send when nobody can be seated.
    void open_invite(double now);
    // Opens straight on Community's tab (Encore's dash: Friends and Messages; the preview tool). Over the dash it is the Guide's only
    // page (over_dash); elsewhere the Guide's menu is behind it.
    void open_community(int tab, double now);
    // Opens straight on Lobbies (lobbies.cpp), as Encore's dash's Lobbies tiles do, on a game's tab (0 Forza Horizon 2, 1 Forza Horizon 3).
    void open_lobbies(double now, int game = 0);
    // The screen on top (the tests' look at where the Guide is).
    Page screen() const { return stack_.back(); }
    // The Lobbies page or a lobby is on screen: the lobbies are read while it is (net_watch_lobbies).
    bool lobbies_open() const { return open && (page() == Page::Lobbies || page() == Page::Lobby); }
    // Forza Horizon 3's lobbies, which the host reads and gives (Encore's dash, from the FH3MP server). With fh3_given the Lobbies page
    // has a tab per game; the Guide's own worker reads only Forza Horizon 2's. A seat held or let go there is asked of the host
    // (HoldLobby and CancelHold with id 1) and its answer given back by fh3_hold_done.
    bool fh3_given = false;
    LobbySet fh3_lobbies;
    bool wants_fh3_lobbies() const { return fh3_given && lobbies_open() && lobby_game_ == 1; }
    void fh3_hold_done(bool ok, const std::string& message, bool cancel, bool new_lobby, double now);
    // Players online by game (0 Forza Horizon 2, 1 Forza Horizon 3) as the host last read its servers (Encore's dash), -1 unknown: the
    // Lobbies page's tabs say them.
    int64_t online[2] = {-1, -1};
    // The game asked the Xbox system UI for a player's gamercard: the Guide opens on that player's profile alone (B closes the Guide).
    void open_profile_for_game(uint64_t xuid, double now);
    // The game asked for the system keyboard: the Guide opens on its keyboard alone, with the game's title, description and text.
    void open_keyboard_for_game(const std::string& text, const std::string& title, const std::string& description, double now);
    // After that keyboard closed: true and the text when the player chose Done, false when they backed out.
    bool take_game_text(std::string* text);
    // The game asked for the system people picker: the Guide opens on its player list alone, with the game's prompt and the players the
    // game named. max 1: A chooses the player; more: A ticks, X finishes once at least min (and at least one) are ticked.
    void open_people_for_game(const std::string& prompt, const std::vector<uint64_t>& people, const std::vector<uint64_t>& chosen, unsigned min,
                              unsigned max, double now);
    // After that list closed: true and the chosen players when the player finished, false when they backed out.
    bool take_game_people(std::vector<uint64_t>* chosen);
    // One pad or key event while open; what the overlay must ask of the server.
    std::vector<GuideRequest> handle(PadEvent e, double now);
    // The mouse over the frame last drawn (x, y in its pixels): moved, it focuses the row under it; a left click presses what is under it
    // (a legend's button, a row: focused and chosen, a blade's tab); the wheel moves the focus up (wheel > 0) or down a row a notch.
    std::vector<GuideRequest> pointer(float x, float y, bool moved, bool click, int wheel, double now);
    // The keyboard screen is up: typed characters go to type_char ('\b' backspace, '\r' done).
    bool typing() const { return open && page() == Page::Keyboard && !box_.on; }
    std::vector<GuideRequest> type_char(uint32_t cp, double now);
    // The friend list, invites and messages as the server last gave them.
    void set_social(const Social& s);
    // Settings > Voice as the overlay keeps it (voice_page.cpp): microphone, voice chat, volume 0..4. A change comes back as SetVoice
    // (id: bit 0 mic, bit 1 chat, the volume from bit 2).
    void set_voice(bool mic, bool chat, int volume) { voice_mic_ = mic, voice_chat_ = chat, voice_volume_ = volume; }
    void open_voice(double now);
    // Settings > Notifications as the overlay keeps it (notify_page.cpp): how an achievement is shown, 0 the Guide's toast, 1 the
    // Xbox 360's notification, 2 the Xbox One's toast. A change comes back as SetNotify (id: the style).
    void set_notify(int style) { ach_style_ = style == 1 || style == 2 ? style : 0; }
    int ach_style() const { return ach_style_; }
    // How the Guide itself is laid out (Settings > System): 0 the Xbox 360's blades, 1 the Xbox One's panel (one.h), 2 the Encore look
    // (encore_look.cpp). The theme's surfaces follow it. A change comes back as SetLayout (id: the layout).
    void set_guide_style(int style) {
        guide_style_ = style == 1 || style == 2 ? style : 0, theme_layout(guide_style_);
        messages_.clamp(1 + int(messages().size()), msg_rows());  // the layouts show different numbers of messages
    }
    int guide_style() const { return guide_style_; }
    void open_choices(int which, double now);  // 0 Settings > Notifications, 1 Settings > System
    // Settings > Theme, opened on the theme in use (theme_page.cpp).
    void open_theme(double now);
    // Who is talking right now (the voice engine's list: xuids, 0 for this player): the Players tab marks them.
    void set_talking(const uint64_t* ids, int n) { talking_.assign(ids, ids + n); }
    // This player's unlocked achievements as the Achievements mod's file has them (not known: the Achievements row is greyed; over the
    // dash, with no file on this PC, the list the server keeps for this player stands in: refresh_ach).
    void set_achievements(const AchUnlocks& u);
    // An achievement was unlocked: its toast (they queue). gamerscore -1: none to show (the Mythic Achievement, whose name is the game's);
    // percent -1: not known (a rare one's share of players); index: its place in the list, for opening the Guide on it (-1: none).
    void ach_toast(AchTier tier, int gamerscore, const std::string& name, const std::string& desc, float percent, int index, double now);
    // A toast started just now: the sound that goes with it, once.
    bool take_ach_sound(AchTier* tier);
    // The Xbox 360 theme's Guide sounds since the last call, in order (none in the other themes and in the Xbox One layout; a toast's
    // sound is take_ach_sound's).
    std::vector<Sfx> take_sounds();
    bool ach_toast_showing(double now) const;
    // What came of a request, or what arrived: the 360's toasts and message boxes.
    void on_result(const NetResult& r, const GuideAssets& a, double now);
    // What on_result wants done (JoinGame), for the overlay to take after it.
    std::vector<GuideRequest> take_requests();
    // Draws into the game's frame (w x h pixels). Returns true while something is on screen (the Guide or a toast).
    bool draw(ImDrawList* dl, const GuideAssets& a, float w, float h, double now);
    // A 360 toast at the bottom centre (7.5 s cycle of the canvas, played once). pic: the other player's picture on an invite toast (it
    // glides in over the icon at 2.0 s), 0 for none.
    void toast(ToastKind kind, const char* title, const char* detail, uint32_t icon, ImTextureID pic, double now);
    // The same, for something the player can go to: opening the Guide while the toast plays opens that item, as the 360 did (an
    // invite or a message: its Message screen; a friend who came online: their profile).
    enum ToastTarget { NoTarget, ToInvite, ToFriendRequest, ToText, ToPlayer };
    void toast_to(ToastTarget target, uint64_t xuid, int64_t id, ToastKind kind, const char* title, const char* detail, uint32_t icon, ImTextureID pic,
                  double now);
    bool busy(double now) const;

private:
    struct Tween {
        float from = 0, to = 0;
        double start = -10;
        float secs = 0;
        void go(float v, double now, float s);
        void set(float v) { from = to = v, secs = 0; }
        float value(double now) const;
    };
    // A scrolling list's focus: the row, the first row on screen, and the bar gliding to the row.
    struct ListFocus {
        int row = 0, top = 0;
        Tween bar;
        void clamp(int n, int visible);
        void move(int dy, int n, int visible, double now);
    };
    // The 360's message box: heading, text, buttons one under another. tag says what asked.
    struct Box {
        bool on = false;
        std::string title, body;
        std::vector<std::string> buttons;
        int focus = 0, tag = 0;
        Tween bar;
        double at = -10;
    };
    // A message, game invite or friend request being written (the 360's New Message screen).
    struct Draft {
        enum Kind { Message, GameInvite, FriendRequest } kind = Message;
        std::vector<Friend> to;  // Message, GameInvite
        std::string gamertag;    // FriendRequest: the gamertag asked for
        uint64_t xuid = 0;       // FriendRequest from a profile: the player
        std::string text;
        bool by_game = false;    // GameInvite the game's own Invite Friends asked for
        bool sending = false;
        int pending = 0, failed = 0;
        std::string fail_code;
    };
    // The on-screen keyboard (artboard 6).
    struct Keys {
        enum Purpose { Text, Gamertag, Field, Game } purpose = Text;
        int field = 0;  // Field: which profile text (0 motto, 1 name, 2 location, 3 bio)
        std::u32string text;
        size_t caret = 0;
        bool caps = false;
        int mode = 0;  // 0 letters, 1 symbols, 2 accents
        int focus = 1;
        size_t max = 120;
    };
    struct Key {
        std::string label, badge;
        uint32_t icon = 0, ch = 0;
        int col = 0, row = 0, cols = 1, rows = 1;  // grid cell (12 columns, 5 rows) and span
        int act = 0;                                // 0 a character, else KeyAct
        bool lit = false, side = false, wide = false;
        ImU32 badge_col = 0;
        float badge_w = 20, badge_r = 999, size = 22;
    };

    // the Xbox 360 theme's sounds: what an event changed decides which (guide.cpp, sounds_for)
    std::vector<Sfx> sounds_;
    void sound(Sfx s);
    struct UiSnap {
        bool open = false;
        size_t depth = 0;
        int blade = 0;
        uint64_t focus = 0, tabs = 0, keys = 0, state = 0;
    };
    UiSnap snap() const;
    void sounds_for(PadEvent e, const UiSnap& was, bool asked);
    std::vector<GuideRequest> handle_event(PadEvent e, double now);
    // home
    int blade_ = 1;
    int focus_[4] = {0, 1, 0, -1};
    double opened_ = -10, closed_ = -10, switched_ = -10;
    int switch_dir_ = 1;
    Tween bar_[4], width_[4];
    bool widths_set_ = false;
    // pages
    std::vector<Page> stack_ = {Page::Home};
    double page_at_ = -10;
    int page_dir_ = 1;
    int flow_base_ = -1;  // the stack's depth a compose flow returns to when it is sent or dropped; 0 closes the Guide; -1 no flow
    // community
    int comm_tab_ = TabFriends, comm_dir_ = 1;
    double comm_at_ = -10;
    ListFocus friends_, messages_, players_;
    std::vector<uint64_t> talking_;  // who is heard right now (voice), by xuid; 0 = this player
    // profile
    Friend prof_;
    int prof_tab_ = 0, prof_dir_ = 1;
    double prof_at_ = -10;
    int prof_row_[2] = {0, 0};
    Tween prof_bar_;
    // Settings > Theme (theme_page.cpp): the tab (0 Themes, 1 Plastic), the focus in each, and the theme kept when the page opened
    int theme_tab_ = 0, theme_dir_ = 1, theme_row_[2] = {0, 0};
    double theme_at_ = -10;
    Tween theme_bar_;
    std::string theme_kept_;
    bool voice_mic_ = true, voice_chat_ = true;
    int voice_volume_ = 2, voice_row_ = 0;
    Tween voice_bar_;
    int ach_style_ = 0, notify_row_ = 0, guide_style_ = 0, choice_page_ = 0;
    Tween notify_bar_;
    ListFocus party_;
    // Lobbies (lobbies.cpp): the list's focus; the lobby open (its id), its tab (0 the lobby's options, 1 its players) and focus in each
    ListFocus lobbies_;
    int lobby_game_ = 0;  // the game's tab: 0 Forza Horizon 2, 1 Forza Horizon 3 (fh3_given)
    double lobby_game_at_ = -10;
    const LobbySet& lobby_set() const { return lobby_game_ == 1 ? fh3_lobbies : social_.lobbies; }
    std::string lobby_id_;
    int lobby_tab_ = 0, lobby_dir_ = 1, lobby_row_[2] = {0, 0};
    double lobby_at_ = -10;
    Tween lobby_bar_;
    ListFocus lobby_players_;
    bool holding_ = false;  // a seat is being held or let go: the options wait for the server
    const LobbyRoom* lobby_now() const;  // the lobby open, as the server last listed it (null: gone)
    std::vector<Opt> lobby_options() const;
    int lobby_rows() const;           // the list's rows on screen (one fewer under the held seat's band)
    bool hold_live() const;           // a seat is held in this game's lobbies and has time left
    std::vector<std::string> lobby_lines(const LobbyRoom& r) const;  // mode, what it is doing, how full (or the held seat's time left)
    int hold_left() const;  // seconds the held seat has left, -1 when none
    void hold_lobby(const std::string& id, const std::string& kind, std::vector<GuideRequest>& out);
    void on_hold(const NetResult& r, double now);
    void handle_lobbies(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_lobby(PadEvent e, std::vector<GuideRequest>& out, double now);
    void draw_lobbies(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_lobby(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_lobbies_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_lobby_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void handle_voice(PadEvent e, std::vector<GuideRequest>& out, double now);
    void draw_voice(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void handle_notify(PadEvent e, std::vector<GuideRequest>& out, double now);
    void draw_notify(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    std::vector<const Friend*> party_rows() const;     // the Party tab: this player's private game, this player first; empty when in none
    void handle_theme(PadEvent e, std::vector<GuideRequest>& out, double now);
    void draw_theme(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    uint64_t waiting_xuid_ = 0;  // an option of this profile is on its way to the server
    int edit_row_ = 0;           // Edit Profile's focus
    Tween edit_bar_;
    // one message
    MessageItem open_msg_;
    int msg_opt_ = 0;
    Tween opt_bar_;
    // create new, recipients, compose, keyboard
    int new_row_ = 0;
    Tween new_bar_;
    bool pick_many_ = false;
    ListFocus pick_;
    Draft draft_;
    int draft_row_ = 0;
    Tween draft_bar_;
    Keys keys_;
    // achievements: this player's (the page lists ach_: the mod's file, ach_file_, or over the dash without one the server's list of this
    // player, ach_server_), the focused tile and the first row of tiles on screen
    AchUnlocks ach_, ach_file_, ach_server_;
    uint64_t ach_server_for_ = 0;  // whose list ach_server_ is
    int ach_focus_ = 0, ach_top_ = 0;
    // the Games page (games_page.cpp): the games the dash gave and its list's focus
    static constexpr int GAME_ROWS = 7;  // 69-unit rows under the header
    std::vector<GameEntry> games_;
    ListFocus games_list_;
    // the achievement toast: the one showing, the ones waiting
    struct AchToast {
        AchTier tier = AchTier::Normal;
        int g = -1, index = -1;
        float percent = -1;
        std::string name, desc;
    };
    AchToast ach_now_;
    std::deque<AchToast> ach_toasts_;
    double ach_at_ = -100;
    float ach_lift_ = 0;
    int ach_sound_ = 0;  // 1 + the tier whose sound is to be played
    void toast_sound();
    // Compare Games: the other player, the list's focus, and the achievement whose details are open
    Friend cmp_;
    ListFocus cmp_list_;
    int ach_detail_ = 0;
    std::string game_title_, game_description_, game_text_;  // the game's keyboard request and its answer
    bool game_done_ = false;
    // the game's people picker request and its answer
    struct GamePick {
        bool on = false, done = false;
        std::string prompt;
        std::vector<uint64_t> people, chosen;
        unsigned min = 0, max = 0;
    };
    GamePick game_pick_;
    mutable std::vector<Friend> game_people_;  // the rows of that list (pick_rows)
    // the message box (shown over the page; one that arrives while the Guide is closed waits for the next opening)
    Box box_, box_waiting_;
    // a join held back by the Exit Session question: the invite to accept, or the player whose game to join
    int held_ = 0;  // 0 none, 1 an invite, 2 a player's game, 3 a lobby (held_lobby_: its id)
    std::string held_lobby_;
    MessageItem held_msg_;
    Friend held_player_;
    std::vector<GuideRequest> wanted_;
    std::set<uint64_t> sent_;
    Social social_;
    // toast: the one playing and the ones waiting for it
    struct ToastItem {
        ToastKind kind = ToastKind::Info;
        std::string title, detail;
        uint32_t icon = 0;
        ImTextureID pic = 0;
        int target = 0;  // ToastTarget
        uint64_t xuid = 0;
        int64_t id = 0;
    };
    ToastItem toast_;
    std::deque<ToastItem> toasts_;
    double toast_at_ = -100;

    Page page() const { return stack_.back(); }
    void push(Page p, double now);
    void pop(double now);
    void pop_to(size_t depth, double now);
    void entered(Page p, double now);
    void switch_to(int b, double now);
    void fix_home_focus();
    void refresh_ach();
    void open_on_toast(double now);
    void show_box(int tag, const char* title, const std::string& body, std::vector<std::string> buttons, double now);
    void box_done(int tag, int button, std::vector<GuideRequest>& out, double now);

    // who is who
    Relation relation(uint64_t xuid) const;
    const Friend* find(uint64_t xuid) const;
    bool my_game_takes_invites() const;
    bool can_invite(const Friend& f) const;
    bool can_join(const Friend& f) const;
    std::string waiting_words(const Friend& f, Relation rel) const;
    struct FriendRow {
        const Friend* f;
        Relation rel;
    };
    std::vector<FriendRow> friend_rows() const;        // the Friends tab under its Add Friend row
    std::vector<const Friend*> player_rows() const;    // the Players tab: who is in this player's game, by gamertag
    std::vector<const Friend*> pick_rows() const;      // the recipients list
    void handle_game_pick(PadEvent e, double now);
    std::vector<MessageItem> messages() const;
    std::vector<Opt> home_rows(int blade) const;
    std::vector<Opt> shown_rows(int blade) const;
    void encore_blade(double now);
    std::vector<Opt> profile_options(int tab) const;
    std::vector<Opt> message_options(const MessageItem& m) const;
    std::vector<Opt> create_options() const;
    std::vector<Opt> draft_options() const;
    std::vector<Key> keyboard() const;

    void start_draft(Draft::Kind kind, double now);
    void open_keyboard(Keys::Purpose purpose, const std::string& text, double now);
    void keyboard_done(std::vector<GuideRequest>& out, double now);
    void press_key(const Key& k, std::vector<GuideRequest>& out, double now);
    std::vector<Opt> edit_options() const;
    void handle_edit(PadEvent e, std::vector<GuideRequest>& out, double now);
    void draw_edit(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    // The right half of a profile screen (artboards 8 and 9): the player's card, and under it the gamer or the personal pane.
    void profile_side(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float x, float top, const Friend& p, bool personal,
                      float pop, float fade) const;
    void profile_side_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float x, float top, const Friend& p, bool personal,
                      float pop, float fade) const;
    void send_draft(std::vector<GuideRequest>& out, double now);
    void end_flow(double now);
    void delete_message(const MessageItem& m, std::vector<GuideRequest>& out, double now);
    bool ask_exit_session(double now);
    void accept_invite(const MessageItem& m, std::vector<GuideRequest>& out, double now);
    void join_player(const Friend& p, std::vector<GuideRequest>& out, double now);

    void handle_home(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_community(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_profile(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_message(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_create(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_pick(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_compose(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_keyboard(PadEvent e, std::vector<GuideRequest>& out, double now);
    void handle_games(PadEvent e, std::vector<GuideRequest>& out, double now);
    void draw_games(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void open_games(double now);  // the Games page, from the Achievements row of the Games blade
    // what the Games page says of a game: the line under its name, whether its list opens, and the Gamerscore earned (-1: none)
    struct GameAch {
        std::string line;
        bool opens = false;
        int score = -1;
    };
    GameAch game_ach(const GameEntry& g) const;
    void handle_achievements(PadEvent e, double now);
    void open_compare(const Friend& them, std::vector<GuideRequest>& out, double now);
    void handle_compare(PadEvent e, double now);
    void handle_ach_detail(PadEvent e, double now);

    void draw_home(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_community(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_profile(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_message(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_create(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_pick(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_compose(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_keyboard(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_achievements(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_compare(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_ach_detail(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_box(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float w, float h, double now);
    void draw_header(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, const char* title, float title_op,
                     bool half = false, float slide = 0);

    // One player's row of a list (artboard 4): picture, name, state and what they are doing. check: -1 none, 0 an empty box, 1 ticked.
    void player_row(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float x, float y, const Friend& f, Relation rel,
                    bool focused, bool greyed, int check, float op) const;
    void draw_toast(ImDrawList* dl, const GuideAssets& a, float s, ImVec2 origin, double now);
    void draw_ach_toast(ImDrawList* dl, const GuideAssets& a, float s, ImVec2 origin, double now);
    // the Encore look (the Encore layout, in any theme): the canvas' own frame and pages (guide.cpp, encore_look.cpp)
    void draw_encore(ImDrawList* dl, const GuideAssets& a, float w, float h, ImVec2 origin, float s, double now);
    void draw_header_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, float left, float width,
                            const char* title, float title_op);
    void draw_box_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float w, float h, double now);
    void draw_home_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_community_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_profile_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_edit_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_message_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_create_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_pick_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_compose_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_keyboard_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_achievements_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_compare_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_ach_detail_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_theme_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_voice_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_notify_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_lobbies_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_lobby_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now);
    void draw_ach_toast_360(ImDrawList* dl, const GuideAssets& a, float s, ImVec2 origin, float t);
    void draw_ach_toast_one(ImDrawList* dl, const GuideAssets& g, float s, ImVec2 origin, float a);
    void draw_home_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_community_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void one_player(const one::Panel& p, float y, const Friend& f, Relation rel, bool greyed) const;
    void one_note(const one::Panel& p, float y, const MessageItem& m) const;
    int msg_rows() const;  // how many of the Messages tab's entries show at once in this layout
    // The Xbox One layout's four tabs (guide.cpp): which one the screen on top belongs to, and going to another.
    int one_tab() const;
    void one_tab_to(int tab, double now);
    mutable Tween one_bar_;  // the accent bar under the tabs, gliding to the open one
    mutable int one_bar_at_ = -1;
    void draw_theme_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_profile_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_edit_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_message_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_create_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_pick_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_compose_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    void draw_box_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, double now);
    void draw_voice_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now);
    one::Panel one_frame(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now, const std::string& title,
                         bool home = false) const;
    // The slide and fade of the page that just came in: x offset (canvas units) and opacity; title_op for the header's title.
    void page_motion(double now, float op, float* slide, float* pop, float* title_op) const;
};

// Cubic-bezier easing as CSS defines it (x1, y1, x2, y2), for t in 0..1.
float css_bezier(float x1, float y1, float x2, float y2, float t);

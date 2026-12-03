// ui-test.exe: the Guide's screens drawn off screen, with no game and no window: Dear ImGui makes each frame's triangles as it does in the
// game and in Encore's dash (guide_host_frame), and these checks read them, and the Guide's state, for what the user sees:
//  - the Encore look's legend (the pad's keys and their words) has nothing under it on any of its screens, in the game and over the dash:
//    no panel, no strip, no line behind it, only the keys and their words over whatever is there (the user, 2026-12-01: "button controls
//    shouldnt have ANY background, on ALL Encore theme guide screens");
//  - a page Encore's dash opened the Guide on (Friends, Messages, Lobbies, a player's card) is the Guide's only one: B closes the Guide and
//    the dash has the pad again (the user, 2026-12-01: "if messages were opened from dash button, closing it shall get back to dash"); in the
//    game, where the Guide's button opens its menu, B on a page goes back to the menu;
//  - the Guide's menu (Start held) comes up with its blades laid out right after any such page, whichever blade it was left on;
//  - the Achievements row is greyed in the game without the mod's file, and over the dash without it takes the server's list of this player
//    (the user, 2026-12-01: "achievements arent working even though they are implemented");
//  - over the dash the Achievements row opens a page of the games the launcher knows, each with its logo, its achievements and Gamerscore
//    (the user, 2026-12-01: "it only accounts for horizon 2. it should show a game picker"): A on Forza Horizon 2 opens its list, the games
//    with none say "Not available" and A does nothing on them, B goes back to the menu.
// Exit code 0 when every check held.
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <ctime>
#include <functional>
#include <initializer_list>
#include <string>
#include <vector>

#include "guide.h"
#include "imgui.h"
#include "port.h"
#include "theme.h"
#include "ui.h"

namespace {

// The frame: the canvas' own 1280 x 720, so the Guide's scale is 1 and a canvas unit is a pixel before the layout's own size.
const float W = 1280, H = 720;
GuideAssets g_assets;
int g_checks = 0, g_failed = 0;

void check(bool ok, const std::string& what) {
    g_checks++;
    if (!ok) g_failed++;
    printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
}

// One triangle of a frame: its bounds in pixels, and whether it is a flat shape (its three corners on one spot of the atlas: a fill, a
// line, a ring) and not a glyph or a picture.
struct Tri {
    ImVec2 lo, hi;
    bool flat;
    ImTextureID tex;  // the texture it is drawn from: 1 the font atlas' (made here), a game's logo its own
};

// What the Guide draws at `now`, as triangles. The textures Dear ImGui asks for are taken as made, as a host's renderer would.
std::vector<Tri> frame(Guide& g, double now) {
    ImGuiIO& io = ImGui::GetIO();
    io.DisplaySize = ImVec2(W, H);
    io.DeltaTime = 1.0f / 60;
    ImGui::NewFrame();
    g.draw(ImGui::GetForegroundDrawList(), g_assets, W, H, now);
    ImGui::Render();
    ImDrawData* dd = ImGui::GetDrawData();
    std::vector<Tri> out;
    for (const ImDrawList* l : dd->CmdLists)
        for (const ImDrawCmd& c : l->CmdBuffer) {
            if (c.UserCallback) continue;
            for (unsigned i = 0; i + 2 < c.ElemCount; i += 3) {
                const ImDrawVert* v[3];
                for (int k = 0; k < 3; k++) v[k] = &l->VtxBuffer[int(c.VtxOffset + l->IdxBuffer[int(c.IdxOffset + i + k)])];
                if (!((v[0]->col | v[1]->col | v[2]->col) >> IM_COL32_A_SHIFT)) continue;  // nothing of it shows
                Tri t;
                t.lo = ImVec2(std::min({v[0]->pos.x, v[1]->pos.x, v[2]->pos.x}), std::min({v[0]->pos.y, v[1]->pos.y, v[2]->pos.y}));
                t.hi = ImVec2(std::max({v[0]->pos.x, v[1]->pos.x, v[2]->pos.x}), std::max({v[0]->pos.y, v[1]->pos.y, v[2]->pos.y}));
                t.flat = v[0]->uv.x == v[1]->uv.x && v[1]->uv.x == v[2]->uv.x && v[0]->uv.y == v[1]->uv.y && v[1]->uv.y == v[2]->uv.y;
                t.tex = c.TexRef._TexData ? ImTextureID(1) : c.TexRef._TexID;  // (the atlas is made after this frame: GetTexID would assert)
                out.push_back(t);
            }
        }
    if (dd->Textures)
        for (ImTextureData* t : *dd->Textures) {
            if (t->Status == ImTextureStatus_WantCreate) t->SetTexID(ImTextureID(1)), t->SetStatus(ImTextureStatus_OK);
            else if (t->Status == ImTextureStatus_WantUpdates) t->SetStatus(ImTextureStatus_OK);
            else if (t->Status == ImTextureStatus_WantDestroy && t->UnusedFrames > 0) t->SetTexID(ImTextureID_Invalid), t->SetStatus(ImTextureStatus_Destroyed);
        }
    return out;
}

// ---- what the Guide shows

Friend card(uint64_t x, const char* tag, Friend::State st, const char* lobby, const char* status, const char* club, int level) {
    Friend f;
    f.xuid = x, f.tag = tag, f.state = st, f.lobby_id = lobby, f.lobby_kind = *lobby ? "freeroam" : "", f.lobby_status = status, f.club = club, f.level = level;
    f.lobby_players = *lobby ? 3 : 0, f.lobby_capacity = *lobby ? 12 : 0;
    return f;
}

// Sample players, messages and lobbies (not real ones: guide-preview's).
Social sample() {
    Social so;
    so.session = so.loaded = true;
    so.me.xuid = 1, so.me.tag = "DebugFox", so.me.state = Friend::Playing, so.me.lobby_id = "L1", so.me.lobby_kind = "freeroam";
    so.me.level = 27, so.me.has_profile = true, so.me.motto = "S1 or nothing", so.me.location = "Kyiv";
    so.friends.push_back(card(2, "DebugWolf", Friend::Playing, "L1", "Free Roam", "", 12));
    so.friends.push_back(card(3, "NightRunR", Friend::Playing, "L2", "Free Roam", "APEX", 41));
    so.friends.push_back(card(4, "Kestrel 88", Friend::Online, "", "", "", 7));
    so.friends.push_back(card(6, "Vellum", Friend::Offline, "", "", "", 3));
    so.friends[1].motto = "meet at the nice docks after 9", so.friends[1].location = "Nice, France";
    so.requests.push_back(card(9, "PaperLantern", Friend::Online, "", "", "", 22));
    so.outgoing.push_back(card(10, "Ugandan Hobo", Friend::Offline, "", "", "", 31));
    so.players.push_back(so.friends[0]);
    ReceivedInvite iv;
    iv.id = 9, iv.from = so.friends[1], iv.kind = "freeroam", iv.age = 75, iv.expires_in = 525, iv.text = "meet at the docks";
    so.invites.push_back(iv);
    TextMessage tm;
    tm.id = 17, tm.from = 4, tm.tag = "Kestrel 88", tm.body = "you up for the Castello sprint later?", tm.chat = "4", tm.created = double(time(nullptr)) - 3 * 3600, tm.unread = true;
    so.texts.push_back(tm);
    auto room = [&](const char* id, const char* kind, const char* status, int players, std::vector<Friend> who) {
        LobbyRoom r;
        r.id = id, r.kind = kind, r.status = status, r.players = players, r.occupied = players, r.capacity = 12, r.members = who;
        return r;
    };
    so.lobbies.loaded = true;
    so.lobbies.rooms.push_back(room("L1fbece95a", "freeroam", "Free roaming", 3, {so.me, so.friends[0]}));
    so.lobbies.rooms.push_back(room("77aa3c10-0000", "roadtrip", "Voting for a destination", 12, {}));
    so.lobbies.rooms.push_back(room("c3d4e5f6-1111", "freeroam", "Free roaming", 5, {so.friends[1]}));
    so.lobbies.time = 1000, so.lobbies.tick = tick_ms();
    return so;
}

// The games the launcher gives the dash's Guide (dash/guide.rs games_in): its six titles in its order, the two it runs with a package here.
std::vector<GameEntry> sample_games() {
    auto game = [](const char* id, const char* name, bool installed) {
        GameEntry e;
        e.id = id, e.name = name, e.installed = installed;
        return e;
    };
    return {game("fh2", "Forza Horizon 2", true),       game("fh3", "Forza Horizon 3", true),       game("fh", "Forza Horizon", false),
            game("fm4", "Forza Motorsport 4", false),   game("fm5", "Forza Motorsport 5", false),   game("fm6", "Forza Motorsport 6", false)};
}

// A Guide in a layout (0 the Xbox 360's, 1 the Xbox One's, 2 the Encore look), in the game or over Encore's dash (where Forza Horizon 3's
// lobbies are the dash's to give, and so are the games), with the sample's players.
void make(Guide& g, int layout, bool over_dash) {
    g.set_guide_style(layout);
    g.gamertag = "DebugFox";
    g.over_dash = over_dash, g.fh3_given = over_dash;
    if (over_dash) g.set_games(sample_games());
    if (over_dash)
        lobbies_parse("{\"time\":1000,\"lobbies\":[{\"id\":\"9a1f0c22\",\"kind\":\"freeroam\",\"map\":\"mainland\",\"players\":4,\"held\":0,\"occupied\":4,"
                      "\"capacity\":12,\"members\":[{\"xuid\":\"2\",\"gamertag\":\"NightRunR\"}]}]}",
                      &g.fh3_lobbies);
    g.set_social(sample());
    AchUnlocks au;
    ach_parse("[unlocked]\nwelcome_festival=2026-10-20 18:02:11 UTC\nwelcome_sisteron=2026-10-20 18:40:03 UTC\n", &au);
    au.known = true;
    g.set_achievements(au);
}

const PadEvent U = PadEvent::Up, D = PadEvent::Down, A = PadEvent::A, B = PadEvent::B, LB = PadEvent::Lb, RB = PadEvent::Rb;

// Pad events at half-second steps from t (every motion is over before the next).
void press(Guide& g, double& t, const std::vector<PadEvent>& evs) {
    for (PadEvent e : evs) g.handle(e, t += 0.5);
}

// ---- the legend

// The legend's rows in the Encore look: from the panels' foot (canvas y 607) to 45 units under it (a key is 22 high, centred on 629.5).
struct Zone {
    float top, bottom, wide;
};
Zone legend_zone() {
    ui::View v{ImVec2(0, 0), 1.0f, 1.0f};
    return {v.pt(0, 607).y, v.pt(0, 652).y, v.sz(80)};  // 80 units: wider than a key (34) and its word, as wide as a panel's part
}

// What is in the legend's rows: anything as wide as a panel (a strip, a line: what the legend would be on; no key or word is), the keys'
// own flat shapes (their discs), and glyphs (the keys' letters and their words, and the keys' rings, which Dear ImGui draws from its
// atlas' baked lines).
struct Legend {
    int wide = 0, keys = 0, words = 0;
};
Legend legend_of(const std::vector<Tri>& tris) {
    Legend l;
    const Zone z = legend_zone();
    for (const Tri& t : tris) {
        const bool backdrop = t.hi.x - t.lo.x >= W - 2 && t.hi.y - t.lo.y >= H - 2;  // the dim over the whole frame is the scene's own
        const bool in = t.hi.y > z.top + 1.5f && t.lo.y < z.bottom - 1.5f;
        if (!in || backdrop) continue;
        if (t.hi.x - t.lo.x >= z.wide) l.wide++;
        else if (!t.flat) l.words++;
        else l.keys++;
    }
    return l;
}

struct Scene {
    const char* name;
    std::function<void(Guide&, double&)> go;  // from a Guide in the Encore look, closed, to the screen
    bool dash_only = false;                   // needs what the dash gives: Forza Horizon 3's tab of Lobbies, the page of games
};

// Every screen of the Encore look that has a legend, by the way the Guide gets there.
std::vector<Scene> encore_scenes() {
    const int Friends = TabFriends, Party = TabParty, Messages = TabMessages, Players = TabPlayers;
    return {
        {"Home", [](Guide& g, double& t) { g.toggle(t); }},
        {"Home, Games", [](Guide& g, double& t) { g.toggle(t), press(g, t, {LB}); }},
        {"Home, Settings", [](Guide& g, double& t) { g.toggle(t), press(g, t, {RB}); }},
        {"Community, Friends", [=](Guide& g, double& t) { g.open_community(Friends, t); }},
        {"Community, Party", [=](Guide& g, double& t) { g.open_community(Party, t); }},
        {"Community, Messages", [=](Guide& g, double& t) { g.open_community(Messages, t); }},
        {"Community, Players", [=](Guide& g, double& t) { g.open_community(Players, t); }},
        {"a player's card", [=](Guide& g, double& t) { g.open_community(Friends, t), press(g, t, {D, D, D, A}); }},
        {"a player's card, Personal Profile", [=](Guide& g, double& t) { g.open_community(Friends, t), press(g, t, {D, D, D, A, RB}); }},
        {"a message", [=](Guide& g, double& t) { g.open_community(Messages, t), press(g, t, {D, A}); }},
        {"Create New", [=](Guide& g, double& t) { g.open_community(Messages, t), press(g, t, {A}); }},
        {"Recipients", [=](Guide& g, double& t) { g.open_community(Messages, t), press(g, t, {A, A}); }},
        {"Compose", [=](Guide& g, double& t) { g.open_community(Messages, t), press(g, t, {A, A, D, D, D, A}); }},
        {"the keyboard", [=](Guide& g, double& t) { g.open_community(Messages, t), press(g, t, {A, A, D, D, D, A, D, D, A}); }},
        {"Achievements", [](Guide& g, double& t) { g.toggle(t), press(g, t, {LB, D, A}); }},
        {"Achievements, Forza Horizon 2's", [](Guide& g, double& t) { g.toggle(t), press(g, t, {LB, D, A, A}); }, true},  // over the dash: the game's list
        {"Compare Games", [=](Guide& g, double& t) { g.open_community(Friends, t), press(g, t, {D, D, D, A, D, D, D, A}); }},
        {"an achievement", [=](Guide& g, double& t) { g.open_community(Friends, t), press(g, t, {D, D, D, A, D, D, D, A, A}); }},
        {"Profile", [](Guide& g, double& t) { g.toggle(t), press(g, t, {RB, A}); }},
        {"Edit Profile", [](Guide& g, double& t) { g.toggle(t), press(g, t, {RB, A, A}); }},
        {"Theme", [](Guide& g, double& t) { g.toggle(t), press(g, t, {RB, D, A}); }},
        {"Voice", [](Guide& g, double& t) { g.toggle(t), press(g, t, {RB, D, D, A}); }},
        {"Notifications", [](Guide& g, double& t) { g.toggle(t), press(g, t, {RB, D, D, D, A}); }},
        {"System", [](Guide& g, double& t) { g.toggle(t), press(g, t, {RB, D, D, D, D, A}); }},
        {"Lobbies", [](Guide& g, double& t) { g.open_lobbies(t, 0); }},
        {"a lobby", [](Guide& g, double& t) { g.open_lobbies(t, 0), press(g, t, {A}); }},
        {"Lobbies, Forza Horizon 3", [](Guide& g, double& t) { g.open_lobbies(t, 1); }, true},
        {"a lobby, Players", [](Guide& g, double& t) { g.open_lobbies(t, 0), press(g, t, {A, RB}); }},
    };
}

void legend_checks() {
    for (bool over_dash : {false, true})
        for (const Scene& s : encore_scenes()) {
            if (s.dash_only && !over_dash) continue;
            Guide g;
            make(g, 2, over_dash);
            double t = 100;
            s.go(g, t);
            Legend l = legend_of(frame(g, t + 3));
            const std::string where = std::string(s.name) + (over_dash ? " over the dash" : " in the game");
            check(l.keys >= 4 && l.words >= 8, where + ": the legend is drawn (" + std::to_string(l.keys) + " triangles of keys, " + std::to_string(l.words) + " of words)");
            check(l.wide == 0, where + ": nothing under the legend (" + std::to_string(l.wide) + " triangles as wide as a panel)");
        }
}

// ---- where B goes

const char* const LAYOUT[3] = {"Xbox 360", "Xbox One", "Encore"};

// What Encore's dash opens the Guide on (dash/guide.rs, by dash_host.cpp's calls), and the presses to a screen opened from it (none: the
// page has nothing to open).
struct DashPage {
    const char* name;
    std::function<void(Guide&, double)> open;
    std::vector<PadEvent> deeper;
};
std::vector<DashPage> dash_pages() {
    return {
        {"Friends", [](Guide& g, double t) { g.open_community(TabFriends, t); }, {D, D, D, A}},  // a player's card
        {"Party", [](Guide& g, double t) { g.open_community(TabParty, t); }, {}},
        {"Messages", [](Guide& g, double t) { g.open_community(TabMessages, t); }, {D, A}},  // a message
        {"Players", [](Guide& g, double t) { g.open_community(TabPlayers, t); }, {A}},       // a player's card
        {"Lobbies", [](Guide& g, double t) { g.open_lobbies(t, 0); }, {A}},                    // a lobby
        {"Lobbies, Forza Horizon 3", [](Guide& g, double t) { g.open_lobbies(t, 1); }, {A}},
        {"a player's card", [](Guide& g, double t) { g.open_profile_for_game(3, t); }, {}},
    };
}

// Over the dash a page it opened is the Guide's only one: B closes the Guide and the dash has the pad again (it came up on the Guide's
// menu, laid out wrong); a screen opened from the page goes back to it first.
void dash_back_checks() {
    for (int layout : {0, 1, 2})
        for (const DashPage& p : dash_pages()) {
            Guide g;
            make(g, layout, true);
            double t = 100;
            const std::string where = std::string(p.name) + " in the " + LAYOUT[layout] + " layout";
            p.open(g, t);
            check(g.open, where + ": the dash opened the Guide");
            g.handle(B, t += 1);
            check(!g.open, where + ": B closes the Guide, back to the dash");
            if (p.deeper.empty()) continue;
            p.open(g, t += 1);
            press(g, t, p.deeper);
            g.handle(B, t += 1);
            check(g.open, where + ": B on a screen opened from it goes back to it");
            g.handle(B, t += 1);
            check(!g.open, where + ": and B there closes the Guide");
        }
}

// In the game the Guide is opened by its button, on its menu: B on a page goes back to the menu, and B on the menu closes the Guide.
void game_back_checks() {
    struct Way {
        const char* name;
        std::vector<PadEvent> from_menu[3];  // the presses from the menu to the page, by layout (the Xbox One's guide opens on Community)
    };
    const Way ways[] = {
        {"Friends", {{A}, {}, {A}}},
        {"Messages", {{RB, A}, {}, {D, D, A}}},
        {"Lobbies", {{D, D, D, A}, {}, {D, D, D, D, A}}},
    };
    for (int layout : {0, 2})
        for (const Way& w : ways) {
            Guide g;
            make(g, layout, false);
            double t = 100;
            const std::string where = std::string(w.name) + " in the " + LAYOUT[layout] + " layout, in the game";
            g.toggle(t);
            press(g, t, w.from_menu[layout]);
            g.handle(B, t += 1);
            check(g.open, where + ": B goes back to the Guide's menu");
            g.handle(B, t += 1);
            check(!g.open, where + ": and B there closes the Guide");
        }
}

// ---- the menu

// The Guide's menu (Start held) over the dash after a page the dash opened, from each blade it may have been left on: its blades lie
// inside the frame (the Lobbies page once set their widths in the 360's units, and the menu came up thousands of units wide).
void menu_checks() {
    struct Blade {
        const char* name;
        std::vector<PadEvent> go;
    };
    const Blade blades[] = {{"Games", {LB}}, {"the player's", {}}, {"Settings", {RB, RB}}};
    for (int layout : {0, 2})
        for (const Blade& b : blades)
            for (const DashPage& p : dash_pages()) {
                Guide g;
                make(g, layout, true);
                double t = 100;
                g.toggle(t), press(g, t, b.go), g.toggle(t += 1);  // the menu, left on that blade, closed
                p.open(g, t += 1), g.handle(B, t += 1);            // a page the dash opened, and B
                if (!g.open) g.toggle(t += 1);                     // Start held
                const std::vector<Tri> tris = frame(g, t + 3);
                bool inside = tris.size() > 100;
                for (const Tri& q : tris) inside = inside && q.lo.x >= -2 && q.hi.x <= W + 2 && q.lo.y >= -2 && q.hi.y <= H + 2;
                check(inside, std::string("the menu left on ") + b.name + " blade, after " + p.name + " in the " + LAYOUT[layout] +
                                  " layout: its blades lie inside the frame");
            }
}

// ---- Achievements

// Some unlocks, as the Achievements mod's file or the server's list has them.
AchUnlocks ach_list() {
    AchUnlocks u;
    ach_parse("[unlocked]\nwelcome_festival=2026-09-01 10:00:00 UTC\nwelcome_sisteron=2026-09-01 11:00:00 UTC\n", &u);
    u.known = true;
    return u;
}

// The Games blade's Achievements row, pressed (LB, Down, A). In the game the page of the open game's achievements opens and the Guide
// stays open, or the row is greyed, the focus stays on the game's own row and A resumes the game (the Guide closes). Over the dash the page
// of games opens, and A on Forza Horizon 2 (its first row) opens its list, or does nothing without one.
void ach_checks() {
    struct Setup {
        const char* name;
        bool over_dash, file;  // the Achievements mod's unlock file is on this PC
        int server;            // the server's list: 0 none (not asked, not answered, signed out), 1 this player's, 2 another player's only
        bool opens;            // the list of achievements opens (in the game: from the row; over the dash: from Forza Horizon 2's row)
    };
    const Setup setups[] = {
        {"in the game, from the mod's file", false, true, 0, true},
        {"in the game, no file, the server's list of this player (the game's Guide does not take it)", false, false, 1, false},
        {"in the game, no file, nothing else", false, false, 0, false},
        {"over the dash, from the mod's file", true, true, 0, true},
        {"over the dash, no file, the server's list of this player", true, false, 1, true},
        {"over the dash, no file, the server not answering", true, false, 0, false},
        {"over the dash, no file, only another player's list", true, false, 2, false},
    };
    for (int layout : {0, 2})
        for (const Setup& s : setups) {
            Guide g;
            make(g, layout, s.over_dash);
            if (!s.file) g.set_achievements(AchUnlocks());
            Social so = sample();
            if (s.server) so.ach_of[s.server == 1 ? so.me.xuid : so.friends[0].xuid] = ach_list();
            g.set_social(so);
            double t = 100;
            g.toggle(t), press(g, t, {LB, D, A});
            const std::string where = std::string("Achievements ") + s.name + ", " + LAYOUT[layout] + " layout";
            if (s.over_dash) {
                check(g.open && g.screen() == Page::Games, where + ": the page of games opens");
                g.handle(A, t += 1);  // Forza Horizon 2
                check(g.open && g.screen() == (s.opens ? Page::Achievements : Page::Games),
                      where + (s.opens ? ": A on Forza Horizon 2 opens its list" : ": Forza Horizon 2 has no list: A does nothing"));
            } else {
                check(g.open == s.opens, where + (s.opens ? ": the page opens" : ": the row is greyed"));
            }
            if (s.opens) {
                const std::vector<Tri> tris = frame(g, t + 3);
                check(tris.size() > 200, where + ": the page is drawn (" + std::to_string(tris.size()) + " triangles)");
            }
        }
    // the player signs out under the list: it goes back to the page of games, then the menu, where B closes the Guide
    Guide g;
    make(g, 2, true);
    g.set_achievements(AchUnlocks());
    Social so = sample();
    so.ach_of[so.me.xuid] = ach_list();
    g.set_social(so);
    double t = 100;
    g.toggle(t), press(g, t, {LB, D, A, A});
    check(g.open && g.screen() == Page::Achievements, "Achievements over the dash from the server's list: the list opens");
    g.set_social(Social());
    check(g.open && g.screen() == Page::Games, "Achievements over the dash: signed out under the list, it goes back to the games");
    g.handle(B, t += 1);
    g.handle(B, t += 1);
    check(!g.open, "Achievements over the dash: and B on the games, then the menu, closes the Guide");
}

// The page of games (over the dash: LB, Down, A): a row for each of the launcher's six titles, drawn in every layout with the logo a host
// gave in its icon's place, A on a game with no achievements here (every title but Forza Horizon 2) does nothing, the focus stays inside
// the list at its ends, B goes back to the menu, and the row is greyed when the dash has given no games.
void games_checks() {
    for (int layout : {0, 1, 2}) {
        const std::string in = std::string(" in the ") + LAYOUT[layout] + " layout";
        Guide g;
        make(g, layout, true);
        double t = 100;
        g.toggle(t), press(g, t, {LB, D, A});
        check(g.open && g.screen() == Page::Games, "the page of games over the dash opens" + in);
        const size_t plain = frame(g, t + 3).size();
        check(plain > 300, "the page of games is drawn (" + std::to_string(plain) + " triangles)" + in);
        // a logo given for Forza Horizon 2 is drawn as its own picture: one square, its icon's size, from its own texture
        g_assets.logos["fh2"] = ImTextureID(5);
        std::vector<Tri> logo;
        for (const Tri& q : frame(g, t + 3))
            if (q.tex == ImTextureID(5)) logo.push_back(q);
        g_assets.logos.clear();
        float w = 0, h = 0;
        for (const Tri& q : logo) w = std::max(w, q.hi.x - q.lo.x), h = std::max(h, q.hi.y - q.lo.y);
        check(logo.size() == 2 && w > 30 && std::abs(w - h) < 1, "the logo of a game is one square in its row" + in);
        // down through the six, the focus stays inside at the ends, A does nothing on a game with no achievements
        for (int i = 1; i < 6; i++) {
            g.handle(D, t += 1);
            check(g.handle(A, t += 1).empty() && g.open && g.screen() == Page::Games, "A on game " + std::to_string(i + 1) + " of 6 does nothing: it has no achievements" + in);
        }
        press(g, t, {D, D});
        check(g.open && g.screen() == Page::Games && frame(g, t + 3).size() > 300, "Down past the last game stays on it" + in);
        g.handle(B, t += 1);
        check(g.open && g.screen() == Page::Home, "B on the page of games goes back to the menu" + in);
    }
    for (int layout : {0, 2}) {
        Guide g;
        make(g, layout, true);
        g.set_games({});
        double t = 100;
        g.toggle(t), press(g, t, {LB, D, A});
        check(!(g.open && g.screen() == Page::Games), std::string("the Achievements row is greyed when the dash has given no games, in the ") + LAYOUT[layout] + " layout");
    }
}

}  // namespace

int main() {
    ImGui::CreateContext();
    ImGuiIO& io = ImGui::GetIO();
    io.IniFilename = nullptr, io.LogFilename = nullptr;
    io.BackendFlags |= ImGuiBackendFlags_RendererHasTextures | ImGuiBackendFlags_RendererHasVtxOffset;
    load_fonts_given(g_assets, GuideFonts{});
    legend_checks();
    dash_back_checks();
    game_back_checks();
    menu_checks();
    ach_checks();
    games_checks();
    printf("%s: %d of %d checks held\n", g_failed ? "FAILED" : "all ok", g_checks - g_failed, g_checks);
    return g_failed ? 1 : 0;
}

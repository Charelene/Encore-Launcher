// Lobbies: the online lobbies of Forza Horizon 2 (Online Free Roam and Online Road Trip) as the FH2MP server lists them for launchers
// (/v1/community/lobbies), behind the player's blade's Lobbies row and Encore's dash's Lobbies tiles; over the dash also Forza Horizon 3's
// (Online Free Roam and Online Adventure), which the dash reads from the FH3MP server and gives (fh3_given). The list is a page with a
// tab per game (one tab across its width in the game, the Guide's rule for a page with one tab, as Messages has it); a lobby has two tabs, Lobby (Join Lobby or Let the
// Spot Go, and what it is) and Players (their cards, A opening a profile). Y asks for a new lobby: a seat held for five minutes in the
// next Online Free Roam or Road Trip this player's game searches for.
//
// A seat held in a lobby is taken the way Join Session In Progress takes one: in the game, the game is handed the lobby's session and
// joins it; over Encore's dash, the dash starts Forza Horizon 2 (Play), whose search then lands in the held seat. A seat for a new
// lobby has no session to hand over: the game's own search makes the lobby, so in the game the player is told to go online.
#include <algorithm>
#include <cstdio>

#include "guide.h"
#include "one.h"
#include "port.h"
#include "ui.h"

using namespace ui;

namespace {

const int LOBBY_ROWS = 6;  // 69-unit rows under the tab, as the Community lists
enum LobbyCmd { LJoin, LRelease, LPlay };

const char* const GAME_NAMES[2] = {"Forza Horizon 2", "Forza Horizon 3"};

std::string mode_words(const std::string& kind, int game) {
    if (kind == "roadtrip") return game == 1 ? "Online Adventure" : "Online Road Trip";
    return "Online Free Roam";
}

// Forza Horizon 3's maps as the FH3MP server names them, and FH2's Storm Island (lobbykind.h)
std::string map_words(const std::string& map) {
    if (map == LOBBY_MAP_STORM_ISLAND) return "Storm Island";
    if (map == "mainland") return "Australia";
    if (map == "blizzard") return "Blizzard Mountain";
    if (map == "hotwheels") return "Hot Wheels";
    return map;
}

std::string clock_words(int secs) {
    char b[16];
    snprintf(b, sizeof b, "%d:%02d", secs / 60, secs % 60);
    return b;
}

std::string count_words(const LobbyRoom& r) {
    if (r.capacity <= 0) return std::to_string(r.players);
    return std::to_string(r.occupied) + " of " + std::to_string(r.capacity);
}

}  // namespace

const LobbyRoom* Guide::lobby_now() const {
    for (const LobbyRoom& r : lobby_set().rooms)
        if (r.id == lobby_id_) return &r;
    return nullptr;
}

// The held seat's time left by the server's clock (its answer's time, plus what has passed here since), -1 when there is none.
int Guide::hold_left() const {
    if (!lobby_set().has_hold || lobby_set().hold.expires_at <= 0) return -1;
    int64_t since = lobby_set().tick ? int64_t((tick_ms() - lobby_set().tick) / 1000) : 0;
    return int(std::max<int64_t>(0, lobby_set().hold.expires_at - (lobby_set().time + since)));
}

// A lobby's three lines: its mode; what it is doing (a Road Trip's event first; this player's own new lobby says so); how full it is,
// or the held seat's time left in the lobby it is held in.
std::vector<std::string> Guide::lobby_lines(const LobbyRoom& r) const {
    std::string doing = r.pending ? "Your new lobby" : r.status.empty() ? map_words(r.map) : r.status;
    if (!r.pending && r.event > 0 && r.events > 0) {
        std::string ev = "Event " + std::to_string(r.event) + " of " + std::to_string(r.events);
        doing = doing.empty() ? ev : ev + "  -  " + doing;
    }
    int left = lobby_set().has_hold && lobby_set().hold.id == r.id ? hold_left() : -1;
    std::string how = left >= 0 ? clock_words(left) : r.full() ? "Full" : count_words(r);
    return {mode_words(r.kind, lobby_game_), doing, how};
}

// The open lobby's options: Join Lobby, or with a seat held in it Play (over the dash) and Let the Spot Go. Greyed while a seat is on
// its way, in a full lobby, and in this player's own game.
std::vector<Opt> Guide::lobby_options() const {
    const LobbyRoom* r = lobby_now();
    if (!r) return {};
    const bool held = lobby_set().has_hold && lobby_set().hold.id == r->id && hold_left() != 0;
    std::vector<Opt> o;
    if (held) {
        if (over_dash) o.push_back({std::string("Play ") + GAME_NAMES[lobby_game_], LPlay, true, I_PLAY_CIRCLE});
        o.push_back({"Let the Spot Go", LRelease, !holding_, I_SCHEDULE});
        return o;
    }
    const bool mine = !social_.me.lobby_id.empty() && social_.me.lobby_id == r->id;
    o.push_back({mine ? "In Your Game" : "Join Lobby", LJoin, !mine && !r->full() && !r->pending && !holding_ && social_.session, I_FLAG});
    return o;
}

bool Guide::hold_live() const { return lobby_set().has_hold && hold_left() > 0; }

// The Encore look puts the held seat in a band over the list, a row's height, so the list has one row fewer under it.
int Guide::lobby_rows() const { return ENCORE && guide_style_ != 1 && hold_live() ? LOBBY_ROWS - 1 : LOBBY_ROWS; }

void Guide::hold_lobby(const std::string& id, const std::string& kind, std::vector<GuideRequest>& out) {
    GuideRequest r;
    r.action = GuideAction::HoldLobby, r.text = id, r.kind = kind, r.id = lobby_game_;
    holding_ = true;
    out.push_back(r);
}

// Forza Horizon 3's seat held or let go, as the dash's answer to GH_LOBBY: what came back as the worker's answer for Forza Horizon 2's.
void Guide::fh3_hold_done(bool ok, const std::string& message, bool cancel, bool new_lobby, double now) {
    NetResult r;
    r.op = cancel ? NetOp::CancelHold : NetOp::Hold, r.ok = ok, r.message = message, r.new_lobby = new_lobby, r.id = 1;
    on_hold(r, now);
}

// A seat held or let go came back (id: the game, 1 Forza Horizon 3).
void Guide::on_hold(const NetResult& r, double now) {
    const int game = r.id == 1 ? 1 : 0;
    holding_ = false;
    if (r.op == NetOp::CancelHold) {
        if (!r.ok) show_box(BoxInfo, "Lobbies", r.message.empty() ? "Couldn't let the spot go. Please try again." : r.message, {"OK"}, now);
        return;
    }
    if (!r.ok) {
        show_box(BoxInfo, "Lobbies", r.message.empty() ? "Couldn't hold a spot. Please try again." : r.message, {"OK"}, now);
        return;
    }
    if (over_dash) {
        // the dash starts the game, whose search lands in the held seat
        toast(ToastKind::Info, "A spot is held for 5 minutes", game == 1 ? "Starting Forza Horizon 3" : "Starting Forza Horizon 2", I_FLAG, 0, now);
        GuideRequest j;
        j.action = GuideAction::JoinGame, j.text = r.session, j.kind = r.tmpl, j.scid = r.scid, j.id = game;
        wanted_.push_back(j);
        if (open) toggle(now);
    } else if (game_joins && !r.new_lobby && !r.session.empty()) {
        GuideRequest j;
        j.action = GuideAction::JoinGame, j.text = r.session, j.kind = r.tmpl, j.scid = r.scid;
        wanted_.push_back(j);
        if (open) toggle(now);
    } else {
        show_box(BoxInfo, "Lobbies", "A spot is held for you for 5 minutes. Go online in " + mode_words(r.kind, game) + " to take it.", {"OK"}, now);
    }
}

void Guide::handle_lobbies(PadEvent e, std::vector<GuideRequest>& out, double now) {
    const int n = int(lobby_set().rooms.size());
    switch (e) {
    case PadEvent::Up:
    case PadEvent::Down:
        if (n) lobbies_.move(e == PadEvent::Up ? -1 : 1, n, lobby_rows(), now);
        break;
    case PadEvent::Left:
    case PadEvent::Lb:
    case PadEvent::Right:
    case PadEvent::Rb: {
        const int d = (e == PadEvent::Left || e == PadEvent::Lb) ? -1 : 1;
        // a tab per game: the 360 layout's tabs, the Xbox One layout's segments (LB and RB; left and right go from tab to tab there)
        const bool game_key = fh3_given && (guide_style_ != 1 || e == PadEvent::Lb || e == PadEvent::Rb);
        if (game_key) {
            int g = std::clamp(lobby_game_ + d, 0, 1);
            if (g != lobby_game_) {
                lobby_dir_ = d, lobby_game_ = g, lobby_game_at_ = now;
                lobbies_ = ListFocus();
                sound(Sfx::TabSwitch);
            }
        } else if (guide_style_ == 1) {
            one_tab_to(one_tab() + d, now);
        }
        break;
    }
    case PadEvent::A:
        if (lobbies_.row >= 0 && lobbies_.row < n) {
            lobby_id_ = lobby_set().rooms[lobbies_.row].id;
            lobby_tab_ = 0, lobby_at_ = -10, lobby_row_[0] = -1, lobby_players_ = ListFocus();
            push(Page::Lobby, now);
        }
        break;
    case PadEvent::X:
        // the seat held in this game's lobbies let go, from the list (its band in the Encore look)
        if (hold_live() && !holding_) {
            GuideRequest r;
            r.action = GuideAction::CancelHold, r.id = lobby_game_;
            holding_ = true;
            out.push_back(r);
        }
        break;
    case PadEvent::Y:
        if (social_.session && !holding_)
            show_box(BoxNewLobby, "New Lobby", "A spot is held for you for 5 minutes in a new lobby, made when you go online. Which one?",
                     {"Online Free Roam", mode_words("roadtrip", lobby_game_), "Cancel"}, now);
        break;
    case PadEvent::B:
        if (guide_style_ == 1) toggle(now);
        else pop(now);
        break;
    default: break;
    }
}

void Guide::handle_lobby(PadEvent e, std::vector<GuideRequest>& out, double now) {
    const LobbyRoom* room = lobby_now();
    if (!room) return pop(now);
    std::vector<Opt> opts = lobby_options();
    const int players = int(room->members.size());
    switch (e) {
    case PadEvent::Left:
    case PadEvent::Lb:
    case PadEvent::Right:
    case PadEvent::Rb: {
        int d = (e == PadEvent::Left || e == PadEvent::Lb) ? -1 : 1, t = std::clamp(lobby_tab_ + d, 0, 1);
        if (t == lobby_tab_) break;
        lobby_dir_ = d, lobby_tab_ = t, lobby_at_ = now;
        lobby_bar_.set(float(std::max(0, lobby_row_[0])));
        break;
    }
    case PadEvent::Up:
    case PadEvent::Down: {
        int dy = e == PadEvent::Up ? -1 : 1;
        if (lobby_tab_ == 0) {
            int& row = lobby_row_[0];
            row = step_focus(opts, row, dy);
            if (row >= 0) lobby_bar_.go(float(row), now, 0.14f);
        } else if (players) {
            lobby_players_.move(dy, players, LOBBY_ROWS, now);
        }
        break;
    }
    case PadEvent::B: pop(now); break;
    case PadEvent::A: {
        if (lobby_tab_ == 1) {
            if (lobby_players_.row < 0 || lobby_players_.row >= players) break;
            prof_ = room->members[lobby_players_.row];
            if (const Friend* f = find(prof_.xuid)) {
                prof_ = *f;
            } else if (prof_.xuid) {
                // not someone the friend list has (the FH3MP server names its players only): the server is asked for their card
                GuideRequest r;
                r.action = GuideAction::Lookup, r.xuid = prof_.xuid;
                out.push_back(r);
            }
            prof_tab_ = 0, prof_at_ = -10, prof_row_[0] = prof_row_[1] = -1;
            push(Page::Profile, now);
            break;
        }
        const int row = lobby_row_[0];
        if (row < 0 || row >= int(opts.size()) || !opts[row].enabled) break;
        if (opts[row].cmd == LRelease) {
            GuideRequest r;
            r.action = GuideAction::CancelHold, r.id = lobby_game_;
            holding_ = true;
            out.push_back(r);
        } else if (opts[row].cmd == LPlay) {
            GuideRequest j;
            j.action = GuideAction::JoinGame, j.id = lobby_game_;
            wanted_.push_back(j);
            toggle(now);
        } else if (!over_dash && ask_exit_session(now)) {
            held_ = 3, held_lobby_ = room->id;  // the 360's question first: the join takes the player out of their game
        } else {
            hold_lobby(room->id, "", out);
        }
        break;
    }
    default: break;
    }
}

// ---- the Xbox 360 layout

// The page: its one tab (the flag, "Lobbies (2 Open)") across the page's width, then the lobbies 69 high: the flag on its square, the
// mode over what the lobby is doing, the state's glyph (room in it, full, the seat held there) and how full it is. While the server
// has not answered, a spinner in the middle of the list.
void Guide::draw_lobbies(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    if (guide_style_ == 1) return draw_lobbies_one(dl, a, origin, s, op, now);
    View v{origin, s, zoom};
    const float L = PAGE_L, W = PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header(dl, a, origin, s, zoom, op, "Lobbies", title_op);
    const float x = L + slide;
    const int n = int(lobby_set().rooms.size());
    const bool waiting = social_.session && !lobby_set().loaded && lobby_set().error.empty();

    if (fh3_given) {
        // a tab per game, as a profile's: the open one with how many are open
        for (int t = 0; t < 2; t++) {
            const bool on = t == lobby_game_;
            const float tx = x + t * 431;
            char name[48];
            if (on && lobby_set().loaded) snprintf(name, sizeof name, "%s (%d)", GAME_NAMES[t], n);
            else snprintf(name, sizeof name, "%s", GAME_NAMES[t]);
            if (on) panel_fill(dl, v.pt(tx, 96), v.pt(tx + 431, 138), pop);
            else dl->AddRectFilled(v.pt(tx, 96), v.pt(tx + 431, 138), alpha(TAB, pop));
            if (!on) tab_shadow(dl, v, t ? tx : tx + 431, 96, 138, t ? 1 : -1, pop);
            float lw = a.text->CalcTextSizeA(24, FLT_MAX, 0, name).x;
            ImVec2 lp = v.pt(on ? tx + 27 : tx + (431 - lw) / 2, 117);
            text_mid(dl, a.text, a.text_m, v.sz(24), lp.x, lp.y, alpha(on ? TEXT : TAB_TEXT, pop), name);
        }
    } else {
        panel_fill(dl, v.pt(x, 96), v.pt(x + W, 138), pop);
        char label[48];
        if (lobby_set().loaded) snprintf(label, sizeof label, "Lobbies (%d Open)", n);
        else snprintf(label, sizeof label, "Lobbies");
        ImVec2 ic = v.pt(x + 27 + 14, 117), lp = v.pt(x + 27 + 28 + 14, 117);
        icon_mid(dl, a, v.sz(28), ic.x, ic.y, alpha(TEXT, pop), I_FLAG);
        text_mid(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, alpha(TEXT, pop), label);
    }

    ImVec2 p0 = v.pt(x, 138), p1 = v.pt(x + W, PAGE_B);
    panel_fill(dl, p0, p1, pop);
    dl->PushClipRect(p0, p1, true);
    auto empty = [&](const std::string& why) {
        float ww = std::min(a.text->CalcTextSizeA(22, FLT_MAX, 0, why.c_str()).x, W - 54);
        ImVec2 c = v.pt(x + (W - ww) / 2, (138 + PAGE_B) / 2);
        text_fit(dl, a.text, a.text_m, v.sz(22), c.x, c.y, v.sz(W - 54), alpha(MUTED, pop), why);
    };
    if (!social_.session) {
        empty(signed_out_text(social_));
    } else if (waiting) {
        ImVec2 c = v.pt(x + W / 2, (138 + PAGE_B) / 2);
        spinner(dl, c.x, c.y, v.sz(22), v.sz(4), alpha(TEXT, pop), now);
    } else if (!lobby_set().loaded) {
        empty(lobby_set().error);
    } else if (!n) {
        empty("No lobbies are open. Press Y to start one.");
    } else {
        float by = 138 + lobbies_.bar.value(now) * 69;
        dl->AddRectFilled(v.pt(x, by), v.pt(x + W, by + 69), alpha(ACCENT, pop));
        for (int i = lobbies_.top; i < std::min(n, lobbies_.top + LOBBY_ROWS); i++) {
            const LobbyRoom& r = lobby_set().rooms[i];
            const float y = 138 + (i - lobbies_.top) * 69, cy = y + 34.5f;
            const bool foc = i == lobbies_.row, held = lobby_set().has_hold && lobby_set().hold.id == r.id, room = !r.full();
            if (!foc) dl->AddLine(v.pt(x, y + 68.5f), v.pt(x + W, y + 68.5f), alpha(LINE, pop), v.sz(1));
            dl->AddRectFilled(v.pt(x + 9, y + 4.5f), v.pt(x + 69, y + 64.5f), alpha(foc ? DARK : RAISED, pop));
            ImVec2 gp = v.pt(x + 39, cy);
            icon_mid(dl, a, v.sz(36), gp.x, gp.y, alpha(foc ? INK : TEXT, pop), I_FLAG);
            std::vector<std::string> l = lobby_lines(r);
            ImU32 fg = foc ? INK : room || held ? TEXT : MUTED2, sub = foc ? INK : MUTED2;
            ImVec2 n0 = v.pt(x + 78, l[1].empty() ? cy : cy - 13), n1 = v.pt(x + 78, cy + 14.15f);
            if (fg == TEXT) row_text(dl, a.text, a.text_m, v.sz(22), n0.x, n0.y, v.sz(305), alpha(fg, pop), l[0], v.sz(uu(1)), pop);
            else text_fit(dl, a.text, a.text_m, v.sz(22), n0.x, n0.y, v.sz(305), alpha(fg, pop), l[0]);
            if (!l[1].empty()) text_fit(dl, a.text, a.text_m, v.sz(20), n1.x, n1.y, v.sz(W - 78 - 230), alpha(sub, pop), l[1]);
            ImVec2 sp = v.pt(x + W - 200, cy);
            icon_mid(dl, a, v.sz(28), sp.x, sp.y, alpha(foc ? INK : held || room ? BRIGHT : MUTED2, pop), held ? I_SCHEDULE : I_GROUPS);
            ImVec2 hp = v.pt(x + W - 27, cy);
            text_mid(dl, a.text, a.text_m, v.sz(22), hp.x, hp.y, alpha(foc ? INK : held ? BRIGHT : fg, pop), l[2].c_str(), true);
        }
        scroll_marks(dl, a, v, x + W - 30, PAGE_B - 27.5f, lobbies_.top > 0, lobbies_.top + LOBBY_ROWS < n, pop);
    }
    dl->PopClipRect();
    // A Select (with lobbies), B Back, Y New Lobby (signed in), LB RB Switch (a tab per game)
    Hint hints[5];
    int nh = 0;
    if (n && lobby_set().loaded) hints[nh++] = {"A", "Select", RING_A};
    hints[nh++] = {"B", "Back", RING_B};
    if (social_.session) hints[nh++] = {"Y", "New Lobby", RING_Y};
    if (fh3_given) hints[nh++] = {"LB", nullptr, MUTED3}, hints[nh++] = {"RB", "Switch", MUTED3};
    hint_bar(dl, a, v, HINT_X, HINT_Y, hints, nh, op);
}

// A lobby: two tabs as a profile has them (Lobby, Players). Lobby: its options on the left, and on the right pane what it is (its mode
// over what it is doing, then its facts). Players: their rows, as the Community's.
void Guide::draw_lobby(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    if (guide_style_ == 1) return draw_lobby_one(dl, a, origin, s, op, now);
    const LobbyRoom* room = lobby_now();
    if (!room) return;
    View v{origin, s, zoom};
    const float L = PAGE_L, W = PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    std::vector<std::string> lines = lobby_lines(*room);
    draw_header(dl, a, origin, s, zoom, op, lines[0].c_str(), title_op);
    const float x = L + slide;
    char players_label[32];
    snprintf(players_label, sizeof players_label, "Players (%d)", int(room->members.size()));
    const char* names[2] = {"Lobby", players_label};
    for (int t = 0; t < 2; t++) {
        bool on = t == lobby_tab_;
        float tx = x + t * 431;
        if (on) panel_fill(dl, v.pt(tx, 96), v.pt(tx + 431, 138), pop);
        else dl->AddRectFilled(v.pt(tx, 96), v.pt(tx + 431, 138), alpha(TAB, pop));
        if (!on) tab_shadow(dl, v, t ? tx : tx + 431, 96, 138, t ? 1 : -1, pop);
        float lw = a.text->CalcTextSizeA(24, FLT_MAX, 0, names[t]).x;
        ImVec2 lp = v.pt(on ? tx + 27 : tx + (431 - lw) / 2, 117);
        text_mid(dl, a.text, a.text_m, v.sz(24), lp.x, lp.y, alpha(on ? TEXT : TAB_TEXT, pop), names[t]);
    }
    ImVec2 p0 = v.pt(x, 138), p1 = v.pt(x + W, PAGE_B);
    panel_fill(dl, p0, p1, pop);
    dl->PushClipRect(p0, p1, true);
    float te = ease_guide(std::clamp(float((now - lobby_at_) / 0.26), 0.0f, 1.0f));
    float ox = x + (1 - te) * 110 * lobby_dir_, oop = pop * te;
    if (lobby_tab_ == 0) {
        std::vector<Opt> opts = lobby_options();
        dl->PushClipRect(v.pt(x, 138), v.pt(x + 431, PAGE_B), true);
        option_list(dl, a, v, ox, 138, 431, 42, 24, 27, opts, lobby_row_[0], lobby_bar_.value(now), oop);
        dl->PopClipRect();
        // the pane: the mode, what the lobby is doing, then its facts one per line, their values at the right
        const float px = x + 431, pw = W - 431;
        side_fill(dl, v.pt(px, 138), v.pt(px + pw, PAGE_B), pop);
        ImVec2 mp = v.pt(px + 27, 138 + 32);
        text_fit(dl, a.text, a.text_m, v.sz(24), mp.x, mp.y, v.sz(pw - 54), alpha(TEXT, oop), lines[0]);
        float y = 138 + 68;
        if (!lines[1].empty()) {
            y += wrapped(dl, a, v, 20, 1.3f, px + 27, y - 14, pw - 54, alpha(MUTED2, oop), lines[1]) + 4;
        }
        std::vector<std::pair<std::string, std::string>> facts = {{"Lobby", room->id.substr(0, 8)},
                                                                   {"Players", count_words(*room)},
                                                                   {"Spots held", std::to_string(room->held)}};
        int left = lobby_set().has_hold && lobby_set().hold.id == room->id ? hold_left() : -1;
        if (left >= 0) facts.push_back({"Your spot", clock_words(left)});
        for (auto& f : facts) {
            ImVec2 kp = v.pt(px + 27, y + 18), vp = v.pt(px + pw - 27, y + 18);
            text_mid(dl, a.text, a.text_m, v.sz(20), kp.x, kp.y, alpha(MUTED2, oop), f.first.c_str());
            text_mid(dl, a.text, a.text_m, v.sz(20), vp.x, vp.y, alpha(TEXT, oop), f.second.c_str(), true);
            y += 36;
        }
    } else {
        const int n = int(room->members.size());
        if (!n) {
            const char* why = "Nobody is in this lobby yet";
            float ww = a.text->CalcTextSizeA(22, FLT_MAX, 0, why).x;
            ImVec2 c = v.pt(ox + (W - ww) / 2, (138 + PAGE_B) / 2);
            text_mid(dl, a.text, a.text_m, v.sz(22), c.x, c.y, alpha(MUTED, oop), why);
        } else {
            float by = 138 + lobby_players_.bar.value(now) * 69;
            dl->AddRectFilled(v.pt(ox, by), v.pt(ox + W, by + 69), alpha(ACCENT, oop));
            for (int i = lobby_players_.top; i < std::min(n, lobby_players_.top + LOBBY_ROWS); i++) {
                Friend f = room->members[i];
                if (const Friend* known = find(f.xuid)) f = *known;
                const bool mine = f.xuid == social_.me.xuid;
                player_row(dl, a, origin, s, zoom, ox, 138 + (i - lobby_players_.top) * 69, f, mine ? Relation::Friend : relation(f.xuid),
                           i == lobby_players_.row, false, -1, oop);
            }
            scroll_marks(dl, a, v, ox + W - 30, PAGE_B - 27.5f, lobby_players_.top > 0, lobby_players_.top + LOBBY_ROWS < n, oop);
        }
    }
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}, {"LB", nullptr, MUTED3}, {"RB", "Switch", MUTED3}};
    hint_bar(dl, a, v, HINT_X, HINT_Y, hints, 4, op);
}

// ---- the Xbox One layout (one.h)

// The list's name with how many are open, then the lobbies two lines high: the flag in its circle, the mode over what it is doing,
// how full it is at the right.
void Guide::draw_lobbies_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now) {
    using namespace one;
    const int n = int(lobby_set().rooms.size());
    char title[48];
    if (lobby_set().loaded) snprintf(title, sizeof title, "Lobbies  -  %d open", n);
    else snprintf(title, sizeof title, "Lobbies");
    Panel p = one_frame(dl, a, origin, s, op, now, title);
    float top = PY + LIST;
    if (fh3_given) {
        static const char* const GAMES[2] = {"Forza Horizon 2", "Forza Horizon 3"};
        p.segments(GAMES, 2, lobby_game_);
        top += SEG_H;
    }
    auto empty = [&](const std::string& why) { p.para(PX + 32, top + 20, 23, p.lcol(GREY1), why, PW - 64); };
    dl->PushClipRect(p.P(PX, top - 6), p.P(PX + PW, PY + PH - 6), true);
    if (!social_.session) {
        empty(signed_out_text(social_));
    } else if (!lobby_set().loaded && lobby_set().error.empty()) {
        ImVec2 c = p.L(PX + PW / 2, PY + PH / 2);
        spinner(dl, c.x, c.y, 30 * p.U, 5 * p.U, p.lcol(WHITE), now);
    } else if (!lobby_set().loaded) {
        empty(lobby_set().error);
    } else if (!n) {
        empty("No lobbies are open. Press Y to start one.");
    } else {
        p.focus(top + lobbies_.bar.value(now) * TWO_H, TWO_H);
        for (int i = lobbies_.top; i < std::min(n, lobbies_.top + LOBBY_ROWS); i++) {
            const LobbyRoom& r = lobby_set().rooms[i];
            float y = top + (i - lobbies_.top) * TWO_H;
            std::vector<std::string> l = lobby_lines(r);
            ImVec2 c = p.L(PX + 60, y + TWO_H / 2);
            dl->AddCircleFilled(c, 34 * p.U, p.lcol(CARD1), 48);
            p.icon(I_FLAG, c, 34, p.lcol(WHITE));
            float mw = p.width(l[2], 23) + 20;
            p.two(y, PX + 112, l[0], l[1], !r.full() || (lobby_set().has_hold && lobby_set().hold.id == r.id), PX + 509 - mw - (PX + 112));
            p.text(p.L(PX + 509, y + 33), 23, p.lcol(GREY1), l[2], false, 1);
        }
        p.more(lobbies_.top > 0, lobbies_.top + LOBBY_ROWS < n);
    }
    dl->PopClipRect();
    const Hint lb = {"LB", nullptr, MUTED3}, rb = {"RB", "Switch", MUTED3};
    if (n && lobby_set().loaded) {
        const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}, {"Y", "New lobby", RING_Y}, lb, rb};
        p.hints(hints, 5);
    } else if (social_.session) {
        const Hint hints[] = {{"B", "Back", RING_B}, {"Y", "New lobby", RING_Y}, lb, rb};
        p.hints(hints, 4);
    } else {
        const Hint hints[] = {{"B", "Back", RING_B}, lb, rb};
        p.hints(hints, 3);
    }
}

// A lobby: its mode as the name, its two tabs' names, then the options and its facts, or its players.
void Guide::draw_lobby_one(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float op, double now) {
    using namespace one;
    const LobbyRoom* room = lobby_now();
    if (!room) return;
    std::vector<std::string> lines = lobby_lines(*room);
    Panel p = one_frame(dl, a, origin, s, op, now, lines[0]);
    static const char* const NAMES[2] = {"Lobby", "Players"};
    p.segments(NAMES, 2, lobby_tab_);
    float te = ease_guide(std::clamp(float((now - lobby_at_) / 0.26), 0.0f, 1.0f));
    p.cop *= te, p.cdx += (1 - te) * 40 * lobby_dir_;
    const float top = PY + LIST + SEG_H;
    dl->PushClipRect(p.P(PX, top - 6), p.P(PX + PW, PY + PH - 6), true);
    if (lobby_tab_ == 0) {
        std::vector<Opt> opts = lobby_options();
        const int row = lobby_row_[0];
        if (row >= 0 && row < int(opts.size()) && opts[row].enabled) p.focus(top + lobby_bar_.value(now) * LINE_H, LINE_H);
        for (size_t i = 0; i < opts.size(); i++) p.line(top + i * LINE_H, opts[i].icon, opts[i].label, "", opts[i].enabled);
        float y = top + opts.size() * LINE_H + 14;
        p.divider(y);
        y += 16;
        if (!lines[1].empty()) y += p.para(PX + 32, y, 23, p.lcol(GREY1), lines[1], PW - 64) + 12;
        std::vector<std::pair<std::string, std::string>> facts = {{"Lobby", room->id.substr(0, 8)}, {"Players", count_words(*room)},
                                                                   {"Spots held", std::to_string(room->held)}};
        int left = lobby_set().has_hold && lobby_set().hold.id == room->id ? hold_left() : -1;
        if (left >= 0) facts.push_back({"Your spot", clock_words(left)});
        for (auto& f : facts) {
            p.text(p.L(PX + 32, y + 18), 23, p.lcol(GREY1), f.first);
            p.text(p.L(PX + PW - 32, y + 18), 23, p.lcol(WHITE), f.second, false, 1);
            y += 40;
        }
    } else {
        const int n = int(room->members.size());
        if (!n) {
            p.text(p.L(PX + 32, top + 40), 23, p.lcol(GREY1), "Nobody is in this lobby yet");
        } else {
            p.focus(top + lobby_players_.bar.value(now) * TWO_H, TWO_H);
            for (int i = lobby_players_.top; i < std::min(n, lobby_players_.top + LOBBY_ROWS); i++) {
                Friend f = room->members[i];
                if (const Friend* known = find(f.xuid)) f = *known;
                const bool mine = f.xuid == social_.me.xuid;
                one_player(p, top + (i - lobby_players_.top) * TWO_H, f, mine ? Relation::Friend : relation(f.xuid), false);
            }
            p.more(lobby_players_.top > 0, lobby_players_.top + LOBBY_ROWS < n);
        }
    }
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}, {"LB", nullptr, MUTED3}, {"RB", "Switch", MUTED3}};
    p.hints(hints, 4);
}

// ---- the Encore look (encore_look.cpp has its other pages): the canvas' page, its tabs and rows as the Community's, its legend under
// the panel. The mouse: a row under the pointer takes the focus and a click chooses it, a tab not chosen is clicked to, the legend's keys
// press theirs, the wheel moves the focus.

namespace {
const float ENC_L = 205, ENC_W = 862, ENC_TOP = 138, ENC_FOOT = 607;
}  // namespace

// The page: a tab per game (one across the page's width without Forza Horizon 3), then the lobbies 69 high on the page's panel. While
// the server has not answered, a spinner in the middle of the panel; the list slides in from the side of the game switched to.
void Guide::draw_lobbies_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_L, W = ENC_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Lobbies", title_op);
    const float x = L + slide;
    const int n = int(lobby_set().rooms.size());
    const bool waiting = social_.session && !lobby_set().loaded && lobby_set().error.empty();

    const int tabs = fh3_given ? 2 : 1;
    for (int t = 0; t < tabs; t++) {
        const bool on = t == lobby_game_ || tabs == 1;
        const float tw = W / tabs, tx = x + t * tw;
        dl->AddRectFilled(v.pt(tx, 96), v.pt(tx + tw, ENC_TOP), alpha(on ? PANEL : TAB, pop));
        // the game and its players online as the servers last said (the chosen tab: the game at the left, the players at the right;
        // without a tab per game, how many lobbies are open)
        const char* game = tabs == 1 ? "Lobbies" : GAME_NAMES[t];
        const int64_t players = online[tabs == 1 ? lobby_game_ : t];
        char name[48], count[32] = "";
        if (tabs == 1 && lobby_set().loaded) snprintf(name, sizeof name, "%s (%d Open)", game, n);
        else snprintf(name, sizeof name, "%s", game);
        if (players >= 0) snprintf(count, sizeof count, "%lld Online", (long long)players);
        const ImU32 fg = on ? WHITE : TAB_TEXT;
        if (on) {
            ImVec2 ic = v.pt(tx + 27 + 14, 117), lp = v.pt(tx + 27 + 28 + 14, 117), cp = v.pt(tx + tw - 27, 117);
            icon_mid(dl, a, v.sz(28), ic.x, ic.y, alpha(fg, pop), I_FLAG);
            text_mid(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, alpha(fg, pop), name);
            if (*count) text_mid(dl, a.text, a.text_m, v.sz(20), cp.x, cp.y, alpha(MUTED, pop), count, true);
        } else {
            // a tab not chosen: the game's name alone (its players show on it once chosen)
            float lw = a.text->CalcTextSizeA(22, FLT_MAX, 0, name).x;
            ImVec2 lp = v.pt(tx + (tw - lw) / 2, 117);
            text_mid(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, alpha(fg, pop), name);
            hit(Hit::Pad, v.pt(tx, 96), v.pt(tx + tw, ENC_TOP), int(t < lobby_game_ ? PadEvent::Lb : PadEvent::Rb));
        }
    }

    ImVec2 p0 = v.pt(x, ENC_TOP), p1 = v.pt(x + W, ENC_FOOT);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->PushClipRect(p0, p1, true);
    const float ge = ease_guide(std::clamp(float((now - lobby_game_at_) / 0.26), 0.0f, 1.0f));
    const float cx = x + (1 - ge) * 110 * lobby_dir_, cop = pop * ge, mid = (ENC_TOP + ENC_FOOT) / 2;
    auto empty = [&](const std::string& why) {
        float ww = std::min(a.text->CalcTextSizeA(22, FLT_MAX, 0, why.c_str()).x, W - 54);
        ImVec2 c = v.pt(cx + (W - ww) / 2, mid);
        text_fit(dl, a.text, a.text_m, v.sz(22), c.x, c.y, v.sz(W - 54), alpha(MUTED, cop), why);
    };
    if (!social_.session) {
        empty(signed_out_text(social_));
    } else if (waiting) {
        ImVec2 c = v.pt(cx + W / 2, mid);
        spinner(dl, c.x, c.y, v.sz(22), v.sz(4), alpha(WHITE, cop), now);
    } else if (!lobby_set().loaded) {
        empty(lobby_set().error);
    } else if (!n) {
        empty("No lobbies are open. Press Y to start one.");
    }
    // the seat held: a band over the list, the clock on its time left; a click lets it go (X)
    const bool band = social_.session && hold_live();
    const float top = band ? ENC_TOP + 69 : ENC_TOP;
    if (band) {
        const LobbyHold& h = lobby_set().hold;
        const LobbyRoom* in = nullptr;
        for (const LobbyRoom& r : lobby_set().rooms)
            if (r.id == h.id) in = &r;
        const float y = ENC_TOP, cy = y + 34.5f;
        dl->AddRectFilled(v.pt(cx, y), v.pt(cx + W, y + 69), alpha(PANE, cop));
        dl->AddRectFilled(v.pt(cx + 9, y + 4.5f), v.pt(cx + 69, y + 64.5f), alpha(ACCENT, cop));
        ImVec2 gp = v.pt(cx + 39, cy);
        icon_mid(dl, a, v.sz(34), gp.x, gp.y, alpha(INK, cop), I_SCHEDULE);
        const std::string mode = mode_words(in ? in->kind : h.kind, lobby_game_);
        const std::string where = h.new_lobby || !in ? "In a new lobby, made when you go online" : lobby_lines(*in)[1];
        ImVec2 n0 = v.pt(cx + 78, cy - 13), n1 = v.pt(cx + 78, cy + 14.15f);
        text_fit(dl, a.text, a.text_m, v.sz(22), n0.x, n0.y, v.sz(W - 78 - 230), alpha(WHITE, cop), "Spot held: " + mode);
        text_fit(dl, a.text, a.text_m, v.sz(20), n1.x, n1.y, v.sz(W - 78 - 230), alpha(MUTED, cop), where);
        ImVec2 hp = v.pt(cx + W - 27, cy);
        text_mid(dl, a.text, a.text_m, v.sz(22), hp.x, hp.y, alpha(BRIGHT, cop), clock_words(hold_left()).c_str(), true);
        if (!holding_) hit(Hit::Pad, v.pt(x, y), v.pt(x + W, y + 69), int(PadEvent::X));
    }
    if (social_.session && lobby_set().loaded && n) {
        const int rows = lobby_rows();
        const float by = top + lobbies_.bar.value(now) * 69;
        ImVec2 b0 = v.pt(cx, by), b1 = v.pt(cx + W, by + 69);
        dl->AddRectFilled(b0, b1, alpha(ACCENT, cop));
        dl->AddLine(ImVec2(b0.x, b1.y - v.sz(0.5f)), ImVec2(b1.x, b1.y - v.sz(0.5f)), alpha(DARK, cop), v.sz(1));
        for (int i = lobbies_.top; i < std::min(n, lobbies_.top + rows); i++) {
            const LobbyRoom& r = lobby_set().rooms[i];
            const float y = top + (i - lobbies_.top) * 69, cy = y + 34.5f;
            const bool foc = i == lobbies_.row, held = lobby_set().has_hold && lobby_set().hold.id == r.id, room = !r.full();
            hit(Hit::Row, v.pt(x, y), v.pt(x + W, y + 69), i - lobbies_.row);
            if (!foc) dl->AddLine(v.pt(cx, y + 68.5f), v.pt(cx + W, y + 68.5f), alpha(LINE, cop), v.sz(1));
            dl->AddRectFilled(v.pt(cx + 9, y + 4.5f), v.pt(cx + 69, y + 64.5f), alpha(foc ? DARK : RAISED, cop));
            ImVec2 gp = v.pt(cx + 39, cy);
            icon_mid(dl, a, v.sz(36), gp.x, gp.y, alpha(WHITE, cop), I_FLAG);
            std::vector<std::string> l = lobby_lines(r);
            const ImU32 fg = foc ? INK : room || held ? WHITE : MUTED, sub = foc ? INK : MUTED;
            ImVec2 n0 = v.pt(cx + 78, l[1].empty() ? cy : cy - 13), n1 = v.pt(cx + 78, cy + 14.15f);
            text_fit(dl, a.text, a.text_m, v.sz(22), n0.x, n0.y, v.sz(W - 78 - 230), alpha(fg, cop), l[0]);
            if (!l[1].empty()) text_fit(dl, a.text, a.text_m, v.sz(20), n1.x, n1.y, v.sz(W - 78 - 230), alpha(sub, cop), l[1]);
            ImVec2 sp = v.pt(cx + W - 200, cy);
            icon_mid(dl, a, v.sz(28), sp.x, sp.y, alpha(foc ? INK : held || room ? BRIGHT : MUTED, cop), held ? I_SCHEDULE : I_GROUPS);
            ImVec2 hp = v.pt(cx + W - 27, cy);
            text_mid(dl, a.text, a.text_m, v.sz(22), hp.x, hp.y, alpha(foc ? INK : held ? BRIGHT : fg, cop), l[2].c_str(), true);
        }
        scroll_marks(dl, a, v, cx + W - 30, ENC_FOOT - 27.5f, lobbies_.top > 0, lobbies_.top + rows < n, cop);
    }
    dl->PopClipRect();
    Hint hints[6];
    int nh = 0;
    if (n && lobby_set().loaded) hints[nh++] = {"A", "Select", RING_A};
    hints[nh++] = {"B", "Back", RING_B};
    if (band && !holding_) hints[nh++] = {"X", "Let the Spot Go", RING_X};
    if (social_.session) hints[nh++] = {"Y", "New Lobby", RING_Y};
    if (fh3_given) hints[nh++] = {"LB", nullptr, MUTED3}, hints[nh++] = {"RB", "Switch", MUTED3};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, nh, op);
}

// A lobby, as a profile is drawn: two tabs (Lobby, Players). Lobby: its options on the left, on the right a card with its mode, what it
// is doing and its facts. Players: their rows, as the Community's.
void Guide::draw_lobby_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    const LobbyRoom* room = lobby_now();
    if (!room) return;
    View v{origin, s, zoom};
    const float L = ENC_L, W = ENC_W, TOP = 152;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    std::vector<std::string> lines = lobby_lines(*room);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, lines[0].c_str(), title_op);
    const float x = L + slide;
    char players_label[32];
    snprintf(players_label, sizeof players_label, "Players (%d)", int(room->members.size()));
    const char* names[2] = {"Lobby", players_label};
    for (int t = 0; t < 2; t++) {
        const bool on = t == lobby_tab_;
        const float tx = x + t * 431;
        dl->AddRectFilled(v.pt(tx, 96), v.pt(tx + 431, TOP), alpha(on ? PANEL : TAB, pop));
        float lw = a.text->CalcTextSizeA(24, FLT_MAX, 0, names[t]).x;
        ImVec2 lp = v.pt(on ? tx + 30 : tx + (431 - lw) / 2, 124);
        text_mid(dl, a.text, a.text_m, v.sz(24), lp.x, lp.y, alpha(on ? WHITE : TAB_TEXT, pop), names[t]);
        if (!on) hit(Hit::Pad, v.pt(tx, 96), v.pt(tx + 431, TOP), int(t ? PadEvent::Rb : PadEvent::Lb));
    }
    ImVec2 p0 = v.pt(x, TOP), p1 = v.pt(x + W, ENC_FOOT);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->PushClipRect(p0, p1, true);
    const float te = ease_guide(std::clamp(float((now - lobby_at_) / 0.26), 0.0f, 1.0f));
    const float ox = x + (1 - te) * 110 * lobby_dir_, oop = pop * te;
    if (lobby_tab_ == 0) {
        std::vector<Opt> opts = lobby_options();
        dl->PushClipRect(v.pt(x, TOP), v.pt(x + 431, ENC_FOOT), true);
        enc_option_list(dl, a, v, ox, TOP + 4, 431, 50, 23, 30, opts, lobby_row_[0], lobby_bar_.value(now), oop);
        dl->PopClipRect();
        // the card: the mode on the accent, what the lobby is doing, then its facts one per line, their values at the right
        const float fade = pop * std::clamp(float((now - lobby_at_) / 0.16), 0.0f, 1.0f);
        const float cx = x + 431 + 14, cw = 431 - 28, cy0 = TOP + 14;
        dl->AddRectFilled(v.pt(cx, cy0), v.pt(cx + cw, cy0 + 46), alpha(ACCENT, fade));
        ImVec2 mp = v.pt(cx + 16, cy0 + 23);
        text_fit(dl, a.text, a.text_m, v.sz(24), mp.x, mp.y, v.sz(cw - 32), alpha(INK, fade), lines[0]);
        dl->AddRectFilled(v.pt(cx, cy0 + 46), v.pt(cx + cw, ENC_FOOT - 14), alpha(PANE, fade));
        float y = cy0 + 46 + 16;
        if (!lines[1].empty()) y += wrapped(dl, a, v, 21, 1.3f, cx + 16, y, cw - 32, alpha(WHITE, fade), lines[1]) + 10;
        std::vector<std::pair<std::string, std::string>> facts = {{"Game", GAME_NAMES[lobby_game_]},
                                                                   {"Lobby", room->id.substr(0, 8)},
                                                                   {"Players", count_words(*room)},
                                                                   {"Spots held", std::to_string(room->held)}};
        int left = lobby_set().has_hold && lobby_set().hold.id == room->id ? hold_left() : -1;
        if (left >= 0) facts.push_back({"Your spot", clock_words(left)});
        for (auto& f : facts) {
            ImVec2 kp = v.pt(cx + 16, y + 16), vp = v.pt(cx + cw - 16, y + 16);
            text_mid(dl, a.text, a.text_m, v.sz(21), kp.x, kp.y, alpha(MUTED, fade), f.first.c_str());
            text_mid(dl, a.text, a.text_m, v.sz(21), vp.x, vp.y, alpha(WHITE, fade), f.second.c_str(), true);
            y += 32;
        }
    } else {
        const int n = int(room->members.size());
        if (!n) {
            const char* why = "Nobody is in this lobby yet";
            float ww = a.text->CalcTextSizeA(22, FLT_MAX, 0, why).x;
            ImVec2 c = v.pt(ox + (W - ww) / 2, (TOP + ENC_FOOT) / 2);
            text_mid(dl, a.text, a.text_m, v.sz(22), c.x, c.y, alpha(MUTED, oop), why);
        } else {
            const float by = TOP + lobby_players_.bar.value(now) * 69;
            ImVec2 b0 = v.pt(ox, by), b1 = v.pt(ox + W, by + 69);
            dl->AddRectFilled(b0, b1, alpha(ACCENT, oop));
            dl->AddLine(ImVec2(b0.x, b1.y - v.sz(0.5f)), ImVec2(b1.x, b1.y - v.sz(0.5f)), alpha(DARK, oop), v.sz(1));
            for (int i = lobby_players_.top; i < std::min(n, lobby_players_.top + LOBBY_ROWS); i++) {
                Friend f = room->members[i];
                if (const Friend* known = find(f.xuid)) f = *known;
                const bool mine = f.xuid == social_.me.xuid;
                const float y = TOP + (i - lobby_players_.top) * 69;
                hit(Hit::Row, v.pt(x, y), v.pt(x + W, y + 69), i - lobby_players_.row);
                player_row(dl, a, origin, s, zoom, ox, y, f, mine ? Relation::Friend : relation(f.xuid), i == lobby_players_.row, false, -1, oop);
            }
            scroll_marks(dl, a, v, ox + W - 30, ENC_FOOT - 27.5f, lobby_players_.top > 0, lobby_players_.top + LOBBY_ROWS < n, oop);
        }
    }
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}, {"LB", nullptr, MUTED3}, {"RB", "Switch", MUTED3}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 4, op);
}

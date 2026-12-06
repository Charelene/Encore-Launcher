// The Encore look: the Guide's pages as the design canvas draws them ("FH2MP Guide" canvas: Metro's flat panels on the canvas' own 1280x720
// grid, the Guide at 0.84 of it), in the Encore layout (the dash's Encore theme) and any colour; the Xbox 360 layout keeps the 360
// Guide's own frame (community.cpp, messages.cpp, achievements.cpp, theme_page.cpp, voice_page.cpp). These are the pages as Encore drew them up to bbbe457, before the 360's geometry
// came in for every theme (377adb5); what the pages do is shared with the 360's (their handle_ functions).
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <ctime>

#include "achievements.h"
#include "guide.h"
#include "theme.h"
#include "port.h"
#include "ui.h"

using namespace ui;

namespace {

// The canvas' page: its left edge and width.
const float ENC_PAGE_L = 205, ENC_PAGE_W = 862;

const int FRIEND_ROWS = 6;  // 69-unit rows under the tabs
const int MSG_ROWS = 8;     // 56-unit rows
const uint32_t COMM_ICON[4] = {I_GROUPS, I_PERSON, I_MAIL, I_GAMES};

enum ProfileCmd { PInvite, PJoin, PMessage, PAddFriend, PAccept, PDecline, PCancel, PRemove, PBio, PEdit, PCompare };

// The profile texts a player can set, as the server names them, and how long each may be.
const char* FIELD_NAME[4] = {"Motto", "Name", "Location", "Bio"};

uint32_t kind_icon(const MessageItem& m) {
    if (m.kind == MessageItem::GameInvite) return I_GAMES;
    if (m.kind == MessageItem::FriendRequest) return I_PERSON_ADD;
    return m.unread ? I_MAIL : I_DRAFTS;
}

// The 360's one-line summaries of the Messages tab.
const char* summary(const MessageItem& m) {
    if (m.kind == MessageItem::GameInvite) return "Wants to play with you";
    if (m.kind == MessageItem::FriendRequest) return "Wants to be your friend";
    return "Sent you a message";
}

int rank(const Friend& f, Relation rel) {
    if (rel == Relation::RequestReceived) return 0;
    if (rel == Relation::RequestSent) return 3;
    return f.state == Friend::Playing ? 1 : f.state == Friend::Online ? 2 : 4;
}

std::string status_words(const Friend& f) {
    if (f.state == Friend::Playing) return activity::game_name(f.act_game);
    if (f.state == Friend::Online) return "Online";
    return f.last_seen >= 0 ? ago(f.last_seen, "Last online ") : "Offline";
}

const int PICK_ROWS = 6;

enum MessageCmd { MAccept, MDecline, MReply, MProfile, MDelete, MAcceptFriend, MDeclineFriend };
enum CreateCmd { CMessage, CGameInvite, CFriendRequest };
enum DraftCmd { DSend, DRecipients, DText };
enum KeyAct { KChar, KLeft, KRight, KSymbols, KAccents, KCaps, KBackspace, KSpace, KDone };

const char* KEY_ROWS[3][4] = {{"1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm_@."},
                              {"!?#$%&*()/", "+-=_[]{}<>", "'\":;,.~^|\\", "\xE2\x82\xAC\xC2\xA3\xC2\xA5\xC2\xA9\xC2\xAE\xC2\xB0\xE2\x80\xA2\xE2\x80\xA6@`"},
                              {"\xC3\xA0\xC3\xA1\xC3\xA2\xC3\xA4\xC3\xA3\xC3\xA5\xC3\xA6\xC3\xA7\xC3\xA8\xC3\xA9", "\xC3\xAA\xC3\xAB\xC3\xAC\xC3\xAD\xC3\xAE\xC3\xAF\xC3\xB1\xC3\xB2\xC3\xB3\xC3\xB4",
                               "\xC3\xB6\xC3\xB5\xC3\xB8\xC5\x93\xC3\xB9\xC3\xBA\xC3\xBB\xC3\xBC\xC3\xBD\xC3\xBF", "\xC3\x9F\xC3\xB0\xC3\xBE\xC2\xA1\xC2\xBF\xC2\xAB\xC2\xBB\xC3\xA7\xC3\xB1."}};


const char* type_name(const MessageItem& m) {
    return m.kind == MessageItem::GameInvite ? "Game Invite" : m.kind == MessageItem::FriendRequest ? "Friend Request" : "Message";
}

// The keyboard's grid (artboard 6): a 116-unit column, ten letter columns, a 116-unit column; five 54-unit rows; 5 apart.
struct KeyGrid {
    float x0, y0, letter;
    ImVec2 at(int col) const {  // a column's left edge and width
        if (col == 0) return ImVec2(x0, 116);
        if (col == 11) return ImVec2(x0 + 116 + 5 + 10 * (letter + 5), 116);
        return ImVec2(x0 + 116 + 5 + (col - 1) * (letter + 5), letter);
    }
};



const int COLS = 11, ROWS = 3;         // tiles across, rows on screen
const float TILE = 64, GAP = 8;        // canvas units
const uint32_t I_LOCK = 0xe897;        // Material Icons "lock"

// The Gamerscore mark: a ring with a G, d across, centred on (cx, cy).
void g_mark(ImDrawList* dl, const GuideAssets& a, float cx, float cy, float d, ImU32 col) {
    ImFont* f = a.text_bold ? a.text_bold : a.text;
    dl->AddCircle(ImVec2(cx, cy), d * 0.5f - d * 0.05f, col, 32, d * 0.1f);
    float size = d * 0.62f, w = text_w(f, size, "G");
    add_text(dl, f, size, ImVec2(cx - w * 0.5f, caps_top(a.bold_m, size, cy)), col, "G");
}

// A number with the mark before it, ending at x (right aligned), centred on cy; returns where it starts.
float g_score(ImDrawList* dl, const GuideAssets& a, const View& v, float x, float cy, float size, ImU32 col, int points) {
    char num[16];
    snprintf(num, sizeof num, "%d", points);
    float w = text_w(a.text, v.sz(size), num);
    text_mid(dl, a.text, a.text_m, v.sz(size), x, cy, col, num, true);
    float d = v.sz(size);
    g_mark(dl, a, x - w - v.sz(7) - d * 0.5f, cy, d, col);
    return x - w - v.sz(7) - d;
}

void tile(ImDrawList* dl, const GuideAssets& a, ImVec2 p0, ImVec2 p1, bool unlocked, float op) {
    dl->AddRectFilled(p0, p1, alpha(unlocked ? ACCENT : RAISED, op));
    float side = p1.x - p0.x;
    icon_mid(dl, a, side * 0.56f, (p0.x + p1.x) * 0.5f, (p0.y + p1.y) * 0.5f, alpha(unlocked ? WHITE : DISABLED, op), unlocked ? I_TROPHY : I_LOCK);
}

// The Theme page's tabs (theme_page.cpp): Themes (the eight and Xbox 360) and Plastic.
std::vector<std::string> theme_keys(int tab) {
    std::vector<std::string> out;
    for (const ThemeDef& t : theme_presets())
        if (tab == 0) out.push_back(t.key);
        else if (t.plastic_too) out.push_back(std::string(t.key) + "-plastic");
    return out;
}

const int CMP_ROWS = 6;
const uint32_t I_CHECK = 0xe5ca;  // Material Icons "check"


}  // namespace

// ---- community.cpp
// The chosen tab is 388 wide and named with its count; the others show their icon and count (artboard 2). Under them, 469 units of the
// chosen tab's rows.
void Guide::draw_community_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Community", title_op);
    float x = L + slide;

    std::vector<FriendRow> friends = friend_rows();
    std::vector<MessageItem> msgs = messages();
    int online = 0, unread = 0;
    for (const Friend& f : social_.friends) online += f.state != Friend::Offline;
    for (const MessageItem& m : msgs) unread += m.unread;
    std::vector<const Friend*> players = player_rows();
    std::vector<const Friend*> party = party_rows();
    int counts[4] = {int(party.size()), online, int(msgs.size()), int(players.size())};
    float tx = x;
    for (int t = 0; t < 4; t++) {
        bool on = t == comm_tab_;
        float tw = on ? 388 : 158;
        dl->AddRectFilled(v.pt(tx, 96), v.pt(tx + tw, 138), alpha(on ? PANEL : TAB, pop));
        if (!on) hit(Hit::Side, v.pt(tx, 96), v.pt(tx + tw, 138), t - comm_tab_);
        char label[48];
        if (!on) snprintf(label, sizeof label, "%d", counts[t]);
        else if (t == TabParty) snprintf(label, sizeof label, "Party (%d)", counts[t]);
        else if (t == TabFriends) snprintf(label, sizeof label, "Friends (%d Online)", online);
        else if (t == TabMessages) snprintf(label, sizeof label, "Messages (%d New)", unread);
        else snprintf(label, sizeof label, "Players (%d Online)", counts[t]);
        ImU32 fg = on ? WHITE : TAB_TEXT;
        if (on) {
            // canvas: the chosen tab's icon and name start 27 in, 14 apart
            ImVec2 ic = v.pt(tx + 27 + 14, 117), lp = v.pt(tx + 27 + 28 + 14, 117);
            icon_mid(dl, a, v.sz(28), ic.x, ic.y, alpha(fg, pop), COMM_ICON[t]);
            text_mid(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, alpha(fg, pop), label);
        } else {
            float lw = a.text->CalcTextSizeA(22, FLT_MAX, 0, label).x, cw = 26 + 12 + lw;
            float cx = tx + (tw - cw) / 2;
            ImVec2 ic = v.pt(cx + 13, 117), lp = v.pt(cx + 38, 117);
            icon_mid(dl, a, v.sz(26), ic.x, ic.y, alpha(fg, pop), COMM_ICON[t]);
            text_mid(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, alpha(fg, pop), label);
        }
        tx += tw;
    }
    ImVec2 p0 = v.pt(x, 138), p1 = v.pt(x + W, 607);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->PushClipRect(p0, p1, true);
    float ce = ease_look(std::clamp(float((now - comm_at_) / look_secs(0.26f)), 0.0f, 1.0f));
    float cxs = x + (1 - ce) * 110 * comm_dir_, cop = pop * ce;
    auto empty = [&](const char* why) {
        float ww = a.text->CalcTextSizeA(22, FLT_MAX, 0, why).x;
        ImVec2 c = v.pt(cxs + (W - ww) / 2, 372);
        text_mid(dl, a.text, a.text_m, v.sz(22), c.x, c.y, alpha(MUTED, cop), why);
    };
    auto bar = [&](float row, float row_h) {
        float by = 138 + row * row_h;
        ImVec2 b0 = v.pt(cxs, by), b1 = v.pt(cxs + W, by + row_h);
        dl->AddRectFilled(b0, b1, alpha(ACCENT, cop));
        dl->AddLine(ImVec2(b0.x, b1.y - v.sz(0.5f)), ImVec2(b1.x, b1.y - v.sz(0.5f)), alpha(DARK, cop), v.sz(1));
    };
    switch (comm_tab_) {
    case TabFriends: {
        if (!social_.session) { empty(signed_out_text(social_)); break; }
        if (!social_.loaded && !social_.error.empty()) { empty("Server unavailable"); break; }
        int n = 1 + int(friends.size());
        bar(friends_.bar.value(now), 69);
        for (int i = friends_.top; i < std::min(n, friends_.top + FRIEND_ROWS); i++) {
            float y = 138 + (i - friends_.top) * 69;
            bool foc = i == friends_.row;
            hit(Hit::Row, v.pt(cxs, y), v.pt(cxs + W, y + 69), i - friends_.row);
            if (i == 0) {
                // Add Friend, the list's first row
                if (!foc) dl->AddLine(v.pt(cxs, y + 68.5f), v.pt(cxs + W, y + 68.5f), alpha(LINE, cop), v.sz(1));
                dl->AddRectFilled(v.pt(cxs + 9, y + 4.5f), v.pt(cxs + 69, y + 64.5f), alpha(foc ? DARK : RAISED, cop));
                ImVec2 ip = v.pt(cxs + 39, y + 34.5f), lp = v.pt(cxs + 78, y + 34.5f);
                icon_mid(dl, a, v.sz(36), ip.x, ip.y, alpha(WHITE, cop), I_PERSON_ADD);
                text_mid(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, alpha(foc ? INK : WHITE, cop), "Add Friend");
                continue;
            }
            const FriendRow& r = friends[i - 1];
            player_row(dl, a, origin, s, zoom, cxs, y, *r.f, r.rel, foc, false, -1, cop);
        }
        scroll_marks(dl, a, v, cxs + W - 30, 579.5f, friends_.top > 0, friends_.top + FRIEND_ROWS < n, cop);
        break;
    }
    case TabMessages: {
        // Create New, then the sender (left) and what it is (right: its icon and the 360's summary)
        bar(messages_.bar.value(now), 56);
        int n = 1 + int(msgs.size());
        for (int i = messages_.top; i < std::min(n, messages_.top + MSG_ROWS); i++) {
            float y = 138 + (i - messages_.top) * 56, cy = y + 28;
            bool foc = i == messages_.row;
            hit(Hit::Row, v.pt(cxs, y), v.pt(cxs + W, y + 56), i - messages_.row);
            if (!foc) dl->AddLine(v.pt(cxs, y + 55.5f), v.pt(cxs + W, y + 55.5f), alpha(LINE, cop), v.sz(1));
            ImVec2 np = v.pt(cxs + 27, cy);
            if (i == 0) {
                text_mid(dl, a.text, a.text_m, v.sz(24), np.x, np.y, alpha(foc ? INK : WHITE, cop), "Create New");
                continue;
            }
            const MessageItem& m = msgs[i - 1];
            ImU32 fg = foc ? INK : m.unread ? WHITE : MUTED;  // the ink on the accent bar
            text_fit(dl, a.text, a.text_m, v.sz(24), np.x, np.y, v.sz(380), alpha(fg, cop), m.from.tag);
            ImVec2 ip = v.pt(cxs + 431 + 18, cy);
            icon_mid(dl, a, v.sz(30), ip.x, ip.y, alpha(fg, cop), kind_icon(m));
            ImVec2 sp = v.pt(cxs + 431 + 46, cy);
            text_fit(dl, a.text, a.text_m, v.sz(24), sp.x, sp.y, v.sz(W - 431 - 46 - 27), alpha(fg, cop), summary(m));
        }
        scroll_marks(dl, a, v, cxs + W - 30, 138 + MSG_ROWS * 56 + 10.5f, messages_.top > 0, messages_.top + MSG_ROWS < n, cop);
        break;
    }
    case TabParty: {
        int n = int(party.size());
        if (!n) {
            // not in a party: the 360's one entry (a party is started by inviting friends to a private game, so it is greyed here)
            std::vector<Opt> opts = {{"Start a Party", 0, false, 0}};
            enc_option_list(dl, a, v, cxs, 138, W, 46, 22, 27, opts, -1, 0, cop);
            break;
        }
        bar(party_.bar.value(now), 69);
        for (int i = party_.top; i < std::min(n, party_.top + FRIEND_ROWS); i++) {
            float y = 138 + (i - party_.top) * 69;
            hit(Hit::Row, v.pt(cxs, y), v.pt(cxs + W, y + 69), i - party_.row);
            Friend f = *party[i];
            if (f.tag.empty()) f.tag = gamertag;
            bool foc = i == party_.row, mine = f.xuid == social_.me.xuid;
            player_row(dl, a, origin, s, zoom, cxs, y, f, mine ? Relation::Friend : relation(f.xuid), foc, false, -1, cop);
            float ex = cxs + W - 20 - 16;
            bool talks = std::find(talking_.begin(), talking_.end(), mine ? 0 : f.xuid) != talking_.end();
            if (talks) {
                ImVec2 mp = v.pt(ex, y + 34.5f);
                icon_mid(dl, a, v.sz(30), mp.x, mp.y, alpha(foc ? INK : BRIGHT, cop), I_MIC);
                ex -= 38;
            }
            if (social_.me.lobby_leader && f.xuid == social_.me.lobby_leader) {
                // the party's leader
                ImVec2 sp = v.pt(ex, y + 34.5f);
                icon_mid(dl, a, v.sz(30), sp.x, sp.y, alpha(foc ? INK : BRIGHT, cop), I_STAR);
            }
        }
        scroll_marks(dl, a, v, cxs + W - 30, 579.5f, party_.top > 0, party_.top + FRIEND_ROWS < n, cop);
        break;
    }
    default: {
        int n = int(players.size());
        if (!n) { empty("No recent players"); break; }
        bar(players_.bar.value(now), 69);
        for (int i = players_.top; i < std::min(n, players_.top + FRIEND_ROWS); i++) {
            float y = 138 + (i - players_.top) * 69;
            hit(Hit::Row, v.pt(cxs, y), v.pt(cxs + W, y + 69), i - players_.row);
            const Friend& f = *players[i];
            player_row(dl, a, origin, s, zoom, cxs, y, f, relation(f.xuid), i == players_.row, false, -1, cop);
            if (std::find(talking_.begin(), talking_.end(), f.xuid) != talking_.end()) {
                // heard right now: a microphone at the row's end
                ImVec2 mp = v.pt(cxs + W - 20 - 16, y + 34.5f);
                icon_mid(dl, a, v.sz(30), mp.x, mp.y, alpha(i == players_.row ? INK : BRIGHT, cop), I_MIC);
            }
        }
        scroll_marks(dl, a, v, cxs + W - 30, 579.5f, players_.top > 0, players_.top + FRIEND_ROWS < n, cop);
        break;
    }
    }
    dl->PopClipRect();
    if (comm_tab_ == TabMessages) {
        const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}, {"X", "Delete", RING_X}, {"Y", "Create New", RING_Y}};
        enc_hint_bar(dl, a, v, L + 27, 617, hints, 4, op);
    } else if (comm_tab_ == TabFriends || (comm_tab_ == TabPlayers && !social_.players.empty()) || (comm_tab_ == TabParty && !party.empty())) {
        const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
        enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
    } else {
        const Hint hints[] = {{"B", "Back", RING_B}};
        enc_hint_bar(dl, a, v, L + 27, 617, hints, 1, op);
    }
}



// ---- community.cpp
// Artboards 8 and 9: two tabs (56 units), then 455 units: the options on the left (50-unit rows), the player's card and a pane on the right.
void Guide::draw_profile_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Profile", title_op);
    float x = L + slide;
    const Friend* live = find(prof_.xuid);
    const Friend& p = live ? *live : prof_;

    const char* names[2] = {"Gamer Profile", "Personal Profile"};
    for (int t = 0; t < 2; t++) {
        bool on = t == prof_tab_;
        float tx = x + t * 431;
        dl->AddRectFilled(v.pt(tx, 96), v.pt(tx + 431, 152), alpha(on ? PANEL : TAB, pop));
        float lw = a.text->CalcTextSizeA(24, FLT_MAX, 0, names[t]).x;
        ImVec2 lp = v.pt(on ? tx + 30 : tx + (431 - lw) / 2, 124);
        text_mid(dl, a.text, a.text_m, v.sz(24), lp.x, lp.y, alpha(on ? WHITE : TAB_TEXT, pop), names[t]);
    }
    ImVec2 p0 = v.pt(x, 152), p1 = v.pt(x + W, 607);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->PushClipRect(p0, p1, true);

    // the options (they slide in when the tab changes)
    float te = ease_look(std::clamp(float((now - prof_at_) / look_secs(0.26f)), 0.0f, 1.0f));
    float ox = x + (1 - te) * 110 * prof_dir_, oop = pop * te;
    std::vector<Opt> opts = profile_options(prof_tab_);
    int row = prof_row_[prof_tab_];
    dl->PushClipRect(v.pt(x, 152), v.pt(x + 431, 607), true);
    enc_option_list(dl, a, v, ox, 156, 431, 50, 23, 30, opts, row, prof_bar_.value(now), oop);
    dl->PopClipRect();

    float fade = pop * std::clamp(float((now - prof_at_) / 0.16), 0.0f, 1.0f);  // the pane fades when the tab changes
    profile_side_encore(dl, a, origin, s, zoom, x, 152, p, prof_tab_ == 1, pop, fade);
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}, {"LB", nullptr, MUTED3}, {"RB", "Switch", MUTED3}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 4, op);
}



// ---- community.cpp
void Guide::draw_edit_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Edit Profile", title_op);
    float x = L + slide;
    ImVec2 p0 = v.pt(x, 96), p1 = v.pt(x + W, 607);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->PushClipRect(p0, p1, true);
    enc_option_list(dl, a, v, x, 100, 431, 50, 23, 30, edit_options(), edit_row_, edit_bar_.value(now), pop);
    Friend me = social_.me;
    if (me.tag.empty()) me.tag = gamertag;
    profile_side_encore(dl, a, origin, s, zoom, x, 96, me, true, pop, pop);
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
}



// ---- messages.cpp
// Left: when it came and the options (56-unit rows); right: the sender's card and the message text.
void Guide::draw_message_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    const MessageItem& m = open_msg_;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, type_name(m), title_op);
    float x = L + slide;
    dl->AddRectFilled(v.pt(x, 96), v.pt(x + 431, 607), alpha(PANEL, pop));
    std::vector<std::string> lines = {"Message Received"};
    if (m.age >= 0) {
        LocalTime st = local_time(m.age);
        char date[32], clock[32];
        snprintf(date, sizeof date, "%d/%d/%d", st.month, st.day, st.year);
        snprintf(clock, sizeof clock, "%d:%02d  %s", st.hour % 12 == 0 ? 12 : st.hour % 12, st.minute, st.hour < 12 ? "AM" : "PM");
        lines.push_back(date), lines.push_back(clock);
        if (m.expires_in < 0) lines.push_back(ago(m.age));
    }
    if (m.expires_in >= 0) lines.push_back(expires(m.expires_in));
    for (size_t i = 0; i < lines.size(); i++) {
        ImVec2 p = v.pt(x + 27, 96 + 26 + 13.2f + i * 32.4f);
        text_mid(dl, a.text, a.text_m, v.sz(22), p.x, p.y, alpha(i == 0 ? MUTED : WHITE, pop), lines[i].c_str());
    }
    float my = 96 + 231;
    dl->AddLine(v.pt(x, my - 0.5f), v.pt(x + 431, my - 0.5f), alpha(LINE, pop), v.sz(1));
    enc_option_list(dl, a, v, x, my, 431, 56, 24, 27, message_options(m), msg_opt_, opt_bar_.value(now), pop);

    float rx = x + 431;
    dl->AddRectFilled(v.pt(rx, 96), v.pt(rx + 431, 607), alpha(PANE, pop));
    float cx = rx + 22, cw = 431 - 44, cy0 = 96 + 22;
    dl->AddRectFilled(v.pt(cx, cy0), v.pt(cx + cw, cy0 + 46 + 128), alpha(PANEL, pop));
    // the sender's card: its title bar in the sender's theme
    const Friend* sender = find(m.from.xuid);
    const ThemeDef& own = theme_preset(sender ? sender->theme : m.from.theme);
    dl->AddRectFilled(v.pt(cx, cy0), v.pt(cx + cw, cy0 + 46), alpha(own.accent, pop));
    ImFont* bf = a.text_bold ? a.text_bold : a.text;
    ImVec2 np = v.pt(cx + 16, cy0 + 23);
    text_fit(dl, bf, a.bold_m, v.sz(26), np.x, np.y, v.sz(cw - 32), alpha(own.ink, pop), m.from.tag);
    player_pic(dl, a, a.pic(m.from.xuid), m.from.xuid, v.pt(cx, cy0 + 46), v.pt(cx + 128, cy0 + 46 + 128), pop);
    const Friend* live = find(m.from.xuid);
    const Friend& from = live ? *live : m.from;
    std::string zone = from.state == Friend::Playing ? (lobby_words(from).empty() ? activity::game_name(from.act_game) : lobby_words(from)) : from.state == Friend::Online ? "Online" : "Offline";
    std::string facts[3][2] = {{"Club", from.club.empty() ? "-" : from.club}, {"Level", from.level > 0 ? std::to_string(from.level) : "-"}, {"Zone", zone}};
    for (int i = 0; i < 3; i++) {
        float fy = cy0 + 46 + 64 + (i - 1) * 31.2f;
        ImVec2 l = v.pt(cx + 128 + 16, fy), r = v.pt(cx + cw - 16, fy);
        text_mid(dl, a.text, a.text_m, v.sz(21), l.x, l.y, alpha(WHITE, pop), facts[i][0].c_str());
        text_mid(dl, a.text, a.text_m, v.sz(21), r.x, r.y, alpha(WHITE, pop), facts[i][1].c_str(), true);
    }
    float my2 = cy0 + 46 + 128 + 30;
    ImVec2 mi = v.pt(rx + 32 + 15, my2 + 16);
    icon_mid(dl, a, v.sz(30), mi.x, mi.y, alpha(MUTED, pop), I_MAIL);
    ImVec2 mt = v.pt(rx + 32 + 40, my2 + 16);
    text_mid(dl, a.text, a.text_m, v.sz(24), mt.x, mt.y, alpha(MUTED, pop), "Message Text");
    // the 360's wording: "%1 invites you to play %2. %3" with what the sender added after it
    std::string body = m.kind == MessageItem::GameInvite      ? m.from.tag + " invites you to play Forza Horizon 2."
                       : m.kind == MessageItem::FriendRequest ? m.from.tag + " wants to be your friend."
                                                              : m.text;
    dl->PushClipRect(v.pt(rx, 96), v.pt(rx + 431, 607), true);
    float used = wrapped(dl, a, v, 24, 1.35f, rx + 32, my2 + 40, 431 - 64, alpha(WHITE, pop), body);
    if (m.kind == MessageItem::GameInvite && !m.text.empty()) wrapped(dl, a, v, 22, 1.35f, rx + 32, my2 + 40 + used + 8, 431 - 64, alpha(MUTED, pop), m.text);
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
}



// ---- messages.cpp
// Artboard 3: the types on the left (88-unit rows with their icons), what the highlighted one is on the right (the 360's words).
void Guide::draw_create_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Create New", title_op);
    float x = L + slide;
    dl->AddRectFilled(v.pt(x, 96), v.pt(x + 431, 607), alpha(PANEL, pop));
    std::vector<Opt> opts = create_options();
    enc_option_list(dl, a, v, x, 96, 431, 88, 24, 22, opts, new_row_, new_bar_.value(now), pop, 48, 52, 20);
    dl->AddRectFilled(v.pt(x + 431, 96), v.pt(x + W, 607), alpha(PANE, pop));
    const char* words[3] = {"Send a message to one or more people.", "Invite others to play a game.", "Ask another player to join your friends list."};
    if (new_row_ >= 0 && new_row_ < int(opts.size()))
        wrapped(dl, a, v, 24, 1.4f, x + 431 + 34, 96 + 30, 431 - 68, alpha(WHITE, pop), words[opts[new_row_].cmd]);
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
}



// ---- messages.cpp
// Artboard 4's list: six 69-unit rows, a 55-unit foot with the place in the list. One player (Select Gamertag), or ticks (Edit Recipients).
void Guide::draw_pick_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    const GamePick& g = game_pick_;
    bool one = g.max <= 1, full = g.on && !one && g.chosen.size() >= g.max;
    auto ticked = [&](uint64_t xuid) { return std::find(g.chosen.begin(), g.chosen.end(), xuid) != g.chosen.end(); };
    // a row that cannot be chosen: a game invite to someone already in the game; the game's list once it is full
    auto grey = [&](const Friend& f) { return g.on ? full && !ticked(f.xuid) : draft_.kind == Draft::GameInvite && same_game(f, social_.me); };
    bool ticks = g.on ? !one : pick_many_;
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, g.on && !g.prompt.empty() ? g.prompt.c_str() : ticks && !g.on ? "Edit Recipients" : "Select Gamertag", title_op);
    float x = L + slide;
    std::vector<const Friend*> rows = pick_rows();
    int n = int(rows.size());
    ImVec2 p0 = v.pt(x, 96), p1 = v.pt(x + W, 552);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->PushClipRect(p0, p1, true);
    if (!n) {
        const char* why = !social_.session ? signed_out_text(social_) : !social_.loaded && !social_.error.empty() ? "Server unavailable" : g.on ? "" : social_.loaded ? "No friends" : "";
        float ww = a.text->CalcTextSizeA(22, FLT_MAX, 0, why).x;
        ImVec2 c = v.pt(x + (W - ww) / 2, 324);
        text_mid(dl, a.text, a.text_m, v.sz(22), c.x, c.y, alpha(MUTED, pop), why);
    } else {
        bool grey_focus = pick_.row < n && grey(*rows[pick_.row]);
        if (!grey_focus) {
            float by = 96 + pick_.bar.value(now) * 69;
            ImVec2 b0 = v.pt(x, by), b1 = v.pt(x + W, by + 69);
            dl->AddRectFilled(b0, b1, alpha(ACCENT, pop));
            dl->AddLine(ImVec2(b0.x, b1.y - v.sz(0.5f)), ImVec2(b1.x, b1.y - v.sz(0.5f)), alpha(DARK, pop), v.sz(1));
        }
        for (int i = pick_.top; i < std::min(n, pick_.top + PICK_ROWS); i++) {
            const Friend& f = *rows[i];
            hit(Hit::Row, v.pt(x, 96 + (i - pick_.top) * 69), v.pt(x + W, 96 + (i - pick_.top + 1) * 69), i - pick_.row);
            bool greyed = grey(f);
            int check = -1;
            if (ticks) {
                check = g.on && ticked(f.xuid);
                for (const Friend& t : draft_.to) check |= t.xuid == f.xuid;
            }
            player_row(dl, a, origin, s, zoom, x, 96 + (i - pick_.top) * 69, f, g.on ? relation(f.xuid) : Relation::Friend, i == pick_.row && !greyed, greyed,
                       check, pop);
        }
    }
    dl->PopClipRect();
    ImVec2 f0 = v.pt(x, 552), f1 = v.pt(x + W, 607);
    dl->AddRectFilled(f0, f1, alpha(PANEL, pop));
    dl->AddLine(ImVec2(f0.x, f0.y + v.sz(0.5f)), ImVec2(f1.x, f0.y + v.sz(0.5f)), alpha(LINE, pop), v.sz(1));
    ImVec2 fr = v.pt(x + W - 30, 579.5f);
    icon_mid(dl, a, v.sz(28), fr.x - v.sz(14), fr.y, alpha(pick_.top + PICK_ROWS < n ? MUTED : DISABLED, pop), I_EXPAND_MORE);
    icon_mid(dl, a, v.sz(28), fr.x - v.sz(42), fr.y, alpha(pick_.top > 0 ? MUTED : DISABLED, pop), I_EXPAND_LESS);
    char count[32];
    snprintf(count, sizeof count, "%d of %d", n ? pick_.row + 1 : 0, n);
    text_mid(dl, a.text, a.text_m, v.sz(20), fr.x - v.sz(64), fr.y, alpha(MUTED, pop), count, true);
    if (g.on && !one && g.chosen.size() >= std::max(1u, g.min)) {
        const Hint hints[] = {{"A", "Select", RING_A}, {"X", "Done", RING_X}, {"B", "Back", RING_B}};
        enc_hint_bar(dl, a, v, L + 27, 617, hints, 3, op);
    } else {
        const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
        enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
    }
}



// ---- messages.cpp
// Artboard 4's compose: the options on the left (76-unit rows with their icons), who it goes to and what it says on the right.
void Guide::draw_compose_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    const Draft& d = draft_;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, d.kind == Draft::GameInvite ? "Game Invite" : d.kind == Draft::FriendRequest ? "Friend Request" : "Message", title_op);
    float x = L + slide;
    dl->AddRectFilled(v.pt(x, 96), v.pt(x + 431, 607), alpha(PANEL, pop));
    enc_option_list(dl, a, v, x, 96, 431, 76, 24, 24, draft_options(), draft_row_, draft_bar_.value(now), pop, 40, 44, 20);
    float rx = x + 431;
    dl->AddRectFilled(v.pt(rx, 96), v.pt(rx + 431, 607), alpha(PANE, pop));
    dl->PushClipRect(v.pt(rx, 96), v.pt(rx + 431, 607), true);
    ImVec2 tp = v.pt(rx + 32, 96 + 30 + 13);
    text_mid(dl, a.text, a.text_m, v.sz(22), tp.x, tp.y, alpha(MUTED, pop), "To:");
    std::string to = d.gamertag;
    if (d.kind != Draft::FriendRequest) {
        to.clear();
        for (size_t i = 0; i < d.to.size(); i++) to += (i ? ", " : "") + d.to[i].tag;
    }
    float y = 96 + 30 + 26 + 6;
    y += wrapped(dl, a, v, 26, 1.2f, rx + 32, y, 431 - 64, alpha(WHITE, pop), to);
    if (d.kind != Draft::FriendRequest) {
        y += 40;
        ImVec2 mi = v.pt(rx + 32 + 14, y + 14), ml = v.pt(rx + 32 + 38, y + 14);
        icon_mid(dl, a, v.sz(28), mi.x, mi.y, alpha(MUTED, pop), I_MAIL);
        text_mid(dl, a.text, a.text_m, v.sz(22), ml.x, ml.y, alpha(MUTED, pop), "Message Text:");
        y += 28 + 6;
        // a game invite reads as the 360's did, with the player's own words after it
        if (d.kind == Draft::GameInvite) y += wrapped(dl, a, v, 24, 1.35f, rx + 32, y, 431 - 64, alpha(WHITE, pop), gamertag + " invites you to play Forza Horizon 2.") + 8;
        if (!d.text.empty()) wrapped(dl, a, v, d.kind == Draft::GameInvite ? 22 : 24, 1.35f, rx + 32, y, 431 - 64, alpha(d.kind == Draft::GameInvite ? MUTED : WHITE, pop), d.text);
    }
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
}



// ---- messages.cpp
// Artboard 6: the prompt, the count and the text field (168 units), then the keys.
void Guide::draw_keyboard_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    bool tag = keys_.purpose == Keys::Gamertag;
    static const char* field_title[4] = {"Motto", "Name", "Location", "Bio"};
    static const char* field_prompt[4] = {"Enter your motto.", "Enter your name.", "Enter your location.", "Enter your bio."};
    int field = keys_.purpose == Keys::Field ? std::clamp(keys_.field, 0, 3) : -1;
    bool game = keys_.purpose == Keys::Game;
    draw_header_encore(dl, a, origin, s, zoom, op, L, W,
                game ? (game_title_.empty() ? "Keyboard" : game_title_.c_str()) : field >= 0 ? field_title[field] : tag ? "Enter Gamertag" : "Add Text", title_op);
    float x = L + slide;
    dl->AddRectFilled(v.pt(x, 96), v.pt(x + W, 264), alpha(PANE, pop));
    ImVec2 pp = v.pt(x + 26, 96 + 22 + 14), cp = v.pt(x + W - 26, 96 + 22 + 14);
    text_mid(dl, a.text, a.text_m, v.sz(22), pp.x, pp.y, alpha(MUTED, pop), game ? game_description_.c_str() : field >= 0 ? field_prompt[field] : tag ? "Enter a recipient's gamertag." : "Enter your message.");
    char count[32];
    snprintf(count, sizeof count, "%d / %d", int(keys_.text.size()), int(keys_.max));
    text_mid(dl, a.text, a.text_m, v.sz(22), cp.x, cp.y, alpha(MUTED, pop), count, true);
    // the field: 52 units high at the pane's foot; the caret is a 3x30 accent bar; text longer than the field keeps the caret in view
    float fy = 264 - 22 - 52, fx = x + 26, fw = W - 52;
    ImVec2 f0 = v.pt(fx, fy), f1 = v.pt(fx + fw, fy + 52);
    dl->AddRectFilled(f0, f1, alpha(LINE, pop));
    std::string before = utf8(keys_.text.substr(0, keys_.caret)), after = utf8(keys_.text.substr(keys_.caret));
    float bw = a.text->CalcTextSizeA(22, FLT_MAX, 0, before.c_str()).x, room = fw - 32 - 3;
    float shift = bw > room ? bw - room : 0;
    dl->PushClipRect(v.pt(fx + 16, fy), v.pt(fx + fw - 16, fy + 52), true);
    ImVec2 tp = v.pt(fx + 16 - shift, fy + 26);
    text_mid(dl, a.text, a.text_m, v.sz(22), tp.x, tp.y, alpha(WHITE, pop), before.c_str());
    ImVec2 c0 = v.pt(fx + 16 - shift + bw, fy + 11), c1 = v.pt(fx + 16 - shift + bw + 3, fy + 41);
    dl->AddRectFilled(c0, c1, alpha(ACCENT, pop));
    ImVec2 ap = v.pt(fx + 16 - shift + bw + 3, fy + 26);
    text_mid(dl, a.text, a.text_m, v.sz(22), ap.x, ap.y, alpha(WHITE, pop), after.c_str());
    dl->PopClipRect();

    dl->AddRectFilled(v.pt(x, 264), v.pt(x + W, 607), alpha(PANEL, pop));
    KeyGrid g{x + 26, 264 + 20, (W - 52 - 2 * 116 - 11 * 5) / 10};
    std::vector<Key> keys = keyboard();
    ImFont* bf = a.text_bold ? a.text_bold : a.text;
    (void)bf;
    for (int i = 0; i < int(keys.size()); i++) {
        const Key& k = keys[i];
        bool on = i == keys_.focus;
        ImVec2 c0x = g.at(k.col), c1x = g.at(k.col + k.cols - 1);
        float kx = c0x.x, kw = c1x.x + c1x.y - c0x.x, ky = g.y0 + k.row * 59, kh = k.rows * 54 + (k.rows - 1) * 5;
        ImVec2 k0 = v.pt(kx, ky), k1 = v.pt(kx + kw, ky + kh);
        dl->AddRectFilled(k0, k1, alpha(on ? ACCENT : k.lit ? DARK : KEY, pop));
        dl->AddRect(ImVec2(k0.x + v.sz(0.5f), k0.y + v.sz(0.5f)), ImVec2(k1.x - v.sz(0.5f), k1.y - v.sz(0.5f)), alpha(on || k.lit ? ACCENT : KEY_LINE, pop), 0, 0, v.sz(1));
        float cx = kx + kw / 2, cy = ky + kh / 2;
        float lw = a.text->CalcTextSizeA(k.size, FLT_MAX, 0, k.label.c_str()).x;
        if (k.side) {
            // a column: the badge or the icon over the word, 6 apart, centred
            float top_h = k.icon ? 28.0f : 22.0f, total = top_h + 6 + k.size * 1.2f, ty = cy - total / 2;
            if (k.icon) {
                ImVec2 ip = v.pt(cx, ty + 14);
                icon_mid(dl, a, v.sz(28), ip.x, ip.y, alpha(WHITE, pop), k.icon);
            } else {
                ImVec2 bp = v.pt(cx - k.badge_w / 2, ty + 11);
                badge(dl, a, k.badge.c_str(), k.badge_col, bp.x, bp.y, v.sz(1), pop, k.badge_w, k.badge_r);
            }
            ImVec2 lp = v.pt(cx - lw / 2, ty + top_h + 6 + k.size * 0.6f);
            text_mid(dl, a.text, a.text_m, v.sz(k.size), lp.x, lp.y, alpha(WHITE, pop), k.label.c_str());
        } else if (k.wide) {
            // Backspace, Space: the badge then the word, from the left, 10 in and 10 apart
            ImVec2 bp = v.pt(kx + 10, cy);
            float used = badge(dl, a, k.badge.c_str(), k.badge_col, bp.x, bp.y, v.sz(1), pop) / v.sz(1);
            ImVec2 lp = v.pt(kx + 10 + used + 10, cy);
            text_mid(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, alpha(WHITE, pop), k.label.c_str());
        } else {
            ImVec2 lp = v.pt(cx - lw / 2, cy);
            text_mid(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, alpha(WHITE, pop), k.label.c_str());
        }
    }
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
}



// ---- achievements.cpp
void Guide::draw_achievements_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    ImFont* bf = a.text_bold ? a.text_bold : a.text;
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Achievements", title_op);
    float x = L + slide;
    int n = int(ach_defs().size());

    // the game, its count and the Gamerscore earned in it
    dl->AddRectFilled(v.pt(x, 96), v.pt(x + W, 386), alpha(PANEL, pop));
    ImVec2 tp = v.pt(x + 27, 123);
    text_mid(dl, a.text, a.text_m, v.sz(22), tp.x, tp.y, alpha(WHITE, pop), "Forza Horizon 2");
    ImVec2 rp = v.pt(x + W - 30, 123);
    float left = g_score(dl, a, v, rp.x, rp.y, 22, alpha(WHITE, pop), ach_.gamerscore());
    char count[48];
    snprintf(count, sizeof count, "%d of %d Achievements", ach_.count(), n);
    text_mid(dl, a.text, a.text_m, v.sz(20), left - v.sz(22), rp.y, alpha(MUTED, pop), count, true);
    dl->AddLine(v.pt(x, 150), v.pt(x + W, 150), alpha(LINE, pop), v.sz(1));

    // the grid: three rows on screen, the rest scroll under them
    const float gx = x + (W - (COLS * TILE + (COLS - 1) * GAP)) / 2, gy = 150 + 14;
    int rows = (n + COLS - 1) / COLS;
    dl->PushClipRect(v.pt(x, gy - 5), v.pt(x + W, gy + ROWS * TILE + (ROWS - 1) * GAP + 5), true);
    for (int i = ach_top_ * COLS; i < std::min(n, (ach_top_ + ROWS) * COLS); i++) {
        float tx = gx + (i % COLS) * (TILE + GAP), ty = gy + (i / COLS - ach_top_) * (TILE + GAP);
        ImVec2 p0 = v.pt(tx, ty), p1 = v.pt(tx + TILE, ty + TILE);
        tile(dl, a, p0, p1, ach_.has(ach_defs()[i].id), pop);
        if (i == ach_focus_) dl->AddRect(ImVec2(p0.x - v.sz(2.5f), p0.y - v.sz(2.5f)), ImVec2(p1.x + v.sz(2.5f), p1.y + v.sz(2.5f)), alpha(WHITE, pop), 0, 0, v.sz(3));
    }
    dl->PopClipRect();
    ImVec2 up = v.pt(x + W - 20, gy + 84), down = v.pt(x + W - 20, gy + 124);
    icon_mid(dl, a, v.sz(28), up.x, up.y, alpha(ach_top_ > 0 ? MUTED : DISABLED, pop), I_EXPAND_LESS);
    icon_mid(dl, a, v.sz(28), down.x, down.y, alpha(ach_top_ + ROWS < rows ? MUTED : DISABLED, pop), I_EXPAND_MORE);

    // the focused achievement: its tile, name, date (when unlocked), points and description
    dl->AddRectFilled(v.pt(x, 386), v.pt(x + W, 607), alpha(PANE, pop));
    if (ach_focus_ >= 0 && ach_focus_ < n) {
        const AchDef& d = ach_defs()[ach_focus_];
        bool got = ach_.has(d.id);
        const float y0 = 386 + 24, tx = x + 27, side = 96, ix = tx + side + 22, right = x + W - 30;
        tile(dl, a, v.pt(tx, y0), v.pt(tx + side, y0 + side), got, pop);
        float name_w = right - ix;
        if (got) {
            std::string date = ach_date(ach_.when.at(d.id));
            if (!date.empty()) {
                ImVec2 dp = v.pt(right, y0 + 16);
                text_mid(dl, a.text, a.text_m, v.sz(20), dp.x, dp.y, alpha(WHITE, pop), date.c_str(), true);
                name_w -= a.text->CalcTextSizeA(20, FLT_MAX, 0, date.c_str()).x + 20;
            }
        }
        ImVec2 np = v.pt(ix, y0 + 16);
        text_fit(dl, bf, a.bold_m, v.sz(26), np.x, np.y, v.sz(name_w), alpha(WHITE, pop), d.name);
        // points: the mark, then the number
        ImVec2 gp = v.pt(ix + 11, y0 + 52);
        g_mark(dl, a, gp.x, gp.y, v.sz(22), alpha(got ? WHITE : MUTED, pop));
        char pts[16];
        snprintf(pts, sizeof pts, "%d", d.g);
        text_mid(dl, a.text, a.text_m, v.sz(22), gp.x + v.sz(11 + 8), gp.y, alpha(got ? WHITE : MUTED, pop), pts);
        wrapped(dl, a, v, 21, 1.35f, ix, y0 + 76, right - ix, alpha(MUTED, pop), d.desc);
    }
    const Hint hints[] = {{"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 1, op);
}



// ---- achievements.cpp
void Guide::draw_compare_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Compare Games", title_op);
    float x = L + slide;
    int n = int(ach_defs().size());
    auto it = social_.ach_of.find(cmp_.xuid);
    const AchUnlocks* theirs = it == social_.ach_of.end() ? nullptr : &it->second;  // null until the server answered

    // the two players: this one at the left, the other at the right, as their marks in the rows below
    dl->AddRectFilled(v.pt(x, 96), v.pt(x + W, 164), alpha(PANEL, pop));
    player_pic(dl, a, a.gamerpic, social_.me.xuid, v.pt(x + 14, 106), v.pt(x + 62, 154), pop);
    ImVec2 mn = v.pt(x + 74, 118), mg = v.pt(x + 74 + 10, 142);
    text_fit(dl, a.text, a.text_m, v.sz(20), mn.x, mn.y, v.sz(250), alpha(WHITE, pop), gamertag);
    g_mark(dl, a, mg.x, mg.y, v.sz(20), alpha(MUTED, pop));
    char mine[16];
    snprintf(mine, sizeof mine, "%d", ach_.gamerscore());
    text_mid(dl, a.text, a.text_m, v.sz(20), mg.x + v.sz(10 + 7), mg.y, alpha(MUTED, pop), mine);
    player_pic(dl, a, a.pic(cmp_.xuid), cmp_.xuid, v.pt(x + W - 62, 106), v.pt(x + W - 14, 154), pop);
    ImVec2 tn = v.pt(x + W - 74, 118), tg = v.pt(x + W - 74, 142);
    float tw = a.text->CalcTextSizeA(20, FLT_MAX, 0, cmp_.tag.c_str()).x;
    if (tw <= 250) text_mid(dl, a.text, a.text_m, v.sz(20), tn.x, tn.y, alpha(WHITE, pop), cmp_.tag.c_str(), true);
    else text_fit(dl, a.text, a.text_m, v.sz(20), tn.x - v.sz(250), tn.y, v.sz(250), alpha(WHITE, pop), cmp_.tag);
    int their_score = theirs ? theirs->gamerscore() : cmp_.gamerscore;
    if (their_score >= 0) g_score(dl, a, v, tg.x, tg.y, 20, alpha(MUTED, pop), their_score);
    float gw = a.text->CalcTextSizeA(20, FLT_MAX, 0, "Forza Horizon 2").x;
    ImVec2 gp = v.pt(x + (W - gw) / 2, 130);
    text_mid(dl, a.text, a.text_m, v.sz(20), gp.x, gp.y, alpha(MUTED, pop), "Forza Horizon 2");

    // the achievements: tile, name over description, then this player's mark and the other's
    const float top = 164, RH = 69, col_me = W - 112, col_them = W - 44;
    ImVec2 p0 = v.pt(x, top), p1 = v.pt(x + W, top + CMP_ROWS * RH);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->AddLine(v.pt(x, top), v.pt(x + W, top), alpha(LINE, pop), v.sz(1));
    dl->PushClipRect(p0, p1, true);
    float by = top + cmp_list_.bar.value(now) * RH;
    dl->AddRectFilled(v.pt(x, by), v.pt(x + W, by + RH), alpha(ACCENT, pop));
    for (int i = cmp_list_.top; i < std::min(n, cmp_list_.top + CMP_ROWS); i++) {
        const AchDef& d = ach_defs()[i];
        float y = top + (i - cmp_list_.top) * RH, cy = y + RH / 2;
        hit(Hit::Row, v.pt(x, y), v.pt(x + W, y + RH), i - cmp_list_.row);
        bool foc = i == cmp_list_.row, got_me = ach_.has(d.id), got_them = theirs && theirs->has(d.id);
        if (!foc) dl->AddLine(v.pt(x, y + RH - 0.5f), v.pt(x + W, y + RH - 0.5f), alpha(LINE, pop), v.sz(1));
        ImVec2 t0 = v.pt(x + 12, y + 10.5f), t1 = v.pt(x + 60, y + 58.5f);
        dl->AddRectFilled(t0, t1, alpha(foc ? DARK : RAISED, pop));
        icon_mid(dl, a, v.sz(28), (t0.x + t1.x) * 0.5f, (t0.y + t1.y) * 0.5f, alpha(got_me || got_them ? WHITE : DISABLED, pop), I_TROPHY);
        ImVec2 n0 = v.pt(x + 74, cy - 13), n1 = v.pt(x + 74, cy + 14.15f);
        float room = col_me - 74 - 40;
        text_fit(dl, a.text, a.text_m, v.sz(22), n0.x, n0.y, v.sz(room), alpha(WHITE, pop), d.name);
        text_fit(dl, a.text, a.text_m, v.sz(18), n1.x, n1.y, v.sz(room), alpha(foc ? INK : MUTED2, pop), d.desc);
        auto mark = [&](float cx, bool got) {
            ImVec2 c = v.pt(x + cx, cy);
            icon_mid(dl, a, v.sz(got ? 30 : 24), c.x, c.y, alpha(got ? (foc ? INK : BRIGHT) : (foc ? DARK : DISABLED), pop), got ? I_CHECK : I_LOCK);
        };
        mark(col_me, got_me);
        if (theirs) mark(col_them, got_them);
    }
    dl->PopClipRect();
    ImVec2 f0 = v.pt(x, top + CMP_ROWS * RH), f1 = v.pt(x + W, 607);
    dl->AddRectFilled(f0, f1, alpha(PANEL, pop));
    dl->AddLine(ImVec2(f0.x, f0.y + v.sz(0.5f)), ImVec2(f1.x, f0.y + v.sz(0.5f)), alpha(LINE, pop), v.sz(1));
    ImVec2 fr = v.pt(x + W - 30, (top + CMP_ROWS * RH + 607) / 2);
    icon_mid(dl, a, v.sz(24), fr.x - v.sz(12), fr.y, alpha(cmp_list_.top + CMP_ROWS < n ? MUTED : DISABLED, pop), I_EXPAND_MORE);
    icon_mid(dl, a, v.sz(24), fr.x - v.sz(36), fr.y, alpha(cmp_list_.top > 0 ? MUTED : DISABLED, pop), I_EXPAND_LESS);
    char count[32];
    snprintf(count, sizeof count, "%d of %d", cmp_list_.row + 1, n);
    text_mid(dl, a.text, a.text_m, v.sz(18), fr.x - v.sz(56), fr.y, alpha(MUTED, pop), count, true);
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
}



// ---- achievements.cpp
void Guide::draw_ach_detail_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    ImFont* bf = a.text_bold ? a.text_bold : a.text;
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Compare Games", title_op);
    float x = L + slide;
    dl->AddRectFilled(v.pt(x, 96), v.pt(x + W, 607), alpha(PANEL, pop));
    if (ach_detail_ >= 0 && ach_detail_ < int(ach_defs().size())) {
        const AchDef& d = ach_defs()[ach_detail_];
        auto it = social_.ach_of.find(cmp_.xuid);
        bool got = ach_.has(d.id) || (it != social_.ach_of.end() && it->second.has(d.id));
        const float y0 = 96 + 27, tx = x + 27, side = 96, ix = tx + side + 22, right = x + W - 30;
        tile(dl, a, v.pt(tx, y0), v.pt(tx + side, y0 + side), got, pop);
        ImVec2 np = v.pt(ix, y0 + 30);
        text_fit(dl, bf, a.bold_m, v.sz(26), np.x, np.y, v.sz(right - ix), alpha(WHITE, pop), d.name);
        ImVec2 gp = v.pt(ix + 11, y0 + 68);
        g_mark(dl, a, gp.x, gp.y, v.sz(22), alpha(WHITE, pop));
        char pts[16];
        snprintf(pts, sizeof pts, "%d", d.g);
        text_mid(dl, a.text, a.text_m, v.sz(22), gp.x + v.sz(11 + 8), gp.y, alpha(WHITE, pop), pts);
        ImVec2 lp = v.pt(tx, y0 + side + 38);
        text_mid(dl, a.text, a.text_m, v.sz(18), lp.x, lp.y, alpha(MUTED, pop), "Achievement Description");
        wrapped(dl, a, v, 22, 1.4f, tx, y0 + side + 60, W - 54, alpha(WHITE, pop), d.desc);
    }
    const Hint hints[] = {{"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 1, op);
}



// ---- theme_page.cpp
void Guide::draw_theme_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Theme", title_op);
    float x = L + slide;

    const char* names[2] = {"Themes", "Plastic"};
    for (int t = 0; t < 2; t++) {
        bool on = t == theme_tab_;
        float tx = x + t * 431;
        dl->AddRectFilled(v.pt(tx, 96), v.pt(tx + 431, 152), alpha(on ? PANEL : TAB, pop));
        float lw = a.text->CalcTextSizeA(24, FLT_MAX, 0, names[t]).x;
        ImVec2 lp = v.pt(on ? tx + 30 : tx + (431 - lw) / 2, 124);
        text_mid(dl, a.text, a.text_m, v.sz(24), lp.x, lp.y, alpha(on ? WHITE : TAB_TEXT, pop), names[t]);
    }
    ImVec2 p0 = v.pt(x, 152), p1 = v.pt(x + W, 607);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->PushClipRect(p0, p1, true);

    // the themes (they slide in when the tab changes), each with its saturated, bright and dark squares at the row's end
    float te = ease_look(std::clamp(float((now - theme_at_) / look_secs(0.26f)), 0.0f, 1.0f));
    float ox = x + (1 - te) * 110 * theme_dir_, oop = pop * te;
    std::vector<std::string> keys = theme_keys(theme_tab_);
    std::vector<Opt> opts;
    for (const std::string& k : keys) opts.push_back({theme_name(k), 0, true, 0});
    const float RH = 50, TOP = 156;
    dl->PushClipRect(v.pt(x, 152), v.pt(x + 431, 607), true);
    enc_option_list(dl, a, v, ox, TOP, 431, RH, 23, 30, opts, theme_row_[theme_tab_], theme_bar_.value(now), oop);
    for (size_t i = 0; i < keys.size(); i++) {
        const ThemeDef& t = theme_preset(keys[i]);
        float cy = TOP + i * RH + RH * 0.5f, sx = ox + 431 - 30 - 3 * 22 - 2 * 6;
        ImU32 sw[3] = {t.accent, t.bright, t.dark};
        for (int k = 0; k < 3; k++) {
            ImVec2 q0 = v.pt(sx + k * 28, cy - 11), q1 = v.pt(sx + k * 28 + 22, cy + 11);
            dl->AddRectFilled(q0, q1, alpha(sw[k], oop));
            if (k == 2) dl->AddRect(q0, q1, alpha(LINE, oop), 0, 0, v.sz(1));
        }
    }
    dl->PopClipRect();

    // the player's own card, in the theme in focus
    Friend me = social_.me;
    if (me.tag.empty()) me.tag = gamertag;
    profile_side_encore(dl, a, origin, s, zoom, x, 152, me, false, pop, pop);
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}, {"LB", nullptr, MUTED3}, {"RB", "Switch", MUTED3}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 4, op);
}



// ---- voice_page.cpp
void Guide::draw_voice_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const float L = ENC_PAGE_L, W = ENC_PAGE_W;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    draw_header_encore(dl, a, origin, s, zoom, op, L, W, "Voice", title_op);
    float x = L + slide;
    ImVec2 p0 = v.pt(x, 96), p1 = v.pt(x + W, 607);
    dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    dl->PushClipRect(p0, p1, true);
    const float RH = 56, TOP = 100;
    std::vector<Opt> opts = {{"Microphone", 0, true, I_MIC}, {"Voice Chat", 0, true, I_CHAT}, {"Volume", 0, true, I_VOLUME}};
    enc_option_list(dl, a, v, x, TOP, W, RH, 24, 27, opts, voice_row_, voice_bar_.value(now), pop, 30, 34, 14);
    for (int i = 0; i < 3; i++) {
        float cy = TOP + i * RH + RH * 0.5f;
        ImU32 fg = alpha(i == voice_row_ ? INK : WHITE, pop);
        if (i < 2) {
            bool on = i == 0 ? voice_mic_ : voice_chat_;
            ImVec2 tp = v.pt(x + W - 27, cy);
            text_mid(dl, a.text, a.text_m, v.sz(24), tp.x, tp.y, on ? fg : alpha(i == voice_row_ ? INK : MUTED2, pop), on ? "On" : "Off", true);
        } else {
            // five steps, the ones up to the level filled
            for (int k = 0; k < 5; k++) {
                float bx = x + W - 27 - (5 - k) * 22.0f, bh = 10.0f + k * 5.0f;
                ImVec2 b0 = v.pt(bx, cy + 15 - bh), b1 = v.pt(bx + 14, cy + 15);
                if (k <= voice_volume_) dl->AddRectFilled(b0, b1, fg);
                else dl->AddRect(b0, b1, alpha(i == voice_row_ ? INK : MUTED2, pop * 0.7f), 0, 0, v.sz(1));
            }
        }
    }
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
    enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
}

// ---- community.cpp
// The right half of a profile screen, from y top down to the panel's foot: the card (name and level on the accent, the picture, the
// facts) and under it the gamer pane (what they play, their presence) or the personal pane (Motto, Name, Location, Bio).
void Guide::profile_side_encore(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float x, float top, const Friend& p, bool personal,
                         float pop, float fade) const {
    View v{origin, s, zoom};
    ImFont* bf = a.text_bold ? a.text_bold : a.text;
    bool me = p.xuid && p.xuid == social_.me.xuid;
    float cx = x + 431 + 14, cw = 431 - 28, cy0 = top + 14;
    dl->AddRectFilled(v.pt(cx, cy0), v.pt(cx + cw, cy0 + 46 + 112), alpha(RAISED, pop));
    // the title bar in the card owner's theme (the player's own: the one in use, which the Theme screen previews)
    const ThemeDef& own = theme_preset(p.theme);
    ImU32 bar_col = me ? ACCENT : own.accent, ink = me ? INK : own.ink;
    dl->AddRectFilled(v.pt(cx, cy0), v.pt(cx + cw, cy0 + 46), alpha(bar_col, pop));
    float name_w = cw - 16 - 14;
    if (p.level > 0) {
        std::string lv = std::to_string(p.level);
        float lw = bf->CalcTextSizeA(32, FLT_MAX, 0, lv.c_str()).x, tw = bf->CalcTextSizeA(13, FLT_MAX, 0, "LVL").x;
        ImVec2 lp = v.pt(cx + cw - 14, cy0 + 23), tp = v.pt(cx + cw - 14 - lw - 12, cy0 + 23);
        text_mid(dl, bf, a.bold_m, v.sz(32), lp.x, lp.y, alpha(ink, pop), lv.c_str(), true);
        text_mid(dl, bf, a.bold_m, v.sz(13), tp.x, tp.y, alpha(ink, pop * 0.85f), "LVL", true);
        name_w -= lw + 12 + tw + 12;
    }
    ImVec2 np = v.pt(cx + 16, cy0 + 23);
    text_fit(dl, bf, a.bold_m, v.sz(25), np.x, np.y, v.sz(name_w), alpha(ink, pop), p.tag);
    player_pic(dl, a, me ? a.gamerpic : a.pic(p.xuid), p.xuid, v.pt(cx, cy0 + 46), v.pt(cx + 112, cy0 + 46 + 112), pop);
    std::vector<std::pair<std::string, std::string>> facts = {{"Club", p.club.empty() ? "-" : p.club}};
    // Gamerscore, as on the 360's gamercard: this player's from the Achievements mod's file, another player's from the server
    int score = me && ach_.known ? ach_.gamerscore() : p.gamerscore;
    if (score >= 0) facts.push_back({"Gamerscore", std::to_string(score)});
    if (!p.name.empty() && !personal) facts.push_back({"Name", p.name});
    float fh = 28.0f * facts.size() + 4.0f * (facts.size() - 1), fy = cy0 + 46 + (112 - fh) / 2 + 14;
    for (size_t i = 0; i < facts.size(); i++) {
        ImVec2 l = v.pt(cx + 112 + 16, fy + i * 32), r = v.pt(cx + cw - 16, fy + i * 32);
        text_mid(dl, a.text, a.text_m, v.sz(21), l.x, l.y, alpha(WHITE, pop), facts[i].first.c_str());
        float lw = a.text->CalcTextSizeA(21, FLT_MAX, 0, facts[i].first.c_str()).x;
        std::string val = facts[i].second;
        float vw = a.text->CalcTextSizeA(21, FLT_MAX, 0, val.c_str()).x, room = cw - 112 - 32 - lw - 12;
        if (vw <= room) text_mid(dl, a.text, a.text_m, v.sz(21), r.x, r.y, alpha(WHITE, pop), val.c_str(), true);
        else text_fit(dl, a.text, a.text_m, v.sz(21), l.x + v.sz(lw + 12), l.y, v.sz(room), alpha(WHITE, pop), val);
    }

    float py = cy0 + 46 + 112 + 14, pb = 607 - 14;
    dl->AddRectFilled(v.pt(cx, py), v.pt(cx + cw, pb), alpha(PANE, pop));
    dl->PushClipRect(v.pt(cx, py), v.pt(cx + cw, pb), true);
    float ix = cx + 20, iw = cw - 40;
    if (p.tag.empty()) {
        // a player the server is still being asked about: nothing is claimed about them yet
    } else if (!personal) {
        float y = py + 16;
        if (!p.location.empty()) {
            ImVec2 lp = v.pt(ix, y + 14);
            text_fit(dl, a.text, a.text_m, v.sz(22), lp.x, lp.y, v.sz(iw), alpha(WHITE, fade), p.location);
            y += 28 + 16;
        }
        if (p.state == Friend::Playing) {
            // what they are playing: the accent circle, the game, where in it
            ImVec2 c = v.pt(ix + 26, y + 26);
            dl->AddCircleFilled(c, v.sz(26), alpha(ACCENT, fade), 48);
            icon_mid(dl, a, v.sz(30), c.x, c.y, alpha(WHITE, fade), I_CAR);
            std::string where = !me && same_game(p, social_.me) ? "In Your Game" : lobby_words(p);
            ImVec2 g0 = v.pt(ix + 52 + 14, where.empty() ? y + 26 : y + 14), g1 = v.pt(ix + 52 + 14, y + 39);
            text_fit(dl, a.text, a.text_m, v.sz(21), g0.x, g0.y, v.sz(iw - 66), alpha(WHITE, fade), "Forza Horizon 2");
            if (!where.empty()) text_fit(dl, a.text, a.text_m, v.sz(17), g1.x, g1.y, v.sz(iw - 66), alpha(MUTED, fade), where);
        }
        // presence, at the pane's foot
        bool on = p.state != Friend::Offline || me;
        std::string pres = on ? "Online" : p.last_seen >= 0 ? ago(p.last_seen, "Last online ") : "Offline";
        std::string waiting = me ? "" : waiting_words(p, relation(p.xuid));
        if (!waiting.empty()) pres += ", " + waiting;
        ImVec2 ip = v.pt(ix + 12, pb - 16 - 13), tp = v.pt(ix + 32, pb - 16 - 13);
        icon_mid(dl, a, v.sz(24), ip.x, ip.y, alpha(on ? BRIGHT : OFFLINE, fade), I_PERSON);
        text_fit(dl, a.text, a.text_m, v.sz(22), tp.x, tp.y, v.sz(iw - 32), alpha(WHITE, fade), pres);
    } else {
        // a 15-unit label over 19-unit text; the 360's words when there is none
        const std::string* vals[4] = {&p.motto, &p.name, &p.location, &p.bio};
        const char* none[4] = {"(No motto)", "(No name)", "(No location)", "(No bio)"};
        float y = py + 14;
        for (int i = 0; i < 4; i++) {
            ImVec2 lp = v.pt(ix, y + 10);
            text_mid(dl, a.text, a.text_m, v.sz(15), lp.x, lp.y, alpha(MUTED, fade), FIELD_NAME[i]);
            y += 20;
            bool has = !vals[i]->empty();
            y += wrapped(dl, a, v, 19, 1.25f, ix, y, iw, alpha(has ? WHITE : MUTED2, fade), has ? *vals[i] : none[i]);
            y += 8;
        }
    }
    dl->PopClipRect();
}

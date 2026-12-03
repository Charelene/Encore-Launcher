// The Games page: over Encore's dash the Games blade's Achievements row leads here, to the list of the games the launcher knows: for each
// how many of its achievements the player has and the Gamerscore earned in it. A opens that game's list; a game with no achievements here
// says "Not available" and is greyed. It is the Xbox 360 dashboard's Achievements screen, GameShowcaseMeScene (gp\820_GameShowcaseMe.xur),
// whose list is a row per game in the 360's "list_twoline-icon_RightGS" look, 46 units high in the 360's 852 x 480 (69 in the canvas'
// units): the icon 40 square at (6, 3), the title and the line under it ("%1!u! of %2!u! Achievements") from x 51, the Gamerscore ending
// 38 from the row's right with the G mark after it (14 square, 17 from the edge), the chosen row lit and the scroll arrows at the list's
// foot. The colours, the focus and the text sizes are the Encore
// look's (the Community's player rows), the 360's only in its own layout.
#include <algorithm>
#include <cstdio>

#include "guide.h"
#include "port.h"
#include "ui.h"

using namespace ui;

namespace {

const float ROW_H = 69;     // a game's row (the 360's 46 x 1.5)
const float LIST_TOP = 96;  // the list starts at the panel's top (these pages have no tab strip)

// The Gamerscore mark: a ring with a G, d across, centred on (cx, cy).
void g_mark(ImDrawList* dl, const GuideAssets& a, float cx, float cy, float d, ImU32 col) {
    ImFont* f = a.text_bold ? a.text_bold : a.text;
    dl->AddCircle(ImVec2(cx, cy), d * 0.5f - d * 0.05f, col, 32, d * 0.1f);
    float size = d * 0.62f, w = text_w(f, size, "G");
    add_text(dl, f, size, ImVec2(cx - w * 0.5f, caps_top(a.bold_m, size, cy)), col, "G");
}

// A game's initials, for its icon's place when it has no logo ("Forza Horizon 2" is "FH2"): the first letter of each word, digits kept.
std::string initials(const std::string& name) {
    std::string out;
    bool start = true;
    for (char c : name) {
        if (c == ' ') {
            start = true;
        } else if (start) {
            out += char(toupper((unsigned char)c));
            start = false;
        } else if (c >= '0' && c <= '9') {
            out += c;
        }
    }
    return out;
}

}  // namespace

void Guide::set_games(const std::vector<GameEntry>& games) {
    games_ = games;
    fix_home_focus();  // the Achievements row is greyed without games
    if (open && page() == Page::Games) games_list_.clamp(int(games_.size()), GAME_ROWS);
}

void Guide::open_games(double now) {
    games_list_ = ListFocus();
    push(Page::Games, now);
}

// What the page says of a game: only Forza Horizon 2 has achievements (the Achievements mod's list, or the one the server keeps for the
// player: ach_), the others are "Not available".
Guide::GameAch Guide::game_ach(const GameEntry& g) const {
    GameAch r;
    r.line = "Not available";
    if (g.id == "fh2" && ach_.known) {
        char n[64];
        snprintf(n, sizeof n, "%d of %d Achievements", ach_.count(), int(ach_defs().size()));
        r.line = n, r.opens = true, r.score = ach_.gamerscore();
    }
    return r;
}

void Guide::handle_games(PadEvent e, std::vector<GuideRequest>& out, double now) {
    (void)out;
    const int n = int(games_.size());
    switch (e) {
    case PadEvent::Up:
    case PadEvent::Down:
        if (n) games_list_.move(e == PadEvent::Up ? -1 : 1, n, GAME_ROWS, now);  // (does not wrap, as the Guide's other lists)
        break;
    case PadEvent::B: pop(now); break;
    case PadEvent::A:
        // a game with no list: nothing (the row is greyed; the sound says so)
        if (games_list_.row >= 0 && games_list_.row < n && game_ach(games_[games_list_.row]).opens) {
            ach_focus_ = ach_top_ = 0;
            push(Page::Achievements, now);
        }
        break;
    default: break;
    }
}

void Guide::draw_games(ImDrawList* dl, const GuideAssets& a, ImVec2 origin, float s, float zoom, float op, double now) {
    View v{origin, s, zoom};
    const bool enc = ENCORE;
    const float L = enc ? 205 : PAGE_L, W = PAGE_W, bottom = enc ? 607 : PAGE_B;
    float slide, pop, title_op;
    page_motion(now, op, &slide, &pop, &title_op);
    const char* title = "Achievements";
    if (enc) draw_header_encore(dl, a, origin, s, zoom, op, L, W, title, title_op);
    else draw_header(dl, a, origin, s, zoom, op, title, title_op);
    const float x = L + slide;
    ImVec2 p0 = v.pt(x, LIST_TOP), p1 = v.pt(x + W, bottom);
    if (enc) dl->AddRectFilled(p0, p1, alpha(PANEL, pop));
    else panel_fill(dl, p0, p1, pop);
    dl->PushClipRect(p0, p1, true);
    const int n = int(games_.size());
    if (!n) {
        const char* why = "No games";
        float ww = text_w(a.text, 22, why);
        ImVec2 c = v.pt(x + (W - ww) / 2, (LIST_TOP + bottom) / 2);
        text_mid(dl, a.text, a.text_m, v.sz(22), c.x, c.y, alpha(MUTED, pop), why);
    } else {
        // the chosen row: a bar in the accent (in the Encore look with its dark line under it), gliding; dim on a game with no list
        const bool cur_on = game_ach(games_[std::clamp(games_list_.row, 0, n - 1)]).opens;
        float by = LIST_TOP + games_list_.bar.value(now) * ROW_H;
        ImVec2 b0 = v.pt(x, by), b1 = v.pt(x + W, by + ROW_H);
        dl->AddRectFilled(b0, b1, alpha(cur_on ? ACCENT : TAB, pop));
        if (enc && cur_on) dl->AddLine(ImVec2(b0.x, b1.y - v.sz(0.5f)), ImVec2(b1.x, b1.y - v.sz(0.5f)), alpha(DARK, pop), v.sz(1));
        for (int i = games_list_.top; i < std::min(n, games_list_.top + GAME_ROWS); i++) {
            const GameEntry& g = games_[i];
            const GameAch ach = game_ach(g);
            const float y = LIST_TOP + (i - games_list_.top) * ROW_H, cy = y + ROW_H / 2;
            const bool foc = i == games_list_.row;
            hit(Hit::Row, v.pt(x, y), v.pt(x + W, y + ROW_H), i - games_list_.row);
            if (!foc) dl->AddLine(v.pt(x, y + ROW_H - 0.5f), v.pt(x + W, y + ROW_H - 0.5f), alpha(LINE, pop), v.sz(1));
            // its logo (the package's Mount\Logo.png, 60 square at 9, 4.5), or a tile with its initials
            ImVec2 i0 = v.pt(x + 9, y + 4.5f), i1 = v.pt(x + 69, y + 64.5f);
            if (ImTextureID logo = a.logo(g.id)) {
                dl->AddImage(logo, i0, i1, ImVec2(0, 0), ImVec2(1, 1), alpha(ach.opens ? WHITE : IM_COL32(255, 255, 255, 140), pop));
            } else {
                dl->AddRectFilled(i0, i1, alpha(foc ? DARK : RAISED, pop));
                ImFont* bf = a.text_bold ? a.text_bold : a.text;
                const std::string ini = initials(g.name);
                ImVec2 c((i0.x + i1.x) * 0.5f, (i0.y + i1.y) * 0.5f);
                float size = v.sz(ini.size() > 2 ? 20 : 24), tw = text_w(bf, size, ini.c_str());
                add_text(dl, bf, size, ImVec2(c.x - tw * 0.5f, caps_top(a.bold_m, size, c.y)), alpha(foc ? INK : TEXT, pop), ini.c_str());
            }
            // the title and the line under it (its achievements), from x 78 (line centres 19.5 and 49.5 down the row)
            const bool live = ach.opens;
            const ImU32 fg = alpha(!live ? DISABLED : foc ? INK : TEXT, pop), sub = alpha(!live ? DISABLED : foc ? INK : MUTED2, pop);
            const float room = v.sz(W - 78 - (ach.score >= 0 ? 190 : 40));
            ImVec2 n0 = v.pt(x + 78, y + 19.5f), n1 = v.pt(x + 78, y + 49.5f);
            if (!foc && !enc && live) row_text(dl, a.text, a.text_m, v.sz(22), n0.x, n0.y, room, fg, g.name, v.sz(uu(1)), pop);
            else text_fit(dl, a.text, a.text_m, v.sz(22), n0.x, n0.y, room, fg, g.name);
            if (!foc && !enc && live) row_text(dl, a.text, a.text_m, v.sz(20), n1.x, n1.y, room, sub, ach.line, v.sz(uu(1)), pop);
            else text_fit(dl, a.text, a.text_m, v.sz(20), n1.x, n1.y, room, sub, ach.line);
            if (ach.score >= 0) {
                // the Gamerscore earned ends 38 units (57) from the row's end, the G mark after it (21 square, 10.5 on)
                char num[16];
                snprintf(num, sizeof num, "%d", ach.score);
                ImVec2 rp = v.pt(x + W - 57, cy), gp = v.pt(x + W - 36.5f, cy);
                text_mid(dl, a.text, a.text_m, v.sz(22), rp.x, rp.y, fg, num, true);
                g_mark(dl, a, gp.x, gp.y, v.sz(21), fg);
            }
        }
        // the scroll arrows at the list's foot, where rows lie beyond
        scroll_marks(dl, a, v, x + W - 21, LIST_TOP + 501, games_list_.top > 0, games_list_.top + GAME_ROWS < n, pop);
    }
    dl->PopClipRect();
    const Hint hints[] = {{"A", "Select", RING_A}, {"B", "Back", RING_B}};
    if (enc) enc_hint_bar(dl, a, v, L + 27, 617, hints, 2, op);
    else hint_bar(dl, a, v, HINT_X, HINT_Y, hints, 2, op);
}

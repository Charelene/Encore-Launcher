// The hold ring: while Start (the Menu button, three lines) is held toward the Guide's hold, a small round meter in the screen's top
// right corner fills over the hold's 1.5 seconds (HOLD_S), where Azimuth's own ring is (the user, 2026-11-27), with Start's three lines in the
// middle. Its arc is the dash's focused tile's gradient (the Encore theme's orange, pink and lavender), flowing round the ring as it fills. Let go early: it fades out where it
// was; held to the end: the ring is full, swells and fades as the Guide opens (or closes). The game's overlay (overlay.cpp) and the
// dash's Guide (dash_host.cpp) both draw it, over everything else. Header only: one HoldRing per host.
#pragma once

#include <algorithm>
#include <cmath>

#include "imgui.h"
#include "imgui_internal.h"

struct HoldRing {
    // In the game: Azimuth draws its own ring (loading, saving) in the top right corner, centred 54.5 units in from the right and 46.6
    // down with a radius of 17.5 (the user's 2557 x 1437 capture, 2026-11-27); this one then stands just left of it, centre to centre
    // level, so the two never overlap when both show.
    bool beside_azimuth = false;

    // How long Start is held to open or close the Guide (PadReader::HOLD_MS, pad.rs GUIDE_HOLD_MS): the same time, 1.5 s (it was 2.5).
    static constexpr float HOLD_S = 1.5f;
    // A press shorter than this shows nothing (a tap of Start is the game's pause menu, or the dash's Play), and the ring fades in over
    // the next FADE_IN_S.
    static constexpr float SHOW_AFTER_S = 0.15f, FADE_IN_S = 0.15f, FADE_OUT_S = 0.22f, DONE_S = 0.38f;

    // Each frame: how long Start has been held toward the hold (seconds), or below 0 when it is not; top: pixels kept clear at the
    // screen's top (the dash's window buttons), the ring goes under them.
    void set(float held, double now, float top = 0) {
        top_ = top;
        if (held >= 0) {
            if (!on_) shown_ = false;  // a new hold: what was shown before is over
            on_ = true, held_ = held;
        } else if (on_) {
            on_ = false, end_ = now;
            // the reader stops the hold as it fires: the last reading was at most a poll (33 ms) short of the end
            done_ = held_ >= HOLD_S - 0.1f;
            if (done_) held_ = HOLD_S;
        }
    }
    // Something to draw now or in a moment.
    bool busy(double now) const { return (on_ && held_ >= SHOW_AFTER_S) || (end_ > 0 && now - end_ < (done_ ? DONE_S : FADE_OUT_S) && shown_); }

    // Over the w x h screen, in its top right corner.
    void draw(ImDrawList* dl, float w, float h, double now) {
        float op, swell = 0;
        if (on_) {
            if (held_ < SHOW_AFTER_S) return;
            op = std::clamp((held_ - SHOW_AFTER_S) / FADE_IN_S, 0.0f, 1.0f);
            shown_ = true;
        } else {
            if (!shown_ || end_ <= 0) return;
            float t = float(now - end_) / (done_ ? DONE_S : FADE_OUT_S);
            if (t >= 1) {
                shown_ = false;
                return;
            }
            op = 1 - t * t;
            if (done_) swell = 1 - (1 - t) * (1 - t) * (1 - t);
        }
        float p = std::clamp(held_ / HOLD_S, 0.0f, 1.0f);
        // the 1280 x 720 canvas' units: the ring is 44 across, its centre 26 in from the corner plus its radius
        float s = std::min(w / 1280.0f, h / 720.0f);
        s = std::max(s, 0.5f);
        float zoom = 0.86f + 0.14f * ease(op) + 0.18f * swell;
        float R = 22 * s * zoom, thick = 4.2f * s * zoom;
        // the corner (under the dash's window buttons), or left of Azimuth's ring: its left edge 72 in, a 12 unit gap, then this disc's
        // 30 (26 and its shadow)
        ImVec2 c = beside_azimuth ? ImVec2(w - 114 * s, 46.6f * s) : ImVec2(w - (26 * s + 22 * s), (top_ > 0 ? top_ + 12 * s : 26 * s) + 22 * s);
        float t = float(std::fmod(now, 1000.0));

        // the disc behind it, a soft shadow, and the empty track
        for (int i = 4; i >= 1; i--) dl->AddCircleFilled(ImVec2(c.x, c.y + 1.5f * s), R + 4 * s + i * 1.6f * s, IM_COL32(0, 0, 0, int(14 * op)), 48);
        dl->AddCircleFilled(c, R + 4 * s * zoom, IM_COL32(18, 12, 30, int(178 * op)), 48);
        dl->AddCircle(c, R + 4 * s * zoom, IM_COL32(255, 255, 255, int(22 * op)), 48, 1.0f * s);
        dl->AddCircle(c, R, IM_COL32(255, 255, 255, int(34 * op)), 48, thick);

        // the arc from twelve o'clock clockwise: a wide faint glow under it, then the arc itself
        const float a0 = -IM_PI * 0.5f, a1 = a0 + p * 2 * IM_PI;
        if (p > 0.002f) {
            arc(dl, c, R, thick * 2.6f, a0, a1, t, op * 0.28f * (0.75f + 0.25f * std::sin(t * 6.0f)), p);
            arc(dl, c, R, thick, a0, a1, t, op, p);
            // round ends, the head a little brighter
            dl->AddCircleFilled(at(c, R, a0), thick * 0.5f, with_alpha(colour(0, t, p), op), 16);
            dl->AddCircleFilled(at(c, R, a1), thick * 0.5f, with_alpha(colour(p, t, p), op), 16);
            dl->AddCircleFilled(at(c, R, a1), thick * 0.3f, IM_COL32(255, 255, 255, int(150 * op)), 12);
        }
        if (done_ && swell > 0) dl->AddCircle(c, R + thick * (1 + 2.5f * swell), with_alpha(colour(0.5f, t, 1), op * (1 - swell)), 48, 2 * s);

        // Start's three lines (the Menu button's glyph), white
        float lw = 15 * s * zoom, lt = 2.4f * s * zoom, gap = 5.2f * s * zoom;
        ImU32 ink = IM_COL32(255, 255, 255, int(240 * op));
        for (int i = -1; i <= 1; i++) {
            float y = c.y + i * gap;
            dl->AddRectFilled(ImVec2(c.x - lw * 0.5f, y - lt * 0.5f), ImVec2(c.x + lw * 0.5f, y + lt * 0.5f), ink, lt * 0.5f);
        }
    }

private:
    bool on_ = false, done_ = false, shown_ = false;
    float held_ = 0, top_ = 0;
    double end_ = 0;

    static float ease(float x) { return 1 - (1 - x) * (1 - x); }
    static ImVec2 at(ImVec2 c, float r, float a) { return ImVec2(c.x + std::cos(a) * r, c.y + std::sin(a) * r); }
    static ImU32 with_alpha(ImU32 col, float op) {
        int a = int(((col >> IM_COL32_A_SHIFT) & 0xff) * std::clamp(op, 0.0f, 1.0f));
        return (col & ~IM_COL32_A_MASK) | (ImU32(a) << IM_COL32_A_SHIFT);
    }
    // The gradient at u (0 the arc's start, p its head) at time t: the dash's focused tile in the Encore theme (theme.rs FILLS, the
    // canvas's approved tile): FF9F6E orange, F5BDE6 pink, C78CF7 lavender, flowing round the ring.
    static ImU32 colour(float u, float t, float p) {
        static const float stops[3][3] = {{255, 159, 110}, {245, 189, 230}, {199, 140, 247}};
        // the colours run from orange at the start to lavender at the head as it fills, and a slow wave moves along them
        float k = (p > 0 ? u / std::max(p, 0.25f) : 0) * 0.85f + 0.15f * (0.5f + 0.5f * std::sin(t * 3.2f - u * 9.0f));
        k = std::clamp(k, 0.0f, 1.0f) * 2;
        int i = std::min(int(k), 1);
        float f = k - i;
        auto mix = [&](int ch) { return int(stops[i][ch] + (stops[i + 1][ch] - stops[i][ch]) * f); };
        return IM_COL32(mix(0), mix(1), mix(2), 255);
    }
    // An arc of thickness th from a0 to a1, its colour along it from colour(), with a one-pixel fade at both edges (antialiasing).
    static void arc(ImDrawList* dl, ImVec2 c, float r, float th, float a0, float a1, float t, float op, float p) {
        if (op <= 0) return;
        int n = std::max(8, int((a1 - a0) / (2 * IM_PI) * 96));
        const float rin = r - th * 0.5f, rout = r + th * 0.5f, aa = 1.0f;
        const ImVec2 uv = dl->_Data->TexUvWhitePixel;
        dl->PrimReserve(n * 18, (n + 1) * 4);
        ImDrawIdx base = ImDrawIdx(dl->_VtxCurrentIdx);
        for (int i = 0; i <= n; i++) {
            float u = float(i) / n, a = a0 + (a1 - a0) * u, cs = std::cos(a), sn = std::sin(a);
            ImU32 col = with_alpha(colour(u * p, t, p), op), clear = col & ~IM_COL32_A_MASK;
            const float radii[4] = {rin - aa, rin, rout, rout + aa};
            const ImU32 cols[4] = {clear, col, col, clear};
            for (int k = 0; k < 4; k++) dl->PrimWriteVtx(ImVec2(c.x + cs * radii[k], c.y + sn * radii[k]), uv, cols[k]);
        }
        for (int i = 0; i < n; i++) {
            ImDrawIdx v = ImDrawIdx(base + i * 4), w = ImDrawIdx(v + 4);
            for (int k = 0; k < 3; k++) {
                dl->PrimWriteIdx(ImDrawIdx(v + k)), dl->PrimWriteIdx(ImDrawIdx(w + k)), dl->PrimWriteIdx(ImDrawIdx(w + k + 1));
                dl->PrimWriteIdx(ImDrawIdx(v + k)), dl->PrimWriteIdx(ImDrawIdx(w + k + 1)), dl->PrimWriteIdx(ImDrawIdx(v + k + 1));
            }
        }
    }
};

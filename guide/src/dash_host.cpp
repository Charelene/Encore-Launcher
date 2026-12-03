// The Guide in Encore's dash: the same Guide as FH2MPGuide.dll (guide.cpp and its pages, the fonts, the themes, net.cpp's worker and
// the chat link), hosted in Encore's own process instead of a game's (overlay.cpp). Encore draws what Dear ImGui makes of it in its
// window (crates/encore-guide), passes its pad and keys, gives the session it is signed in with and the chat link it serves, and does
// what the Guide asks of it (Play for a place held in a player's game).
//
// What only a game has is not here: the swap chain and Direct3D 12, the pad and window hooks, the game's system UI (keyboard, people
// picker, gamercard), handing a session to the game's own matchmaking, voice, the memory notice, achievement toasts and the report of
// achievements to the server (the game's Guide does those). The Guide's files are the game's: data\bin under the folder given (Azimuth's),
// so a notification style or the voice settings chosen in either Guide are the other's too. Its look is the dash's: the layout and the
// theme are the dash's Theme and Color (guide_host_set_layout, guide_host_set_theme), a choice of either on this Guide goes to the dash
// as a command, and the dash writes the game's Guide's files from its settings.
#define WIN32_LEAN_AND_MEAN
#include "dash_host.h"

#include <algorithm>
#include <chrono>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <deque>
#include <map>
#include <string>
#include <vector>

#include "achievements.h"
#include "gfx.h"
#include "guide.h"
#include "hold_ring.h"
#include "net.h"
#include "port.h"
#include "theme.h"

namespace {

bool g_started;
GuidePath g_dir;
void (*g_log)(const char*);
GhHttp g_http;  // Encore's HTTP client, for net.cpp's worker
Guide g_guide;
HoldRing g_ring;
int draw_frame(float w, float h, const GhTextures* tex, GhFrame* out, double now);  // at the end
GuideAssets g_assets;
double g_last_frame;
bool g_was_open;
// the player signed in (0: nobody), and when their own list of achievements was last asked of the server (social)
uint64_t g_xuid;
std::string g_tag;
double g_own_asked = -1e9;
std::deque<GhCommand> g_commands;
// the games' logos waiting for a frame to become textures (g_assets.logos), by game id; no pixels: the game has none now
struct PendingLogo {
    std::vector<unsigned char> rgba;
    int w = 0, h = 0;
};
std::map<std::string, PendingLogo> g_logo_pending;
// the player's picture waiting for a frame to become a texture (g_pic_set: a new one, or none, was given)
bool g_pic_set;
std::vector<unsigned char> g_pic_rgba;
int g_pic_w, g_pic_h;
// one frame's lists, kept until the next call
std::vector<GhVert> g_verts;
std::vector<uint32_t> g_idx;
std::vector<GhCmd> g_cmds;

void logf(const char* fmt, ...) {
    char buf[512];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (g_log) g_log(buf);
}

void net_log(const char* line) { logf("%s", line); }

// seconds since the first call
double now_s() {
    static const std::chrono::steady_clock::time_point start = std::chrono::steady_clock::now();
    return std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count();
}

// a small file whole (the Guide's settings), nothing when it is not there
std::vector<unsigned char> read_file(const GuidePath& path) {
    std::vector<unsigned char> out;
    GuideFile* f = file_open(path);
    if (!f) return out;
    out.resize(size_t(file_size(f)));
    size_t got = 0;
    if (!file_read(f, out.data(), out.size(), &got)) got = 0;
    out.resize(got);
    file_close(f);
    return out;
}

void write_file(const GuidePath& path, const std::string& text) { file_write(path, text); }

// The Guide's files, as overlay.cpp keeps them (the same names, the same contents).
GuidePath file(const char* name) { return path_in(g_dir, (std::string("data/bin/") + name).c_str()); }

void put_bytes(void* out, const uint8_t* data, size_t len) { ((std::string*)out)->append((const char*)data, len); }

// net.cpp's requests through Encore's HTTP client
int http_given(const char* method, const std::string& base, const std::string& path, const std::string& token, const std::string& body,
               std::string* out, std::string* err) {
    char why[512] = "";
    int status = g_http(method, base.c_str(), path.c_str(), token.c_str(), (const uint8_t*)body.data(), body.size(), out, put_bytes, why, sizeof why);
    if (status <= 0) {
        why[sizeof why - 1] = 0;
        *err = *why ? why : "Encore's HTTP client gave no answer";
        return 0;
    }
    return status;
}

// a face the host gave
FontBytes font_of(const GhFont& f) { return FontBytes{f.data, f.data ? f.len : 0}; }

// The game's Guide settings the dash's Guide shares; not the theme and the layout, which are the dash's (guide_host_set_theme,
// guide_host_set_layout).
void load_settings() {
    std::vector<unsigned char> b = read_file(file("fh2mp-guide-voice.txt"));
    std::string text(b.begin(), b.end());
    int mic = 1, chat = 1, volume = 2;
    if (sscanf(text.c_str(), "%d %d %d", &mic, &chat, &volume) != 3) mic = 1, chat = 1, volume = 2;
    g_guide.set_voice(mic != 0, chat != 0, std::clamp(volume, 0, 4));
    b = read_file(file("fh2mp-guide-notify.txt"));
    g_guide.set_notify(b.empty() ? 0 : b[0] - '0');
}

void command(int kind, const GuideRequest* r, int tier) {
    GhCommand c{};
    c.kind = kind, c.tier = tier;
    if (r) {
        c.xuid = r->xuid;
        snprintf(c.name, sizeof c.name, "%s", r->name.c_str());
        snprintf(c.kind_of, sizeof c.kind_of, "%s", r->kind.c_str());
        snprintf(c.session, sizeof c.session, "%s", r->text.c_str());
        snprintf(c.scid, sizeof c.scid, "%s", r->scid.c_str());
    }
    if (g_commands.size() < 32) g_commands.push_back(c);
}

// What the Guide asked: the server's part as overlay.cpp's ask() does it, the game's part for the dash.
void ask(const GuideRequest& r) {
    switch (r.action) {
    case GuideAction::Invite: net_invite(r.xuid, r.name, r.text); break;
    case GuideAction::AcceptInvite: net_accept(r.id, r.xuid, r.name); break;
    case GuideAction::DeclineInvite: net_decline(r.id, r.xuid, r.name); break;
    case GuideAction::FriendRequest: net_friend_request(r.name, r.xuid); break;
    case GuideAction::AcceptFriend: net_accept_friend(r.xuid, r.name); break;
    case GuideAction::DeclineFriend: net_decline_friend(r.xuid, r.name); break;
    case GuideAction::RemoveFriend: net_remove_friend(r.xuid, r.name); break;
    case GuideAction::SendText: net_send_text(r.xuid, r.name, r.text); break;
    case GuideAction::ReadChat: net_read_chat(r.name, r.id); break;
    case GuideAction::HideText: net_hide_text(r.id); break;
    case GuideAction::Join: net_join(r.xuid, r.name, r.text, r.kind); break;
    // Forza Horizon 2's seats are the Guide's worker's to ask; Forza Horizon 3's (id 1) the dash's, on the FH3MP server
    case GuideAction::HoldLobby:
        if (r.id == 1) command(GH_LOBBY, &r, 0);
        else net_hold(r.text, r.kind);
        break;
    case GuideAction::CancelHold:
        if (r.id == 1) command(GH_LOBBY, &r, 1);
        else net_cancel_hold();
        break;
    case GuideAction::SetProfile: net_set_profile(r.name, r.text); break;
    case GuideAction::SetVoice: {
        // kept for the game's Guide, which applies it to its voice; the dash has no voice
        bool mic = r.id & 1, chat = r.id & 2;
        int volume = int(r.id >> 2);
        g_guide.set_voice(mic, chat, volume);
        char line[32];
        snprintf(line, sizeof line, "%d %d %d\n", mic ? 1 : 0, chat ? 1 : 0, volume);
        write_file(file("fh2mp-guide-voice.txt"), line);
        break;
    }
    case GuideAction::SetLayout:
        // the dash's Theme: the dash keeps it, and writes the game's Guide's file from it
        command(GH_LAYOUT, nullptr, int(r.id));
        logf("guide: the Guide is laid out as %s: the dash's Theme", r.id == 1 ? "the Xbox One's" : r.id == 2 ? "Encore's" : "the Xbox 360's");
        break;
    case GuideAction::SetNotify: {
        const char line[3] = {char('0' + int(r.id)), '\n', 0};
        write_file(file("fh2mp-guide-notify.txt"), line);
        break;
    }
    case GuideAction::SetTheme:
        // the dash's colour: the dash keeps it (its Preferences' Type and Color) and writes the game's Guide's file from it, and the
        // player's profile has it as the game's Guide puts it there
        command(GH_THEME, &r, 0);
        net_set_profile("theme", r.name);
        logf("guide: theme set to %s: the dash's colour and the player's profile", theme_name(r.name).c_str());
        break;
    case GuideAction::JoinGame: command(GH_JOIN_GAME, &r, int(r.id)); break;  // tier: the game, 1 for a seat held in Forza Horizon 3
    case GuideAction::Resume: command(GH_RESUME, &r, 0); break;
    case GuideAction::Lookup: net_lookup(r.xuid); break;
    case GuideAction::Achievements: net_achievements(r.xuid, r.name); break;
    case GuideAction::None: break;
    }
}

void asks(const std::vector<GuideRequest>& rs) {
    for (const GuideRequest& r : rs) ask(r);
}

// RGBA pixels of a block of an ImGui texture (Alpha8 atlases become white with that alpha).
std::vector<unsigned char> rgba_of(ImTextureData* t, int x, int y, int w, int h) {
    std::vector<unsigned char> out(size_t(w) * size_t(h) * 4);
    for (int row = 0; row < h; row++) {
        const unsigned char* src = (const unsigned char*)t->GetPixelsAt(x, y + row);
        unsigned char* dst = out.data() + size_t(row) * size_t(w) * 4;
        if (t->Format == ImTextureFormat_RGBA32) memcpy(dst, src, size_t(w) * 4);
        else
            for (int i = 0; i < w; i++) dst[4 * i] = dst[4 * i + 1] = dst[4 * i + 2] = 255, dst[4 * i + 3] = src[i];
    }
    return out;
}

// ImGui's textures (the font atlas, which grows as sizes are drawn) made, updated and dropped in Encore's renderer, as a renderer
// backend with ImGuiBackendFlags_RendererHasTextures does it (Dear ImGui's docs/BACKENDS.md).
void textures(ImDrawData* dd, const GhTextures* tex) {
    if (!dd->Textures) return;
    for (ImTextureData* t : *dd->Textures) {
        if (t->Status == ImTextureStatus_WantCreate) {
            std::vector<unsigned char> px = rgba_of(t, 0, 0, t->Width, t->Height);
            t->SetTexID(ImTextureID(tex->create(tex->user, t->Width, t->Height, px.data())));
            t->SetStatus(ImTextureStatus_OK);
        } else if (t->Status == ImTextureStatus_WantUpdates) {
            for (const ImTextureRect& r : t->Updates) {
                std::vector<unsigned char> px = rgba_of(t, r.x, r.y, r.w, r.h);
                tex->update(tex->user, uint64_t(t->GetTexID()), r.x, r.y, r.w, r.h, px.data());
            }
            t->SetStatus(ImTextureStatus_OK);
        } else if (t->Status == ImTextureStatus_WantDestroy && t->UnusedFrames > 0) {
            tex->destroy(tex->user, uint64_t(t->GetTexID()));
            t->SetTexID(ImTextureID_Invalid);
            t->SetStatus(ImTextureStatus_Destroyed);
        }
    }
}

// The games' logos (the Games page) the dash gave since the last frame become textures under the game's id: a new one replaces the one
// there was, none drops it.
void load_logos(const GhTextures* tex) {
    for (const auto& p : g_logo_pending) {
        if (ImTextureID old = g_assets.logo(p.first)) tex->destroy(tex->user, uint64_t(old));
        g_assets.logos.erase(p.first);
        if (!p.second.rgba.empty()) g_assets.logos[p.first] = ImTextureID(tex->create(tex->user, p.second.w, p.second.h, p.second.rgba.data()));
    }
    g_logo_pending.clear();
}

// The server's side, as overlay.cpp's social_and_toasts has it: the friend list (read twice a second at most), this player's
// achievements for the Guide's Achievements page, pictures that arrived, and what came of the player's actions.
void social(double now, const GhTextures* tex) {
    static double last_read = -1;
    static uint64_t version = ~0ull;
    if (now - last_read > 0.5) {
        last_read = now;
        Social so = net_social();
        if (so.version != version) {
            // (the theme stays the dash's colour: the profile's is the game's Guide's to take on a new install)
            version = so.version, g_guide.set_social(so);
        }
    }
    static double last_ach = -10;
    static uint64_t ach_stamp;
    static bool has_file;  // the Achievements mod's unlock file is here
    if (now - last_ach > 3) {
        last_ach = now;
        AchUnlocks u;
        if (ach_refresh(g_dir, &ach_stamp, &u)) {
            has_file = u.known;
            if (u.known) logf("guide: achievements read from the Achievements mod's unlock file (%d of %d unlocked, %dG)", u.count(), int(ach_defs().size()), u.gamerscore());
            else logf("guide: the Achievements mod has no unlock file here (fh2-mods\\Achievements\\User_*.ini): the Achievements page lists what the server keeps for this player");
            g_guide.set_achievements(u);
        }
    }
    // With no unlock file on this PC (the game has not run here yet: a new install, a dash used before its first Play) the player's own list
    // is the server's, what their Guide reported from wherever they played: asked for at once, when the Guide opens (a minute apart at
    // most) and every five minutes, and the Guide takes it as Social::ach_of (Guide::refresh_ach).
    static bool was_open;
    bool opened = g_guide.open && !was_open;
    was_open = g_guide.open;
    if (!has_file && g_xuid && (now - g_own_asked > 300 || (opened && now - g_own_asked > 60))) {
        if (g_own_asked < 0) logf("guide: no Achievements unlock file on this PC (fh2-mods\\Achievements\\User_*.ini): asking the server for this player's own list");
        g_own_asked = now;
        net_achievements(g_xuid, g_tag);
    }
    load_logos(tex);
    if (g_pic_set) {
        g_pic_set = false;
        if (g_assets.gamerpic) tex->destroy(tex->user, uint64_t(g_assets.gamerpic));
        g_assets.gamerpic = g_pic_rgba.empty() ? 0 : ImTextureID(tex->create(tex->user, g_pic_w, g_pic_h, g_pic_rgba.data()));
        g_pic_rgba.clear();
    }
    PicReady pic;
    while (net_take_pic(&pic)) {
        auto it = g_assets.pics.find(pic.xuid);
        if (it != g_assets.pics.end()) tex->destroy(tex->user, uint64_t(it->second));
        g_assets.pics[pic.xuid] = ImTextureID(tex->create(tex->user, pic.w, pic.h, pic.rgba.data()));
    }
    NetResult r;
    while (net_take_result(&r)) g_guide.on_result(r, g_assets, now);
}

void sync_open() {
    if (g_guide.open != g_was_open) net_guide_open(g_guide.open), g_was_open = g_guide.open;
    net_watch_lobbies(g_guide.lobbies_open() && !g_guide.wants_fh3_lobbies());
}

}  // namespace

extern "C" int guide_host_start(const GhConfig* cfg) {
    if (g_started) return 0;
    g_started = true;
    g_dir = cfg->dir ? GuidePath(cfg->dir) : GuidePath();
    g_log = cfg->log;
    g_http = cfg->http;
    if (cfg->gamertag && *cfg->gamertag) g_guide.gamertag = cfg->gamertag;
    ImGui::CreateContext();
    ImGuiIO& io = ImGui::GetIO();
    io.IniFilename = nullptr, io.LogFilename = nullptr;
    io.BackendRendererName = "encore-guide";
    io.BackendFlags |= ImGuiBackendFlags_RendererHasTextures | ImGuiBackendFlags_RendererHasVtxOffset;
    GuideFonts fonts;
    fonts.text = font_of(cfg->text), fonts.bold = font_of(cfg->bold), fonts.one = font_of(cfg->one);
    fonts.one_bold = font_of(cfg->one_bold), fonts.one_icons = font_of(cfg->one_icons);
#ifdef _WIN32
    if (!fonts.text.size) load_fonts(g_assets);  // the game's Guide's faces
    else
#endif
        load_fonts_given(g_assets, fonts);
    load_settings();
    // a place held in a player's game is handed to the dash, which starts Play, rather than told to be taken by hand
    g_guide.game_joins = true;
    g_guide.over_dash = true;
    g_guide.fh3_given = true;  // the dash reads and gives Forza Horizon 3's lobbies (guide_host_set_fh3_lobbies)
    net_start_given(g_dir, g_http ? http_given : nullptr, net_log);
    logf("guide: in Encore's dash");
    return 1;
}

extern "C" void guide_host_set_session(int on, const char* server, uint64_t xuid, const char* token, const char* gamertag) {
    if (on && gamertag && *gamertag) g_guide.gamertag = gamertag;
    g_xuid = on ? xuid : 0, g_tag = on && gamertag ? gamertag : "", g_own_asked = -1e9;
    net_set_session(on != 0, server ? server : "", xuid, token ? token : "");
}

extern "C" void guide_host_set_chat_link(int on, unsigned port, const uint8_t* secret) {
    static const uint8_t none[32] = {};
    net_set_chat_link(on != 0, port, secret ? secret : none);
}

extern "C" void guide_host_set_theme(const char* key) {
    if (!key || !*key || key == theme_current()) return;
    theme_apply(key);
    logf("guide: theme %s, the dash's colour", theme_name(theme_current()).c_str());
}

extern "C" void guide_host_set_layout(int layout) {
    layout = layout == 1 || layout == 2 ? layout : 0;
    if (layout == g_guide.guide_style()) return;
    g_guide.set_guide_style(layout);
    logf("guide: laid out as %s, the dash's Theme", layout == 1 ? "the Xbox One's" : layout == 2 ? "Encore's" : "the Xbox 360's");
}

extern "C" void guide_host_set_gamerpic(const uint8_t* png, size_t len) {
    g_pic_set = true, g_pic_rgba.clear();
    if (png && len && !decode_png(png, len, &g_pic_rgba, &g_pic_w, &g_pic_h)) g_pic_rgba.clear();
}

extern "C" void guide_host_set_games(const GhGame* games, int n) {
    std::vector<GameEntry> list;
    for (int i = 0; games && i < n; i++) {
        const GhGame& g = games[i];
        GameEntry e;
        e.id = std::string(g.id, strnlen(g.id, sizeof g.id)), e.name = std::string(g.name, strnlen(g.name, sizeof g.name));
        e.installed = g.installed != 0;
        list.push_back(e);
    }
    g_guide.set_games(list);
}

extern "C" void guide_host_set_game_logo(const char* id, const uint8_t* png, size_t len) {
    if (!id) return;
    PendingLogo& p = g_logo_pending[id];
    p = PendingLogo();
    if (png && len && !decode_png(png, len, &p.rgba, &p.w, &p.h)) p = PendingLogo();
}

extern "C" void guide_host_pad(int event) {
    if (event < int(PadEvent::Toggle) || event > int(PadEvent::Start)) return;
    double now = now_s();
    PadEvent e = PadEvent(event);
    if (!g_guide.open) {
        if (e == PadEvent::Toggle) g_guide.toggle(now);
    } else {
        asks(g_guide.handle(e, now));
    }
    sync_open();
}

extern "C" void guide_host_char(uint32_t codepoint) {
    if (g_guide.open) asks(g_guide.type_char(codepoint, now_s()));
}

extern "C" void guide_host_toggle(void) {
    g_guide.toggle(now_s());
    sync_open();
}

extern "C" void guide_host_open_community(int tab) {
    g_guide.open_community(std::clamp(tab, 0, 3), now_s());
    sync_open();
}

extern "C" void guide_host_open_lobbies(int game) {
    g_guide.open_lobbies(now_s(), game == 1 ? 1 : 0);
    sync_open();
}

extern "C" void guide_host_set_fh3_lobbies(const char* json, const char* error) {
    LobbySet ls;
    if (json && lobbies_parse(json, &ls)) {
        // the FH3MP server names its players only: they are in Forza Horizon 3
        for (LobbyRoom& r : ls.rooms)
            for (Friend& f : r.members) f.state = Friend::Playing, f.act_game = "fh3";
    } else {
        ls = g_guide.fh3_lobbies;
        ls.loaded = false, ls.error = error && *error ? error : "Couldn't read the lobbies.";
    }
    g_guide.fh3_given = true;
    g_guide.fh3_lobbies = ls;
}

extern "C" void guide_host_set_online(long long fh2, long long fh3) {
    g_guide.online[0] = fh2, g_guide.online[1] = fh3;
}

extern "C" int guide_host_wants_fh3_lobbies(void) { return g_guide.wants_fh3_lobbies() ? 1 : 0; }

extern "C" void guide_host_fh3_lobby_done(int ok, const char* message, int cancel, int new_lobby) {
    g_guide.fh3_hold_done(ok != 0, message ? message : "", cancel != 0, new_lobby != 0, now_s());
    sync_open();
}

extern "C" void guide_host_open_profile(uint64_t xuid) {
    g_guide.open_profile_for_game(xuid, now_s());
    asks(g_guide.take_requests());  // the server is asked for a stranger's card
    sync_open();
}

extern "C" int guide_host_is_open(void) { return g_guide.open ? 1 : 0; }

extern "C" int guide_host_typing(void) { return g_guide.typing() ? 1 : 0; }

extern "C" void guide_host_pointer(float x, float y, int moved, int click, int wheel) {
    if (!g_guide.open) return;
    asks(g_guide.pointer(x, y, moved != 0, click != 0, wheel, now_s()));
    sync_open();
}

extern "C" int guide_host_busy(void) { return g_guide.busy(now_s()) ? 1 : 0; }

extern "C" int guide_host_frame(float w, float h, const GhTextures* tex, GhFrame* out) {
    *out = GhFrame{};
    if (!g_started || w < 1 || h < 1) return 0;
    double now = now_s();
    social(now, tex);
    asks(g_guide.take_requests());
    sync_open();
    // Start held with nothing of the Guide on screen: the hold ring alone
    if (!g_guide.busy(now) && g_ring.busy(now)) return draw_frame(w, h, tex, out, now);
    AchTier tier;
    if (g_guide.take_ach_sound(&tier)) command(GH_SOUND, nullptr, int(tier));
    // the Guide's sounds (the Xbox 360 theme's and the Encore look's) are the dash's to play, from its own pack (GH_SOUND, 10 + the Sfx)
    for (Sfx s : g_guide.take_sounds()) command(GH_SOUND, nullptr, 10 + int(s));
    if (!g_guide.busy(now)) return 0;
    return draw_frame(w, h, tex, out, now);
}

extern "C" int guide_host_take_command(GhCommand* out) {
    if (g_commands.empty()) return 0;
    *out = g_commands.front();
    g_commands.pop_front();
    return 1;
}

// Start held toward the Guide's hold (the dash's pad reader, pad.rs): the hold ring over the dash, as over the game
extern "C" void guide_host_set_hold(float held, float top) { g_ring.set(held, now_s(), top); }

extern "C" int guide_host_hold_busy(void) { return g_ring.busy(now_s()) ? 1 : 0; }

namespace {

// One frame of what is on screen: the Guide (its toasts, when it is closed) and the hold ring over it, as Dear ImGui's lists in out.
int draw_frame(float w, float h, const GhTextures* tex, GhFrame* out, double now) {
    ImGuiIO& io = ImGui::GetIO();
    io.DisplaySize = ImVec2(w, h);
    io.DeltaTime = g_last_frame > 0 ? float(std::min(0.25, std::max(1e-4, now - g_last_frame))) : 1.0f / 60;
    g_last_frame = now;
    ImGui::NewFrame();
    g_guide.draw(ImGui::GetForegroundDrawList(), g_assets, w, h, now);
    g_ring.draw(ImGui::GetForegroundDrawList(), w, h, now);
    ImGui::Render();
    ImDrawData* dd = ImGui::GetDrawData();
    textures(dd, tex);
    g_verts.clear(), g_idx.clear(), g_cmds.clear();
    for (const ImDrawList* l : dd->CmdLists) {
        uint32_t base = uint32_t(g_verts.size());
        for (const ImDrawVert& v : l->VtxBuffer) g_verts.push_back({v.pos.x, v.pos.y, v.uv.x, v.uv.y, v.col});
        for (const ImDrawCmd& c : l->CmdBuffer) {
            if (c.UserCallback || !c.ElemCount) continue;
            GhCmd g{};
            g.tex = uint64_t(c.GetTexID());
            g.clip_x0 = c.ClipRect.x, g.clip_y0 = c.ClipRect.y, g.clip_x1 = c.ClipRect.z, g.clip_y1 = c.ClipRect.w;
            g.first = uint32_t(g_idx.size()), g.count = c.ElemCount;
            for (unsigned i = 0; i < c.ElemCount; i++) g_idx.push_back(base + c.VtxOffset + l->IdxBuffer[int(c.IdxOffset + i)]);
            g_cmds.push_back(g);
        }
    }
    out->verts = g_verts.data(), out->nverts = uint32_t(g_verts.size());
    out->idx = g_idx.data(), out->nidx = uint32_t(g_idx.size());
    out->cmds = g_cmds.data(), out->ncmds = uint32_t(g_cmds.size());
    return g_cmds.empty() ? 0 : 1;
}

}  // namespace

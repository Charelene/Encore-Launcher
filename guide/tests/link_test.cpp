// The chat link client (src/chatlink.cpp) with net.cpp around it, against a fake Encore (this program, speaking include/chat_link_wire.h's
// frames on a loopback listener) and a fake FH2MP server (a loopback HTTP listener answering /v1/community): discovery from data/bin in a
// temp folder, HELLO, CHATS and MESSAGES into the Guide's message data, SEND and SENT, READ, NOTICE into the Guide's toast with its sound,
// a SEND the closing link took with it, the server going away and coming back, a refusal (BYE 4) that leaves the HTTP chat in charge,
// a protocol error (BYE 3), a bad discovery file, BYE 1 when the game closes.
//   build.sh linktest  ->  guide/build/link-test.exe: exit code 0 = every check holds
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>

#include <atomic>
#include <cstdio>
#include <cstring>
#include <deque>
#include <functional>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "chat_link_wire.h"
#include "chatlink.h"
#include "guide.h"
#include "net.h"

static int g_fail;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c), g_fail++; \
    } while (0)

#define DM "2533274790399235"
static const uint64_t ME = 0x0009000000000d01ull, FOX = 0x0009000000000d03ull;

static void log_line(const char* s) { printf("  log: %s\n", s); }

static bool wait_until(const std::function<bool()>& f, int ms) {
    for (ULONGLONG end = GetTickCount64() + ms;;) {
        if (f()) return true;
        if (GetTickCount64() >= end) return false;
        Sleep(20);
    }
}

static bool write_file(const std::wstring& path, const std::string& text) {
    HANDLE f = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    DWORD put = 0;
    bool ok = WriteFile(f, text.data(), DWORD(text.size()), &put, nullptr) && put == text.size();
    CloseHandle(f);
    return ok;
}

static SOCKET listen_any(unsigned* port) {
    SOCKET l = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    sockaddr_in a{};
    a.sin_family = AF_INET, a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bind(l, (const sockaddr*)&a, sizeof a);
    listen(l, 4);
    int len = sizeof a;
    getsockname(l, (sockaddr*)&a, &len);
    *port = ntohs(a.sin_port);
    return l;
}

static bool readable(SOCKET s, int ms) {
    fd_set r;
    FD_ZERO(&r);
    FD_SET(s, &r);
    timeval tv{ms / 1000, (ms % 1000) * 1000};
    return select(0, &r, nullptr, nullptr, &tv) == 1;
}

static SOCKET accept_for(SOCKET l, int ms) { return readable(l, ms) ? accept(l, nullptr, nullptr) : INVALID_SOCKET; }

// ---- the fake FH2MP server: the paths the Guide's worker reads, a request log

struct Http {
    SOCKET l = INVALID_SOCKET;
    unsigned port = 0;
    std::atomic<bool> stop{false};
    std::thread t;
    std::mutex mu;
    std::vector<std::string> seen;  // "METHOD path body"
    std::atomic<int> last_incoming{5};  // 6: the friend wrote again over HTTP ("while linked")

    int count(const std::string& prefix) {
        std::lock_guard<std::mutex> g(mu);
        int n = 0;
        for (const std::string& s : seen) n += s.rfind(prefix, 0) == 0;
        return n;
    }
    std::string last(const std::string& prefix) {
        std::lock_guard<std::mutex> g(mu);
        for (size_t i = seen.size(); i-- > 0;)
            if (seen[i].rfind(prefix, 0) == 0) return seen[i];
        return "";
    }
    void serve(SOCKET c) {
        std::string in;
        size_t head_end;
        char buf[4096];
        while ((head_end = in.find("\r\n\r\n")) == std::string::npos) {
            if (!readable(c, 3000)) return;
            int got = recv(c, buf, sizeof buf, 0);
            if (got <= 0) return;
            in.append(buf, size_t(got));
        }
        size_t length = 0, at = in.find("Content-Length:");
        if (at == std::string::npos) at = in.find("content-length:");
        if (at != std::string::npos && at < head_end) length = strtoul(in.c_str() + at + 15, nullptr, 10);
        while (in.size() < head_end + 4 + length) {
            if (!readable(c, 3000)) return;
            int got = recv(c, buf, sizeof buf, 0);
            if (got <= 0) return;
            in.append(buf, size_t(got));
        }
        std::string line = in.substr(0, in.find("\r\n"));
        std::string method = line.substr(0, line.find(' ')), path = line.substr(line.find(' ') + 1);
        path = path.substr(0, path.find(' '));
        std::string body = in.substr(head_end + 4, length);
        {
            std::lock_guard<std::mutex> g(mu);
            seen.push_back(method + " " + path + " " + body);
        }
        int status = 200;
        std::string out;
        int last = last_incoming.load();
        if (method == "GET" && path == "/v1/community")
            out = "{\"me\":{\"xuid\":2533274790399233,\"gamertag\":\"Me\",\"state\":\"playing\"},"
                  "\"friends\":[{\"xuid\":2533274790399235,\"gamertag\":\"DebugFox\",\"state\":\"online\",\"gamerpicVersion\":1}],"
                  "\"incoming\":[],\"outgoing\":[],\"players\":[],"
                  "\"chats\":[{\"id\":\"2533274790399235\",\"title\":\"DebugFox\",\"last\":\"over http\",\"unread\":1,\"lastIncomingId\":" +
                  std::to_string(last) + "}]}";
        else if (method == "GET" && path == "/v1/community/chat/" DM)
            out = std::string("{\"messages\":[{\"id\":5,\"sender\":2533274790399235,\"gamertag\":\"DebugFox\",\"body\":\"over http\",\"created\":1763510000}") +
                  (last == 6 ? ",{\"id\":6,\"sender\":2533274790399235,\"gamertag\":\"DebugFox\",\"body\":\"while linked\",\"created\":1763510060}" : "") + "]}";
        else if (method == "GET" && path == "/v1/community/invites")
            out = "{\"invites\":[]}";
        else if ((method == "POST" || method == "PATCH") && path == "/v1/community/chat/" DM)
            out = "{}";
        else
            status = 404, out = "{\"error\":\"not_found\"}";
        std::string resp = "HTTP/1.1 " + std::to_string(status) + (status == 200 ? " OK" : " Not Found") + "\r\nContent-Type: application/json\r\nContent-Length: " +
                           std::to_string(out.size()) + "\r\nConnection: close\r\n\r\n" + out;
        send(c, resp.data(), int(resp.size()), 0);
    }
    void start() {
        l = listen_any(&port);
        t = std::thread([this] {
            while (!stop.load()) {
                SOCKET c = accept_for(l, 100);
                if (c == INVALID_SOCKET) continue;
                serve(c);
                shutdown(c, SD_SEND);
                closesocket(c);
            }
        });
    }
    void end() {
        stop.store(true);
        t.join();
        closesocket(l);
    }
};

// ---- the fake Encore: one accepted connection, frames in and out

struct Peer {
    SOCKET s = INVALID_SOCKET;
    std::string in;
    bool eof = false;

    // the next frame within ms: its type and payload; false when none came (eof says whether the connection closed)
    bool frame(int ms, uint16_t* type, std::string* payload) {
        for (ULONGLONG end = GetTickCount64() + ms;;) {
            const uint8_t* p;
            size_t plen, used;
            if (cl_frame((const uint8_t*)in.data(), in.size(), type, &p, &plen, &used) == 1) {
                payload->assign((const char*)p, plen);
                in.erase(0, used);
                return true;
            }
            ULONGLONG now = GetTickCount64();
            if (eof || now >= end || !readable(s, int(end - now))) return false;
            char buf[4096];
            int got = recv(s, buf, sizeof buf, 0);
            if (got <= 0) eof = true;
            else in.append(buf, size_t(got));
        }
    }
    // the next frame, which must be of this type
    bool expect(uint16_t want, std::string* payload, int ms = 3000) {
        uint16_t type = 0;
        if (!frame(ms, &type, payload)) return printf("  (no frame of type %u came)\n", unsigned(want)), false;
        if (type != want) return printf("  (frame of type %u came, not %u)\n", unsigned(type), unsigned(want)), false;
        return true;
    }
    void put(const uint8_t* b, size_t n) { send(s, (const char*)b, int(n), 0); }
    void close() {
        if (s != INVALID_SOCKET) closesocket(s);
        s = INVALID_SOCKET;
    }
};

static uint8_t g_out[CL_MAX_FRAME + 8];
static cl_hello g_hello;
static cl_str g_str;
static cl_send g_send;
static cl_read g_read;

static std::string secret_hex(const uint8_t* secret) {
    std::string h;
    char b[3];
    for (int i = 0; i < 32; i++) snprintf(b, sizeof b, "%02x", secret[i]), h += b;
    return h;
}

// Encore's side of the start: accept the Guide, check its HELLO, say WELCOME and the conversation list
static bool welcome(SOCKET l, Peer* p, const uint8_t* secret, bool chats = true) {
    p->s = accept_for(l, 6000), p->in.clear(), p->eof = false;
    if (p->s == INVALID_SOCKET) return printf("  (the Guide did not connect)\n"), false;
    std::string pl;
    if (!p->expect(CL_HELLO, &pl) || !cl_get_hello((const uint8_t*)pl.data(), pl.size(), &g_hello)) return false;
    CHECK(g_hello.version == 2);
    CHECK(!memcmp(g_hello.secret, secret, 32));
    CHECK(g_hello.pid == GetCurrentProcessId());
    CHECK(g_hello.xuid == ME);  // the session file's
    cl_welcome w{2, CL_WELCOME_E2E, ME};
    p->put(g_out, cl_put_welcome(g_out, sizeof g_out, &w));
    if (chats) {
        cl_list list;
        cl_chats_begin(&list, g_out, sizeof g_out);
        cl_chats_add(&list, "club", 4, "[FHT] FH2MP Testers", 19, "ok, meet at the festival hub", 28, 3, 41, CL_CHAT_CLUB);
        cl_chats_add(&list, DM, 16, "DebugFox", 8, "echo: hi", 8, 1, 9, CL_CHAT_E2E);
        p->put(g_out, cl_list_end(&list));
    }
    return true;
}

static void put_chats(Peer* p, int unread, int64_t last) {
    cl_list list;
    cl_chats_begin(&list, g_out, sizeof g_out);
    cl_chats_add(&list, "club", 4, "[FHT] FH2MP Testers", 19, "ok, meet at the festival hub", 28, 3, 41, CL_CHAT_CLUB);
    cl_chats_add(&list, DM, 16, "DebugFox", 8, "echo: hi", 8, unread, last, CL_CHAT_E2E);
    p->put(g_out, cl_list_end(&list));
}

// the oldest result of this kind within ms; the others wait for their own take
static std::deque<NetResult> g_results;
static bool take(NetOp op, NetResult* r, int ms = 3000) {
    return wait_until([&] {
        NetResult x;
        while (net_take_result(&x)) g_results.push_back(x);
        for (size_t i = 0; i < g_results.size(); i++)
            if (g_results[i].op == op) {
                *r = g_results[i];
                g_results.erase(g_results.begin() + i);
                return true;
            }
        return false;
    }, ms);
}

static const TextMessage* text_with(const Social& s, const char* body) {
    for (const TextMessage& m : s.texts)
        if (m.body == body) return &m;
    return nullptr;
}

// a read of the server now (the worker reads at once when the Guide opens)
static void refresh() { net_guide_open(false), net_guide_open(true); }

int main() {
    WSADATA wd;
    WSAStartup(MAKEWORD(2, 2), &wd);
    wchar_t tmp[MAX_PATH];
    GetTempPathW(MAX_PATH, tmp);
    std::wstring dir = std::wstring(tmp) + L"encore-link-test-" + std::to_wstring(GetCurrentProcessId());
    std::wstring bin = dir + L"\\data\\bin\\";
    CreateDirectoryW(dir.c_str(), nullptr), CreateDirectoryW((dir + L"\\data").c_str(), nullptr), CreateDirectoryW(bin.c_str(), nullptr);
    std::wstring chat_file = bin + L"fh2mp-chat.txt";

    Http http;
    http.start();
    CHECK(write_file(bin + L"fh2mp-session.txt", "xuid=0009000000000d01\ntoken=test-token\n"));
    CHECK(write_file(bin + L"fh2mp-lsp.txt", "http://127.0.0.1:" + std::to_string(http.port) + "\n"));
    chat_link_retry_ms(300);
    net_start(dir, log_line);
    net_guide_open(true);

    // no fh2mp-chat.txt: the HTTP chat is in charge
    CHECK(wait_until([] { const Social s = net_social(); return s.loaded && text_with(s, "over http"); }, 10000));
    CHECK(!chat_link_up());
    CHECK(http.count("GET /v1/community/chat/" DM) >= 1);

    // Encore starts the game: the file, HELLO, WELCOME, CHATS; the DM is opened (the club is not), its MESSAGES, then CLOSE
    uint8_t secret[32];
    for (int i = 0; i < 32; i++) secret[i] = uint8_t(0xa0 + i);
    unsigned port = 0;
    SOCKET l = listen_any(&port);
    CHECK(write_file(chat_file, "port=" + std::to_string(port) + "\nsecret=" + secret_hex(secret) + "\n"));
    Peer p;
    std::string pl;
    CHECK(welcome(l, &p, secret));
    CHECK(p.expect(CL_OPEN, &pl) && cl_get_open((const uint8_t*)pl.data(), pl.size(), &g_str) && !strcmp(g_str.s, DM));
    CHECK(wait_until([] { return chat_link_up(); }, 2000));
    {
        cl_list list;
        cl_messages_begin(&list, g_out, sizeof g_out, DM, 16);
        cl_messages_add(&list, 8, ME, "You", 3, "hi", 2, 1763520000, CL_MSG_SENT);
        cl_messages_add(&list, 9, FOX, "DebugFox", 8, "echo: hi", 8, 1763520003, CL_MSG_UNREAD);
        p.put(g_out, cl_list_end(&list));
    }
    CHECK(p.expect(CL_CLOSE, &pl) && pl.empty());
    CHECK(wait_until([] { return net_social().texts.size() == 1 && net_social().texts[0].body == "echo: hi"; }, 2000));
    {
        Social s = net_social();
        CHECK(s.texts.size() == 1 && !text_with(s, "over http") && !text_with(s, "hi"));  // Encore's messages only, the friend's only
        if (!s.texts.empty()) {
            const TextMessage& m = s.texts[0];
            CHECK(m.id == 9 && m.from == FOX && m.tag == "DebugFox" && m.chat == DM && m.unread && m.created == 1763520003.0);
        }
        CHECK(s.chats.size() == 2);
        if (s.chats.size() == 2) {
            CHECK(s.chats[0].id == "club" && s.chats[0].title == "[FHT] FH2MP Testers" && s.chats[0].unread == 3 && s.chats[0].last_incoming == 41);
            CHECK(s.chats[1].id == DM && s.chats[1].title == "DebugFox" && s.chats[1].last == "echo: hi" && s.chats[1].unread == 1 &&
                  s.chats[1].last_incoming == 9);
        }
        CHECK(s.friends.size() == 1 && s.friends[0].tag == "DebugFox");  // friends stay the server's
    }

    // SEND: Encore's refusal comes back as the result the HTTP path gives, with Encore's words; then one that went
    int posts = http.count("POST /v1/community/chat/");
    net_send_text(FOX, "DebugFox", "ready? \xF0\x9F\x8F\x81");
    CHECK(p.expect(CL_SEND, &pl) && cl_get_send((const uint8_t*)pl.data(), pl.size(), &g_send));
    CHECK(!strcmp(g_send.chat.s, DM) && !strcmp(g_send.text.s, "ready? \xF0\x9F\x8F\x81"));
    uint32_t first = g_send.request;
    p.put(g_out, cl_put_sent(g_out, sizeof g_out, first, 0, "Not friends.", 12));
    NetResult r;
    CHECK(take(NetOp::SendText, &r) && !r.ok && r.message == "Not friends." && r.code == "encore" && r.xuid == FOX && r.name == "DebugFox");
    net_send_text(FOX, "DebugFox", "second");
    CHECK(p.expect(CL_SEND, &pl) && cl_get_send((const uint8_t*)pl.data(), pl.size(), &g_send) && g_send.request != first && !strcmp(g_send.text.s, "second"));
    p.put(g_out, cl_put_sent(g_out, sizeof g_out, g_send.request, 1, "", 0));
    CHECK(take(NetOp::SendText, &r) && r.ok && r.xuid == FOX);
    CHECK(http.count("POST /v1/community/chat/") == posts);  // nothing went over HTTP

    // READ: shown read at once
    net_read_chat(DM, 9);
    CHECK(p.expect(CL_READ, &pl) && cl_get_read((const uint8_t*)pl.data(), pl.size(), &g_read) && !strcmp(g_read.chat.s, DM) && g_read.max_id == 9);
    CHECK(wait_until([] { Social s = net_social(); return s.texts.size() == 1 && !s.texts[0].unread; }, 1000));
    CHECK(http.count("PATCH ") == 0);

    // a new message: CHATS names a newer last incoming id, the DM is read again, the newest is unread. Encore's first answer is what it
    // knows yet (without message 10): the conversation stays open until the MESSAGES that hold it
    put_chats(&p, 1, 10);
    CHECK(p.expect(CL_OPEN, &pl) && cl_get_open((const uint8_t*)pl.data(), pl.size(), &g_str) && !strcmp(g_str.s, DM));
    {
        cl_list list;
        cl_messages_begin(&list, g_out, sizeof g_out, DM, 16);
        p.put(g_out, cl_list_end(&list));
        uint16_t type = 0;
        CHECK(!p.frame(500, &type, &pl));  // no CLOSE yet
    }
    {
        cl_list list;
        cl_messages_begin(&list, g_out, sizeof g_out, DM, 16);
        cl_messages_add(&list, 8, ME, "You", 3, "hi", 2, 1763520000, CL_MSG_READ);
        cl_messages_add(&list, 9, FOX, "DebugFox", 8, "echo: hi", 8, 1763520003, CL_MSG_SEEN);
        cl_messages_add(&list, 10, FOX, "DebugFox", 8, "are you there?", 14, 1763520060, CL_MSG_UNREAD);
        p.put(g_out, cl_list_end(&list));
    }
    CHECK(p.expect(CL_CLOSE, &pl));
    CHECK(wait_until([] { return net_social().texts.size() == 2; }, 2000));
    {
        Social s = net_social();
        CHECK(s.texts.size() == 2 && s.texts[0].id == 10 && s.texts[0].unread && s.texts[1].id == 9 && !s.texts[1].unread);
    }
    // an unknown frame type is skipped; the same last incoming id opens nothing
    p.put((const uint8_t*)"\x03\x00\x00\x00\x4d\x00\x09", 7);
    put_chats(&p, 0, 10);
    {
        uint16_t type = 0;
        CHECK(!p.frame(600, &type, &pl));
    }
    CHECK(chat_link_up());

    // NOTICE: the Guide's new-message toast with its sound; a friend on a new PC; a club post
    p.put(g_out, cl_put_notice(g_out, sizeof g_out, CL_NOTICE_DM, DM, 16, "DebugFox", 8, "are you there?", 14));
    CHECK(take(NetOp::GotText, &r) && r.xuid == FOX && r.name == "DebugFox" && r.id == 0);
    {
        Guide g;
        GuideAssets a;
        AchTier tier = AchTier::Rare;
        CHECK(!g.busy(10));
        g.on_result(r, a, 10);
        CHECK(g.busy(11));
        CHECK(g.take_ach_sound(&tier) && tier == AchTier::Normal);
    }
    p.put(g_out, cl_put_notice(g_out, sizeof g_out, CL_NOTICE_NEW_PC, DM, 16, "DebugFox", 8, "DebugFox is on a new PC.", 24));
    CHECK(take(NetOp::NewPc, &r) && r.xuid == FOX && r.name == "DebugFox");
    {
        Guide g;
        GuideAssets a;
        AchTier tier;
        g.on_result(r, a, 10);
        CHECK(g.busy(11) && g.take_ach_sound(&tier));
    }
    p.put(g_out, cl_put_notice(g_out, sizeof g_out, CL_NOTICE_CLUB, "club", 4, "DebugWolf", 9, "see you there", 13));
    CHECK(take(NetOp::GotPost, &r) && r.xuid == 0 && r.name == "DebugWolf");

    // a message deleted in the Message Center stays hidden with the link
    net_hide_text(10);
    CHECK(wait_until([] { Social s = net_social(); return s.texts.size() == 1 && s.texts[0].id == 9; }, 1000));

    // while the link is up the worker reads the server for friends but no conversation, even one that changed there
    int reads = http.count("GET /v1/community "), chat_reads = http.count("GET /v1/community/chat/");
    http.last_incoming.store(6);
    refresh();
    CHECK(wait_until([&] { return http.count("GET /v1/community ") > reads; }, 5000));
    Sleep(300);
    CHECK(http.count("GET /v1/community/chat/") == chat_reads);
    CHECK(!text_with(net_social(), "while linked"));

    // Encore goes away while a SEND waits for its SENT: that SEND failed ("Connection lost"), the HTTP chat is back, and its first read
    // takes the conversation that changed meanwhile without a toast (Encore told of what came)
    net_send_text(FOX, "DebugFox", "lost");
    CHECK(p.expect(CL_SEND, &pl));
    p.close();
    closesocket(l);
    CHECK(take(NetOp::SendText, &r) && !r.ok && r.code.empty() && r.xuid == FOX);
    CHECK(wait_until([] { return !chat_link_up(); }, 2000));
    CHECK(wait_until([] { const Social s = net_social(); return text_with(s, "over http") && text_with(s, "while linked"); }, 5000));
    CHECK(http.count("GET /v1/community/chat/") == chat_reads + 1);
    CHECK(!take(NetOp::GotText, &r, 1000));

    // Encore comes back on another port: the Guide reads the file again and the link is up again
    l = listen_any(&port);
    CHECK(write_file(chat_file, "port=" + std::to_string(port) + "\nsecret=" + secret_hex(secret) + "\n"));
    CHECK(welcome(l, &p, secret));
    CHECK(p.expect(CL_OPEN, &pl));
    CHECK(wait_until([] { return chat_link_up(); }, 2000));
    // Encore closes (BYE 2): down, and up again on the next try
    p.put(g_out, cl_put_bye(g_out, sizeof g_out, CL_BYE_ENCORE));
    CHECK(wait_until([] { return !chat_link_up(); }, 2000));
    p.close();
    CHECK(welcome(l, &p, secret, false));
    CHECK(wait_until([] { return chat_link_up(); }, 2000));

    // a protocol error (an impossible length): BYE 3 from the Guide, the connection closes
    p.put((const uint8_t*)"\x01\x00\x00\x00\x00\x00", 6);
    CHECK(p.expect(CL_BYE, &pl) && pl.size() == 1 && pl[0] == CL_BYE_PROTOCOL);
    {
        uint16_t type;
        CHECK(!p.frame(2000, &type, &pl) && p.eof);
    }
    CHECK(wait_until([] { return !chat_link_up(); }, 2000));
    p.close();

    // a refusal (BYE 4 to HELLO): no link, the HTTP chat sends and reads; the Guide tries again
    Peer q;
    q.s = accept_for(l, 6000);
    CHECK(q.s != INVALID_SOCKET && q.expect(CL_HELLO, &pl));
    q.put(g_out, cl_put_bye(g_out, sizeof g_out, CL_BYE_REFUSED));
    q.close();
    Sleep(100);
    CHECK(!chat_link_up());
    net_send_text(FOX, "DebugFox", "over http now");
    CHECK(take(NetOp::SendText, &r, 8000) && r.ok && r.xuid == FOX);
    CHECK(http.count("POST /v1/community/chat/" DM) == posts + 1 && http.last("POST ").find("over http now") != std::string::npos);
    net_read_chat(DM, 5);
    CHECK(wait_until([&] { return http.count("PATCH /v1/community/chat/" DM) == 1; }, 8000));
    q.s = accept_for(l, 6000);
    CHECK(q.s != INVALID_SOCKET && q.expect(CL_HELLO, &pl));  // tried again
    q.close();

    // a file that names no port: no tries
    CHECK(write_file(chat_file, "port=abc\nsecret=" + secret_hex(secret) + "\n"));
    {
        SOCKET none = accept_for(l, 1500);
        CHECK(none == INVALID_SOCKET);
        if (none != INVALID_SOCKET) closesocket(none);
    }

    // the game closes: BYE 1, the connection closes, no more tries
    CHECK(write_file(chat_file, "port=" + std::to_string(port) + "\nsecret=" + secret_hex(secret) + "\n"));
    CHECK(welcome(l, &p, secret, false));
    CHECK(wait_until([] { return chat_link_up(); }, 2000));
    chat_link_bye();
    CHECK(p.expect(CL_BYE, &pl) && pl.size() == 1 && pl[0] == CL_BYE_GAME);
    {
        uint16_t type;
        CHECK(!p.frame(2000, &type, &pl) && p.eof);
        SOCKET again = accept_for(l, 1200);
        CHECK(again == INVALID_SOCKET);
        if (again != INVALID_SOCKET) closesocket(again);
    }
    CHECK(!chat_link_up());
    p.close();
    closesocket(l);

    http.end();
    DeleteFileW(chat_file.c_str()), DeleteFileW((bin + L"fh2mp-session.txt").c_str()), DeleteFileW((bin + L"fh2mp-lsp.txt").c_str());
    DeleteFileW((bin + L"fh2mp-guide-hidden.txt").c_str());
    RemoveDirectoryW(bin.c_str()), RemoveDirectoryW((dir + L"\\data").c_str()), RemoveDirectoryW(dir.c_str());
    if (!g_fail) printf("link test: all checks pass\n");
    fflush(stdout);
    // the Guide's HTTP worker has no stop: the process ends with it
    ExitProcess(g_fail != 0);
}

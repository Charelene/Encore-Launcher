// The chat link's client (chatlink.h): one thread with one connection at a time. The socket is non-blocking (Windows: WSAEventSelect
// with an event for the thread's wake; Linux: poll with a pipe for it), so the thread sleeps until Encore sends, the socket has room
// again, an action is queued or a wait runs out (WELCOME within 5 s of HELLO; an opened conversation's MESSAGES holding the last
// incoming message that CHATS named within 5 s of its OPEN, else the next one with what came).
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#else
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>
#endif

#include "chatlink.h"

#include <algorithm>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <mutex>
#include <string>

#include "chat_link_wire.h"
#include "port.h"

namespace {

// ---- the system's side, one signature for both: Winsock and a Win32 event on Windows (as the game's Guide has always had them), BSD
// sockets, poll and a pipe on Linux

const unsigned FOREVER = ~0u;  // a wait without a limit (Windows' INFINITE)

#ifdef _WIN32
typedef SOCKET Sock;
const Sock NO_SOCK = INVALID_SOCKET;
int sock_error() { return WSAGetLastError(); }
bool would_block(int e) { return e == WSAEWOULDBLOCK; }

// a TCP socket that does not block
Sock sock_open() {
    Sock s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (s == INVALID_SOCKET) return s;
    u_long nonblocking = 1;
    ioctlsocket(s, FIONBIO, &nonblocking);
    return s;
}

int sock_send(Sock s, const char* p, int n) { return send(s, p, n, 0); }
void sock_shutdown(Sock s) { shutdown(s, SD_SEND); }
void sock_close(Sock s) { closesocket(s); }

// Connects s to a within 3 s: 0, or why not.
int sock_connect(Sock s, const sockaddr_in& a) {
    int err = 0;
    if (connect(s, (const sockaddr*)&a, sizeof a) != 0) {
        err = WSAGetLastError();
        if (err == WSAEWOULDBLOCK) {
            fd_set w, x;
            FD_ZERO(&w);
            FD_ZERO(&x);
            FD_SET(s, &w);
            FD_SET(s, &x);
            timeval tv{3, 0};
            int len = sizeof err;
            err = 0;
            if (select(0, nullptr, &w, &x, &tv) != 1 || !FD_ISSET(s, &w))
                err = getsockopt(s, SOL_SOCKET, SO_ERROR, (char*)&err, &len) == 0 && err ? err : WSAETIMEDOUT;
        }
    }
    return err;
}

// the thread's wake: an action was queued, the dash gave or took the link, or the game is closing
HANDLE g_wake;
bool wake_made() { return g_wake != nullptr; }
void wake_make() { g_wake = CreateEventW(nullptr, FALSE, FALSE, nullptr); }
void wake() { SetEvent(g_wake); }
void wake_wait(unsigned ms) { WaitForSingleObject(g_wake, ms); }
#else
typedef int Sock;
const Sock NO_SOCK = -1;
int sock_error() { return errno; }
// (a signal that cut a call short: tried again as the socket allows)
bool would_block(int e) { return e == EWOULDBLOCK || e == EAGAIN || e == EINTR; }

#ifdef __APPLE__
// macOS has no SOCK_NONBLOCK, SOCK_CLOEXEC, MSG_NOSIGNAL or pipe2: fcntl sets close-on-exec and non-blocking on a descriptor, and
// SO_NOSIGPIPE keeps a link Encore closed from raising SIGPIPE
bool fd_flags(int fd) {
    int fl = fcntl(fd, F_GETFL);
    return fl >= 0 && fcntl(fd, F_SETFL, fl | O_NONBLOCK) == 0 && fcntl(fd, F_SETFD, FD_CLOEXEC) == 0;
}

// a TCP socket that does not block, and that the games Encore starts do not inherit
Sock sock_open() {
    Sock s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    int on = 1;
    if (s != NO_SOCK && (!fd_flags(s) || setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof on) != 0)) {
        close(s);
        return NO_SOCK;
    }
    return s;
}

int sock_send(Sock s, const char* p, int n) { return int(send(s, p, size_t(n), 0)); }
#else
// a TCP socket that does not block, and that the games Encore starts do not inherit
Sock sock_open() { return socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, IPPROTO_TCP); }

// MSG_NOSIGNAL: a link Encore closed is an error here, not a SIGPIPE for the whole process
int sock_send(Sock s, const char* p, int n) { return int(send(s, p, size_t(n), MSG_NOSIGNAL)); }
#endif
void sock_shutdown(Sock s) { shutdown(s, SHUT_WR); }
void sock_close(Sock s) { close(s); }

int sock_connect(Sock s, const sockaddr_in& a) {
    if (connect(s, (const sockaddr*)&a, sizeof a) == 0) return 0;
    int err = errno;
    if (err != EINPROGRESS && err != EINTR) return err;
    pollfd p{s, POLLOUT, 0};
    int n;
    do n = poll(&p, 1, 3000);
    while (n < 0 && errno == EINTR);
    if (n != 1) return ETIMEDOUT;
    // a refused connection is writable too: SO_ERROR says which
    err = 0;
    socklen_t len = sizeof err;
    if (getsockopt(s, SOL_SOCKET, SO_ERROR, &err, &len) != 0) return errno;
    return err;
}

// the thread's wake, as a pipe: a byte written wakes it, and what was written is read away when it wakes (a Win32 auto-reset event)
int g_wake[2] = {-1, -1};
bool g_wake_made;
bool wake_made() { return g_wake_made; }
void wake_make() {
    g_wake_made = true;
#ifdef __APPLE__
    if (pipe(g_wake) != 0) {
        g_wake[0] = g_wake[1] = -1;
    } else if (!fd_flags(g_wake[0]) || !fd_flags(g_wake[1])) {
        close(g_wake[0]);
        close(g_wake[1]);
        g_wake[0] = g_wake[1] = -1;
    }
#else
    if (pipe2(g_wake, O_CLOEXEC | O_NONBLOCK) != 0) g_wake[0] = g_wake[1] = -1;
#endif
}
void wake() {
    char c = 1;
    ssize_t n = write(g_wake[1], &c, 1);  // (a full pipe is awake already)
    (void)n;
}
void wake_drain() {
    char buf[64];
    while (read(g_wake[0], buf, sizeof buf) > 0) {
    }
}
void wake_wait(unsigned ms) {
    pollfd p{g_wake[0], POLLIN, 0};
    if (poll(&p, 1, ms == FOREVER ? -1 : int(ms)) > 0) wake_drain();
}
#endif

std::mutex g_mu;  // guards everything below that the render side reads or writes
GuidePath g_dir;
void (*g_log)(const char*);
void (*g_changed)();
unsigned g_retry = 10000;
void* g_thread;  // the link's thread (thread_start)
bool g_stop;

bool g_up, g_e2e;
uint64_t g_version;
struct Conv {
    ChatThread t;
    uint8_t flags = 0;
};
std::vector<Conv> g_convs;                               // the last CHATS
std::map<std::string, std::vector<TextMessage>> g_msgs;  // by conversation: the friend's messages, oldest first, the newest 20
struct Op {
    bool send = false;  // SEND, else READ
    uint64_t xuid = 0;
    std::string name, chat, text;
    int64_t max_id = 0;
};
std::deque<Op> g_ops;
std::deque<NetResult> g_results;

// The link thread's own: frames are written here (a SEND is the largest the Guide sends), payloads decoded into these.
uint8_t g_frame[6 + 4 + 2 * (2 + CL_MAX_STR)];
cl_chat g_chat;
cl_message g_msg;
cl_str g_str;
cl_sent g_sent;
cl_notice g_notice;

void logf(const char* fmt, ...) {
    char buf[512];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (g_log) g_log(buf);
}

bool is_club(const Conv& c) { return c.t.id == "club" || (c.flags & CL_CHAT_CLUB); }

// a decimal xuid (a DM's chat id), 0 when it is not one
uint64_t xuid_of(const std::string& chat) {
    if (chat.empty() || chat.size() > 20 || chat.find_first_not_of("0123456789") != std::string::npos) return 0;
    return strtoull(chat.c_str(), nullptr, 10);
}

bool read_small(const GuidePath& path, std::string* out) {
    GuideFile* f = file_open(path);
    if (!f) return false;
    char buf[4096];
    size_t got = 0;
    bool ok = file_read(f, buf, sizeof buf, &got);
    file_close(f);
    if (ok) out->assign(buf, got);
    return ok;
}

int hexval(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

// What fh2mp-chat.txt names ("port=<decimal>", "secret=<64 hex>", a line each), and the session's player for HELLO.
struct Found {
    unsigned port = 0;
    uint8_t secret[32] = {};
    uint64_t xuid = 0;  // fh2mp-session.txt's xuid= (hex, as net.cpp reads it), 0 without a session
    uint64_t gen = 0;   // Encore's dash: which of the links it gave this one is
};

// Encore's dash (chat_link_start_given): the link it gives instead of the discovery file, under g_mu; each change counts up g_given.gen.
bool g_given_mode, g_given_on;
Found g_given;

bool discover(Found* d, std::string* why) {
    {
        std::lock_guard<std::mutex> l(g_mu);
        if (g_given_mode) {
            if (!g_given_on) return *why = "Encore's dash has no link for its Guide now (a game Encore started holds it)", false;
            *d = g_given;
            return true;
        }
    }
    std::string text;
    if (!read_small(path_in(g_dir, "data/bin/fh2mp-chat.txt"), &text)) return *why = "no data\\bin\\fh2mp-chat.txt (the game was not started by Encore)", false;
    bool port = false, secret = false;
    size_t at = 0;
    while (at < text.size()) {
        size_t end = text.find('\n', at);
        std::string line = text.substr(at, end == std::string::npos ? std::string::npos : end - at);
        at = end == std::string::npos ? text.size() : end + 1;
        if (!line.empty() && line.back() == '\r') line.pop_back();
        if (line.rfind("port=", 0) == 0) {
            std::string v = line.substr(5);
            unsigned long p = v.size() <= 5 && !v.empty() && v.find_first_not_of("0123456789") == std::string::npos ? strtoul(v.c_str(), nullptr, 10) : 0;
            port = p > 0 && p < 65536, d->port = unsigned(p);
        } else if (line.rfind("secret=", 0) == 0) {
            secret = line.size() == 7 + 64;
            for (int i = 0; i < 32 && secret; i++) {
                int hi = hexval(line[7 + 2 * i]), lo = hexval(line[8 + 2 * i]);
                if (hi < 0 || lo < 0) secret = false;
                else d->secret[i] = uint8_t(hi * 16 + lo);
            }
        }
    }
    if (!port || !secret) return *why = "data\\bin\\fh2mp-chat.txt holds no port= and secret= lines", false;
    std::string session;
    d->xuid = 0;
    if (read_small(path_in(g_dir, "data/bin/fh2mp-session.txt"), &session)) {
        size_t x = session.find("xuid=");
        if (x != std::string::npos && (x == 0 || session[x - 1] == '\n')) d->xuid = strtoull(session.c_str() + x + 5, nullptr, 16);
    }
    return true;
}

void push_result_locked(NetResult r) {
    if (g_results.size() < 32) g_results.push_back(std::move(r));
}

NetResult send_failed(uint64_t xuid, const std::string& name) {
    NetResult r;
    r.op = NetOp::SendText, r.ok = false, r.xuid = xuid, r.name = name;
    return r;
}

// One connection to Encore.
struct Link {
    Sock s = NO_SOCK;
#ifdef _WIN32
    WSAEVENT ev = WSA_INVALID_EVENT;
#endif
    unsigned port = 0;
    std::string in, out;
    bool welcomed = false, bad = false;
    int bye = 0;                 // Encore's BYE reason, once it said one
    uint64_t hello_by = 0;       // WELCOME by then
    uint32_t next_request = 0;
    std::map<uint32_t, std::pair<uint64_t, std::string>> pending;  // SENDs without their SENT: the friend and their gamertag
    std::map<std::string, int64_t> opened_for;  // a conversation's last incoming id when it was last opened
    std::string waiting;         // the conversation OPEN asked for, until MESSAGES with its last incoming message come
    uint64_t waiting_by = 0;
    std::string open;            // the conversation open at Encore, "" none
};

// What wakes the link's thread for a connection: what Encore sends, room to send again, Encore closing it, and the thread's wake.
#ifdef _WIN32
void watch(Link& k) {
    k.ev = WSACreateEvent();
    WSAEventSelect(k.s, k.ev, FD_READ | FD_WRITE | FD_CLOSE);
}

void unwatch(Link& k) {
    if (k.ev != WSA_INVALID_EVENT) WSACloseEvent(k.ev);
}

// Sleeps until the socket has news (true; closed: Encore closed the connection), or the thread is woken or ms run out (false).
bool wait_link(Link& k, unsigned ms, bool* closed) {
    HANDLE hs[2] = {k.ev, g_wake};
    if (WaitForMultipleObjects(2, hs, FALSE, ms) != WAIT_OBJECT_0) return false;
    WSANETWORKEVENTS ne{};
    WSAEnumNetworkEvents(k.s, k.ev, &ne);
    *closed = (ne.lNetworkEvents & FD_CLOSE) != 0;
    return true;
}
#else
void watch(Link&) {}
void unwatch(Link&) {}

// (room to send is asked for only while something waits to be sent: poll, unlike FD_WRITE, says so for as long as there is room)
bool wait_link(Link& k, unsigned ms, bool* closed) {
    pollfd p[2] = {{k.s, short(POLLIN | (k.out.empty() ? 0 : POLLOUT)), 0}, {g_wake[0], POLLIN, 0}};
    if (poll(p, 2, ms == FOREVER ? -1 : int(ms)) <= 0) return false;
    if (p[1].revents & POLLIN) wake_drain();
    if (!p[0].revents) return false;
    *closed = (p[0].revents & (POLLHUP | POLLERR)) != 0;
    return true;
}
#endif

void put(Link& k, size_t n) {
    if (n) k.out.append((const char*)g_frame, n);
}

// The next conversation to read: one whose last incoming message changed since it was opened (the club's are not listed, as over
// HTTP). With none left the open one is closed.
void sweep(Link& k) {
    if (!k.welcomed || !k.waiting.empty()) return;
    std::vector<Conv> convs;
    {
        std::lock_guard<std::mutex> l(g_mu);
        convs = g_convs;
    }
    for (const Conv& c : convs) {
        if (is_club(c) || c.t.last_incoming <= 0) continue;
        auto it = k.opened_for.find(c.t.id);
        if (it != k.opened_for.end() && it->second == c.t.last_incoming) continue;
        k.opened_for[c.t.id] = c.t.last_incoming;
        size_t n = cl_put_open(g_frame, sizeof g_frame, c.t.id.data(), c.t.id.size());
        if (!n) continue;
        put(k, n);
        k.waiting = k.open = c.t.id, k.waiting_by = tick_ms() + 5000;
        return;
    }
    if (!k.open.empty()) put(k, cl_put_close(g_frame, sizeof g_frame)), k.open.clear();
}

const char* frame_name(uint16_t type) {
    switch (type) {
    case CL_WELCOME: return "WELCOME";
    case CL_CHATS: return "CHATS";
    case CL_MESSAGES: return "MESSAGES";
    case CL_SENT: return "SENT";
    case CL_NOTICE: return "NOTICE";
    case CL_BYE: return "BYE";
    default: return "frame";
    }
}

// One frame from Encore; false when it is a protocol error (a payload of a known type that does not decode, or anything but WELCOME or
// BYE first).
bool handle(Link& k, uint16_t type, const uint8_t* p, size_t n) {
    bool known = type == CL_WELCOME || type == CL_BYE || type == CL_CHATS || type == CL_MESSAGES || type == CL_SENT || type == CL_NOTICE;
    if (!known) return true;  // unknown types, and the Guide's own, are skipped by their length
    bool ok = true;
    if (type == CL_BYE) {
        uint8_t reason = 0;
        ok = cl_get_bye(p, n, &reason);
        if (ok) k.bye = reason ? reason : -1;
    } else if (!k.welcomed) {
        cl_welcome w{};
        if (type != CL_WELCOME) {
            logf("guide: chat link: Encore sent %s before WELCOME: protocol error", frame_name(type));
            return false;
        }
        ok = cl_get_welcome(p, n, &w);
        if (ok && w.version != CL_VERSION) {
            logf("guide: chat link: Encore speaks chat link version %u, this Guide %u: protocol error", unsigned(w.version), unsigned(CL_VERSION));
            return false;
        }
        if (ok) {
            k.welcomed = true;
            {
                std::lock_guard<std::mutex> l(g_mu);
                g_up = true, g_e2e = (w.flags & CL_WELCOME_E2E) != 0, g_version++;
            }
            logf("guide: chat link up: Encore on 127.0.0.1:%u, signed in as %llx, DMs end to end %s: messages through Encore", k.port,
                 (unsigned long long)w.xuid, (w.flags & CL_WELCOME_E2E) ? "now" : "not yet");
            if (g_changed) g_changed();
        }
    } else if (type == CL_CHATS) {
        cl_entries e{};
        std::vector<Conv> list;
        ok = cl_get_chats(p, n, &e);
        while (ok && cl_next_chat(&e, &g_chat)) {
            Conv c;
            c.t.id.assign(g_chat.id.s, g_chat.id.len), c.t.title.assign(g_chat.title.s, g_chat.title.len), c.t.last.assign(g_chat.last.s, g_chat.last.len);
            c.t.unread = std::max(0, int(g_chat.unread)), c.t.last_incoming = g_chat.last_incoming, c.flags = g_chat.flags;
            list.push_back(c);
        }
        if (ok) {
            std::lock_guard<std::mutex> l(g_mu);
            g_convs = list, g_version++;
        }
    } else if (type == CL_MESSAGES) {
        cl_entries e{};
        std::vector<TextMessage> theirs;
        ok = cl_get_messages(p, n, &g_str, &e);
        std::string chat(g_str.s, g_str.len);
        while (ok && cl_next_message(&e, &g_msg)) {
            if (g_msg.state > CL_MSG_SEEN) continue;  // the player's own (sending, sent, read, failed)
            TextMessage m;
            m.id = g_msg.id, m.from = g_msg.sender, m.tag.assign(g_msg.gamertag.s, g_msg.gamertag.len), m.body.assign(g_msg.body.s, g_msg.body.len);
            m.created = double(g_msg.created), m.chat = chat;
            theirs.push_back(m);
        }
        if (ok) {
            if (theirs.size() > 20) theirs.erase(theirs.begin(), theirs.end() - 20);
            {
                std::lock_guard<std::mutex> l(g_mu);
                g_msgs[chat] = theirs, g_version++;
            }
            // read once it holds the last incoming message CHATS named: Encore answers OPEN at once with what it knows (an end-to-end DM
            // whose history is still loading: nothing yet) and again as it learns more, so until then the conversation stays open
            auto want = k.opened_for.find(chat);
            bool whole = false;
            for (const TextMessage& m : theirs) whole |= want != k.opened_for.end() && m.id >= want->second;
            if (k.waiting == chat && whole) k.waiting.clear();
        }
    } else if (type == CL_SENT) {
        ok = cl_get_sent(p, n, &g_sent);
        auto it = ok ? k.pending.find(g_sent.request) : k.pending.end();
        if (it != k.pending.end()) {
            NetResult r = send_failed(it->second.first, it->second.second);
            r.ok = g_sent.ok != 0;
            if (!r.ok) r.message.assign(g_sent.why.s, g_sent.why.len), r.code = "encore";
            if (r.ok) logf("guide: chat link: message to %s (%llx) sent", r.name.c_str(), (unsigned long long)r.xuid);
            else logf("guide: chat link: message to %s (%llx) not sent: %s", r.name.c_str(), (unsigned long long)r.xuid, r.message.c_str());
            k.pending.erase(it);
            std::lock_guard<std::mutex> l(g_mu);
            push_result_locked(r);
        }
    } else if (type == CL_NOTICE) {
        ok = cl_get_notice(p, n, &g_notice);
        if (ok && g_notice.kind >= CL_NOTICE_DM && g_notice.kind <= CL_NOTICE_NEW_PC) {
            std::string chat(g_notice.chat.s, g_notice.chat.len);
            NetResult r;
            r.op = g_notice.kind == CL_NOTICE_DM ? NetOp::GotText : g_notice.kind == CL_NOTICE_CLUB ? NetOp::GotPost : NetOp::NewPc;
            r.ok = true, r.name.assign(g_notice.title.s, g_notice.title.len), r.xuid = g_notice.kind == CL_NOTICE_CLUB ? 0 : xuid_of(chat);
            logf("guide: chat link: Encore tells of %s in chat %s", g_notice.kind == CL_NOTICE_DM ? "a new message" : g_notice.kind == CL_NOTICE_CLUB ? "a new club post" : "a new PC",
                 chat.c_str());
            std::lock_guard<std::mutex> l(g_mu);
            push_result_locked(r);
        }
    }
    if (!ok) logf("guide: chat link: Encore's %s (type %u, %u bytes) does not decode: protocol error", frame_name(type), unsigned(type), unsigned(n));
    return ok;
}

// The actions the render side queued, as frames.
void take_ops(Link& k) {
    std::deque<Op> ops;
    {
        std::lock_guard<std::mutex> l(g_mu);
        ops.swap(g_ops);
    }
    for (const Op& o : ops) {
        if (!o.send) {
            put(k, cl_put_read(g_frame, sizeof g_frame, o.chat.data(), o.chat.size(), o.max_id));
            continue;
        }
        uint32_t request = ++k.next_request;
        size_t len = cl_utf8_cut(o.text.data(), o.text.size(), CL_MAX_STR);
        size_t n = cl_put_send(g_frame, sizeof g_frame, request, o.chat.data(), o.chat.size(), o.text.data(), len);
        if (!n) {
            std::lock_guard<std::mutex> l(g_mu);
            push_result_locked(send_failed(o.xuid, o.name));
            continue;
        }
        put(k, n);
        k.pending[request] = {o.xuid, o.name};
    }
}

// Sends what fits; false when the connection broke.
bool flush(Link& k) {
    while (!k.out.empty()) {
        int n = sock_send(k.s, k.out.data(), int(std::min<size_t>(k.out.size(), 1u << 16)));
        if (n > 0) {
            k.out.erase(0, size_t(n));
            continue;
        }
        return n < 0 && would_block(sock_error());  // wait_link says when there is room again
    }
    return true;
}

// The connection ended: the HTTP chat is in charge again; SENDs that got no SENT failed ("Connection lost").
void finish(Link& k) {
    if (k.s != NO_SOCK) sock_shutdown(k.s), sock_close(k.s);
    unwatch(k);
    bool was_up;
    {
        std::lock_guard<std::mutex> l(g_mu);
        was_up = g_up;
        for (auto& kv : k.pending) push_result_locked(send_failed(kv.second.first, kv.second.second));
        for (const Op& o : g_ops)
            if (o.send) push_result_locked(send_failed(o.xuid, o.name));
        g_ops.clear(), g_convs.clear(), g_msgs.clear();
        if (was_up) g_up = g_e2e = false, g_version++;
    }
    if (was_up && g_changed) g_changed();
}

// Connects to Encore and keeps the link until it ends; returns why it ended (or why there was none), and whether it was up.
std::string run(const Found& d, bool* was_up) {
    Link k;
    k.port = d.port;
    char why[200];
    k.s = sock_open();
    if (k.s == NO_SOCK) return snprintf(why, sizeof why, "no socket (%d)", sock_error()), why;
    sockaddr_in a{};
    a.sin_family = AF_INET, a.sin_port = htons(uint16_t(d.port)), a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int err = sock_connect(k.s, a);
    if (err) {
        sock_close(k.s);
        return snprintf(why, sizeof why, "Encore at 127.0.0.1:%u did not take the connection (%d)", d.port, err), why;
    }
    watch(k);
    cl_hello h{};
    h.version = CL_VERSION, h.pid = process_id(), h.xuid = d.xuid;
    memcpy(h.secret, d.secret, 32);
    put(k, cl_put_hello(g_frame, sizeof g_frame, &h));
    k.hello_by = tick_ms() + 5000;
    std::string ended;
    for (;;) {
        bool stop, taken;
        {
            std::lock_guard<std::mutex> l(g_mu);
            stop = g_stop, taken = g_given_mode && (!g_given_on || g_given.gen != d.gen);
        }
        if (stop) {
            put(k, cl_put_bye(g_frame, sizeof g_frame, CL_BYE_GAME));
            flush(k);
            ended = "the game is closing (BYE 1 sent)";
            break;
        }
        if (taken) {
            put(k, cl_put_bye(g_frame, sizeof g_frame, CL_BYE_GAME));
            flush(k);
            ended = "Encore's dash took the link back or gave another (BYE 1 sent)";
            break;
        }
        if (k.welcomed) take_ops(k), sweep(k);
        if (!flush(k)) {
            snprintf(why, sizeof why, "the connection to Encore broke (%d)", sock_error());
            ended = why;
            break;
        }
        uint64_t now = tick_ms();
        unsigned wait = FOREVER;
        if (!k.welcomed) {
            if (now >= k.hello_by) {
                ended = "Encore did not answer HELLO within 5 s";
                break;
            }
            wait = unsigned(k.hello_by - now);
        } else if (!k.waiting.empty()) {
            if (now >= k.waiting_by) {
                logf("guide: chat link: chat %s: no MESSAGES with its last incoming message %lld within 5 s of OPEN: shown as far as they came",
                     k.waiting.c_str(), (long long)k.opened_for[k.waiting]);
                k.waiting.clear();
                continue;
            }
            wait = unsigned(k.waiting_by - now);
        }
        bool closed = false;
        if (!wait_link(k, wait, &closed)) continue;
        for (;;) {
            char buf[16384];
            int got = int(recv(k.s, buf, sizeof buf, 0));
            if (got > 0) {
                k.in.append(buf, size_t(got));
                continue;
            }
            if (got == 0 || !would_block(sock_error())) closed = true;
            break;
        }
        size_t at = 0;
        while (!k.bad && !k.bye) {
            uint16_t type;
            const uint8_t* p;
            size_t plen, used;
            int r = cl_frame((const uint8_t*)k.in.data() + at, k.in.size() - at, &type, &p, &plen, &used);
            if (r == 0) break;
            if (r < 0) {
                logf("guide: chat link: Encore sent a frame length of %u: protocol error", unsigned(cl_rd((const uint8_t*)k.in.data() + at, 4)));
                k.bad = true;
                break;
            }
            k.bad = !handle(k, type, p, plen);
            at += used;
        }
        k.in.erase(0, at);
        if (k.bad) {
            put(k, cl_put_bye(g_frame, sizeof g_frame, CL_BYE_PROTOCOL));
            flush(k);
            ended = "protocol error (BYE 3 sent)";
            break;
        }
        if (k.bye) {
            snprintf(why, sizeof why, "Encore %s (BYE %d)",
                     k.bye == CL_BYE_ENCORE ? "is closing" : k.bye == CL_BYE_REFUSED ? "refused the game (secret, version or account)"
                     : k.bye == CL_BYE_PROTOCOL ? "saw a protocol error" : "closed the link", k.bye);
            ended = why;
            break;
        }
        if (closed) {
            ended = "Encore closed the connection";
            break;
        }
    }
    finish(k);
    *was_up = k.welcomed;
    return ended;
}

void link_main() {
#ifdef _WIN32
    WSADATA wd;
    if (WSAStartup(MAKEWORD(2, 2), &wd) != 0) {
        logf("guide: chat link off: Winsock did not start (%d); messages over HTTP", WSAGetLastError());
        return;
    }
#endif
    std::string said;  // the last reason there was no link (each said once)
    for (;;) {
        {
            std::lock_guard<std::mutex> l(g_mu);
            if (g_stop) break;
        }
        Found d;
        std::string why;
        bool was_up = false, stop;
        if (discover(&d, &why)) why = run(d, &was_up);
        if (was_up) said.clear();
        unsigned retry;
        bool regiven;  // Encore's dash gave another link (or player) while this one ran: that one is tried at once
        {
            std::lock_guard<std::mutex> l(g_mu);
            stop = g_stop, retry = g_retry, regiven = g_given_mode && g_given_on && g_given.gen != d.gen;
        }
        if (why != said) {
            if (stop) logf("guide: chat link down: %s", why.c_str());
            else logf("guide: %s: %s: messages over HTTP, tried again every %u s", was_up ? "chat link down" : "no chat link", why.c_str(), (retry + 999) / 1000);
        }
        said = why;
        if (stop) break;
        if (!regiven) wake_wait(retry);
    }
}

}  // namespace

void chat_link_retry_ms(unsigned ms) {
    std::lock_guard<std::mutex> l(g_mu);
    g_retry = ms;
}

void chat_link_start(const GuidePath& dir, void (*log)(const char*), void (*changed)()) {
    {
        std::lock_guard<std::mutex> l(g_mu);
        if (wake_made()) return;
        g_dir = dir, g_log = log, g_changed = changed;
        wake_make();
    }
    void* t = thread_start(link_main);
    std::lock_guard<std::mutex> l(g_mu);
    g_thread = t;
}

void chat_link_start_given(void (*log)(const char*), void (*changed)()) {
    {
        std::lock_guard<std::mutex> l(g_mu);
        if (wake_made()) return;
        g_given_mode = true;
    }
    chat_link_start(GuidePath(), log, changed);
}

void chat_link_given(bool on, unsigned port, const uint8_t secret[32]) {
    std::lock_guard<std::mutex> l(g_mu);
    bool same = on == g_given_on && (!on || (port == g_given.port && !memcmp(secret, g_given.secret, 32)));
    if (same) return;
    g_given_on = on;
    if (on) g_given.port = port, memcpy(g_given.secret, secret, 32);
    g_given.gen++;
    if (wake_made()) wake();
}

void chat_link_given_player(uint64_t xuid) {
    std::lock_guard<std::mutex> l(g_mu);
    if (xuid == g_given.xuid) return;
    g_given.xuid = xuid, g_given.gen++;
    if (wake_made()) wake();
}

ChatLinkView chat_link_view() {
    std::lock_guard<std::mutex> l(g_mu);
    ChatLinkView v;
    v.up = g_up, v.e2e = g_e2e, v.version = g_version;
    if (!g_up) return v;
    for (const Conv& c : g_convs) {
        v.chats.push_back(c.t);
        auto it = g_msgs.find(c.t.id);
        if (is_club(c) || it == g_msgs.end()) continue;
        int unread = c.t.unread;  // the newest `unread` of them are unread
        for (size_t i = it->second.size(); i-- > 0;) {
            v.texts.push_back(it->second[i]);
            v.texts.back().unread = unread-- > 0;
        }
    }
    std::stable_sort(v.texts.begin(), v.texts.end(), [](const TextMessage& a, const TextMessage& b) { return a.created > b.created; });
    return v;
}

bool chat_link_up() {
    std::lock_guard<std::mutex> l(g_mu);
    return g_up;
}

bool chat_link_send(uint64_t xuid, const std::string& name, const std::string& text) {
    std::lock_guard<std::mutex> l(g_mu);
    if (!g_up) return false;
    if (g_ops.size() >= 48) {
        push_result_locked(send_failed(xuid, name));
        return true;
    }
    Op o;
    o.send = true, o.xuid = xuid, o.name = name, o.chat = std::to_string(xuid), o.text = text;
    g_ops.push_back(o);
    wake();
    return true;
}

bool chat_link_read(const std::string& chat, int64_t max_id) {
    std::lock_guard<std::mutex> l(g_mu);
    if (!g_up) return false;
    if (g_ops.size() < 48) {
        Op o;
        o.chat = chat, o.max_id = max_id;
        g_ops.push_back(o);
    }
    // read at once on the Guide's pages, until Encore's next CHATS says how many are left
    for (Conv& c : g_convs) {
        if (c.t.id != chat) continue;
        int left = 0;
        for (const TextMessage& m : g_msgs[chat]) left += m.id > max_id;
        c.t.unread = std::min(c.t.unread, left);
    }
    g_version++;
    wake();
    return true;
}

bool chat_link_take_result(NetResult* out) {
    std::lock_guard<std::mutex> l(g_mu);
    if (g_results.empty()) return false;
    *out = std::move(g_results.front());
    g_results.pop_front();
    return true;
}

void chat_link_bye() {
    void* t;
    {
        std::lock_guard<std::mutex> l(g_mu);
        if (!g_thread || g_stop) return;
        g_stop = true, t = g_thread;
    }
    wake();
    thread_wait(t, 500);
}

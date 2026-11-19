// The Guide's chat through Encore: chat link v2 (include/chat_link_wire.h, a copy of FH2MP's shim/src/chat_link_wire.h) over loopback TCP.
// Encore names its port and a secret for this run in data/bin/fh2mp-chat.txt when it starts the game (next to fh2mp-session.txt, and gone
// with it). The link has a thread of its own: it reads that file when it starts and again before every try (every 10 s while there is no
// link), says HELLO with the session's xuid and the game's pid, and keeps the link. While the link is up (Encore said WELCOME) the Messages
// pages take the conversations from Encore's CHATS and each conversation's messages from its MESSAGES (opened one at a time, as the HTTP
// path reads one conversation at a time), sending is SEND and marking read READ, and Encore's NOTICEs are the new-message toasts; while it
// is down, net.cpp's HTTP chat is in charge as before. Friends, presence and lobbies stay on HTTP. The end-to-end DMs' keys stay in Encore:
// only the text it shows comes over. Logs name chat ids, sizes and frame types, never text.
#pragma once

#include <cstdint>
#include <string>
#include <vector>

#include "net.h"

struct ChatLinkView {
    bool up = false;                 // Encore said WELCOME and the link has not closed since
    bool e2e = false;                // WELCOME's flag: DMs are end-to-end now
    std::vector<ChatThread> chats;   // the last CHATS
    std::vector<TextMessage> texts;  // friends' messages of the conversations read so far (the newest 20 each), newest first, the newest
                                     // `unread` of each conversation (CHATS) unread; the club's are not among them (as over HTTP)
    uint64_t version = 0;            // goes up with every change
};

// Starts the link's thread (once). dir: Azimuth's folder (the files are in its data\bin); log: one line each; changed: called from the
// link's thread, outside its lock, after the link went up or down, so that the HTTP side reads again.
void chat_link_start(const std::wstring& dir, void (*log)(const char*), void (*changed)());
// Encore's dash (dash_host.cpp): the link's thread without the discovery file; Encore's port, the secret and the player for HELLO are
// given instead (chat_link_given, chat_link_given_player). Nothing given: no link, and nothing is tried.
void chat_link_start_given(void (*log)(const char*), void (*changed)());
// The dash's link (on), or none (off: a game Encore started holds it; an open link says BYE 1 and is not tried again until given anew).
// A change of either drops an open link and connects with the new one at once.
void chat_link_given(bool on, unsigned port, const uint8_t secret[32]);
void chat_link_given_player(uint64_t xuid);
void chat_link_retry_ms(unsigned ms);  // the time between tries: 10 s (a test sets less before chat_link_start)
ChatLinkView chat_link_view();
bool chat_link_up();
// SEND (the friend's DM) and READ through Encore: true while the link is up, false when it is down (the caller goes over HTTP then).
bool chat_link_send(uint64_t xuid, const std::string& name, const std::string& text);
bool chat_link_read(const std::string& chat, int64_t max_id);
// What came of a SEND (SendText: ok, or Encore's words with the code "encore"; a link that closed first: no code) and what Encore told
// (GotText: a new DM, GotPost: a new club post, NewPc: a friend on a new PC; name: the sender's gamertag, xuid: the friend, 0 for the club).
bool chat_link_take_result(NetResult* out);
// The game is closing (its window went away): BYE 1, and the link is not tried again. Waits up to half a second for the link's thread.
void chat_link_bye();

// Whether the Guide in the game uses the session the launcher wrote at Play (data/bin/fh2mp-session.txt), and how soon it reads the file
// again. Encore's dash gives its session itself (net_start_given) and never comes here.
//
// Two things keep the file's session from being used:
// - its age: FH2MP's shim's rule (FH2MP shim/src/session_age.inc), a file written more than 30 minutes before now, or as far after it, is
//   a leftover of an earlier Play (FH2MP_SESSION_MAX_AGE_S in seconds overrides, 0 = no limit; a time that could not be read is not stale).
// - a refused token: the server answered 401 to the token the file still holds. The worker used to read the file again at once and ask
//   again with the same token, about 32 times a second (the server's invalid_token on /v1/community, up to 220k a day, December 2026); now
//   it asks nothing with that token and reads the file once a minute, until Play writes a new one.
// Either way the player is told to start the game again from Play (SESSION_RESTART). No system calls here: guide/tests/session_gate_test.cpp.
#pragma once

#include <cstdint>
#include <string>

constexpr uint64_t SESSION_MAX_AGE_TICKS = 30ull * 60ull * 10000000ull;  // FILETIME ticks (100 ns): 30 minutes

// The shim's session_is_stale: written and now as FILETIME ticks; max_age 0 = no limit.
inline bool session_is_stale(uint64_t written, uint64_t now, uint64_t max_age) {
    if (!max_age || !written || !now) return false;
    uint64_t age = now >= written ? now - written : written - now;
    return age > max_age;
}

// The age limit as the shim takes it: FH2MP_SESSION_MAX_AGE_S's digits as seconds (none: 0, no limit), or 30 minutes without the variable.
inline uint64_t session_max_age(const char* env) {
    if (!env) return SESSION_MAX_AGE_TICKS;
    uint64_t secs = 0;
    for (const char* c = env; *c >= '0' && *c <= '9'; c++) secs = secs * 10 + uint64_t(*c - '0');
    return secs * 10000000ull;
}

enum class SessionUse { Use, Stale, Refused };

// What the player reads where friends would be when the file's session cannot be used.
constexpr const char* SESSION_RESTART = "Signed out. Restart the game from Play.";

struct SessionGate {
    static constexpr uint64_t RECHECK_MS = 10000;          // no session yet: the file is read again every 10 s
    static constexpr uint64_t REFUSED_RECHECK_MS = 60000;  // the server refused the file's token: once a minute
    std::string refused;  // the token the server last answered 401 to; empty when none was refused

    void refuse(const std::string& token) { refused = token; }

    // A session read from the file: its token, when the file was written and the time now (FILETIME ticks), the age limit.
    SessionUse check(const std::string& token, uint64_t written, uint64_t now, uint64_t max_age) const {
        if (!refused.empty() && token == refused) return SessionUse::Refused;
        if (session_is_stale(written, now, max_age)) return SessionUse::Stale;
        return SessionUse::Use;
    }

    // ms until the file is read again after a read that came to `use` without a session
    static uint64_t wait_ms(SessionUse use) { return use == SessionUse::Refused ? REFUSED_RECHECK_MS : RECHECK_MS; }
};

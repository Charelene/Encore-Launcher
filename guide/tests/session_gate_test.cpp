// The rule for the session the launcher wrote at Play (src/session_gate.h). build.sh sessiontest, then build/session-gate-test.exe: exit
// code 0 = every case holds.
#include <cstdio>

#include "session_gate.h"

static int failures;
#define CHECK(c) ((c) ? (void)0 : (void)(std::printf("FAIL line %d: %s\n", __LINE__, #c), ++failures))

static const uint64_t MINUTE = 60ull * 10000000ull;  // FILETIME ticks
static const uint64_t NOW = 134407296000000000ull;  // 2026-12-03 00:00 UTC in FILETIME ticks (any time will do)

int main() {
    {   // the shim's age rule, as session_age.inc has it
        CHECK(!session_is_stale(NOW - 29 * MINUTE, NOW, SESSION_MAX_AGE_TICKS));
        CHECK(!session_is_stale(NOW - 30 * MINUTE, NOW, SESSION_MAX_AGE_TICKS));  // exactly the limit: still good
        CHECK(session_is_stale(NOW - 30 * MINUTE - 1, NOW, SESSION_MAX_AGE_TICKS));
        CHECK(session_is_stale(NOW - 600 * MINUTE, NOW, SESSION_MAX_AGE_TICKS));
        CHECK(session_is_stale(NOW + 31 * MINUTE, NOW, SESSION_MAX_AGE_TICKS));    // written in the future: as suspect as an old one
        CHECK(!session_is_stale(NOW + 5 * MINUTE, NOW, SESSION_MAX_AGE_TICKS));    // a clock a little off
        CHECK(!session_is_stale(0, NOW, SESSION_MAX_AGE_TICKS));                   // the time could not be read
        CHECK(!session_is_stale(NOW - 600 * MINUTE, 0, SESSION_MAX_AGE_TICKS));
        CHECK(!session_is_stale(NOW - 600 * MINUTE, NOW, 0));                       // no limit (rigs)
    }
    {   // FH2MP_SESSION_MAX_AGE_S as the shim reads it
        CHECK(session_max_age(nullptr) == SESSION_MAX_AGE_TICKS);
        CHECK(session_max_age("0") == 0);
        CHECK(session_max_age("") == 0);
        CHECK(session_max_age("90") == 90ull * 10000000ull);
        CHECK(session_max_age("120s") == 120ull * 10000000ull);
    }
    {   // a fresh file from Play: used
        SessionGate g;
        CHECK(g.check("fh2.aaaa", NOW - 2 * MINUTE, NOW, SESSION_MAX_AGE_TICKS) == SessionUse::Use);
    }
    {   // the server answered 401 to the file's token: while the file still holds it, nothing is asked with it and the file is read once a
        // minute, however fresh it is; Play writing a new token ends it
        SessionGate g;
        g.refuse("fh2.aaaa");
        CHECK(g.check("fh2.aaaa", NOW - 2 * MINUTE, NOW, SESSION_MAX_AGE_TICKS) == SessionUse::Refused);
        CHECK(g.check("fh2.aaaa", NOW - 2 * MINUTE, NOW, 0) == SessionUse::Refused);
        CHECK(SessionGate::wait_ms(SessionUse::Refused) == 60000);
        CHECK(g.check("fh2.bbbb", NOW, NOW, SESSION_MAX_AGE_TICKS) == SessionUse::Use);
    }
    {   // the old worker read the file again at once after a 401 and asked again: a minute of reads is one read now, not thousands
        SessionGate g;
        g.refuse("fh2.aaaa");
        int reads = 0;
        uint64_t next = 0;
        for (uint64_t ms = 0; ms < 60000; ms += 31)
            if (ms >= next) {
                reads++;
                next = ms + SessionGate::wait_ms(g.check("fh2.aaaa", NOW, NOW, SESSION_MAX_AGE_TICKS));
            }
        CHECK(reads == 1);
    }
    {   // a file left over from an earlier Play: stale, read again at the usual pace; a refused token says so first
        SessionGate g;
        CHECK(g.check("fh2.aaaa", NOW - 45 * MINUTE, NOW, SESSION_MAX_AGE_TICKS) == SessionUse::Stale);
        CHECK(SessionGate::wait_ms(SessionUse::Stale) == SessionGate::RECHECK_MS);
        g.refuse("fh2.aaaa");
        CHECK(g.check("fh2.aaaa", NOW - 45 * MINUTE, NOW, SESSION_MAX_AGE_TICKS) == SessionUse::Refused);
    }
    {   // nothing refused yet: an empty token is not taken as the refused one
        SessionGate g;
        CHECK(g.check("", NOW, NOW, SESSION_MAX_AGE_TICKS) == SessionUse::Use);
    }
    if (failures) return std::printf("%d failed\n", failures), 1;
    std::printf("session gate: every case holds\n");
    return 0;
}

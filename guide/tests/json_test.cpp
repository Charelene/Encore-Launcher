// The Guide's JSON reader (src/json.h) and the FH2MP lobby kinds (src/lobbykind.h). build.sh jsontest, then build/json-test.exe: exit code
// 0 = every case holds.
#include <cstdio>

#include "json.h"
#include "lobbykind.h"

static int failures;
#define CHECK(c) ((c) ? (void)0 : (void)(std::printf("FAIL line %d: %s\n", __LINE__, #c), ++failures))

typedef std::pair<std::string, std::string> KindMap;

static KindMap kind_of(const char* json) {
    JVal v;
    if (!json_parse(json, &v)) return {"<not json>", ""};
    return lobby_kind_and_map(v["kind"].str());
}

static bool parses(const char* t) {
    JVal v;
    return json_parse(t, &v);
}

static std::string string_of(const char* t) {
    JVal v;
    return json_parse(t, &v) && v.type == JVal::Str ? v.s : "<not a string>";
}

int main() {
    // \u escapes: four hex digits, a bad digit anywhere refuses the text (it once read "\u000z" as 'c', "\u00z0" as U+0630)
    CHECK(string_of("\"\\u0041\"") == "A");
    CHECK(string_of("\"\\u00e9\"") == "\xc3\xa9");
    CHECK(string_of("\"\\uD83D\\uDE00\"") == "\xf0\x9f\x98\x80");
    CHECK(!parses("\"\\u000z\""));
    CHECK(!parses("\"\\u00z0\""));
    CHECK(!parses("\"\\u0z00\""));
    CHECK(!parses("\"\\uz000\""));
    CHECK(!parses("\"\\u00\""));

    // numbers: JSON's grammar, integers kept exact
    {
        JVal v;
        CHECK(json_parse("9007199254740993", &v) && v.integral && v.i == 9007199254740993LL);
        CHECK(json_parse("-0.5e2", &v) && !v.integral && v.n == -50.0);
        CHECK(json_parse("0", &v) && v.i == 0);
    }
    CHECK(!parses("---+++"));
    CHECK(!parses("-"));
    CHECK(!parses("1."));
    CHECK(!parses("1e"));
    CHECK(!parses(".5"));
    CHECK(!parses("01"));

    // words and trailing text
    {
        JVal v;
        CHECK(json_parse("true", &v) && v.type == JVal::Bool && v.b);
        CHECK(json_parse(" false\r\n", &v) && v.type == JVal::Bool && !v.b);
        CHECK(json_parse("null", &v) && v.type == JVal::Null);
        CHECK(json_parse("{\"a\": [1, \"x\", null]}", &v) && v["a"].a.size() == 3);
    }
    CHECK(!parses("tru"));
    CHECK(!parses("nul"));
    CHECK(!parses("{} trailing"));
    CHECK(!parses("[1] ]"));
    CHECK(!parses(""));

    // FH2MP's Storm Island lobbies (xbl/lobbies.go LobbyKind) are Free Roam and Road Trip on the island's map
    CHECK(lobby_kind_and_map("islandroadtrip") == KindMap("roadtrip", LOBBY_MAP_STORM_ISLAND));
    CHECK(lobby_kind_and_map("islandfreeroam") == KindMap("freeroam", LOBBY_MAP_STORM_ISLAND));
    CHECK(lobby_kind_and_map("islandcarmeet") == KindMap("carmeet", LOBBY_MAP_STORM_ISLAND));

    // the mainland's, FH3's (which name their map apart) and an unknown or empty kind are as they were, with no map from the kind
    CHECK(lobby_kind_and_map("freeroam") == KindMap("freeroam", ""));
    CHECK(lobby_kind_and_map("roadtrip") == KindMap("roadtrip", ""));
    CHECK(lobby_kind_and_map("carmeet") == KindMap("carmeet", ""));
    CHECK(lobby_kind_and_map("") == KindMap("", ""));
    CHECK(lobby_kind_and_map("island") == KindMap("", LOBBY_MAP_STORM_ISLAND));

    // a lobby's kind as the server writes it
    CHECK(kind_of("{\"id\": \"a\", \"kind\": \"islandroadtrip\", \"players\": 1}") == KindMap("roadtrip", LOBBY_MAP_STORM_ISLAND));
    CHECK(kind_of("{\"id\": \"b\", \"kind\": \"freeroam\"}") == KindMap("freeroam", ""));
    CHECK(kind_of("{\"id\": \"c\"}") == KindMap("", ""));

    if (failures) std::printf("%d failed\n", failures);
    else std::printf("json and lobby kinds: all hold\n");
    return failures ? 1 : 0;
}

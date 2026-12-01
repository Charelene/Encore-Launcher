// The Guide's reading of the FH2MP server's JSON: its lobby kinds (src/lobbykind.h), through the same json.h the Guide parses with.
// build.sh jsontest, then build/json-test.exe: exit code 0 = every case holds.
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

int main() {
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
    else std::printf("lobby kinds: all hold\n");
    return failures ? 1 : 0;
}

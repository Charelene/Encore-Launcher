// A lobby kind of the FH2MP server -> (mode, map), as the launcher reads it (encore-core fh2mp_lobbies.rs kind_and_map). Storm Island's
// lobbies are Free Roam and Road Trip lobbies of their own (FH2MP xbl/lobbies.go LobbyKind "islandfreeroam", "islandroadtrip"): the same
// modes on the island's map. The mainland's, and FH3's (which name their map apart), have no map here ("").
#pragma once

#include <string>
#include <utility>

inline const char* const LOBBY_MAP_STORM_ISLAND = "stormisland";

inline std::pair<std::string, std::string> lobby_kind_and_map(const std::string& kind) {
    if (kind.rfind("island", 0) == 0) return {kind.substr(6), LOBBY_MAP_STORM_ISLAND};
    return {kind, ""};
}

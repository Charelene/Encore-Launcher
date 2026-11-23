// What a friend is doing in a game, as their card's `activity` says (FH2MP community.go; Encore's encore-core activity.rs): an action
// and the place, worded "Tuning in Sisteron". The Guide speaks English only; these are the words of Encore's locales/en-US/activity.ftl
// (encore-core's guide_words_match_the_launchers test holds the two together).
#pragma once

#include <string>

namespace activity {

struct Words {
    const char* action;
    const char* text;
};

// ACTIVITY_WORDS: one line per action, in activity.rs ACTIONS order.
inline constexpr Words WORDS[] = {
    {"online", "Online"},
    {"offline", "Offline"},
    {"driving", "Driving"},
    {"freeroam", "Free Roaming"},
    {"roadtrip", "Road Tripping"},
    {"racing", "Racing"},
    {"circuit", "Circuit Racing"},
    {"sprint", "Sprinting"},
    {"cross_country", "Cross Country Racing"},
    {"street_race", "Street Racing"},
    {"showcase", "Racing a Showcase"},
    {"drifting", "Drifting"},
    {"head_to_head", "Racing Head to Head"},
    {"king", "Playing King"},
    {"infection", "Infecting"},
    {"elimination", "Eliminating"},
    {"wager", "Wagering"},
    {"rivals", "Duelling"},
    {"tuning", "Tuning"},
    {"painting", "Painting"},
    {"photo", "Taking Photos"},
    {"autoshow", "Car Shopping"},
    {"auction_house", "Bidding"},
    {"bucket_list", "Bucket Listing"},
    {"car_meet", "At a Car Meet"},
    {"adventure", "Adventuring"},
    {"co_op", "Playing Co-op"},
    {"campaign", "Racing in the Festival"},
    {"forzavista", "In Forzavista"},
};

// "Tuning in Sisteron", the action alone without a place; "" for an action these words do not have.
inline std::string line(const std::string& action, const std::string& place) {
    for (const Words& w : WORDS) {
        if (action == w.action) return place.empty() ? std::string(w.text) : std::string(w.text) + " in " + place;
    }
    return "";
}

// A game's name by its id (Encore's details.rs Game).
inline const char* game_name(const std::string& id) {
    if (id == "fh3") return "Forza Horizon 3";
    return "Forza Horizon 2";
}

}  // namespace activity

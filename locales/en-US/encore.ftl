### Encore Launcher, English (the source language). Translations come from Crowdin into locales/<locale>/encore.ftl.
### The launcher looks like the Xbox 360 dashboard: keep words short, tiles are narrow.

## The four pages of the hub, shown side by side at the top. Lower case on purpose, as on the 360 dashboard.

page-home = home
page-social = social
page-games = games
page-settings = settings
# The Encore theme's blades (the same pages, as the FH2MP Guide's blades)
blade-home = Home
blade-social = Social
blade-games = Games
blade-settings = Settings

## Tiles on the home page

# Starts the selected game
tile-play-game = Play Game
# Online sessions (Free Roam lobbies) the player can join
tile-lobbies = Lobbies
tile-news = News

## Tiles on the social page. The counts sit in the tile's top-left corner.

tile-friends = Friends
# A voice party of up to 12 players
tile-party = Party
tile-messages = Messages
# $count (number): friends online now
friends-online = { $count } online
# $count (number): unread messages
messages-new = { $count } new
# $count (number): lobbies that can be joined
lobbies-open = { $count } open

## Tiles on the games page

tile-my-games = My Games
tile-browse-games = Browse Games
tile-search-games = Search Games

## Tiles on the settings page

tile-profile = Profile
tile-preferences = Preferences
tile-account = Account
# Forza Horizon 2's own settings: offline mode, add-ons, connection, crash reports, setup
tile-fh2 = Forza Horizon 2
# The FH2MP servers this launcher talks to
tile-servers = Servers
# Where the game and Azimuth are on this PC
tile-game-folders = Game folders
tile-controller = Controller
tile-sounds = Sounds
# Settings for this PC: game folders, storage, updates
tile-system = System
tile-folders = Game Folders
tile-storage = Storage
# Linux only: settings for Proton, Steam's compatibility tool the games run in
tile-proton = Proton
# Closes the launcher
tile-exit = Exit

## The Xbox One-style dash's Home (the other words come from the tiles above)

# Opens the launcher's settings
tile-settings = Settings

## The Xbox One-style dash's Settings: the categories down the left, the pages they open as tiles, and the rows on those pages

settings-general = General
settings-account = Account
settings-network = Network
settings-games = Games
# A page under General: the launcher's language, and which console's dashboard it looks like
settings-language-dash = Language & dash
# A page under General
settings-updates-reports = Updates & reports
# A page under Network
settings-connection = Connection
setting-language = Language
# The language choice that follows Windows' own language
setting-language-system = Same as Windows
# Which console's dashboard the launcher looks like
setting-dash = Dashboard
setting-dash-360 = Xbox 360
setting-dash-xb1 = Xbox One
# The FH2MP Guide's own flat look, for the whole dash
setting-dash-encore = Encore
setting-restart-note = The language and the dashboard change as soon as you pick them.
setting-check-updates = Check for updates
setting-crash-report-ask = Offer to send a report after a crash
setting-gamertag = Gamertag
# Shown instead of the gamertag before the player has signed in
setting-not-signed-in = Not signed in
# Solo play without signing in, server checks or downloads
setting-offline = Play offline
# Carry the game's network traffic over TCP every time
setting-tcp-always = Always use TCP for the game
# Switch to TCP for a start when the server gets no UDP answer
setting-tcp-auto = Use TCP when UDP is blocked
# The folder the game is in on this PC
setting-game-folder = Game folder
# Shown for a folder or a text that is empty
setting-not-set = Not set
# Extra command-line arguments the game is started with
setting-extra-args = Extra arguments
# The Extra Options mod for Forza Horizon 2
setting-extra-options = Extra Options
setting-achievements = Achievements
setting-nitro = Nitro
setting-underglow = Underglow
# Play online with the player's own car database (custom cars stay out of events, scores off the boards)
setting-keep-car-packs = Keep my car packs online

## The Xbox 360-style dash's settings: the panel beside the list shows what the focused row is set to

# Over what the focused setting is set to
setting-current = Current Setting
# A setting that is switched on
setting-on = On
# A setting that is switched off
setting-off = Off

## Button legend at the bottom: what a controller button does on this screen

button-select = Select
button-back = Back
button-game-details = Game Details
button-switch-game = Switch Game
button-launch = Launch

## Under the game on Home while Play Game works: $game is the game's name ("Forza Horizon 3")

play-starting = Starting { $game }
play-running = { $game } is running
# Under the game's name on Home while the game Encore started runs
state-running = Running
# Under the game's name on Home: $count (number) players on the game's server now
players-online = { $count } online
# Game Details > Setup in the Encore theme: a part's installed version and the one it needs
setup-needs = { $installed } · needs { $needed }

## While Play Game prepares the game (one line at a time under the game's name)

play-step-azimuth = Checking Azimuth
play-step-server = Connecting to the server
# $part: "FH2MP shim" or "FH3MP shim"
play-step-shim = Checking the { $part }
play-step-addons = Checking add-ons
# Linux only: Proton (Steam's compatibility tool) and the folder it runs the game in get ready
play-step-proton = Preparing Proton
play-step-signin = Signing in
play-step-cars = Getting the car database
play-step-starting = Starting { $game }
# Legend: stops Play Game
button-cancel = Cancel

## Message boxes (the 360's system boxes): their titles and buttons

button-ok = OK
button-yes = Yes
button-no = No
button-try-again = Try Again
# Title of the box that asks to send a report after the game crashed
crash-title = Crash Report
crash-question = The game crashed. Send a report to FH2MP?
# The same question after Forza Horizon 3 crashed (FH3MP is its online service)
crash-question-fh3 = The game crashed. Send a report to FH3MP?
# $error: why sending failed
crash-not-sent = The report wasn't sent: { $error }
crash-sent = Crash report sent.
# Title of a box with a message from the FH2MP server's operators
notice-title = FH2MP
notice-kind = Notice
row-open-in-browser = Open in Browser
maintenance-title = Server Maintenance
update-title = Encore Update
# A button: downloads and installs the newer Encore
button-update = Update Encore
# Play was refused: the server has no account for the key on this PC (a new server). The button opens the keyboard for a gamertag.
new-server-title = New Server
new-server-text = This server doesn't know you yet. Pick a gamertag.
button-pick-gamertag = Pick a Gamertag
# After a game: Encore's memory watch ended it. $grew and $free are in GB, $seconds in seconds.
exit-memory-stop = Encore stopped the game: its memory grew by { $grew } GB in { $seconds } s and your PC had only { $free } GB of RAM left. Please send the crash report or your logs.
# After a game that ended within seconds of its start. $code: its exit code, like 0xc0000005
exit-closed-at-once = The game closed right away (exit code { $code }).
# While the game runs: it did not reach its online services this time. The quoted text is the game's own error.
online-not-started = Online didn't start in this game run ("Unable to connect to the Live configuration servers"). The game keeps running offline; to play online, close the game and press Play.
# A button: opens the folder with the game's logs
button-open-logs = Open Logs Folder
# Closing Encore while a game it started runs
close-title = Game Is Running
close-text = The game keeps running. Close Encore?

## A game's state under its cover in My Games

game-ready = Ready
game-update = Update
game-not-installed = Not installed
# The launcher does not support this game yet
game-not-available = Not available

## Settings screens (the rows of a list; the right panel shows the focused row's current setting)

current-setting = Current Setting
row-theme = Theme
# Preferences > Type: the colour plain or tinted through (the Guide's plastic themes)
row-type = Type
row-color = Color
type-normal = Normal
type-plastic = Plastic
row-language = Language
# The language Windows (or the system) uses
language-system = System language
row-sounds = Navigation sounds
row-fullscreen = Full Screen
value-on = On
value-off = Off
row-gamer-picture = Gamer Picture
# $n (number): which of the stock gamer pictures
gamer-picture-n = Picture { $n }
row-gamertag = Gamertag
# The gamercard's texts
row-motto = Motto
row-real-name = Name
row-location = Location
row-bio = Bio
# Which FH2MP servers the launcher uses
row-server = Server
server-stable = FH2MP
server-dev = FH2MP test servers
# A folder setting that has not been chosen yet
value-not-set = Not set
row-controller = Controller
# The header of the gamer picture grid (the 360's own words)
row-change-gamer-picture = Change Gamer Picture
# Settings > Forza Horizon 2: solo play without signing in to FH2MP, on the same save as online play
row-offline-mode = Offline Mode
# Carries the game's network traffic over TCP always, for networks that block UDP
row-tcp = Connect over TCP
# The game's online settings: offline mode, TCP, crash reports
row-online = Online
# Starts Azimuth with its own window (its settings) before the game
row-azimuth-window = Open Azimuth's Window
# Offers to send a report to FH2MP after the game crashed
row-crash-reports = Offer Crash Reports
# Opens Forza Horizon 2's Game Details on its setup page
row-check-setup = Check My Setup
row-save-manager = Save Manager
# Settings > Game folders: Encore's own settings folder, opened in the file manager
row-data-folder = Data Folder
row-logs-folder = Logs Folder
# Encore's own version
row-version = Version
# Settings > System > Proton (Linux): which Proton build starts the games
row-proton-version = Proton Version
# Linux: what the games start with
row-run-with = Run With
run-proton = Proton
run-wine = Wine
run-custom = Launch Command
row-launch-command = Launch Command
# Under the launch command: the two words it may hold
note-launch-command = {"{"}exe{"}"} is Azimuth, {"{"}dir{"}"} its folder.
# Settings > System > Proton (Linux): the folder Proton keeps its Windows files in (STEAM_COMPAT_DATA_PATH)
row-proton-prefix = Prefix
# A Proton setting left to Encore: the newest Proton, the prefix that holds the game or Encore's own
value-automatic = Automatic
# Under FH2 Extra Options: online play does not start without it
note-needed-online = Needed for online play
# Under Connect over TCP
note-experimental = Experimental
pad-connected = Connected
pad-not-connected = Not connected
# Settings > Preferences, when a newer Encore is released; its value is the new version
row-update-encore = Update Encore
# Under Update Encore: the update waits until the game Encore started has ended
update-game-running = A game is running
# In a folder list: the folder that contains this one
folder-up = Up one level
# Legend: picks the folder whose contents are shown
button-choose-folder = Choose This Folder

## Game Details: a game's pages, switched with LB and RB. Page names are lower case on purpose, as on the 360 dashboard.

details-overview = overview
details-options = options
details-saves = saves
details-setup = setup
# The game's add-ons (mods)
details-mods = mods
details-achievements = achievements
ach-count = { $count } of { $total } Achievements
ach-mod-off = Achievements mod is off
# Legend: LB and RB move between the pages
button-switch = Switch
tile-play-offline = Play Offline
# Opens Azimuth's own window (its settings) before the game
tile-azimuth-settings = Azimuth Settings
tile-mods = Mods
# Under the game's cover when a part of its setup is missing or out of date
state-needs-repair = Needs repair
fact-server = Server
# $count (number): players online now
server-online = Online · { $count } players
server-online-plain = Online
server-unreachable = Unreachable
fact-last-played = Last played
never-played = Never
# $date: the day the profile last saved
saved-on = Saved { $date }
saved-on-mine = Saved { $date } · this account
saves-none = No saves
tile-import-save = Import Save
tile-export-save = Export Save
tile-backups = Backups
# Settings > Profile > Gamer Picture
tile-gamerpic = Gamer Picture
row-stock-pictures = Stock Pictures
row-picture-from-pc = Picture from This PC
row-remove-picture = Remove Picture
picture-changed = Gamer picture changed
picture-unreadable = That file is not a picture Encore can read.
# $name: the save's name (a gamertag, or Azimuth)
save-import-question = Copy { $name } into your profile? Your profile is backed up first.
save-export-question = Copy your profile to Azimuth's own, for playing offline? Azimuth's is backed up first.
save-copied = Save copied
save-refused-title = Save Not Copied
save-admin-question = Windows refused the copy. Try again as administrator?
button-try-admin = Try as Administrator
# The Saves page's row: any profile or backup copied onto any profile, picked in two lists
row-copy-save = Copy a Save
title-copy-from = Copy From
title-copy-to = Copy To
# In those lists: a profile with no save in it
save-empty = Empty
# A profile Azimuth kept when it moved its saves to a new folder; $name: the profile's name
save-azimuth-backup = Azimuth Backup · { $name }
# The two halves of a copy's backup: the save it copied, and the save it replaced; $when: when the copy was made
save-backup-copied = Copied Save · { $when }
save-backup-replaced = Replaced Save · { $when }
# $from, $to: the two saves' names as the lists show them
save-copy-question = Copy { $from } to { $to }? Both are backed up first.
# Setup page: the table's columns (a part, its version here, the version needed)
column-component = Component
column-installed = Installed
column-needed = Needed
# Installs again what is missing or out of date
tile-repair = Repair
# $percent (number): how much is downloaded
install-progress = { $percent } %
install-done = Up to date

## Game Details > mods: Forza Horizon 2's mods. "installed" and "browse" are the page's two halves, switched with LB and RB, lower case
## as on the 360 dashboard. The mod registry is fh2mods.com's list of Forza Horizon 2 mods.

mods-installed = installed
mods-browse = browse
# $count (number): the mods the game has now (the ones FH2MP needs, the add-ons that are on, the ones installed here)
mods-count-installed = { $count } installed
# $count (number): how many mods the mod registry lists
mods-count-registry = { $count } in the registry
mods-registry-unreachable = Cannot reach the mod registry
# A mod FH2MP keeps at its own version, because online play needs it
mod-locked = Required for online
mod-installed = Installed
# A mod that installs with one press
mod-install = Install
# A mod that is installed from its website
mod-website = Website
# $version: the mod's version
mod-version = Version { $version }
# The registry's word for a mod whose author has not given it a version yet
mod-wip = Work in progress
# $author: who made the mod
mod-by = by { $author }
# The tile beside the list: what it does to the mod
tile-locked = Locked
tile-remove = Remove
tile-install = Install
tile-open-website = Open Website
tile-turn-on = Turn On
tile-turn-off = Turn Off
# Legend: opens the mod's page in the browser
button-website = Website
# Notifications; $name: the mod's name
mod-installed-note = { $name } installed
mod-removed-note = { $name } removed
# $count (number): the mod's files the player had changed, left where they are
mod-removed-kept = { $name } removed; { $count } changed files were kept
# Message box titles when an install or a removal failed (the reason follows)
mod-not-installed = Mod Not Installed
mod-not-removed = Mod Not Removed

## My Games

# The screen's title, lower case as on the 360
my-games-title = my games
# $n: the focused title's place, $total: how many titles
games-position = { $n } of { $total }

## Account (Settings > Account, and the first screen when this PC has no account)

button-done = Done
row-new-account = Create Account
row-restore-account = Enter Recovery Code
# The code that brings an account back on another PC
row-recovery-code = Recovery Code
row-invite-code = Invite Code
row-copy = Copy
row-save-code = Save to Documents
row-done = Done
copied = Copied
# $path: the file the code was saved in
saved-to = Saved to { $path }
account-creating = Creating account…
account-restoring = Signing in…
account-renaming = Updating profile…
account-saving = Saving…
# While the account key is read and the system keyring may be asking for its password
keyring-waiting = Waiting for your keyring
keyring-unlock = Unlock it if a prompt appears
keyring-failed = Couldn't read the keyring
invite-needed = This server takes new accounts with an invite code.
# The first screen when this PC has no account (the 360's sign-in list)
signin-title = Sign In
row-create-profile = Create Profile
row-recover-profile = Recover Profile
# The Encore theme's first run (canvas A0): its pages' titles, its first rows, and which page of the six it is
setup-welcome = Welcome
setup-create-account = Create a New Account
setup-have-code = I Have a Recovery Code
setup-your-gamertag = Your gamertag
setup-recovery-code = Recovery code
setup-your-code = Your recovery code
# $step (number): this page; $total (number): how many there are
setup-step = { $step } of { $total }
setup-use-azimuth-folder = Use My Azimuth Folder
# A folder the first run found or was given, beside its path
setup-found = Found
setup-choose-another = Choose Another Folder
setup-choose-folder = Choose a Folder
setup-setting-up = Setting up
setup-continue = Continue
setup-linux = Linux support
setup-ready = Ready to play
# $game: the game's name
setup-play = Play { $game }
setup-to-dash = Go to the Dash
# Beside a new account's recovery code
recovery-explain = This code is the only way back into your account on another PC. Keep it somewhere safe and private: whoever has it can play as you.
row-saved-it = I've Saved It
signed-in-title = Signed In
# $gamertag: the account's gamertag
signed-in-as = You're signed in as { $gamertag }.
row-customize-profile = Customize Profile
# After a new account (the FH2MP launcher's setup goes on to Azimuth), and System > Game Folders > Azimuth
row-set-up-azimuth = Set Up Azimuth
row-azimuth-folder = Azimuth Folder
row-download-azimuth = Download Azimuth
row-azimuth-zip = Use a ZIP File
row-support-azimuth = Support Azimuth
value-installed = Installed
# Under the Azimuth list (the FH2MP launcher's setup credit)
azimuth-credit = Azimuth is by Almost There Games. Encore is not affiliated with Almost There Games.
# An Azimuth folder was chosen that holds other files
folder-not-azimuth = This folder holds other files. Choose an Azimuth folder or an empty one.
azimuth-installing = Installing Azimuth
# $version: Azimuth's version
azimuth-installed = Azimuth { $version } installed
azimuth-install-failed = Azimuth wasn't installed
# The server's answer while a gamertag is typed; $gamertag: the name typed
name-available = { $gamertag } is available.
row-account-id = Account ID
# Asked before Settings > Account shows the recovery code
recovery-question = Your recovery code signs in to your account on any PC. Show it now?
# $game: the game's name
folder-not-game = This folder doesn't hold { $game }.
# A Proton prefix folder was chosen that holds other files
folder-not-prefix = This folder is neither empty nor a Proton prefix.

## The on-screen keyboard's keys (the FH2MP Guide's words)

kb-left = Left
kb-right = Right
kb-symbols = Symbols
kb-accents = Accents
kb-caps = Caps
kb-backspace = Backspace
kb-space = Space
kb-done = Done

## Friends, Messages and Lobbies (the Guide's three-tab page) and a conversation

# Legend: Y opens the keyboard to ask a player, by gamertag or player ID, to be a friend
button-add-friend = Add Friend
# Legend in a conversation: Y opens the keyboard to write in it
button-reply = Reply
button-accept = Accept
button-decline = Decline
button-cancel-request = Cancel Request
# A row of the Friends tab: this player asked you to be friends
friend-request = Friend Request
# A row of the Friends tab: you asked this player to be friends
friend-request-sent = Friend Request Sent
# $gamertag: the player who asked
friend-request-from = { $gamertag } wants to be your friend.
# $gamertag: the player asked; also the note once a request went out
friend-request-sent-to = Friend request sent to { $gamertag }.
presence-online = Online
presence-offline = Offline
presence-playing = Playing
# What a friend in a game is doing: the game's lobby kind
lobby-in-freeroam = In Free Roam
lobby-on-roadtrip = On a Road Trip
# In a conversation, your own messages are from
chat-you = You
# A conversation's row: how many messages you have not read
chat-unread = { $count } new
friends-none = No friends yet.
chats-none = No conversations.
lobbies-none = No lobbies open.
chat-empty = No messages this week.
# $gamertag: a friend whose PC changed: their end-to-end messages start again on the new one
chat-new-pc = { $gamertag } is on a new PC.
social-loading = Signing in…

## A player's card (the Guide's Profile)

card-gamer-profile = Gamer Profile
card-personal-profile = Personal Profile
row-send-message = Send Message
row-invite-to-club = Invite to Club
# Copies the player's ID (like 0x9000000000001) for adding them as a friend
row-copy-player-id = Copy Player ID
row-remove-friend = Remove Friend
row-accept-request = Accept Friend Request
row-decline-request = Decline Friend Request
row-cancel-request = Cancel Friend Request
row-send-request = Send Friend Request
row-view-bio = View Bio
# The gamer card's facts
fact-club = Club
fact-gamerscore = Gamerscore
# Presence under the card: this player asked you to be friends
wants-to-be-friend = Wants to be your friend
# $ago: how long ago, like "3 h ago"
presence-last-online = Last online { $ago }
# The 360's words for a profile text the player has not set
profile-no-motto = (No motto)
profile-no-name = (No name)
profile-no-location = (No location)
profile-no-bio = (No bio)
# $gamertag: the friend to remove
remove-friend-question = Remove { $gamertag } from your friends?
# $gamertag: the player invited
club-invite-sent = Club invite sent to { $gamertag }.
player-id-copied = Player ID copied.

## Lobbies of Forza Horizon 3 and Forza Horizon 2 (each server's lobby list and a seat held for five minutes)

lobby-mode-freeroam = Online Free Roam
lobby-mode-roadtrip = Online Adventure
# Forza Horizon 2's road trip lobbies (the game's own name for the mode)
lobby-mode-roadtrip-fh2 = Online Road Trip
# $status: what the lobby is doing, in the server's words; $event, $events (numbers): the Road Trip's event of how many
lobby-status-event = Event { $event } of { $events } · { $status }
# A Forza Horizon 2 lobby's name: the first characters of its id
fact-lobby = Lobby
lobby-map-mainland = Australia
lobby-map-blizzard = Blizzard Mountain
lobby-map-hotwheels = Hot Wheels
lobby-yours = Your new lobby
lobby-full = Full
# $players, $capacity (numbers): players in a lobby of how many
lobby-count = { $players } of { $capacity }
lobby-tab-lobby = Lobby
lobby-tab-players = Players
# $count (number)
lobby-tab-players-count = Players ({ $count })
row-hold-spot = Hold a Spot
row-release-spot = Let the Spot Go
# $game: the game's name
row-play-game = Play { $game }
fact-map = Map
fact-players = Players
fact-spots-held = Spots held
spot-held = Spot held for you
spot-held-note = A spot is held for 5 minutes. Press Play, then enter the game's { $mode }.
button-new-lobby = New Lobby
new-lobby-title = New Lobby
new-lobby-text = A spot in a new lobby is held for you for 5 minutes.
lobbies-off = This server has no lobbies.

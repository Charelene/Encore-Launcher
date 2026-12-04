### Encore Launcher, English (the source language). Translations come from Crowdin into locales/<locale>/encore.ftl.
### The launcher looks like the Xbox 360 dashboard: keep words short, tiles are narrow.


## The four pages of the hub, shown side by side at the top. Lower case on purpose, as on the 360 dashboard.

page-home = start
page-social = społeczność
page-games = gry
page-settings = ustawienia
# The Encore theme's blades (the same pages, as the FH2MP Guide's blades)
blade-home = Start
blade-social = Społeczność
blade-games = Gry
blade-settings = Ustawienia

## Tiles on the home page

# Starts the selected game
tile-play-game = Uruchom Grę
# Online sessions (Free Roam lobbies) the player can join
tile-lobbies = Lobby
tile-news = Wiadomości

## Tiles on the social page. The counts sit in the tile's top-left corner.

tile-friends = Znajomi
# A voice party of up to 12 players
tile-party = Zespół
tile-messages = Wiadomości
# $count (number): friends online now
friends-online = { $count } online
# $count (number): unread messages
messages-new = { $count } nowych
# $count (number): lobbies that can be joined
lobbies-open = { $count } otwartych

## Tiles on the games page

tile-my-games = Moje gry
tile-browse-games = Przeglądaj gry
tile-search-games = Szukaj gier

## Tiles on the settings page

tile-profile = Profil
tile-preferences = Preferencje
tile-account = Konto
# Forza Horizon 2's own settings: offline mode, add-ons, connection, crash reports, setup
tile-fh2 = Forza Horizon 2
# The FH2MP servers this launcher talks to
tile-servers = Serwery
# Where the game and Azimuth are on this PC
tile-game-folders = Folder gry
tile-controller = Kontroler
tile-sounds = Dźwięk
# Settings for this PC: game folders, storage, updates
tile-system = System
tile-folders = Folder gry
tile-storage = Pamięć
# Linux only: settings for Proton, Steam's compatibility tool the games run in
tile-proton = Proton
# Closes the launcher
tile-exit = Wyjdź

## The Xbox One-style dash's Home (the other words come from the tiles above)

# Opens the launcher's settings
tile-settings = Ustawienia

## The Xbox One-style dash's Settings: the categories down the left, the pages they open as tiles, and the rows on those pages

settings-general = Ogólne
settings-account = Konto
settings-network = Sieć
settings-games = Gry
# A page under General: the launcher's language, and which console's dashboard it looks like
settings-language-dash = Język i panel główny
# A page under General
settings-updates-reports = Aktualizacje i zgłoszenia
# A page under Network
settings-connection = Połączenie
setting-language = Język
# The language choice that follows Windows' own language
setting-language-system = Język systemu
# Which console's dashboard the launcher looks like
setting-dash = Panel główny
setting-dash-360 = Xbox 360
setting-dash-xb1 = Xbox One
# The FH2MP Guide's own flat look, for the whole dash
setting-dash-encore = Encore
setting-restart-note = Zmiana języka i pulpitu następuje natychmiast.
setting-check-updates = Sprawdź dostępność aktualizacji
setting-crash-report-ask = Wyślij raport po wystąpieniu błędu
setting-gamertag = Pseudonim
# Shown instead of the gamertag before the player has signed in
setting-not-signed-in = Nie zalogowano
# Solo play without signing in, server checks or downloads
setting-offline = Graj offline
# Carry the game's network traffic over TCP every time
setting-tcp-always = Zawsze używaj TCP w grze
# Switch to TCP for a start when the server gets no UDP answer
setting-tcp-auto = Używaj TCP, gdy UDP jest zablokowane
# The folder the game is in on this PC
setting-game-folder = Folder gry
# Shown for a folder or a text that is empty
setting-not-set = Nie ustawiono
# Extra command-line arguments the game is started with
setting-extra-args = Dodatkowe argumenty
# The Extra Options mod for Forza Horizon 2
setting-extra-options = Opcje dodatkowe
setting-achievements = Osiągnięcia
setting-nitro = Nitro
setting-underglow = Neony
# Play online with the player's own car database (custom cars stay out of events, scores off the boards)
setting-keep-car-packs = Przechowuj moje paczki samochodów online

## The Xbox 360-style dash's settings: the panel beside the list shows what the focused row is set to

# Over what the focused setting is set to
setting-current = Aktualne ustawienia
# A setting that is switched on
setting-on = Wł
# A setting that is switched off
setting-off = Wył

## Button legend at the bottom: what a controller button does on this screen

button-select = Wybierz
button-back = Powrót
button-game-details = Szczegóły gry
button-switch-game = Zmień grę
button-launch = Uruchom

## Under the game on Home while Play Game works: $game is the game's name ("Forza Horizon 3")

play-starting = Uruchamianie { $game}
play-running = { $game } jest uruchomiona
# Under the game's name on Home while the game Encore started runs
state-running = Uruchomiona
# Under the game's name on Home: $count (number) players on the game's server now
players-online = { $count } online
# Game Details > Setup in the Encore theme: a part's installed version and the one it needs
setup-needs = { $installed } · wymaga { $needed}

## While Play Game prepares the game (one line at a time under the game's name)

play-step-azimuth = Sprawdzanie Azimuth
play-step-server = Łączenie z serwerem
# $part: "FH2MP shim" or "FH3MP shim"
play-step-shim = Sprawdzanie { $part}
play-step-addons = Sprawdzanie dodatków
# Linux only: Proton (Steam's compatibility tool) and the folder it runs the game in get ready
play-step-proton = Przygotowywanie Proton
play-step-crossover = Przygotowywanie CrossOver
play-step-signin = Logowanie
play-step-cars = Pobieranie bazy danych samochodów
play-step-starting = Uruchamianie { $game}
# Legend: stops Play Game
button-cancel = Anuluj

## Message boxes (the 360's system boxes): their titles and buttons

button-ok = OK
button-yes = Tak
button-no = Nie
button-try-again = Spróbuj ponownie
# Title of the box that asks to send a report after the game crashed
crash-title = Zgłoszenie awarii
crash-question = Gra uległa awarii. Wysłać raport do FH2MP?
# The same question after Forza Horizon 3 crashed (FH3MP is its online service)
crash-question-fh3 = Gra uległa awarii. Wysłać raport do FH3MP?
# $error: why sending failed
crash-not-sent = Raport nie został wysłany: { $error}
crash-sent = Wysłano raport o awarii.
# Title of a box with a message from the FH2MP server's operators
notice-title = FH2MP
notice-kind = Powiadomienie
row-open-in-browser = Otwórz w przeglądarce
maintenance-title = Przerwa techniczna serwera
update-title = Aktualizacja Encore
# A button: downloads and installs the newer Encore
button-update = Aktualizuj Encore
# Play was refused: the server has no account for the key on this PC (a new server). The button opens the keyboard for a gamertag.
new-server-title = Nowy serwer
new-server-text = Ten serwer jeszcze Cię nie zna. Wybierz pseudonim.
button-pick-gamertag = Wybierz pseudonim
# After a game: Encore's memory watch ended it. $grew and $free are in GB, $seconds in seconds.
exit-memory-stop = Encore zatrzymał grę: jego zużycie pamięci wzrosło o { $grew } GB w { $seconds } s, a twój komputer miał tylko { $free } GB RAM dostępnych. Prosimy o przesłanie raportu o awarii lub swoje logi.
# After a game that ended within seconds of its start. $code: its exit code, like 0xc0000005
exit-closed-at-once = Gra nieoczekiwanie zakończyła działanie (kod wyjściowy { $code}).
# While the game runs: it did not reach its online services this time. The quoted text is the game's own error.
online-not-started = Tryb online nie uruchomił się podczas tej sesji gry („Nie można połączyć się z serwerami konfiguracji usługi Live”). Gra będzie działać dalej w trybie offline. Aby grać online, zamknij grę i kliknij „Graj”.
# A button: opens the folder with the game's logs
button-open-logs = Otwórz folder logów
# Closing Encore while a game it started runs
close-title = Gra jest uruchomiona
close-text = Gra nadal działa. Zamknąć Encore?

## A game's state under its cover in My Games

game-ready = Gotowa
game-update = Aktualizacja
game-not-installed = Nie zainstalowano
# The launcher does not support this game yet
game-not-available = Niedostępna

## Settings screens (the rows of a list; the right panel shows the focused row's current setting)

current-setting = Aktualne ustawienia
row-theme = Motyw
# Preferences > Type: the colour plain or tinted through (the Guide's plastic themes)
row-type = Rodzaj
row-color = Kolory
type-normal = Normalne
type-plastic = Plastikowe
row-language = Język
# The language Windows (or the system) uses
language-system = Język systemu
row-sounds = Dźwięki nawigacji
row-fullscreen = Pełny ekran
value-on = Wł
value-off = Wył
row-gamer-picture = Zdjęcie gracza
# $n (number): which of the stock gamer pictures
gamer-picture-n = Zdjęcie { $n}
row-gamertag = Pseudonim
row-avatar = Awatar
# The box after selecting your avatar on the social page; Yes opens the avatar editor
avatar-open-question = To otworzy edytor awatarów. Kontynuować?
# A toast while the avatar editor's files are read (downloaded the first time)
avatar-loading = Przygotowanie edytora awatarów
avatar-saved = Twój awatar został zapisany
# Toasts after Save and Exit: the avatar made into the Forza Horizon 2 driver (Extra Options' Player Character)
avatar-driver-making = Ustawianie awatara jako kierowcy
avatar-driver-in = Twój awatar jest ustawiony jako Twój kierowca
avatar-driver-listed = Twój awatar znajduje się na liście kierowców Extra Options
avatar-driver-later = Twój awatar będzie Twoim kierowcą podczas następnej gry
# $why: what went wrong, as the build or the install says it
avatar-driver-failed = Twój awatar nie mógł być ustawiony jako Twój kierowca: { $why }
# The gamercard's texts
row-motto = Motto
row-real-name = Imię
row-location = Lokalizacja
row-bio = Biografia
# Which FH2MP servers the launcher uses
row-server = Serwer
server-stable = FH2MP
server-dev = Serwery testowe FH2MP
# A folder setting that has not been chosen yet
value-not-set = Nie ustawiono
row-controller = Kontroler
# The header of the gamer picture grid (the 360's own words)
row-change-gamer-picture = Zmień zdjęcie gracza
# Settings > Forza Horizon 2: solo play without signing in to FH2MP, on the same save as online play
row-offline-mode = Tryb offline
# Carries the game's network traffic over TCP always, for networks that block UDP
row-tcp = Połącz przez TCP
# The game's online settings: offline mode, TCP, crash reports
row-online = Online
# Starts Azimuth with its own window (its settings) before the game
row-azimuth-window = Otwórz folder Azimuth
# Offers to send a report to FH2MP after the game crashed
row-crash-reports = Proponuj wysyłanie raportów o awariach
# Opens Forza Horizon 2's Game Details on its setup page
row-check-setup = Sprawdź moją konfigurację
row-save-manager = Menedżer zapisów
# Settings > Game folders: Encore's own settings folder, opened in the file manager
row-data-folder = Folder danych
row-logs-folder = Folder logów
# Encore's own version
row-version = Wersja
# Settings > System > Proton (Linux): which Proton build starts the games
row-proton-version = Wersja Proton
# Linux: what the games start with
row-run-with = Uruchom przez
run-proton = Proton
run-wine = Wine
run-custom = Opcje uruchamiania
row-launch-command = Opcje uruchamiania
# Under the launch command: the two words it may hold
note-launch-command = { "{" }exe{ "}" } to Azimuth, { "{" }dir{ "}" } jego folder.
# Settings > System > Proton (Linux): the folder Proton keeps its Windows files in (STEAM_COMPAT_DATA_PATH)
row-proton-prefix = Prefiks
# A Proton setting left to Encore: the newest Proton, the prefix that holds the game or Encore's own
value-automatic = Automatyczna
# Under FH2 Extra Options: online play does not start without it
note-needed-online = Wymagane do gry online
# Under Connect over TCP
note-experimental = Eksperymentalne
pad-connected = Podłączony
pad-not-connected = Nie podłączony
# Settings > Preferences, when a newer Encore is released; its value is the new version
row-update-encore = Aktualizuj Encore
# The same row once the newer Encore is downloaded: a press restarts Encore into it
row-restart-update = Uruchom ponownie, aby zaktualizować
# Under Update Encore: the update waits until the game Encore started has ended
update-game-running = Gra jest uruchomiona
# In a folder list: the folder that contains this one
folder-up = Folder nadrzędny
# Legend: picks the folder whose contents are shown
button-choose-folder = Wybierz ten folder

## Game Details: a game's pages, switched with LB and RB. Page names are lower case on purpose, as on the 360 dashboard.

details-overview = przegląd
details-options = opcje
details-saves = zapisy
details-setup = konfiguracja
# The game's add-ons (mods)
details-mods = mody
details-achievements = osiągnięcia
ach-count = { $count } z { $total } Osiągnięć
ach-mod-off = Mod osiągnięć jest wyłączony
# Legend: LB and RB move between the pages
button-switch = Przełącz
tile-play-offline = Graj offline
# Opens Azimuth's own window (its settings) before the game
tile-azimuth-settings = Ustawienia Azimuth
tile-mods = Mody
# Under the game's cover when a part of its setup is missing or out of date
state-needs-repair = Wymaga naprawy
fact-server = Serwer
# $count (number): players online now
server-online = Online · { $count } graczy
server-online-plain = Online
server-unreachable = Nieosiągalny
fact-last-played = Ostatnio uruchamiane
never-played = Nigdy
# $date: the day the profile last saved
saved-on = Zapisano { $date}
saved-on-mine = Zapisano { $date } · na tym koncie
saves-none = Brak zapisów
tile-import-save = Importuj zapis
tile-export-save = Eksportuj zapis
tile-backups = Kopie zapasowe
# Settings > Profile > Gamer Picture
tile-gamerpic = Zdjęcie gracza
row-stock-pictures = Domyślne zdjęcia
row-picture-from-pc = Obraz z tego komputera
row-remove-picture = Usuń zdjęcie
picture-changed = Zdjęcie gracza zostało zmienione
picture-unreadable = Format pliku zdjęcia nie jest obsługiwany przez Encore.
# $name: the save's name (a gamertag, or Azimuth)
save-import-question = Skopiować { $name } do Twojego profilu? Najpierw zostanie utworzona kopia zapasowa obecnego profilu.
save-export-question = Skopiować Twój profil do profilu Azimuth, aby grać offline? Najpierw zostanie utworzona kopia zapasowa profilu Azimuth.
save-copied = Zapis skopiowany
save-refused-title = Zapis nie został skopiowany
save-admin-question = Windows odmówił skopiowania plików. Spróbować ponownie jako administrator?
button-try-admin = Spróbuj jako administrator
# The Saves page's row: any profile or backup copied onto any profile, picked in two lists
row-copy-save = Skopiuj zapis
title-copy-from = Kopiuj z
title-copy-to = Kopiuj do
# In those lists: a profile with no save in it
save-empty = Pusty
# A profile Azimuth kept when it moved its saves to a new folder; $name: the profile's name
save-azimuth-backup = Kopia zapasowa Azimuth · { $name}
# The two halves of a copy's backup: the save it copied, and the save it replaced; $when: when the copy was made
save-backup-copied = Skopiowano zapis · { $when}
save-backup-replaced = Nadpisano zapis · { $when }
# $from, $to: the two saves' names as the lists show them
save-copy-question = Skopiować { $from } do { $to }? Najpierw zostaną utworzone kopie zapasowe obu profili.
# Setup page: the table's columns (a part, its version here, the version needed)
column-component = Składnik
column-installed = Zainstalowano
column-needed = Wymagane
# Installs again what is missing or out of date
tile-repair = Napraw
# $percent (number): how much is downloaded
install-progress = { $percent } %
install-done = Aktualne

## Game Details > mods: Forza Horizon 2's mods. "installed" and "browse" are the page's two halves, switched with LB and RB, lower case
## as on the 360 dashboard. The mod registry is fh2mods.com's list of Forza Horizon 2 mods.

mods-installed = zainstalowano
mods-browse = przeglądaj
# $count (number): the mods the game has now (the ones FH2MP needs, the add-ons that are on, the ones installed here)
mods-count-installed = { $count } zainstalowano
# $count (number): how many mods the mod registry lists
mods-count-registry = { $count } w rejestrze
mods-registry-unreachable = Nie można połączyć się z rejestrem modów
# A mod FH2MP keeps at its own version, because online play needs it
mod-locked = Wymagane dla trybu online
mod-installed = Zainstalowano
# A mod that installs with one press
mod-install = Zainstaluj
# A mod that is installed from its website
mod-website = Strona internetowa
# $version: the mod's version
mod-version = Wersja { $version}
# The registry's word for a mod whose author has not given it a version yet
mod-wip = W fazie rozwoju
# $author: who made the mod
mod-by = autor: { $author}
# The tile beside the list: what it does to the mod
tile-locked = Zablokowany
tile-remove = Usuń
tile-install = Zainstaluj
tile-open-website = Otwórz stronę internetową
tile-turn-on = Włącz
tile-turn-off = Wyłącz
# Legend: opens the mod's page in the browser
button-website = Strona internetowa
# Notifications; $name: the mod's name
mod-installed-note = { $name } zainstalowany
mod-removed-note = { $name } został usunięty
# $count (number): the mod's files the player had changed, left where they are
mod-removed-kept = { $name } usunięty; { $count } zmienione pliki zostały zachowane
# Message box titles when an install or a removal failed (the reason follows)
mod-not-installed = Mod nie został zainstalowany
mod-not-removed = Mod nie został usunięty

## My Games

# The screen's title, lower case as on the 360
my-games-title = moje gry
# $n: the focused title's place, $total: how many titles
games-position = { $n } z { $total}

## Account (Settings > Account, and the first screen when this PC has no account)

button-done = Gotowe
row-new-account = Utwórz nowe konto
row-restore-account = Wprowadź kod odzyskiwania
# The code that brings an account back on another PC
row-recovery-code = Kod odzyskiwania
row-invite-code = Kod zaproszenia
row-copy = Kopiuj
row-save-code = Zapisz w dokumentach
row-done = Gotowe
copied = Skopiowano
# $path: the file the code was saved in
saved-to = Zapisano w { $path}
account-creating = Tworzenie konta…
account-restoring = Logowanie...
account-renaming = Aktualizowanie profilu…
account-saving = Zapisywanie…
# While the account key is read and the system keyring may be asking for its password
keyring-waiting = Oczekiwanie na odpowiedź menedżera kluczy
keyring-unlock = Odblokuj go, jeśli pojawi się monit
keyring-failed = Nie udało się odczytać menedżera kluczy
invite-needed = Ten serwer przyjmuje nowych użytkowników wyłącznie z kodem zaproszenia.
# The first screen when this PC has no account (the 360's sign-in list)
signin-title = Zaloguj się
row-create-profile = Utwórz profil
row-recover-profile = Odzyskaj profil
# The Encore theme's first run (canvas A0): its pages' titles, its first rows, and which page of the six it is
setup-welcome = Witaj
setup-create-account = Utwórz nowe konto
setup-have-code = Mam kod odzyskiwania
setup-your-gamertag = Twój pseudonim
setup-recovery-code = Kod odzyskiwania
setup-your-code = Twój kod odzyskiwania
# $step (number): this page; $total (number): how many there are
setup-step = { $step } z { $total}
setup-use-azimuth-folder = Użyj mojego folderu Azimuth
# A folder the first run found or was given, beside its path
setup-found = Znaleziono
setup-choose-another = Wybierz inny folder
setup-choose-folder = Wybierz folder
setup-setting-up = Konfigurowanie
setup-continue = Kontynuuj
setup-linux = Wsparcie dla Linux
setup-ready = Gotowy do gry
# $game: the game's name
setup-play = Graj { $game}
setup-to-dash = Przejdź do pulpitu
# Beside a new account's recovery code
recovery-explain = Ten kod to jedyny sposób na odzyskanie dostępu do konta na innym komputerze. Przechowuj go w bezpiecznym i prywatnym miejscu. Każdy, kto go posiada, może grać jako Ty.
row-saved-it = Zapisałem kod
signed-in-title = Zalogowano
# $gamertag: the account's gamertag
signed-in-as = Jesteś zalogowany jako { $gamertag}.
row-customize-profile = Dostosuj profil
# After a new account (the FH2MP launcher's setup goes on to Azimuth), and System > Game Folders > Azimuth
row-set-up-azimuth = Skonfiguruj Azimuth
row-azimuth-folder = Folder Azimuth
row-download-azimuth = Pobierz Azimuth
row-azimuth-zip = Użyj pliku ZIP
row-support-azimuth = Wesprzyj Azimuth
value-installed = Zainstalowano
# Under the Azimuth list (the FH2MP launcher's setup credit)
azimuth-credit = Azimuth jest dziełem Almost There Games. Encore nie jest w żaden sposób powiązany z Almost There Games.
# An Azimuth folder was chosen that holds other files
folder-not-azimuth = Ten folder zawiera inne pliki. Wybierz katalog Azimuth lub pusty.
azimuth-installing = Instalowanie Azimuth
# $version: Azimuth's version
azimuth-installed = Zainstalowano Azimuth { $version}
azimuth-install-failed = Azimuth nie został zainstalowany
# The server's answer while a gamertag is typed; $gamertag: the name typed
name-available = { $gamertag } jest dostępny.
row-account-id = ID konta
# Asked before Settings > Account shows the recovery code
recovery-question = Ten kod odzyskiwania umożliwia zalogowanie się do Twojego konta na dowolnym komputerze. Wyświetlić go teraz?
# $game: the game's name
folder-not-game = Ten folder nie zawiera { $game}.
# A Proton prefix folder was chosen that holds other files
folder-not-prefix = Ten folder nie jest lub nie jest prefiksem Proton.

## The on-screen keyboard's keys (the FH2MP Guide's words)

kb-left = W lewo
kb-right = W prawo
kb-symbols = Symbole
kb-accents = Znaki specjalne
kb-caps = Caps
kb-backspace = Usuń
kb-space = Spacja
kb-done = Gotowe

## Lobbies of Forza Horizon 3 and Forza Horizon 2 (each server's lobby list and a seat held for five minutes)

lobby-mode-freeroam = Swobodna jazda online
lobby-mode-roadtrip = Przygoda online
# Forza Horizon 2's road trip lobbies (the game's own name for the mode)
lobby-mode-roadtrip-fh2 = Road Trip online
# $status: what the lobby is doing, in the server's words; $event, $events (numbers): the Road Trip's event of how many
lobby-status-event = Wydarzenie { $event } z { $events } · { $status}
# A Forza Horizon 2 lobby's name: the first characters of its id
fact-lobby = Lobby
lobby-map-mainland = Australia
lobby-map-blizzard = Blizzard Mountain
lobby-map-hotwheels = Hot Wheels
lobby-yours = Twoje nowe lobby
lobby-full = Pełne
# $players, $capacity (numbers): players in a lobby of how many
lobby-count = { $players } z { $capacity}
lobby-tab-lobby = Lobby
lobby-tab-players = Gracze
# $count (number)
lobby-tab-players-count = Graczy ({ $count})
row-hold-spot = Zarezerwuj miejsce
row-release-spot = Zwolnij miejsce
# $game: the game's name
row-play-game = Graj { $game}
fact-map = Mapa
fact-players = Gracze
fact-spots-held = Zajęte miejsca
spot-held = Zajęte miejsca dla Ciebie
spot-held-note = Miejsce jest zarezerwowane na 5 minut. Naciśnij Graj, a następnie wejdź w grze w { $mode }.
button-new-lobby = Nowe lobby
new-lobby-title = Nowe lobby
new-lobby-text = Miejsce w nowym lobby jest zarezerwowane dla Ciebie przez 5 minut.
lobbies-none = Brak otwartych lobby.
lobbies-off = Ten serwer nie ma żadnych lobby.

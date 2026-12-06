#!/usr/bin/env bash
# Builds guide/build/FH2MPGuide.dll, the in-game Guide (a FH2 Mod Platform mod for fh2-mods/): Dear ImGui 1.92.9b with its DX12 backend
# (third_party/imgui), stb_image (third_party/stb), Material Icons embedded (third_party/material-icons), libopus
# linked statically for voice (MSYS2: pacman -S mingw-w64-x86_64-opus). Needs a mingw-w64 g++ (MSYS2
# mingw64 on Windows: PATH with C:\msys64\mingw64\bin; CXX=x86_64-w64-mingw32-g++ on Linux).
#   build.sh           the mod
#   build.sh preview   guide/build/guide-preview.exe: the same drawing off screen into a PNG (tests/preview.cpp)
#   build.sh voicetest guide/build/voice-test.exe: the voice engine in a loopback without a game (tests/voice_test.cpp)
#   build.sh sfxtest   guide/build/sfx-test.exe: the Xbox 360 theme's Guide sounds for a walk through the Guide (tests/sfx_test.cpp)
#   build.sh memtest   guide/build/memnotice-test.exe: the memory notice's rule (tests/memnotice_test.cpp)
#   build.sh sessiontest guide/build/session-gate-test.exe: when the launcher's session file is used (tests/session_gate_test.cpp)
#   build.sh jsontest  guide/build/json-test.exe: the FH2MP lobby kinds, Storm Island's (tests/json_test.cpp)
#   build.sh chaintest guide/build/swapchain-test.exe: finding the game's swap chain parts against this PC's DXGI (tests/swapchain_test.cpp)
#   build.sh linktest  guide/build/link-test.exe: the chat link client against a fake Encore and a fake FH2MP server on loopback
#                      (tests/link_test.cpp)
#   build.sh uitest    guide/build/ui-test.exe: the Guide's screens drawn off screen, read for what is under the Encore look's legend,
#                      where B goes on a page Encore's dash opened and how the blades lie (tests/ui_test.cpp)
#   build.sh all       all of the above
# Every source is compiled once into build/obj/ and again only when it, or a header it includes (the compiler's own -MMD list), changed;
# the sources compile in parallel (JOBS, default: the number of cores). `rm -rf build` starts from scratch.
set -euo pipefail
cd "$(dirname "$0")"
CXX=${CXX:-g++}
OBJCOPY=${OBJCOPY:-objcopy}
JOBS=${JOBS:-$(nproc 2>/dev/null || echo 4)}
mkdir -p build/obj
root=.                  # third_party/ and include/ live inside guide/ (Encore Launcher); FH2MP's copy had them at the repository root
PLATFORM=$(tr -d '[:space:]' < "$root/third_party/fh2-mod-platform/VERSION")
imgui=$root/third_party/imgui
flags=(-O2 -std=c++17 -DWIDL_EXPLICIT_AGGREGATE_RETURNS -DNOMINMAX
       -Wall -Wno-unused-function -Wno-missing-field-initializers
       -I src -I include -I "$imgui" -I "$root/third_party/fh2-mod-platform" -I "$root/third_party/stb")
link=(-static -static-libgcc -static-libstdc++)
common=(src/guide.cpp src/theme.cpp src/theme_page.cpp src/voice_page.cpp src/notify_page.cpp src/community.cpp src/lobbies.cpp src/messages.cpp src/achievements.cpp src/games_page.cpp
        src/assets.cpp src/gfx.cpp src/net.cpp src/chatlink.cpp src/port.cpp src/probe.cpp src/join.cpp src/sysui.cpp src/d3dcompile.cpp src/encore_look.cpp
        "$imgui/imgui.cpp" "$imgui/imgui_draw.cpp" "$imgui/imgui_tables.cpp" "$imgui/imgui_widgets.cpp" "$imgui/backends/imgui_impl_dx12.cpp")
libs=(-ld3d12 -ldxgi -ldxguid -luuid -lole32 -luser32 -lgdi32 -lwinhttp -lws2_32)

# the object for a source (and a tag, for sources compiled with different defines)
obj_of() { local n=${1//\//_}; echo "build/obj/${n%.cpp}${2:-}.o"; }

# whether an object is missing or older than its source or any file its dependency list (.d) names
stale() {
    local o=$1 d=${1%.o}.d f
    [ -f "$o" ] && [ -f "$d" ] || return 0
    for f in $(sed -e 's/^[^:]*://' -e 's/\\$//' "$d"); do
        [ "$f" -nt "$o" ] && return 0
    done
    return 1
}

# compiles the given "source[:tag[:extra flag]]" entries that are stale, up to JOBS at a time; stops on the first failure
compile() {
    local entry src tag extra o pids=() failed=0
    for entry in "$@"; do
        IFS=: read -r src tag extra <<< "$entry"
        o=$(obj_of "$src" "$tag")
        stale "$o" || continue
        echo "  cc $src"
        "$CXX" "${flags[@]}" ${extra:+"$extra"} -MMD -MP -c "$src" -o "$o" &
        pids+=($!)
        if [ ${#pids[@]} -ge "$JOBS" ]; then
            wait "${pids[0]}" || failed=1
            pids=("${pids[@]:1}")
        fi
    done
    for p in "${pids[@]}"; do wait "$p" || failed=1; done
    return $failed
}

# the icon font as an object file: symbols _binary_MaterialIcons_Regular_ttf_start/_end
icons() {
    local ttf=$root/third_party/material-icons/MaterialIcons-Regular.ttf
    [ build/icons.o -nt "$ttf" ] && return 0
    (cd "$root/third_party/material-icons" && "$OBJCOPY" -I binary -O pe-x86-64 -B i386:x86-64 MaterialIcons-Regular.ttf "$OLDPWD/build/icons.o")
}

common_objs() { local s; for s in "${common[@]}"; do obj_of "$s"; done; echo build/icons.o; }

# a test program from one source: compiled and linked only when stale
single() {
    local src=$1 out=$2; shift 2
    compile "$src"
    local o; o=$(obj_of "$src")
    [ "$out" -nt "$o" ] || "$CXX" "${link[@]}" -o "$out" "$o" "$@"
    echo "built: guide/$out"
}

target=${1:-dll}
case "$target" in
    memtest) single tests/memnotice_test.cpp build/memnotice-test.exe ;;
    sessiontest) single tests/session_gate_test.cpp build/session-gate-test.exe ;;
    jsontest) single tests/json_test.cpp build/json-test.exe ;;
    chaintest)
        single tests/swapchain_test.cpp build/swapchain-test.exe -ld3d12 -ldxgi -ldxguid -luuid -luser32
        # the same test beside a stand-in dxgi.dll that loads before DXGI's own (tests/proxy_dxgi.cpp)
        mkdir -p build/proxy
        "$CXX" "${flags[@]}" "${link[@]}" -shared -o build/proxy/dxgi.dll tests/proxy_dxgi.cpp
        cp build/swapchain-test.exe build/proxy/
        echo "built: guide/build/proxy/swapchain-test.exe" ;;
    voicetest) single tests/voice_test.cpp build/voice-test.exe -l:libopus.a -luuid ;;
    sfxtest)
        icons
        compile "${common[@]}" tests/sfx_test.cpp src/sfx.cpp
        "$CXX" "${link[@]}" -o build/sfx-test.exe "$(obj_of tests/sfx_test.cpp)" "$(obj_of src/sfx.cpp)" $(common_objs) "${libs[@]}"
        echo "built: guide/build/sfx-test.exe" ;;
    preview)
        icons
        compile "${common[@]}" tests/preview.cpp
        "$CXX" "${link[@]}" -o build/guide-preview.exe "$(obj_of tests/preview.cpp)" $(common_objs) "${libs[@]}" -lwindowscodecs
        echo "built: guide/build/guide-preview.exe" ;;
    linktest)
        icons
        compile "${common[@]}" tests/link_test.cpp
        "$CXX" "${link[@]}" -o build/link-test.exe "$(obj_of tests/link_test.cpp)" $(common_objs) "${libs[@]}"
        echo "built: guide/build/link-test.exe" ;;
    uitest)
        icons
        compile "${common[@]}" tests/ui_test.cpp
        "$CXX" "${link[@]}" -o build/ui-test.exe "$(obj_of tests/ui_test.cpp)" $(common_objs) "${libs[@]}"
        echo "built: guide/build/ui-test.exe" ;;
    dll)
        icons
        # the platform version is a define of overlay.cpp's, not a file it includes
        [ "$(obj_of src/overlay.cpp -mod)" -nt "$root/third_party/fh2-mod-platform/VERSION" ] || rm -f "$(obj_of src/overlay.cpp -mod)"
        compile "${common[@]}" "src/overlay.cpp:-mod:-DFH2MOD_PLATFORM_VERSION=\"$PLATFORM\"" src/voice.cpp src/sfx.cpp
        "$CXX" "${link[@]}" -s -shared -o build/FH2MPGuide.dll "$(obj_of src/overlay.cpp -mod)" "$(obj_of src/voice.cpp)" "$(obj_of src/sfx.cpp)" $(common_objs) \
            "${libs[@]}" -l:libopus.a
        echo "built: guide/build/FH2MPGuide.dll" ;;
    all) for t in dll preview voicetest sfxtest memtest sessiontest jsontest chaintest linktest uitest; do bash ./build.sh "$t"; done ;;
    *) echo "usage: build.sh [dll|preview|voicetest|sfxtest|memtest|sessiontest|jsontest|chaintest|linktest|uitest|all]" >&2; exit 2 ;;
esac

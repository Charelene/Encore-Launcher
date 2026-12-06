#!/usr/bin/env bash
# Builds avatar-driver/build/AvatarDriver.dll, the FH2 Mod Platform mod that poses the player's avatar in the car (src/avatardriver.c,
# src/avrig.c), with a mingw-w64 gcc (MSYS2 mingw64 on Windows: PATH with C:\msys64\mingw64\bin; CC=x86_64-w64-mingw32-gcc on Linux).
# Encore carries the DLL and installs it with the package Save in the avatar editor builds (crates/encore-fh2-driver).
#   build.sh        the mod
#   build.sh test   build/frame_test.exe, then avrig.c held to RigBuild::frame on synth.rs's made-up rig and poses (no game file):
#                   `fh2driver ctest synthetic` writes them (cargo; CARGO_TARGET_DIR as the workspace uses it)
# The FH2 Mod Platform header is the one the DLL was first built and tested in the game with (third_party/fh2-mod-platform/VERSION).
set -euo pipefail
cd "$(dirname "$0")"
CC=${CC:-gcc}
mkdir -p build
PLATFORM=$(tr -d '[:space:]' < third_party/fh2-mod-platform/VERSION)
flags=(-O2 -Wall -Wextra)
case ${1:-} in
    "")
        "$CC" "${flags[@]}" -I third_party/fh2-mod-platform -DFH2MOD_PLATFORM_VERSION="\"$PLATFORM\"" -shared -s -static-libgcc \
            -o build/AvatarDriver.dll src/avatardriver.c src/avrig.c -lkernel32
        echo "built: avatar-driver/build/AvatarDriver.dll"
        ;;
    test)
        "$CC" "${flags[@]}" -o build/frame_test.exe tests/frame_test.c src/avrig.c -lm
        # built as part of the whole workspace (`--workspace --bin`, not `-p`): cargo unifies the crates' features over the packages it is
        # given, so `-p encore-fh2-driver` would compile windows-sys and more a second time with fewer features than the workspace's
        # tests used. Same target dir and profile as release/ci.sh's `cargo test --workspace`; what it compiles shows in the log.
        fh2driver=$(cargo build --locked --workspace --bin fh2driver --message-format=json | sed -n 's/.*"executable":"\([^"]*fh2driver[^"]*\)".*/\1/p' | tail -n 1 | sed 's#\\\\#/#g')
        [ -n "$fh2driver" ] || { echo "cargo did not build fh2driver" >&2; exit 1; }
        "$fh2driver" ctest synthetic build/vectors
        build/frame_test.exe build/vectors/synthetic.rig build/vectors/synthetic.frames
        ;;
    *)
        echo "usage: build.sh [test]" >&2
        exit 2
        ;;
esac

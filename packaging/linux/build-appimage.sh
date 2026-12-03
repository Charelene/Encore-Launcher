#!/usr/bin/env bash
# Builds Encore's Linux AppImage: the release binary (cargo build --release -p encore-launcher), then dist/Encore-<version>-x86_64.AppImage
# at the repository root, the name Encore updates itself to (encore-core selfupdate.rs appimage_name; the signed manifest's
# "encore-linux" entry names this file).
#   bash packaging/linux/build-appimage.sh [--skip-build]
# The in-game Guide goes in as usr/lib/encore/FH2MPGuide.dll, which Encore puts into the Azimuth folder at Play (encore-fh2 shim.rs
# carried_guide): GUIDE_DLL=<file>, else guide/build/FH2MPGuide.dll (guide/build.sh, a mingw-w64 g++ with a static libopus; release.yml
# builds it on Windows with MSYS2 and hands it to this job). Without one the script stops. AvatarDriver.dll goes in beside it as
# usr/lib/encore/AvatarDriver.dll, which Save in the avatar editor installs with the avatar's driver (encore-fh2 avatar_driver.rs
# carried_dll): AVATAR_DRIVER_DLL=<file>, else avatar-driver/build/AvatarDriver.dll (avatar-driver/build.sh, a mingw-w64 gcc).
# THIRD-PARTY-NOTICES.txt goes in as usr/share/licenses/encore/: NOTICES=<file>, else encore-notice makes it for the Linux target.
# Runs on x86_64 Linux. Needs: cargo (stable), a C compiler and pkg-config, ALSA's headers (Debian/Ubuntu: libasound2-dev; Fedora:
# alsa-lib-devel), curl and sha256sum. CARGO_TARGET_DIR is used when set, else <repo>/target. The glibc of the build system is the
# oldest one the AppImage starts on: build on Ubuntu 22.04 (glibc 2.35) so SteamOS, Debian 12, Fedora and Arch all run it.
#
# appimagetool and the AppImage type 2 runtime it puts in front of the image are the AppImage project's (github.com/AppImage, MIT), at
# the releases and SHA-256 that FH2MP's release job pins (FH2MP .github/workflows/release.yml); they are downloaded into
# ${XDG_CACHE_HOME:-~/.cache}/encore-packaging and checked before anything runs. APPIMAGETOOL / APPIMAGE_RUNTIME use other copies.
# No zsync update information is embedded: Encore updates itself from the signed release manifest.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
skip_build=0
for a in "$@"; do
    case $a in
        --skip-build) skip_build=1 ;;
        *) echo "unknown option: $a (--skip-build)" >&2; exit 2 ;;
    esac
done
[ "$(uname -s)-$(uname -m)" = "Linux-x86_64" ] || { echo "the AppImage is built on x86_64 Linux" >&2; exit 1; }

# the version: [workspace.package] version in Cargo.toml (= encore_core::VERSION); the server takes X.Y.Z, -rcN and -debug only
version=$(awk '/^\[/ { p = ($0 == "[workspace.package]") } p && /^version *=/ { gsub(/^[^"]*"|".*$/, ""); print; exit }' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+|-debug)?$ ]] || { echo "no usable version in [workspace.package] of Cargo.toml: '$version'" >&2; exit 1; }

target=${CARGO_TARGET_DIR:-$root/target}
bin=$target/release/encore-launcher
if [ $skip_build = 0 ]; then
    cargo build --release --locked -p encore-launcher
fi
[ -x "$bin" ] || { echo "no $bin" >&2; exit 1; }
missing=$(ldd "$bin" | grep 'not found' || true)
if [ -n "$missing" ]; then
    echo "$missing" >&2
    exit 1
fi
guide=${GUIDE_DLL:-$root/guide/build/FH2MPGuide.dll}
[ -f "$guide" ] && [ "$(head -c 2 "$guide")" = MZ ] || {
    echo "no Guide at $guide: build it (CXX=x86_64-w64-mingw32-g++ bash guide/build.sh, with a static mingw libopus) or set GUIDE_DLL" >&2
    exit 1
}
driver=${AVATAR_DRIVER_DLL:-$root/avatar-driver/build/AvatarDriver.dll}
[ -f "$driver" ] && [ "$(head -c 2 "$driver")" = MZ ] || {
    echo "no AvatarDriver.dll at $driver: build it (CC=x86_64-w64-mingw32-gcc bash avatar-driver/build.sh) or set AVATAR_DRIVER_DLL" >&2
    exit 1
}

# the pinned tools
APPIMAGETOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
tools=${XDG_CACHE_HOME:-$HOME/.cache}/encore-packaging
fetch() { # fetch <url> <sha256> <file>: the file at its hash, downloaded when it is missing or another one
    local url=$1 sum=$2 out=$3
    if [ -f "$out" ] && echo "$sum  $out" | sha256sum -c --status; then
        return
    fi
    mkdir -p "$(dirname "$out")"
    curl -fsSL --retry 3 -o "$out.part" "$url"
    if ! echo "$sum  $out.part" | sha256sum -c --status; then
        rm -f "$out.part"
        echo "$url does not have the pinned SHA-256 $sum" >&2
        exit 1
    fi
    mv "$out.part" "$out"
}
tool=${APPIMAGETOOL:-}
if [ -z "$tool" ]; then
    tool=$tools/appimagetool-1.9.1-x86_64.AppImage
    fetch "$APPIMAGETOOL_URL" "$APPIMAGETOOL_SHA256" "$tool"
fi
runtime=${APPIMAGE_RUNTIME:-}
if [ -z "$runtime" ]; then
    runtime=$tools/runtime-x86_64-20251108
    fetch "$RUNTIME_URL" "$RUNTIME_SHA256" "$runtime"
fi
chmod +x "$tool"

# the AppDir: the program as usr/bin/encore (its file name is the window's class on X11, which the menu entry's StartupWMClass names),
# the entry and the icon at the top as appimagetool wants them, and the licence
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/Encore.AppDir
mkdir -p "$app/usr/bin" "$app/usr/lib/encore" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/512x512/apps" \
    "$app/usr/share/licenses/encore"
install -m 0755 "$bin" "$app/usr/bin/encore"
# the in-game Guide (a Windows DLL the game loads under Proton), which Encore installs from here
install -m 0644 "$guide" "$app/usr/lib/encore/FH2MPGuide.dll"
# the FH2 Mod Platform mod that poses the player's avatar as their driver (a Windows DLL too), which Save in the avatar editor installs
install -m 0644 "$driver" "$app/usr/lib/encore/AvatarDriver.dll"
install -m 0644 assets/fh2mp-color-E.png "$app/usr/share/icons/hicolor/512x512/apps/encore.png"
install -m 0644 LICENSE "$app/usr/share/licenses/encore/LICENSE"
# Material Icons (Google, Apache-2.0): the dash's icon font, embedded in the binary and the Guide
install -m 0644 guide/third_party/material-icons/LICENSE "$app/usr/share/licenses/encore/Material Icons"
# Dear ImGui (Omar Cornut, MIT): the Guide's drawing, in the binary (the Guide over the dash) and in FH2MPGuide.dll
install -m 0644 guide/third_party/imgui/LICENSE.txt "$app/usr/share/licenses/encore/Dear ImGui"
# libopus (Xiph.Org and contributors, BSD-3-Clause): the Guide's voice, linked into FH2MPGuide.dll
install -m 0644 guide/third_party/opus/COPYING "$app/usr/share/licenses/encore/libopus"
# the FH2 Mod Platform's API header (Trinculo54, MIT): compiled into FH2MPGuide.dll and AvatarDriver.dll
install -m 0644 avatar-driver/third_party/fh2-mod-platform/LICENSE "$app/usr/share/licenses/encore/FH2 Mod Platform"
# Go's math package (The Go Authors, BSD-3-Clause): ported into the binary for the avatar's driver build (encore-fh2-driver math.rs)
install -m 0644 crates/encore-fh2-driver/third_party/go/LICENSE "$app/usr/share/licenses/encore/Go"
# Selawik (Microsoft, SIL OFL 1.1): the dash's and the Guide's words where the player has no Segoe UI, embedded in the binary
install -m 0644 assets/selawik/LICENSE "$app/usr/share/licenses/encore/Selawik"
# the Rust crates compiled into the binary and their licences (tools/notice), as Setup and the portable zip carry them: NOTICES=<file>,
# else made here for the Linux target
if [ -n "${NOTICES:-}" ]; then
    install -m 0644 "$NOTICES" "$app/usr/share/licenses/encore/THIRD-PARTY-NOTICES.txt"
else
    cargo run --release --locked -p encore-notice -- "$app/usr/share/licenses/encore/THIRD-PARTY-NOTICES.txt" --target x86_64-unknown-linux-gnu
fi
cat > "$app/usr/share/applications/encore.desktop" <<'DESK'
[Desktop Entry]
Type=Application
Name=Encore
Comment=Forza online
Exec=encore
Icon=encore
Categories=Game;
Terminal=false
StartupNotify=true
StartupWMClass=encore
DESK
cp "$app/usr/share/applications/encore.desktop" "$app/encore.desktop"
cp "$app/usr/share/icons/hicolor/512x512/apps/encore.png" "$app/encore.png"
ln -s encore.png "$app/.DirIcon"
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/encore" "$@"
RUN
chmod 0755 "$app/AppRun"

mkdir -p dist
out=$root/dist/Encore-$version-x86_64.AppImage
rm -f "$out"
# --appimage-extract-and-run: appimagetool runs without FUSE (containers, CI)
ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream --runtime-file "$runtime" "$app" "$out"
chmod 0755 "$out"
[ "$(head -c 11 "$out" | tail -c 3 | od -An -tx1 | tr -d ' \n')" = "414902" ] || { echo "$out has no AppImage type 2 mark" >&2; exit 1; }

floor=$(objdump -T "$bin" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -n 1 || true)
echo "$out"
echo "  size   $(stat -c %s "$out") bytes"
echo "  sha256 $(sha256sum "$out" | cut -d' ' -f1)"
if [ -n "$floor" ]; then
    echo "  needs  glibc ${floor#GLIBC_} or newer"
fi
# GLIBC_MAX=<x.y> (release.yml: 2.35, Ubuntu 22.04's): a binary that needs a newer glibc fails the build, so the AppImage a release ships
# starts on SteamOS and the older distributions
if [ -n "${GLIBC_MAX:-}" ] && [ -n "$floor" ] && [ "$(printf '%s\n%s\n' "${floor#GLIBC_}" "$GLIBC_MAX" | sort -V | tail -n 1)" != "$GLIBC_MAX" ]; then
    echo "the binary needs glibc ${floor#GLIBC_}, newer than GLIBC_MAX=$GLIBC_MAX" >&2
    exit 1
fi

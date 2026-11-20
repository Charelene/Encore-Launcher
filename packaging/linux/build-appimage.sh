#!/usr/bin/env bash
# Builds Encore's Linux AppImage: the release binary (cargo build --release -p encore-launcher), then dist/Encore-<version>-x86_64.AppImage
# at the repository root, the name Encore updates itself to (encore-core selfupdate.rs appimage_name; the signed manifest's
# "encore-linux" entry names this file).
#   bash packaging/linux/build-appimage.sh [--skip-build]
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
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/512x512/apps" "$app/usr/share/licenses/encore"
install -m 0755 "$bin" "$app/usr/bin/encore"
install -m 0644 assets/fh2mp-color-E.png "$app/usr/share/icons/hicolor/512x512/apps/encore.png"
install -m 0644 LICENSE "$app/usr/share/licenses/encore/LICENSE"
# Material Icons (Google, Apache-2.0): the dash's icon font, embedded in the binary
install -m 0644 guide/third_party/material-icons/LICENSE "$app/usr/share/licenses/encore/Material Icons"
# Selawik (Microsoft, SIL OFL 1.1): the dash's and the Guide's words where the player has no Segoe UI, embedded in the binary
install -m 0644 assets/selawik/LICENSE "$app/usr/share/licenses/encore/Selawik"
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

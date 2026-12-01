#!/usr/bin/env bash
# A local release feed for trying Encore's update without publishing anything (encore-core selfupdate.rs feed(): ENCORE_RELEASES_URL,
# and ENCORE_RELEASE_PUBKEY for Encore's own releases or FH3MP_RELEASE_PUBKEY for the FH3MP releases).
#   bash release/update-feed.sh [--fh3mp] <dist/Encore-X.Y.Z-x86_64.AppImage | dist/EncoreSetup-X.Y.Z.exe> [port]
# Makes a throwaway Ed25519 key and a release whose manifest's entry is that file ("encore-linux" for the AppImage, "encore" for Setup),
# signed with the key, and serves it as GitHub serves Charelene/Encore-Launcher's releases (the stable channel's latest release, the dev
# channel's release list) on 127.0.0.1:<port> (8787) until Ctrl+C, with the Signer's local release server (encore-signer `scrutineer serve`, Go;
# ENCORE_SIGNER is its checkout, default ../encore-signer). --fh3mp serves it as the FH3MP releases instead (Charelene/FH3MP, release
# v0.1.99), as fh3mp-release `manifest -encore -encore-appimage` writes them: what a build without Encore's own key reads, 2.1.0 and
# 2.0.x. It prints how to start an older Encore against it. That Encore gets a settings folder of its own (ENCORE_HOME): the channel
# remembers the newest manifest tag it saw and refuses older ones, so the test's tag must never reach a real install's settings.
# Needs openssl (3.0 or newer), go and sha256sum.
set -euo pipefail
fh3mp=0
if [ "${1:-}" = --fh3mp ]; then
    fh3mp=1
    shift
fi
[ $# -ge 1 ] || { echo "usage: $0 [--fh3mp] <Encore-X.Y.Z-x86_64.AppImage | EncoreSetup-X.Y.Z.exe> [port]" >&2; exit 2; }
file=$(readlink -f "$1")
port=${2:-8787}
name=$(basename "$file")
if [[ $name =~ ^Encore-([0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+)?)-x86_64\.AppImage$ ]]; then
    key=encore-linux
elif [[ $name =~ ^EncoreSetup-([0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+)?)\.exe$ ]]; then
    key=encore
else
    echo "$name is not named Encore-<version>-x86_64.AppImage or EncoreSetup-<version>.exe" >&2
    exit 2
fi
version=${BASH_REMATCH[1]}
if [ $fh3mp = 1 ]; then
    repo=Charelene/FH3MP
    # a tag above every FH3MP release so far; the release's version is FH3MP's, the entry's Encore's
    tag=v0.1.99
    keyvar=FH3MP_RELEASE_PUBKEY
else
    repo=Charelene/Encore-Launcher
    tag=v$version
    keyvar=ENCORE_RELEASE_PUBKEY
fi
root=$(cd "$(dirname "$0")/.." && pwd)
signer=${ENCORE_SIGNER:-$root/../encore-signer}
[ -f "$signer/cmd/scrutineer/serve.go" ] || { echo "no encore-signer checkout at $signer (set ENCORE_SIGNER)" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

openssl genpkey -algorithm ed25519 -out "$work/key.pem" 2>/dev/null
pub=$(openssl pkey -in "$work/key.pem" -pubout -outform DER | tail -c 32 | base64 -w0)

# scrutineer serve's layout: <dir>/<tag>/<files>
rel=$work/feed/$tag
mkdir -p "$rel"
cp "$file" "$rel/$name"
size=$(stat -c %s "$file")
sum=$(sha256sum "$file" | cut -d' ' -f1)
printf '{"kind":"release","schema":1,"tag":"%s","version":"%s","notes":"local test feed","%s":{"version":"%s","name":"%s","sha256":"%s","size":%s}}' \
    "$tag" "${tag#v}" "$key" "$version" "$name" "$sum" "$size" > "$rel/manifest.json"
openssl pkeyutl -sign -inkey "$work/key.pem" -rawin -in "$rel/manifest.json" | base64 -w0 > "$rel/manifest.json.sig"
(cd "$signer" && go build -o "$work/scrutineer" ./cmd/scrutineer)

cat <<EOF
Serving $name as $repo $tag ("$key", sha256 $sum) on http://127.0.0.1:$port
Start an older Encore against it, from a copy and with settings of its own:
  ENCORE_HOME=<an empty folder> ENCORE_RELEASES_URL=http://127.0.0.1:$port $keyvar=$pub <the older Encore> --cli self-update
(or its Settings > System > Update Encore). Ctrl+C stops the feed.
EOF
"$work/scrutineer" serve -dir "$work/feed" -addr "127.0.0.1:$port" -repo "$repo"

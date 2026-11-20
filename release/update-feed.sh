#!/usr/bin/env bash
# A local release feed for trying Encore's AppImage update without publishing anything (encore-fh3 lib.rs releases(): ENCORE_RELEASES).
#   bash release/update-feed.sh <dist/Encore-X.Y.Z-x86_64.AppImage> [port]
# Makes a throwaway Ed25519 key and a manifest whose "encore-linux" entry is that AppImage, signed with the key, in GitHub's layout for
# both channels (the stable channel's latest release, the dev channel's release list), serves it on 127.0.0.1:<port> (8765) until
# Ctrl+C, and prints how to start an older Encore AppImage against it. That Encore gets a settings folder of its own (ENCORE_HOME):
# the channel remembers the newest manifest tag it saw and refuses older ones, so the test's tag must never reach a real install's
# settings. Needs openssl (3.0 or newer), python3 and sha256sum.
set -euo pipefail
[ $# -ge 1 ] || { echo "usage: $0 <Encore-X.Y.Z-x86_64.AppImage> [port]" >&2; exit 2; }
image=$(readlink -f "$1")
port=${2:-8765}
name=$(basename "$image")
[[ $name =~ ^Encore-([0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+)?)-x86_64\.AppImage$ ]] || {
    echo "$name is not named Encore-<version>-x86_64.AppImage (packaging/linux/build-appimage.sh)" >&2
    exit 2
}
version=${BASH_REMATCH[1]}
tag=v$version
repo=Charelene/FH3MP
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

openssl genpkey -algorithm ed25519 -out "$work/key.pem" 2>/dev/null
pub=$(openssl pkey -in "$work/key.pem" -pubout -outform DER | tail -c 32 | base64 -w0)

feed=$work/feed
dl=$feed/$repo/releases/download/$tag
mkdir -p "$dl" "$feed/$repo/releases/latest/download" "$feed/repos/$repo"
cp "$image" "$dl/$name"
size=$(stat -c %s "$image")
sum=$(sha256sum "$image" | cut -d' ' -f1)
printf '{"kind":"release","schema":1,"tag":"%s","version":"%s","notes":"local test feed","encore-linux":{"version":"%s","name":"%s","sha256":"%s","size":%s}}' \
    "$tag" "$version" "$version" "$name" "$sum" "$size" > "$dl/manifest.json"
openssl pkeyutl -sign -inkey "$work/key.pem" -rawin -in "$dl/manifest.json" | base64 -w0 > "$dl/manifest.json.sig"
cp "$dl/manifest.json" "$dl/manifest.json.sig" "$feed/$repo/releases/latest/download/"
# the dev channel's list (GET /repos/<repo>/releases?per_page=15: the server ignores the query)
printf '[{"tag_name":"%s","name":"%s","draft":false,"prerelease":false,"body":"local test feed","html_url":"","assets":[{"name":"manifest.json"},{"name":"manifest.json.sig"},{"name":"%s"}]}]' \
    "$tag" "$tag" "$name" > "$feed/repos/$repo/releases"

cat <<EOF
Serving $name ($tag, sha256 $sum) on http://127.0.0.1:$port
Start an older Encore AppImage against it, from a copy and with settings of its own:
  home=\$(mktemp -d); cp <Encore-older-x86_64.AppImage> "\$home/Encore.AppImage"
  ENCORE_HOME="\$home" ENCORE_RELEASES=http://127.0.0.1:$port FH3MP_RELEASE_PUBKEY=$pub "\$home/Encore.AppImage"
then Settings > System > Update Encore. Ctrl+C stops the feed.
EOF
exec python3 -m http.server --bind 127.0.0.1 --directory "$feed" "$port"

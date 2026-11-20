#!/usr/bin/env bash
# A local release feed for trying Encore's AppImage update without publishing anything (encore-core selfupdate.rs feed():
# ENCORE_RELEASES_URL and ENCORE_RELEASE_PUBKEY).
#   bash release/update-feed.sh <dist/Encore-X.Y.Z-x86_64.AppImage> [port]
# Makes a throwaway Ed25519 key and a release v<X.Y.Z> whose manifest's "encore-linux" entry is that AppImage, signed with the key, and
# serves it as GitHub serves Charelene/Encore's releases (the stable channel's latest release, the dev channel's release list) on
# 127.0.0.1:<port> (8787) until Ctrl+C, with the Signer's local release server (encore-signer `scrutineer serve`, Go; ENCORE_SIGNER is
# its checkout, default ../encore-signer). It prints how to start an older Encore AppImage against it. That Encore gets a settings folder
# of its own (ENCORE_HOME): the channel remembers the newest manifest tag it saw and refuses older ones, so the test's tag must never
# reach a real install's settings. Needs openssl (3.0 or newer), go and sha256sum.
set -euo pipefail
[ $# -ge 1 ] || { echo "usage: $0 <Encore-X.Y.Z-x86_64.AppImage> [port]" >&2; exit 2; }
image=$(readlink -f "$1")
port=${2:-8787}
name=$(basename "$image")
[[ $name =~ ^Encore-([0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+)?)-x86_64\.AppImage$ ]] || {
    echo "$name is not named Encore-<version>-x86_64.AppImage (packaging/linux/build-appimage.sh)" >&2
    exit 2
}
version=${BASH_REMATCH[1]}
tag=v$version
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
cp "$image" "$rel/$name"
size=$(stat -c %s "$image")
sum=$(sha256sum "$image" | cut -d' ' -f1)
printf '{"kind":"release","schema":1,"tag":"%s","version":"%s","notes":"local test feed","encore-linux":{"version":"%s","name":"%s","sha256":"%s","size":%s}}' \
    "$tag" "$version" "$version" "$name" "$sum" "$size" > "$rel/manifest.json"
openssl pkeyutl -sign -inkey "$work/key.pem" -rawin -in "$rel/manifest.json" | base64 -w0 > "$rel/manifest.json.sig"
(cd "$signer" && go build -o "$work/scrutineer" ./cmd/scrutineer)

cat <<EOF
Serving $name ($tag, sha256 $sum) on http://127.0.0.1:$port
Start an older Encore AppImage against it, from a copy and with settings of its own:
  home=\$(mktemp -d); cp <Encore-older-x86_64.AppImage> "\$home/Encore.AppImage"
  ENCORE_HOME="\$home" ENCORE_RELEASES_URL=http://127.0.0.1:$port ENCORE_RELEASE_PUBKEY=$pub "\$home/Encore.AppImage"
then Settings > System > Update Encore, or: ... "\$home/Encore.AppImage" --cli self-update. Ctrl+C stops the feed.
EOF
"$work/scrutineer" serve -dir "$work/feed" -addr "127.0.0.1:$port"

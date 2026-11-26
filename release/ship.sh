#!/usr/bin/env bash
# Ships an Encore version from the maintainer's PC with the maintainer's own gh login (the same as Actions > ship on GitHub, ship.yml):
#   bash release/ship.sh <X.Y.Z[-rcN]>
# 1. checks that Cargo.toml's workspace version is <version>, the tree is clean and HEAD is pushed;
# 2. tags v<version> and pushes the tag, which starts release.yml (the unsigned kit);
# 3. waits for that run; when it passes, hand-off.yml starts the Signer (Charelene/encore-signer, scrutineering.yml) with it: Authenticode, the manifest signed
#    with Encore's key, the credits gate, then a pre-release on Charelene/Encore (PTR). Live waits for the approval of the Signer's
#    "live" environment (the one tap, from GitHub's site or app).
# Nothing here signs or publishes; the Signer does, and only it holds the keys.
set -euo pipefail
version=${1:-}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+)?$ ]] || { echo "usage: release/ship.sh <X.Y.Z[-rcN]>" >&2; exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
repo=Charelene/Encore-Launcher
signer=Charelene/encore-signer
tag=v$version

have=$(awk '/^\[/ { p = ($0 == "[workspace.package]") } p && /^version *=/ { gsub(/^[^"]*"|".*$/, ""); print; exit }' Cargo.toml)
[ "$have" = "$version" ] || { echo "Cargo.toml's workspace version is $have, not $version" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "the tree is not clean" >&2; exit 1; }
git fetch -q origin
branch=$(git rev-parse --abbrev-ref HEAD)
[ "$(git rev-parse HEAD)" = "$(git rev-parse "origin/$branch" 2>/dev/null || true)" ] || { echo "HEAD is not pushed to origin/$branch" >&2; exit 1; }
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
    echo "$tag exists already" >&2
    exit 1
fi

git tag -a "$tag" -m "Encore $version"
git push origin "refs/tags/$tag"
echo "waiting for release.yml on $tag"
run=""
for _ in $(seq 1 60); do
    run=$(gh run list -R "$repo" --workflow release.yml --branch "$tag" --limit 1 --json databaseId --jq '.[0].databaseId // empty')
    [ -n "$run" ] && break
    sleep 5
done
[ -n "$run" ] || { echo "release.yml did not start for $tag" >&2; exit 1; }
gh run watch -R "$repo" "$run" --exit-status
echo "release.yml passed for $tag (run $run); hand-off.yml starts the Signer with it: https://github.com/$signer/actions"

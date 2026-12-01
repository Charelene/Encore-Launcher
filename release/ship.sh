#!/usr/bin/env bash
# Ships an Encore version, from the maintainer's PC with the maintainer's own gh login:
#   bash release/ship.sh <X.Y.Z[-rcN]>
# 1. checks that Cargo.toml's workspace version is <version>, the tree is clean and HEAD is pushed;
# 2. tags v<version> and pushes the tag, which starts release.yml (the unsigned kit);
# 3. waits for that run, then starts the Signer (Charelene/encore-signer, scrutineering.yml) with it: Authenticode, the manifest signed
#    with Encore's key, the credits gate, then a pre-release on Charelene/Encore-Launcher (PTR). Live is a separate step, once PTR is
#    tested: the Signer's promote.yml, started by hand (the one tap, also from GitHub's site or app; the command is printed below);
# 4. merges the release branch back: a release branch (release-X.Y.Z) is cut from main and merged back after it ships, so once the
#    Signer has started this makes sure a pull request from release-X.Y.Z into main is open (or names the open one). It never pushes to
#    main: main takes the pull request with its required checks. It skips a version not shipped from its release-X.Y.Z branch and a
#    branch main already has. On its own, again as often as needed (it only reads, or opens the one missing pull request):
#   bash release/ship.sh --merge-back <X.Y.Z[-rcN]>
# Nothing here signs or publishes; the Signer does, and only it holds the keys.
set -euo pipefail
merge_only=0
if [ "${1:-}" = --merge-back ]; then
    merge_only=1
    shift
fi
version=${1:-}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+)?$ ]] || { echo "usage: release/ship.sh [--merge-back] <X.Y.Z[-rcN]>" >&2; exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
repo=Charelene/Encore-Launcher
signer=Charelene/encore-signer
tag=v$version
# the branch X.Y.Z and its release candidates ship from
release=release-${version%%-*}

# Step 4: the pull request that merges $release back into main, opened once. Every check reads origin as it is now, so a rerun after
# the pull request was opened, merged or closed does the right thing (names it, or finds nothing left to merge, or opens a new one).
merge_back() {
    local tagged ahead pr
    git fetch -q origin || return 1
    tagged=$(git ls-remote origin "refs/tags/$tag^{}" "refs/tags/$tag" | sort -k2 | tail -n 1 | cut -f1) || return 1
    if [ -z "$tagged" ]; then
        echo "$tag is not on origin: ship it first" >&2
        return 1
    fi
    if ! git rev-parse -q --verify "refs/remotes/origin/$release" >/dev/null; then
        echo "no $release on origin: nothing to merge back"
        return 0
    fi
    if ! git merge-base --is-ancestor "$tagged" "origin/$release" 2>/dev/null; then
        echo "$tag is not on $release: nothing to merge back from it"
        return 0
    fi
    ahead=$(git rev-list --count "origin/main..origin/$release") || return 1
    if [ "$ahead" = 0 ]; then
        echo "main has $release already: nothing to merge back"
        return 0
    fi
    pr=$(gh pr list -R "$repo" --base main --head "$release" --state open --limit 1 --json url --jq '.[0].url // empty') || return 1
    if [ -n "$pr" ]; then
        echo "the pull request that merges $release into main is open: $pr"
        return 0
    fi
    local body="Encore $version shipped from $release ($tag). A release branch is cut from main and merged back after it ships: this"
    body+=" brings $release's commits ($ahead) into main."
    pr=$(gh pr create -R "$repo" --base main --head "$release" --title "Merge $release into main" --body "$body") || return 1
    echo "opened the pull request that merges $release into main: $pr"
}

merge_back_or_say() {
    merge_back || { echo "the merge back of $release did not finish; run again: bash release/ship.sh --merge-back $version" >&2; exit 1; }
}

if [ $merge_only = 1 ]; then
    merge_back_or_say
    exit 0
fi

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
gh workflow run scrutineering.yml -R "$signer" -f product=encore -f run="$run"
echo "the Signer started for Encore $version (kit from run $run): https://github.com/$signer/actions"
echo "once PTR is tested, Live: gh workflow run promote.yml -R $signer -f product=encore -f tag=$tag"
merge_back_or_say

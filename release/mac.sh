#!/usr/bin/env bash
# Runs cargo on the macOS build Mac over SSH: pushes the checked-out branch to the Mac's repository (git remote "mac"), checks it out
# in the Mac's working copy and runs cargo there. With changes not committed yet, what is pushed is a commit of the working tree as
# `git stash create` makes it (tracked files and new files already added; nothing here changes), so a change is built before it is
# committed.
#   bash release/mac.sh [cargo arguments]   (default: build -p encore-launcher --locked)
# ENCORE_MAC: the SSH host (default encore-mac, an ~/.ssh/config entry with its key). ENCORE_MAC_DIR: the working copy there (default
# ~/Encore-Launcher, a clone of the bare ~/encore.git that "mac" points at). The Mac needs the Xcode Command Line Tools and rustup's
# cargo. MACOSX_DEPLOYMENT_TARGET is 11.0, rustc's oldest for aarch64-apple-darwin, so the C and C++ objects cc builds match what
# rustc links; caffeinate keeps the Mac from sleeping while cargo runs.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
host=${ENCORE_MAC:-encore-mac}
dir=${ENCORE_MAC_DIR:-'~/Encore-Launcher'}
branch=$(git symbolic-ref --short HEAD)
[ $# -eq 0 ] && set -- build -p encore-launcher --locked
snapshot=$(git stash create)
git push -q -f mac "${snapshot:-HEAD}:refs/heads/$branch"
args=$(printf '%q ' "$@")
ssh -o BatchMode=yes "$host" "cd $dir && git fetch -q -f origin '$branch:refs/remotes/origin/$branch' && git checkout -q -B '$branch' \
'origin/$branch' && . ~/.cargo/env && export MACOSX_DEPLOYMENT_TARGET=11.0 && caffeinate -i cargo $args"

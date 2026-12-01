#!/usr/bin/env bash
# Encore Launcher's checks, by lane. With no lane: rust and guide.
#   rust     cargo fmt, clippy (warnings are errors) and the tests of the workspace, in one compile (see lane_rust)
#   guide    builds the Guide (guide/build.sh) and runs its memory, voice, sound, swap chain and chat link tests; the headers copied
#            from FH2MP must equal FH2MP's at proto/FH2MP_COMMIT (needs FH2MP_SRC); builds AvatarDriver.dll (avatar-driver/build.sh) and
#            holds its pose code to encore-fh2-driver's on made-up poses (frame_test)
#   interop  the files copied from FH2MP (proto/fh2mp.tl, testdata/) must equal FH2MP's at proto/FH2MP_COMMIT; the Go chat test server is
#            built from that commit and the Rust chat client is tested against it (needs FH2MP_SRC and Go)
# FH2MP_SRC: an FH2MP checkout (default: ../FH2MP next to this repository). Exit 1 when a lane fails, with every failure listed.
set -uo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
lanes=("$@")
[ ${#lanes[@]} -eq 0 ] && lanes=(rust guide)
fh2mp=${FH2MP_SRC:-$root/../FH2MP}
commit=$(tr -d '[:space:]' < proto/FH2MP_COMMIT)
failed=()

run() { # run <name> <command...>
    local name=$1
    shift
    echo "== $name"
    if ! "$@"; then
        failed+=("$name")
    fi
}

# same_as_fh2mp <file here> <path in FH2MP> [skip first line]: the copy equals FH2MP's file at the pinned commit
same_as_fh2mp() {
    local here=$1 there=$2 skip=${3:-0}
    if [ ! -d "$fh2mp/.git" ] && [ ! -f "$fh2mp/.git" ]; then
        echo "no FH2MP checkout at $fh2mp (set FH2MP_SRC)" >&2
        return 1
    fi
    if ! git -C "$fh2mp" cat-file -e "$commit:$there" 2>/dev/null; then
        echo "$there is not in FH2MP at $commit" >&2
        return 1
    fi
    if ! diff -q <(tail -n +$((skip + 1)) "$here") <(git -C "$fh2mp" show "$commit:$there") >/dev/null; then
        echo "$here differs from FH2MP's $there at ${commit:0:7}: copy it again and raise proto/FH2MP_COMMIT together" >&2
        return 1
    fi
}

# cargo fmt --check on this repository's own crates (the packages of the Cargo.toml files Git tracks here), each with its own edition as
# cargo fmt runs it: paddock/ is a submodule, so encore-version's sources are the Paddock repository's to format
fmt_check() {
    local pkgs=() m
    for m in $(git ls-files '*/Cargo.toml'); do
        pkgs+=(-p "$(sed -n 's/^name *= *"\([^"]*\)".*/\1/p' "$m" | head -n 1)")
    done
    cargo fmt --check "${pkgs[@]}"
}

# One compile for clippy and the tests: clippy-driver is the workspace's rustc (RUSTC_WORKSPACE_WRAPPER, as `cargo clippy` sets it), so
# building every target (lib, bins, tests, examples, as `cargo clippy --all-targets` checks them) lints them with -D warnings while it
# compiles them, and `cargo test` then runs what that built. `cargo clippy` would check every dependency once more first (metadata only)
# before the tests compile them: on a build from no cache, a third of the lane. The dependencies are built as plain rustc builds them.
lane_rust() {
    run "cargo fmt" fmt_check
    local driver
    if ! driver=$(rustup which clippy-driver 2>/dev/null); then
        echo "no clippy-driver (rustup component add clippy)" >&2
        failed+=("cargo clippy")
        return
    fi
    run "cargo clippy and the build of the tests" env RUSTC_WORKSPACE_WRAPPER="$driver" CLIPPY_ARGS="-D__CLIPPY_HACKERY__warnings__CLIPPY_HACKERY__" \
        cargo build --workspace --all-targets --locked
    run "cargo test" env RUSTC_WORKSPACE_WRAPPER="$driver" CLIPPY_ARGS="-D__CLIPPY_HACKERY__warnings__CLIPPY_HACKERY__" \
        cargo test --workspace --locked
}

lane_guide() {
    run "guide header fh2mp_online.h" same_as_fh2mp guide/include/fh2mp_online.h shim/src/fh2mp_online.h 1
    run "guide header chat_link_wire.h" same_as_fh2mp guide/include/chat_link_wire.h shim/src/chat_link_wire.h 1
    run "guide build" bash guide/build.sh
    for t in memtest:memnotice-test voicetest:voice-test sfxtest:sfx-test chaintest:swapchain-test linktest:link-test; do
        run "guide $t" sh -c "bash guide/build.sh ${t%%:*} && guide/build/${t#*:}.exe"
    done
    run "guide chaintest beside a stand-in dxgi.dll" guide/build/proxy/swapchain-test.exe
    run "avatar driver build" bash avatar-driver/build.sh
    run "avatar driver frame test" bash avatar-driver/build.sh test
}

lane_interop() {
    run "schema" same_as_fh2mp proto/fh2mp.tl proto/fh2mp.tl
    run "vectors mt" same_as_fh2mp testdata/mt_vectors.json native/testdata/mt_vectors.json
    run "vectors chat link" same_as_fh2mp testdata/chat_link.txt shim/tests/vectors/chat_link.txt
    run "vectors auth" same_as_fh2mp testdata/auth.json native/testdata/auth.json
    run "vectors e2e" same_as_fh2mp testdata/e2e_vectors.json native/testdata/e2e_vectors.json
    run "avatar api" same_as_fh2mp testdata/avatar_api.json native/testdata/avatar_api.json
    local work
    work=$(mktemp -d)
    # the test server from the pinned commit, not from whatever the FH2MP checkout holds now
    if git -C "$fh2mp" archive "$commit" native | tar -x -C "$work" && (cd "$work/native" && go build -o "$work/fh2mp-mt-testserver$(go env GOEXE)" ./cmd/fh2mp-mt-testserver); then
        run "chat interop" env FH2MP_MT_TESTSERVER="$work/fh2mp-mt-testserver$(go env GOEXE)" ENCORE_REQUIRE_INTEROP=1 \
            cargo test --locked -p fh2mp-mtproto -p encore-core
    else
        echo "the Go chat test server did not build from FH2MP ${commit:0:7}" >&2
        failed+=("chat interop")
    fi
    rm -rf "$work"
}

for lane in "${lanes[@]}"; do
    case $lane in
        rust) lane_rust ;;
        guide) lane_guide ;;
        interop) lane_interop ;;
        *) echo "unknown lane: $lane (rust, guide, interop)" >&2; exit 2 ;;
    esac
done
if [ ${#failed[@]} -gt 0 ]; then
    echo "FAILED: ${failed[*]}" >&2
    exit 1
fi
echo "all passed: ${lanes[*]}"

#!/usr/bin/env bash
# Encore Launcher's checks, by lane. With no lane: rust and guide.
#   rust     cargo fmt, clippy (warnings are errors) and the tests of the workspace
#   guide    builds the Guide (guide/build.sh) and runs its memory, voice, sound, swap chain and chat link tests; the headers copied
#            from FH2MP must equal FH2MP's at proto/FH2MP_COMMIT (needs FH2MP_SRC); builds AvatarDriver.dll (avatar-driver/build.sh) and
#            holds its pose code to encore-fh2-driver's on made-up poses (frame_test)
#   interop  the files copied from FH2MP (proto/fh2mp.tl, testdata/) must equal FH2MP's at proto/FH2MP_COMMIT; the Go chat test server is
#            built from that commit and the Rust chat client is tested against it (needs FH2MP_SRC and Go): the tests behind the
#            `interop` feature of fh2mp-mtproto (tests/interop.rs) and encore-core (the two chat tests against the demo server). Those
#            run here and nowhere else; the rust lane's `cargo test --workspace` does not build them.
# FH2MP_SRC: an FH2MP checkout (default: ../FH2MP next to this repository). Exit 1 when a lane fails, with every failure listed.
set -uo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
# no debug info in the test builds, as ci.yml has always set it: the tests need none, and it slows every link (an override still wins)
export CARGO_PROFILE_DEV_DEBUG=${CARGO_PROFILE_DEV_DEBUG:-0}
lanes=("$@")
[ ${#lanes[@]} -eq 0 ] && lanes=(rust guide)
fh2mp=${FH2MP_SRC:-$root/../FH2MP}
commit=$(tr -d '[:space:]' < proto/FH2MP_COMMIT)
# the files copied from FH2MP must be there and agree (chat_link.txt and e2e_vectors.json are read by tests of the rust lane)
export ENCORE_REQUIRE_INTEROP=1
failed=()
lane_now=
# ENCORE_RESULTS_DIR (an absolute, empty folder) collects what encorectl verify counts: summary.tsv (one line per step: step, pass|FAIL,
# seconds, reason) and <lane>.cargo.txt (the output of every `cargo test` the lane ran)
results=${ENCORE_RESULTS_DIR:-}
if [ -n "$results" ]; then
    case $results in
        /*|[A-Za-z]:*) ;; # a path or a drive letter (Git Bash on Windows)
        *) echo "ENCORE_RESULTS_DIR must be an absolute path: $results" >&2; exit 2 ;;
    esac
    mkdir -p "$results" || exit 2
fi

run() { # run <name> <command...>
    local name=$1 t0 rc result=pass reason=
    shift
    echo "== $name"
    t0=$(date +%s)
    "$@"
    rc=$?
    if [ $rc != 0 ]; then
        failed+=("$name")
        result=FAIL
        reason="exit $rc"
    fi
    if [ -n "$results" ]; then
        printf '%s\t%s\t%s\t%s\n' "$name" "$result" $(( $(date +%s) - t0 )) "$reason" >> "$results/summary.tsv"
    fi
}

# `cargo test` writes its output to the lane's results file as well (no colors: verify reads the text). Every other cargo command is cargo.
cargo() {
    if [ "${1:-}" != test ]; then
        command cargo "$@"
        return
    fi
    local log=${results:+$results/$lane_now.cargo.txt}
    CARGO_TERM_COLOR=never command cargo "$@" 2>&1 | tee -a "${log:-/dev/null}" "${CARGO_LAST_OUT:-/dev/null}"
    return "${PIPESTATUS[0]}"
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

# The Go chat test server, from the pinned FH2MP commit (not from whatever the checkout holds now), built into $server_dir/. The rust lane
# starts it in the background while cargo compiles; the tests of fh2mp-mtproto (tests/interop.rs) and encore-core (chat.rs) run against it.
build_test_server() {
    git -C "$fh2mp" archive "$commit" native | tar -x -C "$server_dir" &&
        (cd "$server_dir/native" && go build -o "$server_dir/fh2mp-mt-testserver$(go env GOEXE)" ./cmd/fh2mp-mt-testserver)
}

wait_for_test_server() {
    local rc
    wait "$server_pid"
    rc=$?
    cat "$server_dir/build.log"
    [ $rc = 0 ] || echo "the Go chat test server did not build from FH2MP ${commit:0:7} (FH2MP_SRC=$fh2mp)" >&2
    return $rc
}

lane_rust() {
    server_dir=$(mktemp -d)
    build_test_server > "$server_dir/build.log" 2>&1 &
    server_pid=$!
    run "cargo fmt" cargo fmt --all --check
    run "cargo clippy" cargo clippy --workspace --all-targets --locked -- -D warnings
    run "chat test server" wait_for_test_server
    # a server that did not build fails the lane (and the tests that need it fail too: ENCORE_REQUIRE_INTEROP is set), none is skipped
    export FH2MP_MT_TESTSERVER="$server_dir/fh2mp-mt-testserver$(go env GOEXE)"
    run "cargo test" cargo test --workspace --locked
    unset FH2MP_MT_TESTSERVER
    rm -rf "$server_dir"
}

guide_test_programs() {
    local t
    for t in memtest voicetest sfxtest chaintest linktest; do
        bash guide/build.sh "$t" &
    done
    wait
}

lane_guide() {
    run "guide header fh2mp_online.h" same_as_fh2mp guide/include/fh2mp_online.h shim/src/fh2mp_online.h 1
    run "guide header chat_link_wire.h" same_as_fh2mp guide/include/chat_link_wire.h shim/src/chat_link_wire.h 1
    run "guide build" bash guide/build.sh
    # the test programs compile and link side by side (the DLL build compiled every shared object); the steps below then find them up to
    # date, run each one and report a build that failed
    run "guide test programs" guide_test_programs
    for t in memtest:memnotice-test voicetest:voice-test sfxtest:sfx-test chaintest:swapchain-test linktest:link-test; do
        run "guide $t" sh -c "bash guide/build.sh ${t%%:*} && guide/build/${t#*:}.exe"
    done
    run "guide chaintest beside a stand-in dxgi.dll" guide/build/proxy/swapchain-test.exe
    run "avatar driver build" bash avatar-driver/build.sh
    run "avatar driver frame test" bash avatar-driver/build.sh test
}

# the two chat tests of encore-core that talk to the Go server (the unit tests in src/chat.rs behind the `interop` feature): exactly these,
# and both must have run and passed (a renamed test would otherwise match nothing and the step would pass)
interop_core_chat() {
    local tests=(chat::tests::the_service_against_the_demo_server chat::tests::dms_against_the_demo_peer) t rc bad=0
    CARGO_LAST_OUT=$(mktemp)
    export CARGO_LAST_OUT
    cargo test --locked -p encore-core --features interop --lib -- --exact "${tests[@]}"
    rc=$?
    for t in "${tests[@]}"; do
        if ! grep -q -F "test $t ... ok" "$CARGO_LAST_OUT"; then
            echo "interop: $t did not run and pass" >&2
            bad=1
        fi
    done
    rm -f "$CARGO_LAST_OUT"
    unset CARGO_LAST_OUT
    [ $rc = 0 ] && [ $bad = 0 ]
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
        export FH2MP_MT_TESTSERVER="$work/fh2mp-mt-testserver$(go env GOEXE)"
        # the tests that need the server sit behind the crates' `interop` feature, so the rust lane's `cargo test --workspace` does not
        # build or run them: every test runs in one lane
        run "chat interop: fh2mp-mtproto tests/interop.rs" cargo test --locked -p fh2mp-mtproto --features interop --test interop
        run "chat interop: encore-core chat" interop_core_chat
        unset FH2MP_MT_TESTSERVER
    else
        echo "the Go chat test server did not build from FH2MP ${commit:0:7}" >&2
        failed+=("chat interop")
    fi
    rm -rf "$work"
}

for lane in "${lanes[@]}"; do
    lane_now=$lane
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

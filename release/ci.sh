#!/usr/bin/env bash
# Encore Launcher's checks, by lane. With no lane: rust and guide, one after the other (the lane all runs them and interop side by side).
#   rust     cargo fmt, clippy (warnings are errors; every target of the workspace, run by the same build that compiles the tests) and the tests of the workspace by running every test program of `cargo test --workspace` side by side (see rust_tests). That includes the
#            Rust chat client's tests against the Go chat test server (fh2mp-mtproto tests/interop.rs, encore-core chat.rs): the server
#            is built from FH2MP at proto/FH2MP_COMMIT while cargo compiles (needs FH2MP_SRC and Go; a server that cannot be built
#            fails the lane, no test is skipped). The tests of the real pinned files (Azimuth's ZIP, the mod zips, the 360 and avatar packs,
#            the recorded mod registry) read ENCORE_TEST_DATA (one folder, layout in crates/encore-core/src/prereq.rs) and fail without it.
#            It also builds the avatar tool tools/ppcdis (a Go module of its own, no tests) so it is checked
#   guide   builds the Guide (guide/build.sh) and runs its memory, voice, sound, swap chain and chat link tests; the headers copied
#            from FH2MP must equal FH2MP's at proto/FH2MP_COMMIT (needs FH2MP_SRC); builds AvatarDriver.dll (avatar-driver/build.sh) and
#            holds its pose code to encore-fh2-driver's on made-up poses (frame_test)
#   interop  the files copied from FH2MP (proto/fh2mp.tl, testdata/) must equal FH2MP's at proto/FH2MP_COMMIT (needs FH2MP_SRC). It runs
#            no cargo test: the chat client's tests are the rust lane's, so every test runs once
#   all      rust, guide and interop side by side (what the verify host runs): each lane exactly once, in a subshell of its own with its own log, results
#            (<lane>.cargo.txt, summary.tsv lines) and failures; their output is shown in that order. Give it alone, not with other lanes
# FH2MP_SRC: an FH2MP checkout (default: ../FH2MP next to this repository). Exit 1 when a lane fails, with every failure listed.
set -uo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
# no debug info in the test builds, as ci.yml has always set it: the tests need none, and it slows every link (an override still wins)
export CARGO_PROFILE_DEV_DEBUG=${CARGO_PROFILE_DEV_DEBUG:-0}
# no incremental compilation: the workspace crates are built from another path for every commit verified, so their incremental data is never
# reused and only adds work (CARGO_INCREMENTAL=1 in the environment wins)
export CARGO_INCREMENTAL=${CARGO_INCREMENTAL:-0}
# clippy runs as the wrapper of the test build (see build_job); the flags are the same for every cargo of every lane so they share one build
RUSTC_WORKSPACE_WRAPPER=$(command -v clippy-driver) && export RUSTC_WORKSPACE_WRAPPER || unset RUSTC_WORKSPACE_WRAPPER
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-D warnings"
# 8 code generation units per crate, not the dev profile's 256: a build of every dependency from scratch spends less in LLVM, and 8 per crate keep every core busy
export CARGO_PROFILE_DEV_CODEGEN_UNITS=${CARGO_PROFILE_DEV_CODEGEN_UNITS:-8}
# no symbol table in the test exes: they are 40 percent smaller (169 MB to 102 MB for the launcher's), which linking and first starting
# each of the 30 test programs pays for; nothing reads the names (a panic prints its file and line without them)
export CARGO_PROFILE_DEV_STRIP=${CARGO_PROFILE_DEV_STRIP:-symbols}
lanes=("$@")
[ ${#lanes[@]} -eq 0 ] && lanes=(rust guide)
fh2mp=${FH2MP_SRC:-$root/../FH2MP}
commit=$(tr -d '[:space:]' < proto/FH2MP_COMMIT)
# the files copied from FH2MP must be there and agree (chat_link.txt and e2e_vectors.json are read by tests of the rust lane), and the
# tests that need the Go chat server fail without it instead of saying so and passing
export ENCORE_REQUIRE_INTEROP=1
# test data that is not in Git (the pinned Azimuth ZIP, the pinned mod zips, the 360 and avatar packs, a recorded copy of the mod
# registry): the rust lane's tests of the real pinned files fail without it instead of reporting ok without running. ENCORE_TEST_DATA
# is the one root (its layout is in crates/encore-core/src/prereq.rs); a variable that is already set wins.
# The data is required unless the caller says ENCORE_REQUIRE_DATA=0 (the public workflows do: the packs are extracted from the games and must
# never be in a public repository or artifact). Then a test without its data still does not pass in silence: the rust lane lists it as
# NOT RUN and gives it a `not run` line in summary.tsv (see report_not_run); it is never counted as a pass.
export ENCORE_REQUIRE_DATA=${ENCORE_REQUIRE_DATA:-1}
if [ -n "${ENCORE_TEST_DATA:-}" ]; then
    export ENCORE_AZIMUTH_ZIP=${ENCORE_AZIMUTH_ZIP:-$ENCORE_TEST_DATA/azimuth/azimuth-windows-1.0.4.zip}
    export ENCORE_PIN_CACHE=${ENCORE_PIN_CACHE:-$ENCORE_TEST_DATA/pins}
    export ENCORE_X360_DIR=${ENCORE_X360_DIR:-$ENCORE_TEST_DATA/x360}
    export ENCORE_AVATAR_DIR=${ENCORE_AVATAR_DIR:-$ENCORE_TEST_DATA/avatar}
    export ENCORE_REGISTRY_DIR=${ENCORE_REGISTRY_DIR:-$ENCORE_TEST_DATA/registry}
fi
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

build_ppcdis() (
    cd crates/encore-avatar/tools/ppcdis || exit 1
    go vet ./... || exit 1
    go build -o "$server_dir/ppcdis$(go env GOEXE)" .
)

# The test build, the wrapper and the flags are the same for every cargo of every lane (avatar-driver/build.sh test builds fh2driver too), so
# the dependencies are compiled once for all of them. `cargo clippy` is `cargo check` through clippy-driver: run beside the test build it compiles every
# dependency a second time, in check mode. clippy-driver is instead the RUSTC_WORKSPACE_WRAPPER of the test build (what cargo clippy sets for its
# check): it lints each crate of the workspace, every target the tests are built from (libs, bins, examples, integration tests, and each also as
# its test build), and -D warnings makes a warning in the workspace's code an error (cargo caps the lints of registry crates).
build_job() {
    local t0 rc
    t0=$(date +%s)
    # json on stdout (the test programs, read by rust_tests), the compiler's messages as text on stderr
    command cargo test --workspace --locked --no-run --timings --message-format=json-render-diagnostics > "$server_dir/tests.json" 2> "$server_dir/build.cargo.log"
    rc=$?
    echo "$rc $(( $(date +%s) - t0 ))" > "$server_dir/build.rc"
    return $rc
}

wait_for_build() {
    local rc secs name="cargo clippy (warnings are errors) and the test build"
    echo "== $name (ran beside fmt and the servers)"
    wait "$build_pid"
    cat "$server_dir/build.cargo.log"
    read -r rc secs < "$server_dir/build.rc" || { rc=1; secs=0; }
    [ "$rc" = 0 ] || failed+=("$name")
    if [ -n "$results" ]; then
        printf '%s\t%s\t%s\t%s\n' "$name" "$([ "$rc" = 0 ] && echo pass || echo FAIL)" "$secs" "$([ "$rc" = 0 ] || echo "exit $rc")" >> "$results/summary.tsv"
        # where the build's time went (cargo --timings), for whoever reads this lane's results
        cp "${CARGO_TARGET_DIR:-$root/target}"/cargo-timings/cargo-timing.html "$results/cargo-timing.html" 2>/dev/null || true
    fi
    echo "$name: exit $rc after ${secs}s"
    return $rc
}

# The tests of the workspace. `cargo test` runs the test programs (about 25) one after another, 48 seconds on the host, most of it the slowest few
# (and the first start of each freshly linked 100 MB program is slow too: the virus scanner on execution, most likely). Here each program is run
# exactly once, all of them side by side, each with its own output file and exit code, and the doc tests are run once by `cargo test --doc`, also
# at the same time. The programs come from the build job's own `--message-format=json-render-diagnostics` output (the same build: nothing is
# listed or compiled again), and each is started the way cargo starts it: in its package's folder, with CARGO_MANIFEST_DIR. The combined output
# has the `Running ...` line cargo prints before each program's output, in a stable order (package folder, source file), and the
# `test result:` lines, so what encorectl verify counts is the same. A program that fails fails the lane and is named. The programs bind port 0
# and name their folders by process id, so none shares a port or a file. ENCORE_TEST_JOBS caps how many run at once (default: all of them).
rust_tests() {
    local json=$server_dir/tests.json out=$server_dir/out list=$server_dir/tests.list all=$server_dir/all.txt
    local mf kind src exe mdir rel hdr rootm n=0 i rc found bad=0 k jobs=${ENCORE_TEST_JOBS:-0}
    local t0=$SECONDS t1
    mkdir -p "$out"
    : > "$all"
    # one line per test program: manifest, target kind, source file, executable (paths with / on every platform)
    grep -F '"test":true' "$json" | grep -F '"executable":"' |
        sed -n 's/\\\+/\//g; s/\/\/*/\//g; s/^.*"manifest_path":"\([^"]*\)".*"target":{"kind":\["\([^"]*\)".*"src_path":"\([^"]*\)".*"executable":"\([^"]*\)".*$/\1\t\2\t\3\t\4/p' |
        sort -u -t$'\t' -k1,1 -k3,3 > "$list"
    # every executable the build reported must be in the list: a line this parsing missed would be a test program that never ran
    found=$(grep -F '"test":true' "$json" | grep -o '"executable":"[^"]*"' | sort -u | wc -l)
    if [ "$found" -eq 0 ] || [ "$(wc -l < "$list")" -ne "$found" ]; then
        echo "the test programs: the build made $found, $(wc -l < "$list") were read from its json output" >&2
        return 1
    fi
    ( CARGO_TERM_COLOR=never command cargo test --workspace --locked --doc > "$server_dir/doc.txt" 2>&1; echo $? > "$server_dir/doc.rc" ) &
    rootm=$(cygpath -m "$root" 2>/dev/null || echo "$root")
    while IFS=$'\t' read -r mf kind src exe; do
        mdir=${mf%/Cargo.toml}
        rel=${src#"$mdir/"}
        hdr=$rel
        [ "$kind" = test ] || hdr="unittests $rel"
        n=$((n + 1))
        printf '%s\t%s\n' "$hdr" "${exe#"$rootm/"}" > "$out/$n.name"
        while [ "$jobs" -gt 0 ] && [ "$(jobs -pr | wc -l)" -ge "$jobs" ]; do wait -n; done
        (
            cd "$mdir" || exit 97
            # each program says in its own file which of its tests found no data, so its own `test result:` line can say it too
            if [ -n "${ENCORE_NOT_RUN_FILE:-}" ]; then
                export ENCORE_NOT_RUN_FILE=$(cygpath -m "$out/$n.notrun" 2>/dev/null || echo "$out/$n.notrun")
            fi
            CARGO_MANIFEST_DIR=$mdir "$exe" > "$out/$n.txt" 2>&1
            echo $? > "$out/$n.rc"
        ) &
    done < "$list"
    wait
    for i in $(seq 1 "$n"); do
        IFS=$'\t' read -r hdr rel < "$out/$i.name"
        rc=$(cat "$out/$i.rc" 2>/dev/null || echo 98)
        # libtest counts a test that returned early for want of data as passed: its program's result line counts it as NOT RUN instead
        # (`test result: ok. 177 passed; ...; 5 NOT RUN (no data); finished in ...`), so no line anywhere calls it a pass
        k=0
        if [ -s "$out/$i.notrun" ]; then
            k=$(cut -f1 "$out/$i.notrun" | sort -u | wc -l)
            cat "$out/$i.notrun" >> "$not_run_file"
            awk -v k="$k" '/^test result: / && !done { sub(/ [0-9]+ passed;/, " " ($4 - k) " passed;"); sub(/filtered out;/, "filtered out; " k " NOT RUN (no data);"); done = 1 } { print }' \
                "$out/$i.txt" > "$out/$i.txt.new" && mv "$out/$i.txt.new" "$out/$i.txt"
        fi
        {
            printf '     Running %s (%s)\n' "$hdr" "$rel"
            cat "$out/$i.txt"
        } >> "$all"
        if [ "$rc" != 0 ]; then
            bad=$((bad + 1))
            printf 'FAILED test program (exit %s): %s (%s)\n' "$rc" "$hdr" "$rel" >> "$out/failed.txt"
        fi
    done
    cat "$server_dir/doc.txt" >> "$all"
    cat "$all"
    rc=$(cat "$server_dir/doc.rc" 2>/dev/null || echo 98)
    echo "rust tests: $n test programs and the doc tests side by side in $((SECONDS - t0)) s"
    if [ -n "$results" ]; then
        cat "$all" >> "$results/$lane_now.cargo.txt"
    fi
    awk '/^test result: /{p+=$4; f+=$6; i+=$8} END{print p+0, f+0, i+0}' "$all" > "$server_dir/totals"
    if [ "$bad" -gt 0 ]; then
        cat "$out/failed.txt" >&2
        return 1
    fi
    return "$rc"
}

# rust_totals: the lane's totals. The result lines already leave the tests that did not run (report_not_run) out of the passed.
rust_totals() {
    local p f i line
    read -r p f i < "$server_dir/totals" || return 0
    line="rust: $p passed"
    [ "$f" -eq 0 ] || line+=", $f failed"
    [ "$i" -eq 0 ] || line+=", $i ignored"
    [ "$not_run_count" -eq 0 ] || line+=", $not_run_count NOT RUN (no data)"
    echo "$line"
    if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
        printf '%s\n' "$line" >> "$GITHUB_STEP_SUMMARY"
    fi
}

# report_not_run: each test that did not run for want of data (a line of $not_run_file: test, variable, what it holds) is printed as NOT RUN and
# is a `not run` step of summary.tsv, once per test. A test is never counted as a pass by this: the lane just does not fail for it.
report_not_run() {
    local test var what seen=" "
    not_run_count=0
    while IFS=$'\t' read -r test var what; do
        [ -n "$test" ] || continue
        case $seen in *" $test "*) continue ;; esac
        seen+="$test "
        not_run_count=$((not_run_count + 1))
        echo "NOT RUN (no data): $test ($var is not set: $what)"
        if [ -n "$results" ]; then
            printf '%s\t%s\t%s\t%s\n' "$test" "not run" 0 "no data: $var is not set ($what)" >> "$results/summary.tsv"
        fi
    done < "$not_run_file"
    rm -f "$not_run_file"
}

lane_rust() {
    server_dir=$(mktemp -d)
    build_test_server > "$server_dir/build.log" 2>&1 &
    server_pid=$!
    if [ -z "${RUSTC_WORKSPACE_WRAPPER:-}" ]; then
        failed+=("clippy-driver is not on PATH")
    fi
    build_job &
    build_pid=$!
    run "cargo fmt" cargo fmt --all --check
    # a Go module of its own (not reached by any ./...): it has no tests, so what a lane can hold it to is that it vets and builds
    run "ppcdis vet and build" build_ppcdis
    run "chat test server" wait_for_test_server
    # a server that did not build fails the lane (and the tests that need it fail too: ENCORE_REQUIRE_INTEROP is set), none is skipped
    export FH2MP_MT_TESTSERVER="$server_dir/fh2mp-mt-testserver$(go env GOEXE)"
    wait_for_build
    # the tests that found no data (only with ENCORE_REQUIRE_DATA=0) say so in this file, as libtest calls them ok
    not_run_file=$(mktemp)
    export ENCORE_NOT_RUN_FILE=$(cygpath -m "$not_run_file" 2>/dev/null || echo "$not_run_file")
    run "cargo test" rust_tests
    report_not_run
    rust_totals
    unset ENCORE_NOT_RUN_FILE
    unset FH2MP_MT_TESTSERVER
    rm -rf "$server_dir"
}

guide_test_programs() {
    local t pids=() rc=0 pid
    for t in memtest voicetest sfxtest chaintest linktest; do
        bash guide/build.sh "$t" &
        pids+=($!)
    done
    # each of the five, not every background job of the lane (the avatar driver's steps run beside this one)
    for pid in "${pids[@]}"; do
        wait "$pid" || rc=1
    done
    return $rc
}

# Steps that do not depend on each other run side by side: par_start <function> starts a function that calls run (one or more steps) in the
# background, par_wait prints what each one printed, in the order they started, and counts a step that failed. Every step still runs once, with its
# own line in summary.tsv.
par_names=()
par_pids=()
par_dir=
par_start() {
    local n=${#par_pids[@]} before=${#failed[@]}
    [ -n "$par_dir" ] || par_dir=$(mktemp -d)
    par_names+=("$*")
    ( "$@"; [ ${#failed[@]} -eq "$before" ] ) > "$par_dir/$n.log" 2>&1 &
    par_pids+=($!)
}

par_wait() {
    local i
    for i in "${!par_pids[@]}"; do
        wait "${par_pids[$i]}" || failed+=("${par_names[$i]}")
        cat "$par_dir/$i.log"
    done
    par_pids=()
    par_names=()
    rm -rf "$par_dir"
    par_dir=
}

guide_program() { # guide_program <build.sh name>:<exe name>
    run "guide $1" sh -c "bash guide/build.sh ${1%%:*} && guide/build/${1#*:}.exe"
}

guide_swapchain() {
    guide_program chaintest:swapchain-test
    run "guide chaintest beside a stand-in dxgi.dll" guide/build/proxy/swapchain-test.exe
}

avatar_driver() {
    run "avatar driver build" bash avatar-driver/build.sh
    run "avatar driver frame test" bash avatar-driver/build.sh test
}

lane_guide() {
    run "guide header fh2mp_online.h" same_as_fh2mp guide/include/fh2mp_online.h shim/src/fh2mp_online.h 1
    run "guide header chat_link_wire.h" same_as_fh2mp guide/include/chat_link_wire.h shim/src/chat_link_wire.h 1
    # the avatar driver is its own C program and a cargo build of fh2driver: it runs beside everything else of the lane
    par_start avatar_driver
    run "guide build" bash guide/build.sh
    # the test programs compile and link side by side (the DLL build compiled every shared object); the steps below then find them up to
    # date, run each one and report a build that failed
    run "guide test programs" guide_test_programs
    par_start guide_program memtest:memnotice-test
    par_start guide_program voicetest:voice-test
    par_start guide_program sfxtest:sfx-test
    par_start guide_swapchain
    par_start guide_program linktest:link-test
    par_wait
}

lane_interop() {
    run "schema" same_as_fh2mp proto/fh2mp.tl proto/fh2mp.tl
    run "vectors mt" same_as_fh2mp testdata/mt_vectors.json native/testdata/mt_vectors.json
    run "vectors chat link" same_as_fh2mp testdata/chat_link.txt shim/tests/vectors/chat_link.txt
    run "vectors auth" same_as_fh2mp testdata/auth.json native/testdata/auth.json
    run "vectors e2e" same_as_fh2mp testdata/e2e_vectors.json native/testdata/e2e_vectors.json
    run "avatar api" same_as_fh2mp testdata/avatar_api.json native/testdata/avatar_api.json
}

# The lane all: rust, guide and interop side by side, each exactly once. A lane runs in a subshell of its own (its own lane_now, failed list, server
# folder and exported variables) and writes to a log that is shown here in the order rust, guide, interop, each as soon as it and the ones before it have
# finished. summary.tsv and <lane>.cargo.txt get what they get from one lane at a time (a line is one append), and the guide lane's desktop session
# is the one of this process tree: nothing new is started for it. The cargo of the guide lane's avatar driver waits for the rust lane's build for
# cargo's lock on the target folder, then finds its dependencies built.
lane_all() {
    local l i f dir pids=() names=(rust guide interop)
    dir=$(mktemp -d)
    for l in "${names[@]}"; do
        (
            lane_now=$l
            failed=()
            "lane_$l"
            rc=$?
            printf '%s\n' "${failed[@]}" > "$dir/$l.failed"
            [ $rc = 0 ] && [ ${#failed[@]} -eq 0 ]
        ) > "$dir/$l.log" 2>&1 &
        pids+=($!)
    done
    for i in "${!names[@]}"; do
        l=${names[$i]}
        echo "== lane $l"
        wait "${pids[$i]}" || failed+=("lane $l")
        cat "$dir/$l.log"
        while IFS= read -r f; do
            [ -z "$f" ] || [[ " ${failed[*]} " == *" $f "* ]] || failed+=("$f")
        done < "$dir/$l.failed" 2>/dev/null
    done
    rm -rf "$dir"
}

case " ${lanes[*]} " in
    *" all "*) [ ${#lanes[@]} -eq 1 ] || { echo "the lane all runs rust, guide and interop: give it alone" >&2; exit 2; } ;;
esac
for lane in "${lanes[@]}"; do
    lane_now=$lane
    case $lane in
        all) lane_all ;;
        rust) lane_rust ;;
        guide) lane_guide ;;
        interop) lane_interop ;;
        *) echo "unknown lane: $lane (all, rust, guide, interop)" >&2; exit 2 ;;
    esac
done
if [ ${#failed[@]} -gt 0 ]; then
    echo "FAILED: ${failed[*]}" >&2
    exit 1
fi
echo "all passed: ${lanes[*]}"

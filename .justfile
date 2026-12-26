# Recipes print their own results; just does not echo each command line first.
set quiet := true

# Cargo profile for iteration recipes (session, benches, live checks): fast optimized build,
# not fat LTO. STILRA_BENCH_PROFILE=release selects shipping settings. See docs/development/checks.md.
export STILRA_BENCH_PROFILE := env("STILRA_BENCH_PROFILE", "bench-fast")
bench_profile := STILRA_BENCH_PROFILE

# Build PACKAGE...'s binaries with each package's own features, as shipped: one Cargo call per package, since
# package feature unification links a crate against two builds of a dependency when one call selects several (E0308).
build_each := 'flags=(); while [[ $1 != -- ]]; do flags+=("$1"); shift; done; shift; export CARGO_RESOLVER_FEATURE_UNIFICATION=package; for package; do case $package in stilra-bench|stilra-dev|stilra-launch) bins=(--bin "$package");; *) bins=(--bins);; esac; cargo build --quiet --locked "${flags[@]}" -p "$package" "${bins[@]}" || exit; done'

# Build release binaries.
build:
    #!/usr/bin/env bash
    set -euo pipefail
    packages=$(cargo metadata --no-deps --locked --format-version 1 --manifest-path '{{justfile_directory()}}/Cargo.toml' | python3 -c '
    import json, sys
    for package in json.load(sys.stdin)["packages"]:
        if package["name"] not in sys.argv and any("bin" in target["kind"] for target in package["targets"]):
            print(package["name"])
    ' stilra-journey-boot stilra-fakes wm-bench wm-journey)
    mapfile -t packages <<<"$packages"
    bash -c {{quote(build_each)}} build --release -- "${packages[@]}"

# Build the compositor for development.
build-dev:
    @tools/devtools/dev-env cargo dev-build --quiet --locked -p stilra-wm

# Run journeys and workspace tests.
[private]
test: journey workspace-tests

workspace_test := 'RUST_TEST_THREADS="${RUST_TEST_THREADS:-$(nproc)}" cargo flow-test --quiet --locked --workspace'

[private]
workspace-tests:
    @timeout -k 10 "${FLOW_TEST_TIMEOUT:-1800}" tools/scripts/dev/run workspace-tests -- tools/scripts/dev/sandbox env {{workspace_test}}

# Quiet nextest for named crates (package, short name or directory): `just test-crates -p stilra-wm -p wlclient`; `--changed` tests the affected crates. Doctests run in `just gate` and `just test`, or here with `--doc`.
# Run focused tests, e.g. just test-crates -p stilra-wm.
[positional-arguments]
test-crates +args:
    @tools/scripts/dev/stilra-dev test-crates --no-doc "$@"

# Dev-loop wall times to .target/speed/latest.tsv: `just speed [--quick] [--tests] [--ci] [--out PATH]`.
[private]
[positional-arguments]
speed *args:
    @tools/scripts/dev/stilra-dev speed "$@"

# Test changed crates and journeys.
[positional-arguments]
affected *paths:
    @tools/scripts/dev/stilra-dev affected "$@"

[private]
workspace-test-artifacts:
    @tools/scripts/dev/sandbox env {{workspace_test}} --no-run --message-format=json

# Format changes and check policy and Clippy.
lint:
    tools/scripts/dev/stilra-dev lint lint

[private]
lint-preflight:
    tools/scripts/dev/stilra-dev lint preflight

# Fast pre-push checks, seconds and no crate builds: rustfmt, line limit, docs when changed. Opt-in hook: `tools/scripts/dev/stilra-dev install-prepush-hook`.
[private]
prepush:
    @tools/scripts/dev/stilra-dev prepush

# Fast static tree health before parallel work, no tree builds or tests: fmt, opt lint, docs, line limit, build shape, scoped Clippy. Runs every check, lists failing rules first, exits non-zero if any failed (also through a pipe).
[private]
health:
    @tools/scripts/dev/stilra-dev health

# Clippy with `-D warnings` only for the crates that own files changed against origin/dev (no dependents).
[private]
lint-touched:
    @tools/scripts/dev/stilra-dev lint-touched

# Block until PATH exists and, with PATTERN, matches it (extended regex), or TIMEOUT seconds pass (default 600, exit 124). For run_in_background commands.
[private]
[positional-arguments]
wait-for path pattern="" timeout="600":
    @tools/scripts/dev/stilra-dev wait-for "$@"

# Foreground wait (max 10 min, the one approved blocking wait) until a staging/dev CI run changes, origin/dev or origin/staging moves, or --until-file appears: `just wait [--max-minutes N] [--until-file PATH]`.
[private]
[positional-arguments]
wait *args:
    @tools/scripts/dev/stilra-dev wait "$@"

# Check a docs-only change (Markdown files only): doc links and policy, no tests or builds.
[private]
check-docs:
    @env -u STILRA_DEV_BIN tools/scripts/dev/stilra-dev lint docs

# Words left per capped docs page, fewest first; run before editing a capped page. Optional paths.
[private]
[positional-arguments]
doc-budget *paths:
    @tools/scripts/dev/stilra-dev doc-budget "$@"

# Print the shared UI components (generated from libs/toolkit/ui widgets/mod.rs docs; nothing is committed).
[private]
ui-catalog:
    tools/scripts/dev/stilra-dev check-ui-home --catalog

# `opt!` switch sites and their 14-day lifetime: `just opt list`, `just opt lint`.
[private]
[positional-arguments]
opt *args:
    @tools/scripts/dev/stilra-dev opt "$@"

# Run affected tests, journeys and the wm-pixels scenes with every opt! switch on and both branches compared; bisects a failure to its switch. `just opt-verify [--switches a,b | --all-switches] [--no-pixels] [PATH...]` (default: switches in changed files). Never for timing.
[private]
[positional-arguments]
opt-verify *args:
    @tools/scripts/dev/stilra-dev opt-verify "$@"

# Compile cost of a change, base against head in warm lanes (perf instructions; wall time and per-unit timings without perf): `just compile-bench [--base REF] [--head REF] [--profile dev|bench-fast|release] [--touch CRATE]... [--prefixes]`.
[private]
[positional-arguments]
compile-bench *args:
    @tools/scripts/dev/stilra-bench compile "$@"

# The repository dev tool (tools/dev): `just tool check-docs`; `just tool` lists its commands.
[private]
[positional-arguments]
tool *args:
    @tools/scripts/dev/stilra-dev "$@"

[private]
lint-format:
    @tools/scripts/dev/stilra-dev fmt-check

[private]
lint-clippy:
    @tools/scripts/dev/stilra-dev clippy-scoped

# Check each affected workspace binary and library crate with its own default features (all on main).
[private]
check-packages:
    @tools/scripts/dev/stilra-dev check-packages --scoped

# The loop command: build + affected tests (Rust journey cases included) for the current diff; five lines, log .target/logs/verdict.log, exit code = verdict.
[private]
verdict:
    @tools/scripts/dev/stilra-dev verdict

# One gate: lint + shipped builds + tests + journeys in parallel, then the test list; a summary line for each (logs in .target/logs). `--changed` runs only what the branch touches; `--no-cache` ignores earlier passes of an identical clean tree.
[private]
[positional-arguments]
[no-exit-message]
gate *args:
    @tools/scripts/dev/stilra-dev gate "$@"

# The whole suite: the normal gate, then the full-only journeys, then vm-test (one at a time). A vm-test without /dev/kvm ends REDUCED and the summary says so.
[private]
full:
    @tools/scripts/dev/stilra-dev gate --full --no-cache

# Verify formatting, lints, tests and release compilation.
[private]
check:
    @tools/scripts/dev/stilra-dev check

[private]
[parallel]
check-preflight: lint-preflight lint-format check-packages

# Start or operate a private headless compositor.
[private]
[positional-arguments]
session *args:
    @CARGO_RESOLVER_FEATURE_UNIFICATION=package cargo build --quiet --locked --profile {{bench_profile}} -p stilra-wm --features stilra-sys/test-switches
    tools/scripts/dev/sandbox tools/scripts/dev/session "$@"

# Long mutation run of parser robustness tests. Target: config, wm-config, dbus, pipewire, keymap, icc, image, webp or svg; empty runs all.
[private]
robustness target="" iterations="20000":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{target}}" in
        "") packages="--workspace" ;;
        config) packages="-p stilra-config" ;;
        wm-config) packages="-p wm-core" ;;
        dbus) packages="-p stilra-dbus" ;;
        pipewire) packages="-p stilra-pipewire" ;;
        keymap) packages="-p stilra-keymap" ;;
        icc) packages="-p stilra-color" ;;
        image) packages="-p stilra-image" ;;
        webp) packages="-p stilra-image"; filter=webp_survives_damaged_files ;;
        svg) packages="-p stilra-svg" ;;
        *) echo "unknown target {{target}}" >&2; exit 2 ;;
    esac
    STILRA_ROBUSTNESS_ITERATIONS={{iterations}} \
        tools/scripts/dev/sandbox cargo flow-test --quiet $packages --test robustness ${filter:-}

# Tier-2 journey cases: a real session in a private sandbox (`journey-boot gate [--full] [CASE...]`); tier-1 cases run with `just test`/nextest.
# Repository tools run on the host. Tier 2 needs every session binary and both fixture examples.
# Run desktop journeys in a private session.
[private]
[positional-arguments]
journey *cases:
    @cargo flow-build --quiet --locked --workspace --exclude stilra-dev --exclude stilra-bench --exclude stilra-launch \
        --bins --example panel-fixtures --example flow-client --features stilra-wm/testing || exit; \
    "${CARGO_TARGET_DIR:-.target}/debug/journey-boot" gate "$@"

# Run the guest with real greetd and PAM before pushing.
[private]
[positional-arguments]
vm-test *cases:
    #!/usr/bin/env bash
    set -euo pipefail
    if (( $# )); then
        echo "vm-test runs one ordered session. Use just journey for named cases." >&2
        exit 2
    fi
    driver=$(nix build --no-link --print-out-paths .#checks.x86_64-linux.session.driver)
    output=$(mktemp -d)
    trap 'rm -rf "$output"' EXIT
    # Keep the caller's CPU affinity for the VM.
    code=0
    env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$output" LOGFILE=/dev/null \
        tools/scripts/dev/run vm-test -- "$driver/bin/nixos-test-driver" -o "$output" || code=$?
    # Without /dev/kvm only the boot proof runs and the exit code is still 0: say so after the digest.
    grep -h "vm-test REDUCED" "${CARGO_TARGET_DIR:-.target}/logs/vm-test.log" || true
    exit "$code"

# Regenerate or check a checked-in table from data files (dev shell supplies the sources): keysyms | filename-fold [--check].
[private]
[positional-arguments]
tables *args:
    @tools/scripts/dev/stilra-dev tables "$@"

# Benchmark one crate's benches/ at two versions side by side, building only that crate:
# CRATE [FILTER] [--base REF (origin/dev)] [--head REF|worktree (worktree)] [--rounds N] [--json].
# Compare benchmarks for a crate at two revisions.
[private]
[positional-arguments]
bench *args:
    @cargo build --quiet --locked -p stilra-bench
    @"${CARGO_TARGET_DIR:-.target}/debug/stilra-bench" bench "$@"

# Optimize-from-profile ledger: one row per entry of every capture (directory or ZIP), no cutoff. `just ledger CAPTURE... OUT.md`.
[private]
[positional-arguments]
ledger *args:
    @cargo build --quiet --locked -p stilra-bench
    @"${CARGO_TARGET_DIR:-.target}/debug/stilra-bench" ledger "$@"

# Merge per-package status files (`id | status | reason`) into the ledger; fails listing ids without a final status. `just ledger-status OUT.md STATUS.md...`.
[private]
[positional-arguments]
ledger-status *args:
    @cargo build --quiet --locked -p stilra-bench
    @"${CARGO_TARGET_DIR:-.target}/debug/stilra-bench" ledger-status "$@"

# Harden workflow: cargo-fuzz one target on the pinned toolchain (`just fuzz` lists targets, `all` runs each). Crashes stay in .target/harden/fuzz/NAME/crashes.
[private]
[positional-arguments]
fuzz *args:
    @tools/scripts/dev/stilra-dev fuzz "$@"

# Harden workflow: ASan test run of CRATE when the toolchain ships the runtime, else Miri on its `unsafe` modules; exit 3 when neither exists.
[private]
sanitize crate:
    @tools/scripts/dev/stilra-dev sanitize {{crate}}

# Harden workflow: cargo-deny advisories, licenses and bans from deny.toml; nonzero on unignored findings. `--db DIR` uses an offline advisory-db snapshot, `--json OUT` keeps diagnostics.
[private]
[positional-arguments]
advisories *args:
    @tools/scripts/dev/stilra-dev advisories "$@"

# Harden workflow: merge fuzz crash dirs, sanitizer logs, cargo-deny JSON, nextest JUnit or CI logs and audit files into one findings table. `just harden-ledger OUT.md [INPUT...]`.
[private]
[positional-arguments]
harden-ledger *args:
    @tools/scripts/dev/stilra-dev harden-ledger "$@"

# Stress a branch or commit in isolation; keep repeated captures, logs and a ZIP. `--lane NAME` reuses one
# persistent worktree and target across commits; `--profile bench-fast` (default release) builds incrementally for iteration.
# Measure desktop performance at a Git revision.
[private]
[positional-arguments]
stress reference *args:
    @tools/scripts/dev/run --tee stress-runner-build -- cargo build --quiet --locked -p stilra-bench
    @"${CARGO_TARGET_DIR:-.target}/debug/stilra-bench" bench-stress-ref "$@"

# Store the compact stress metrics of REF (usually origin/dev) once per commit SHA in .target/stress-baseline/<sha>/; a stored SHA is
# reused without running. `just stress REF --against-baseline` compares a head run to the origin/dev baseline. Extra args as `just stress`.
# Store baseline stress measurements for a revision.
[private]
[positional-arguments]
stress-baseline reference *args:
    @tools/scripts/dev/run --tee stress-runner-build -- cargo build --quiet --locked -p stilra-bench
    @"${CARGO_TARGET_DIR:-.target}/debug/stilra-bench" bench-stress-ref "$1" --store-baseline "${@:2}"

# Desktop stress run: ~100 windows (Firefox, Files, foot, fillers) at 5120x1440 scale 1.15, cursor bursts, Dashboard, previews,
# Super+W, overlapping retiles, reorders, sends and toggles. Per-phase lag, CPU and frame pacing in .target/stress. The panel and
# its daemons report CPU and wakeups; `--panel-services` feeds the panel fixtures, `--zerotier` a fake ZeroTier host and
# `--notify-burst` notification bursts; all three run by default in mixed runs, `--no-services` turns them off.
# Run a desktop stress workload in this checkout.
[private]
[positional-arguments]
bench-stress *args:
    #!/usr/bin/env bash
    set -euo pipefail
    # Match stress::parse: the last --files / --rounds wins.
    # Forward every argument unchanged so the runner still reports invalid inputs.
    build_stress() {
        local files=default rounds=default mode=default services=1 panel=0
        while (( $# )); do
            case "$1" in
                --no-perf) shift; continue ;;
                --panel-services) panel=1; shift; continue ;;
                --no-services) services=0; shift; continue ;;
                --quick) files=1; rounds=1; shift; continue ;;
                --no-fit|--no-probes) shift; continue ;;
                --startup) mode=--desktop-only; shift; continue ;;
                --only)
                    case ${2-} in
                        desktop) mode=--desktop-only ;;
                        focus) mode=--focus-only ;;
                        panel) panel=1; services=0 ;;
                        zerotier|notify) services=0 ;;
                        mixed) ;;
                        *) mode=--hidden-workspace ;;
                    esac
                    (( $# >= 2 )) || break
                    shift 2; continue ;;
                --zerotier|--notify-burst) shift; continue ;;
                --desktop-only|--focus-only|--hidden-workspace) mode=$1; shift; continue ;;
                --smoke) mode=--hidden-workspace; shift; continue ;;
                --journey) mode=--hidden-workspace ;;
                --files) files=${2-} ;;
                --rounds) rounds=${2-} ;;
            esac
            (( $# >= 2 )) || break
            shift 2
        done
        local packages=(stilra-wm stilra-profile wm-bench)
        [[ $mode == --hidden-workspace ]] || packages+=(stilra-panel)
        if [[ $mode == --focus-only ]]; then
            packages+=(stilra-task-manager)
        elif [[ $mode == --desktop-only || ( $mode == default && ! $rounds =~ ^[+]?0+$ ) ]]; then
            packages+=(stilra-files stilra-wallpaper stilra-seek stilra-image-viewer stilra-task-manager stilra-lock stilra-osd stilra-screenshot
                       stilra-greeter stilra-polkit stilra-notifications-daemon stilra-portal stilra-fakes)
        elif [[ $mode == default && ! $files =~ ^[+]?0+$ ]]; then
            packages+=(stilra-files)
        fi
        # --panel-services serves the panel's buses with its fixture example (mixed run only).
        local fixtures=0
        (( ! services && ! panel )) || [[ $mode != default || $rounds =~ ^[+]?0+$ ]] || fixtures=1
        # Fat LTO links peak at several GiB each: size cargo's jobs to available RAM (about 6 GiB per job)
        # for the shipping profile only. The profile itself is untouched; STILRA_STRESS_BUILD_JOBS overrides.
        if [[ $STILRA_BENCH_PROFILE == release && -z ${CARGO_BUILD_JOBS-} ]]; then
            local avail_kib cpus jobs
            avail_kib=$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo)
            cpus=$(nproc)
            jobs=${STILRA_STRESS_BUILD_JOBS:-$(( avail_kib / 6291456 ))}
            (( jobs >= 1 )) || jobs=1
            (( jobs <= cpus )) || jobs=$cpus
            export CARGO_BUILD_JOBS=$jobs
            echo "stress build: $jobs cargo jobs for ${avail_kib} KiB available (fat LTO)"
        fi
        # The workload drives and measures through test switches (WM_PANEL_MEASURE, WM_TEST_ANIMATIONS, STILRA_OPT).
        local flags=(--profile "$STILRA_BENCH_PROFILE" --features stilra-sys/test-switches)
        tools/scripts/dev/run --tee stress-release-build -- bash -c {{quote(build_each)}} build "${flags[@]}" -- "${packages[@]}"
        (( ! fixtures )) || tools/scripts/dev/run --tee stress-fixtures-build -- env CARGO_RESOLVER_FEATURE_UNIFICATION=package cargo build --quiet --locked "${flags[@]}" -p stilra-panel --example panel-fixtures
    }
    build_stress "$@"
    tools/scripts/dev/run --tee stress-tool-build -- cargo build --quiet --locked -p stilra-bench
    target=${CARGO_TARGET_DIR:-.target}
    tools/scripts/dev/run --tail 220 bench-stress -- tools/scripts/dev/sandbox --bench "$target/debug/stilra-bench" bench-stress "$target/$STILRA_BENCH_PROFILE" "$@"

# Check local tools and caches.
[positional-arguments]
doctor *args:
    @tools/scripts/dev/doctor "$@"

# Review branch changes against main, optionally scoped to paths.
[doc]
[private]
[no-exit-message]
[positional-arguments]
review *paths:
    @tools/scripts/dev/stilra-dev review "$@"

# Explain the Nix source selection and declared runtime inputs of a Rust component.
[private]
[positional-arguments]
explain-package component:
    @tools/scripts/dev/stilra-dev package-scope "$1"

# Run the catalog-checked CI desktop smoke cases in the Nix development shell.
[private]
[positional-arguments]
smoke-de *args:
    @tools/scripts/dev/stilra-dev de-smoke "$@"

# Report staged Rust changes and preview optional Development-Log trailers.
[private]
[positional-arguments]
review-size *args:
    @tools/scripts/dev/stilra-dev review-size "$@"

# Compare saved stress runs, base against head (2+ runs per side): BASE_DIR... -- HEAD_DIR... [--all].
[private]
[positional-arguments]
stress-compare *args:
    @tools/scripts/dev/run --tee stress-runner-build -- cargo build --quiet --locked -p stilra-bench
    @"${CARGO_TARGET_DIR:-.target}/debug/stilra-bench" stress-compare "$@"

# Screen opt switches in one batch on a build lane: REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [-- STRESS_ARGS].
[private]
[positional-arguments]
stress-batch *args:
    @tools/scripts/dev/run --tee stress-runner-build -- cargo build --quiet --locked -p stilra-bench
    @"${CARGO_TARGET_DIR:-.target}/debug/stilra-bench" stress-batch "$@"

# Run a command with bounded output.
[positional-arguments]
run +args:
    @tools/devtools/execute "$@"

# Run the complete local review gate.
[positional-arguments]
pre-review *args:
    @tools/devtools/pre-review "$@"

# Measure edits in a private copy under the CPU cap.
[private]
[positional-arguments]
iteration *args:
    @tools/devtools/review iteration "$@"

# Run a timing command alone on fixed cores.
[private]
[positional-arguments]
measure +args:
    @tools/devtools/measure "$@"

# Run CMD alongside N busy loops: just load N -- CMD...
[private]
[positional-arguments]
load +args:
    @tools/devtools/review load "$@"

# Check whether a test catches an edit in a scratch copy.
[private]
[positional-arguments]
mutate +args:
    @tools/devtools/review mutate "$@"

# Show the hottest symbols: just profile [--top N] -- CMD...
[private]
[positional-arguments]
profile +args:
    @tools/devtools/review profile "$@"

# Check changed crates under contention against the timing limits.
[private]
[positional-arguments]
slowest *args:
    @tools/devtools/review slowest "$@"

# Preview idle worktrees and build outputs eligible for cleanup (--yes applies).
[private]
[positional-arguments]
prune *args:
    @tools/devtools/prune "$@"

# Apply the project CPU quota on hosts with user systemd.
[private]
cpu-cap:
    @tools/devtools/cpu-cap

# Refresh the RustSec database over SSH before an offline check.
[private]
refresh-advisories:
    @tools/devtools/refresh-advisories

# List all documented commands, including specialist tools.
commands:
    #!/usr/bin/env python3
    import json
    import subprocess
    import textwrap

    data = subprocess.check_output(["just", "--dump", "--dump-format", "json"])
    recipes = json.loads(data)["recipes"]
    for name, recipe in recipes.items():
        if recipe["doc"]:
            print(textwrap.fill(recipe["doc"], width=100, initial_indent=f"{name:23}",
                                subsequent_indent=" " * 23))

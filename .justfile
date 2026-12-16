# Recipes print their own results; just does not echo each command line first.
set quiet := true

# Cargo profile for iteration recipes (session, benches, live checks): fast optimized build,
# not fat LTO. STILRA_BENCH_PROFILE=release selects shipping settings. See docs/development/checks.md.
export STILRA_BENCH_PROFILE := env("STILRA_BENCH_PROFILE", "bench-fast")
bench_profile := STILRA_BENCH_PROFILE

# Build the release binaries; harness and bench crates stay out so no test switch unifies in.
build:
    @cargo build --quiet --locked --release --workspace --exclude stilra-journey --exclude stilra-journey-boot --exclude stilra-fakes --exclude stilra-test --exclude wm-bench

# Build the iteration profile (STILRA_BENCH_PROFILE, default bench-fast).
[private]
build-bench:
    @cargo build --quiet --locked --profile {{bench_profile}}

# Build for development using mold.
build-dev:
    @cargo dev-build --quiet --locked -p wm

test: journey workspace-tests

workspace_test := 'RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}" cargo flow-test --quiet --locked --workspace'

[private]
workspace-tests:
    @timeout -k 10 "${FLOW_TEST_TIMEOUT:-1800}" scripts/dev/run workspace-tests -- scripts/dev/sandbox env {{workspace_test}}

# Quiet nextest for named crates (package, short name or directory): `just test-crates -p wm -p wlclient`; `--changed` tests the affected crates. Doctests run in `just gate` and `just test`, or here with `--doc`.
[positional-arguments]
test-crates +args:
    @scripts/dev/stilra-dev test-crates --no-doc "$@"

# Targeted crate tests and journeys for a change: `just affected [PATH...]`.
[positional-arguments]
affected *paths:
    @scripts/dev/stilra-dev affected "$@"

[private]
workspace-test-artifacts:
    @scripts/dev/sandbox env {{workspace_test}} --no-run --message-format=json

# Fix spacing and Rust format in changed files, then check policy and scoped Clippy.
lint:
    cargo run -q --locked -p stilra-dev -- lint lint

[private]
lint-preflight:
    cargo run -q --locked -p stilra-dev -- lint preflight

# Check a docs-only change (Markdown files only): doc links and policy, no tests or builds.
check-docs:
    @env -u STILRA_DEV_BIN scripts/dev/stilra-dev lint docs

# Print the shared UI components (generated from libs/toolkit/ui widgets/mod.rs docs; nothing is committed).
ui-catalog:
    cargo run -q --locked -p stilra-dev -- check-ui-home --catalog

# The repository dev tool (tools/dev): `just tool check-docs`; `just tool` lists its commands.
[positional-arguments]
tool *args:
    @cargo run -q --locked -p stilra-dev -- "$@"

# Emit scoped guidance; --list/--explain inspect it, --since reuses a same-session manifest.
[positional-arguments]
agent-context +args:
    @env -u STILRA_DEV_BIN scripts/dev/stilra-dev agent-context "$@"

[private]
lint-format:
    @cargo fmt --all -- --check

[private]
lint-clippy:
    @cargo run -q --locked -p stilra-dev -- clippy-scoped

# Check each affected workspace binary and library crate with its own default features (all on main).
check-packages:
    @cargo run -q --locked -p stilra-dev -- check-packages --scoped

# The loop command: build + affected tests (Rust journey cases included) for the current diff; five lines, log .target/logs/verdict.log, exit code = verdict.
verdict:
    @scripts/dev/stilra-dev verdict

# One gate: lint + tests + journeys in parallel, a summary of at most five lines (logs in .target/logs). `--changed` runs only what the branch touches; `--no-cache` ignores earlier passes of an identical clean tree.
[positional-arguments]
[no-exit-message]
gate *args:
    @scripts/dev/stilra-dev gate "$@"

# The whole suite: the normal gate, then the full-only journeys, then vm-test (one at a time). A vm-test without /dev/kvm ends REDUCED and the summary says so.
full:
    @scripts/dev/stilra-dev gate --full --no-cache

# Verify formatting, lints, tests and release compilation.
check:
    @scripts/dev/stilra-dev check

[private]
[parallel]
check-preflight: lint-preflight lint-format check-packages

# Start or operate a private headless compositor.
[positional-arguments]
session *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm --features stilra-sys/test-switches
    scripts/dev/sandbox scripts/dev/session "$@"

# Long mutation run of parser robustness tests. Target: config, wm-config, dbus, pipewire, keymap, icc, image, webp or svg; empty runs all.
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
        scripts/dev/sandbox cargo flow-test --quiet $packages --test robustness ${filter:-}

# Tier-2 journey cases: a real session in a private sandbox (`journey-boot gate [--full] [CASE...]`); tier-1 cases run with `just test`/nextest.
# Repository tools run on the host. Tier 2 needs every session binary and both fixture examples.
[positional-arguments]
journey *cases:
    @cargo flow-build --quiet --locked --workspace --exclude stilra-dev --exclude stilra-bench --exclude stilra-tables --exclude stilra-launch \
        --bins --example panel-fixtures --example flow-client --features wm/testing || exit; \
    "${CARGO_TARGET_DIR:-.target}/flow/journey-boot" gate "$@"

# Run the guest with real greetd and PAM before pushing.
[positional-arguments]
vm-test *cases:
    #!/usr/bin/env bash
    set -euo pipefail
    driver=$(nix build --no-link --print-out-paths .#checks.x86_64-linux.session.driver)
    output=$(mktemp -d)
    trap 'rm -rf "$output"' EXIT
    # Keep the caller's CPU affinity for the VM.
    code=0
    env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$output" LOGFILE=/dev/null \
        STILRA_VM_JOURNEY_CASES="$*" scripts/dev/run vm-test -- "$driver/bin/nixos-test-driver" -o "$output" || code=$?
    # Without /dev/kvm only the boot proof runs and the exit code is still 0: say so after the digest.
    grep -h "vm-test REDUCED" "${CARGO_TARGET_DIR:-.target}/logs/vm-test.log" || true
    exit "$code"

# Show direct workspace users of a crate without building.
[positional-arguments]
dependents crate:
    cargo tree --locked --offline --workspace --invert "$1" --depth 1

# Exercise Vulkan dma-buf import on lavapipe, or measure a render-node commit.
dmabuf-gpu mode="":
    @cargo flow-build --quiet --locked -p wm -p wm-bench --bins --example flow-client
    @cargo build --quiet --locked -p stilra-bench
    case "{{mode}}" in profile|tiled) set -- --bench ;; *) set -- ;; esac; scripts/dev/sandbox "$@" .target/debug/stilra-bench dmabuf-gpu "${CARGO_TARGET_DIR:-.target}/flow" {{mode}}

# Measure fullscreen tearing policy on private headless outputs.
bench-tearing *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench
    @cargo build --quiet --locked -p stilra-bench
    @scripts/dev/run --tail 30 bench-tearing -- scripts/dev/sandbox --bench .target/debug/stilra-bench bench-tearing "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" {{args}}

# Measure plane planner cost per frame on private headless outputs.
bench-planes *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench --bins --example flow-client
    @cargo build --quiet --locked -p stilra-bench
    @scripts/dev/run --tail 30 bench-planes -- scripts/dev/sandbox --bench .target/debug/stilra-bench bench-planes "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" {{args}}

# Gate the memory snapshot's pixel gauges (once, at resident size) on 5120x1440 Vulkan sessions.
bench-pixel-ledger *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench -p wm-wallpaper --bins
    @cargo build --quiet --locked -p stilra-bench
    @scripts/dev/run --tail 30 bench-pixel-ledger -- scripts/dev/sandbox --bench .target/debug/stilra-bench bench-pixel-ledger "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" {{args}}

# Profile partial photo updates in a release compositor at both output sizes.
dmabuf-gpu-profile:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench --bins --example flow-client
    @cargo build --quiet --locked -p stilra-bench
    @scripts/dev/run --tail 30 dmabuf-gpu-profile -- scripts/dev/sandbox --bench .target/debug/stilra-bench dmabuf-gpu "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" profile

# Measure compositor latency and resource usage.
[positional-arguments]
bench *args:
    @cargo build --quiet --locked -p stilra-bench
    @scripts/dev/run --tail 30 bench -- scripts/dev/sandbox --bench .target/debug/stilra-bench bench "$@"

# Capture a pinned, repeated Stage 2 run.
[positional-arguments]
bench-stage2 *args:
    @cargo build --quiet --locked -p stilra-bench
    @scripts/dev/run --tail 30 bench-stage2 -- .target/debug/stilra-bench bench-stage2 "$@"

# Build every binary bench-ram spawns (journey features: test control + virtual clock) and copy them to DIR, immune to later rebuilds.
# DIR must be inside the workspace (e.g. .target/ram-base).
bench-ram-snapshot dir:
    @cargo build --quiet --locked --profile {{bench_profile}} --workspace --bins --features stilra-sys/test-switches,wm/testing
    @mkdir -p "{{dir}}"
    @find "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" -maxdepth 1 -type f -perm -u+x -exec cp {} "{{dir}}/" \;

# Regenerate or check a checked-in table from data files (dev shell supplies the sources): keysyms | filename-fold [--check].
tables *args:
    @cargo build --quiet --locked -p stilra-tables
    @.target/debug/stilra-tables {{args}}

# Idle budget (RSS/PSS split, CPU, wakes/s; SDR/HDR, 0/5 windows, profiler on/off, pointer motion) plus the
# owner-desktop scenarios at scale 1.15 on the fake-clock KMS path; fails above thresholds and idle_limits.json.
[positional-arguments]
bench-idle *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench -p stilra-notifications-daemon --bins --example flow-client
    @cargo build --quiet --locked -p stilra-bench
    @scripts/dev/run --tail 40 bench-idle -- scripts/dev/sandbox --bench .target/debug/stilra-bench bench-idle "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" "$@"

# Stress a branch or commit in isolation; keep repeated release captures, logs and a ZIP.
[positional-arguments]
stress reference *args:
    @scripts/dev/run --tee stress-runner-build -- cargo build --quiet --locked -p stilra-bench
    @"${CARGO_TARGET_DIR:-.target}/debug/stilra-bench" bench-stress-ref "$@"

# Desktop stress run: ~100 windows (Firefox, Files, foot, fillers) at 5120x1440 scale 1.15, cursor bursts, Dashboard, previews,
# Super+W, overlapping retiles, reorders, sends and toggles. Per-phase lag, CPU and frame pacing in .target/stress. The panel and
# its daemons report CPU and wakeups; `--panel-services` feeds the panel fixtures, `--zerotier` a fake ZeroTier host and
# `--notify-burst` notification bursts.
[positional-arguments]
bench-stress *args:
    #!/usr/bin/env bash
    set -euo pipefail
    # Match stress::parse: the last --files / --rounds wins.
    # Forward every argument unchanged so the runner still reports invalid inputs.
    build_stress() {
        local files=default rounds=default mode=default services=0
        while (( $# )); do
            case "$1" in
                --no-perf) shift; continue ;;
                --panel-services) services=1; shift; continue ;;
                --zerotier|--notify-burst) shift; continue ;;
                --desktop-only|--focus-only|--hidden-workspace) mode=$1; shift; continue ;;
                --files) files=${2-} ;;
                --rounds) rounds=${2-} ;;
            esac
            (( $# >= 2 )) || break
            shift 2
        done
        local bins=(--bin wm --bin stilra --bin wm-bench --bin stilra-profile --bin panel)
        # Keep -p files for identical feature resolution, even without the executable.
        local packages=(-p wm -p wm-bench -p files -p stilra-profile -p panel)
        if [[ $mode == --hidden-workspace ]]; then
            bins=(--bin wm --bin wm-bench --bin stilra-profile)
        elif [[ $mode == --focus-only ]]; then
            packages+=(-p stilra-task-manager)
            bins+=(--bin stilra-task-manager)
        elif [[ $mode == --desktop-only || ! $rounds =~ ^[+]?0+$ ]]; then
            packages+=(-p wm-wallpaper -p stilra-seek -p image-viewer -p stilra-task-manager -p lock -p osd
                       -p screenshot -p stilra-greeter -p stilra-polkit -p stilra-notifications-daemon -p stilra-fakes -p wm-portal)
            bins+=(--bin files --bin wallpaper --bin stilra-seek --bin image-viewer --bin stilra-task-manager
                   --bin lock --bin osd --bin screenshot --bin stilra-greeter --bin stilra-ssh-askpass
                   --bin stilra-notify --bin stilra-fakes --bin stilra-polkit --bin wm-portal)
        else
            [[ $files =~ ^[+]?0+$ ]] || bins+=(--bin files)
        fi
        # --panel-services serves the panel's buses with its fixture example (mixed run only).
        (( ! services )) || [[ $mode != default ]] || bins+=(--example panel-fixtures)
        scripts/dev/run --tee stress-release-build -- cargo build --quiet --locked --profile "$STILRA_BENCH_PROFILE" "${packages[@]}" "${bins[@]}"
    }
    build_stress "$@"
    scripts/dev/run --tee stress-tool-build -- cargo build --quiet --locked -p stilra-bench
    target=${CARGO_TARGET_DIR:-.target}
    scripts/dev/run --tail 220 bench-stress -- scripts/dev/sandbox --bench "$target/debug/stilra-bench" bench-stress "$target/$STILRA_BENCH_PROFILE" "$@"

# Per-process memory of the real desktop at each state in a private sandbox (`journey-boot ram`): BASE [CANDIDATE] directories
# from bench-ram-snapshot (default: a fresh build), --pairs N, --output FILE (JSON lines), --greeter-only. Lists states NOT MEASURED.
[positional-arguments]
bench-ram *args:
    @cargo build --quiet --locked --profile {{bench_profile}} --workspace --bins --features stilra-sys/test-switches,wm/testing
    @JOURNEY_RAM_BINARIES="${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}/journey-boot" ram "$@"

# Print regressions against a saved Stage 2 run.
[no-exit-message]
[positional-arguments]
bench-gate +args:
    @cargo build --quiet --locked -p stilra-bench
    @STILRA_BENCH_PROFILE=release .target/debug/stilra-bench bench-compare --sandbox gate "$@"

# Compute one optimization round's summed gain.
[positional-arguments]
bench-round +args:
    @cargo build --quiet --locked -p stilra-bench
    @STILRA_BENCH_PROFILE=release .target/debug/stilra-bench bench-compare --sandbox round "$@"

# Report stripped bytes and analyze a separate profiling build with symbols.
size: build
    wc -c "${CARGO_TARGET_DIR:-.target}/release/wm"
    cargo bloat --profile profiling --crates

# Print a numbered file or inclusive line range.
[no-exit-message]
[positional-arguments]
read +args:
    @scripts/dev/read "$@"

# Check the pinned toolchain and local caches without downloading dependencies.
[positional-arguments]
doctor *args:
    @scripts/dev/doctor "$@"

# Print architecture layout entries matching words, with parents and children.
[no-exit-message]
[positional-arguments]
layout +words:
    @scripts/dev/layout "$@"

# Review branch changes against main, optionally scoped to paths.
[no-exit-message]
[positional-arguments]
review *paths:
    @scripts/dev/stilra-dev review "$@"

# List declarations with line numbers.
[positional-arguments]
outline *files:
    @./scripts/dev/outline "$@"

# Print one section of a Markdown doc by heading text. `file` may be a path or a docs name.
[positional-arguments]
section file heading:
    @./scripts/dev/section "$@"

# Deterministic code retrieval: find, show, outline, impact (see scripts/dev/ctx).
[no-exit-message]
[positional-arguments]
ctx +args:
    @scripts/dev/ctx "$@"

# Print one fn/struct/impl by name, with line numbers.
[positional-arguments]
show file name:
    @./scripts/dev/show "$@"
# Check portal streams against real PipeWire, xdg-desktop-portal and libpipewire consumers
# in a private sandbox. Manual: needs daemons, so not part of `check`. `--bench` adds rows.
share-real *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-portal -p wm-bench --bins --example flow-client
    @cargo build --quiet --locked -p stilra-bench
    scripts/dev/sandbox .target/debug/stilra-bench share-real "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" {{args}}

# Explain the Nix source selection and declared runtime inputs of a Rust component.
[positional-arguments]
explain-package component:
    @python3 nix/tests/package_scope.py "$1"

# Run the catalog-checked CI desktop smoke cases in the Nix development shell.
[positional-arguments]
smoke-de *args:
    @python3 scripts/checks/de_smoke.py "$@"

# Report staged Rust changes and preview optional Development-Log trailers.
[positional-arguments]
review-size *args:
    @python3 scripts/checks/review_size.py "$@"

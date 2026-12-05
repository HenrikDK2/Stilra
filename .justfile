# Build the stripped release binary.
build:
    @cargo build --quiet --locked --release

# Build for development using mold.
build-dev:
    @cargo dev-build --quiet --locked -p wm

# Read, follow, filter or bundle Stilra diagnostics.
[positional-arguments]
logs *args:
    @bash scripts/dev/stilra-logs "$@"

# Keep compilation and the software GPU suite out of the smoke flows' wall budgets.
test: smoke gpu-flow workspace-tests

workspace_test := 'RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}" cargo flow-test --quiet --locked --workspace'

[private]
workspace-tests: flow-tools
    #!/usr/bin/env bash
    set -euo pipefail
    export XDG_STATE_HOME="$(mktemp -d)"
    trap 'rm -rf -- "$XDG_STATE_HOME"' EXIT
    export STILRA_LOG_DIR="$XDG_STATE_HOME/stilra/logs"
    {{workspace_test}}

[private]
workspace-test-artifacts:
    @{{workspace_test}} --no-run --message-format=json

# Fix spacing and Rust format in changed files, then check policy and scoped Clippy.
lint:
    python3 scripts/checks/lint.py lint

[private]
lint-preflight:
    python3 scripts/checks/lint.py preflight

# Check a docs-only change (Markdown files only): doc links and policy, no tests or builds.
check-docs:
    python3 scripts/checks/lint.py docs

[private]
lint-format:
    @cargo fmt --all -- --check

[private]
lint-clippy:
    @cargo clippy --quiet --locked --profile flow --workspace --all-targets -- -D warnings

# Verify formatting, lints, tests and release compilation.
check:
    @python3 scripts/dev/check-gate.py

[private]
check-local:
    @python3 scripts/dev/check-gate.py --local

[private]
[parallel]
check-preflight: lint-preflight lint-format

# Run the whole desktop nested in a window on your session: owner only, never agents.
# Options: --size WxH, --config FILE, --private-bus.
[positional-arguments]
desktop *args:
    @cargo build --quiet --locked --release -p wm -p panel -p osd -p wm-wallpaper -p wm-portal -p wm-calibrate --bins
    ./scripts/dev/desktop --wm "${CARGO_TARGET_DIR:-.target}/release/wm" "$@"

alias run := desktop

# Start or operate a private headless compositor.
[positional-arguments]
session *args:
    @cargo build --quiet --locked --release -p wm
    ./scripts/dev/session "$@"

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
        cargo flow-test --quiet $packages --test robustness ${filter:-}

[private]
flow-tools:
    @python3 scripts/flows/flow_tools.py

# Independent, event-driven compositor flows.
smoke: flow-tools
    ./scripts/flows/session-smoke "${CARGO_TARGET_DIR:-.target}/flow"

# Run selected interaction flows.
[positional-arguments]
flow +names:
    ./scripts/flows/session-smoke "${CARGO_TARGET_DIR:-.target}/flow" --build "$@"

# List registered flows and their source modules without building.
[positional-arguments]
flow-list hint="":
    ./scripts/flows/session-smoke "${CARGO_TARGET_DIR:-.target}/flow" --list "$1"

# Show direct workspace users of a crate without building.
[positional-arguments]
dependents crate:
    cargo tree --locked --offline --workspace --invert "$1" --depth 1

# Exercise Vulkan dma-buf import on lavapipe, or measure a render-node commit.
dmabuf-gpu mode="": flow-tools
    ./scripts/flows/dmabuf-gpu "${CARGO_TARGET_DIR:-.target}/flow" {{mode}}

# Measure fullscreen tearing policy on private headless outputs.
bench-tearing *args:
    @cargo build --quiet --locked --release -p wm -p wm-bench
    python3 scripts/bench/bench-tearing "${CARGO_TARGET_DIR:-.target}/release" {{args}}

# Measure plane planner cost per frame on private headless outputs.
bench-planes *args:
    @cargo build --quiet --locked --release -p wm -p wm-bench --bins --example flow-client
    python3 scripts/bench/bench-planes "${CARGO_TARGET_DIR:-.target}/release" {{args}}

# Profile partial photo updates in a release compositor at both output sizes.
dmabuf-gpu-profile:
    @cargo build --quiet --locked --release -p wm -p wm-bench --bins --example flow-client
    ./scripts/flows/dmabuf-gpu "${CARGO_TARGET_DIR:-.target}/release" profile

# Compare complete headless Vulkan frames to software on lavapipe.
gpu-flow: flow-tools
    WM_FLOW_GPU_SUITE=1 python3 scripts/flows/gpu_flow.py "${CARGO_TARGET_DIR:-.target}/flow"
    WM_FLOW_GPU_SUITE=1 python3 scripts/flows/gpu_lost_flow.py "${CARGO_TARGET_DIR:-.target}/flow"
    WM_FLOW_GPU_SUITE=1 python3 scripts/flows/kms_gpu_target_flow.py "${CARGO_TARGET_DIR:-.target}/flow"

# Measure compositor latency and resource usage.
[positional-arguments]
bench *args:
    ./scripts/bench/bench "$@"

# Show benchmark flags and examples without building.
bench-help:
    #!/usr/bin/env bash
    set -euo pipefail
    {
        ./scripts/bench/bench --help
        ./scripts/bench/bench-ab --help
        python3 scripts/bench/bench_stage2.py --help
        python3 scripts/bench/bench_compare.py gate --help
        python3 scripts/bench/bench_compare.py round --help
    } | sed -n '/^usage:/,/^$/p; /^Examples:/p'

# Measure the standalone file manager on two private headless outputs.
[positional-arguments]
bench-files *args:
    @cargo build --quiet --locked --release -p files -p wm -p wm-bench --bins
    python3 scripts/bench/bench-files "${CARGO_TARGET_DIR:-.target}/release" "$@"

# Measure archive creation through the headless file manager.
[positional-arguments]
bench-files-compress *formats:
    @cargo build --quiet --locked --release -p files -p wm -p wm-bench --bins
    python3 scripts/bench/bench-files-compress "${CARGO_TARGET_DIR:-.target}/release" "$@"

# Compare two headless releases in alternating pairs.
[positional-arguments]
bench-ab *args:
    ./scripts/bench/bench-ab "$@"

# Capture a pinned, repeated Stage 2 run.
[positional-arguments]
bench-stage2 *args:
    python3 scripts/bench/bench_stage2.py "$@"

# Print regressions against a saved Stage 2 run.
[no-exit-message]
[positional-arguments]
bench-gate +args:
    @python3 scripts/bench/bench_compare.py gate "$@"

# Compute one optimization round's summed gain.
[positional-arguments]
bench-round +args:
    @python3 scripts/bench/bench_compare.py round "$@"

# Report stripped bytes and analyze a separate profiling build with symbols.
size: build
    wc -c "${CARGO_TARGET_DIR:-.target}/release/wm"
    cargo bloat --profile profiling --crates

# Print a numbered file or inclusive line range.
[no-exit-message]
[positional-arguments]
read +args:
    @python3 scripts/dev/read.py "$@"

# Review branch changes against main, optionally scoped to paths.
[no-exit-message]
[positional-arguments]
review *paths:
    @python3 scripts/dev/review.py "$@"

# List declarations with line numbers.
[positional-arguments]
outline *files:
    @./scripts/dev/outline "$@"

# Print one section of a Markdown doc by heading text.
[positional-arguments]
section file heading:
    @./scripts/dev/section "$@"

# Print one fn/struct/impl by name, with line numbers.
[positional-arguments]
show file name:
    @./scripts/dev/show "$@"

# Measure panel startup, one widget redraw, PSS and idle wakeups.
bench-panel: build
    ./scripts/bench/bench-panel "${CARGO_TARGET_DIR:-.target}/release" --services

# Measure rail blur: cold build, hover redraws, fading wallpaper behind it, neighbour window.
bench-panel-blur: build
    ./scripts/bench/bench-panel-blur "${CARGO_TARGET_DIR:-.target}/release"

# Check portal streams against real PipeWire, xdg-desktop-portal and libpipewire consumers
# in a private sandbox. Manual: needs daemons, so not part of `check`. `--bench` adds rows.
share-real *args:
    @cargo build --quiet --locked --release -p wm -p wm-portal -p wm-bench --bins --example flow-client
    ./scripts/bench/share-real "${CARGO_TARGET_DIR:-.target}/release" {{args}}

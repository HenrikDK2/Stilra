# Recipes print their own results; just does not echo each command line first.
set quiet := true

# Cargo profile for iteration recipes (session, benches, live checks): fast optimized build,
# not fat LTO. Final numbers: STILRA_BENCH_PROFILE=release just <recipe>. See docs/workflow/verification.md.
export STILRA_BENCH_PROFILE := env("STILRA_BENCH_PROFILE", "bench-fast")
bench_profile := STILRA_BENCH_PROFILE

# Build the stripped release binary.
build:
    @cargo build --quiet --locked --release

# Build the iteration profile (STILRA_BENCH_PROFILE, default bench-fast).
[private]
build-bench:
    @cargo build --quiet --locked --profile {{bench_profile}}

# Build for development using mold.
build-dev:
    @cargo dev-build --quiet --locked -p wm

# Read, follow, filter or bundle Stilra diagnostics.
[positional-arguments]
logs *args:
    @bash scripts/dev/stilra-logs "$@"

test: journey workspace-tests

workspace_test := 'RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}" cargo flow-test --quiet --locked --workspace'

[private]
workspace-tests:
    @timeout -k 10 "${FLOW_TEST_TIMEOUT:-1800}" scripts/dev/run workspace-tests -- scripts/dev/sandbox env {{workspace_test}}

# Quiet nextest for named crates (package, short name or directory): `just test-crates -p wm -p wlclient`; `--changed` tests the affected crates. Doctests run in `just gate`, merge and `just test`, or here with `--doc`.
[positional-arguments]
test-crates +args:
    @python3 scripts/dev/test-crates.py --no-doc "$@"

[private]
workspace-test-artifacts:
    @scripts/dev/sandbox env {{workspace_test}} --no-run --message-format=json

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
    @python3 scripts/checks/clippy-scoped.py

# Check each affected workspace binary and library crate with its own default features (all on main).
check-packages:
    @python3 scripts/checks/check-packages.py --scoped

# The loop command: build + affected tests (Rust journey cases included) for the current diff; five lines, log .target/logs/verdict.log, exit code = verdict.
verdict:
    @python3 scripts/dev/verdict.py

# One gate: lint + tests + journeys in parallel, a summary of at most five lines (logs in .target/logs). `--changed` runs only what the branch touches; `--no-cache` ignores earlier passes of an identical clean tree.
[positional-arguments]
[no-exit-message]
gate *args:
    @python3 scripts/dev/gate.py "$@"

# Verify formatting, lints, tests and release compilation.
check:
    @python3 scripts/dev/check-gate.py

[private]
check-local:
    @python3 scripts/dev/check-gate.py --local

[private]
[parallel]
check-preflight: lint-preflight lint-format check-packages

# Run the whole desktop nested in a window on your session: owner only, never agents.
# Options: --size WxH, --config FILE, --private-bus.
[positional-arguments]
desktop *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p panel -p osd -p wm-wallpaper -p wm-portal -p wm-calibrate -p stilra-seek --bins
    ./scripts/dev/desktop --wm "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}/wm" "$@"

alias run := desktop

# Start or operate a private headless compositor.
[positional-arguments]
session *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm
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

# Capture a current default-theme surface in the private headless session.
[positional-arguments]
shot *args:
    @python3 scripts/journey/shot.py "${CARGO_TARGET_DIR:-.target}/flow" "$@"

# Drive the greeter and desktop on both headless renderers.
[positional-arguments]
journey *cases:
    @args=$(python3 scripts/journey/changed_cases.py "$@") || exit; set -- $args; \
    if [ "$*" = "--none" ]; then echo "journey: no cases affected by the changes"; exit 0; fi; \
    if [ "$*" = "--done" ]; then exit 0; fi; \
    build_start=$(date +%s); \
    cargo flow-build --quiet --locked --workspace --bins --example panel-fixtures --example flow-client || exit; \
    consumer="${CARGO_TARGET_DIR:-.target}/flow/share-consumer"; \
    if [ ! -e "$consumer" ] || [ scripts/bench/share_real_consumer.c -nt "$consumer" ]; then \
      cc scripts/bench/share_real_consumer.c -o "$consumer" $(pkg-config --cflags --libs libpipewire-0.3) || exit; \
    fi; \
    case " $* " in "  "|*" launcher "*) \
      JOURNEY_LOOK="$(scripts/dev/nix-out look)" && export JOURNEY_LOOK || \
        echo "look placement will skip: nix build .#look unavailable" >&2;; \
    esac; \
    case " $* " in "  "|*" files-compress "*) \
      JOURNEY_FILES_RUNTIME="${JOURNEY_FILES_RUNTIME:-$(scripts/dev/nix-out files-runtime)}" || exit; \
      export JOURNEY_FILES_RUNTIME;; \
    esac; \
    case " $* " in "  "|*" greeter-login "*) \
      JOURNEY_COMPOSITOR="${JOURNEY_COMPOSITOR:-$(scripts/dev/nix-out compositor)}" || exit; \
      export JOURNEY_COMPOSITOR;; \
    esac; \
    JOURNEY_BUILD_SECONDS=$(( $(date +%s) - build_start )); export JOURNEY_BUILD_SECONDS; \
    echo "journey build phase: $JOURNEY_BUILD_SECONDS s"; \
    python3 scripts/journey/host.py "${CARGO_TARGET_DIR:-.target}/flow" "$@"

# Crop a PPM or PNG frame and locate a color without throwaway probe scripts.
[positional-arguments]
frame *args:
    @python3 scripts/journey/frame_tool.py "$@"

# Apply each product-breaking patch, require a journey assertion failure, revert.
[positional-arguments]
break-check *args:
    @python3 scripts/journey/break_check.py "$@"

# Real-time smoke subset: every virtual-clock case (vclock.CASES) on wall-clock time, so pacing
# the skips hide still runs before merge. Unconverted cases always run on real time.
journey-realtime:
    @JOURNEY_VCLOCK=0 just journey $(cd scripts/journey && python3 -c 'import vclock; print(*sorted(vclock.CASES))')

# Journey cases changed paths need (default: the branch since origin/main), for merge and gate:
# one case per line, `--all` for the full suite, `--none` for nothing. `--all` forces the suite.
[positional-arguments]
journey-select *args:
    @python3 scripts/journey/journey_paths.py "$@"

journey-list hint="":
    @python3 scripts/checks/check-journey.py --list "{{hint}}"

# Run the guest with real greetd and PAM before pushing.
[positional-arguments]
vm-test *cases:
    #!/usr/bin/env bash
    set -euo pipefail
    driver=$(nix build --no-link --print-out-paths .#checks.x86_64-linux.session.driver)
    output=$(mktemp -d)
    trap 'rm -rf "$output"' EXIT
    # Keep the caller's CPU affinity for the VM.
    env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$output" LOGFILE=/dev/null \
        STILRA_VM_JOURNEY_CASES="$*" scripts/dev/run vm-test -- "$driver/bin/nixos-test-driver" -o "$output"

# Show direct workspace users of a crate without building.
[positional-arguments]
dependents crate:
    cargo tree --locked --offline --workspace --invert "$1" --depth 1

# Exercise Vulkan dma-buf import on lavapipe, or measure a render-node commit.
dmabuf-gpu mode="":
    @cargo flow-build --quiet --locked -p wm -p wm-bench --bins --example flow-client
    case "{{mode}}" in profile|tiled) set -- --bench ;; *) set -- ;; esac; scripts/dev/sandbox "$@" ./scripts/fixtures/dmabuf-gpu "${CARGO_TARGET_DIR:-.target}/flow" {{mode}}

# Measure fullscreen tearing policy on private headless outputs.
bench-tearing *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench
    @scripts/dev/run --tail 30 bench-tearing -- scripts/dev/sandbox --bench python3 scripts/bench/bench-tearing "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" {{args}}

# Measure plane planner cost per frame on private headless outputs.
bench-planes *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench --bins --example flow-client
    @scripts/dev/run --tail 30 bench-planes -- scripts/dev/sandbox --bench python3 scripts/bench/bench-planes "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" {{args}}

# Profile partial photo updates in a release compositor at both output sizes.
dmabuf-gpu-profile:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench --bins --example flow-client
    @scripts/dev/run --tail 30 dmabuf-gpu-profile -- scripts/dev/sandbox --bench ./scripts/fixtures/dmabuf-gpu "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" profile

# Measure compositor latency and resource usage.
[positional-arguments]
bench *args:
    @scripts/dev/run --tail 30 bench -- scripts/dev/sandbox --bench ./scripts/bench/bench "$@"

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
    @cargo build --quiet --locked --profile {{bench_profile}} -p files -p wm -p wm-bench --bins
    @scripts/dev/run --tail 30 bench-files -- scripts/dev/sandbox --bench python3 scripts/bench/bench-files "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" "$@"

# Measure archive creation through the headless file manager.
[positional-arguments]
bench-files-compress *formats:
    @cargo build --quiet --locked --profile {{bench_profile}} -p files -p wm -p wm-bench --bins
    @scripts/dev/run --tail 30 bench-files-compress -- scripts/dev/sandbox --bench python3 scripts/bench/bench-files-compress "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" "$@"

# Compare two headless releases in alternating pairs.
[positional-arguments]
bench-ab *args:
    @scripts/dev/run --tail 30 bench-ab -- ./scripts/bench/bench-ab "$@"

# Capture a pinned, repeated Stage 2 run.
[positional-arguments]
bench-stage2 *args:
    @scripts/dev/run --tail 30 bench-stage2 -- python3 scripts/bench/bench_stage2.py --sandbox "$@"

# Build every binary bench-ram spawns and copy them to DIR, immune to later rebuilds.
# DIR must be inside the workspace (e.g. .target/ram-base); the sandbox hides host /tmp.
bench-ram-snapshot dir:
    @cargo build --quiet --locked --profile {{bench_profile}} --workspace --bins
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm-bench --bins
    @cargo build --quiet --locked --profile {{bench_profile}} -p panel --example panel-fixtures
    @mkdir -p "{{dir}}/examples"
    @find "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" -maxdepth 1 -type f -perm -u+x -exec cp {} "{{dir}}/" \;
    @cp "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}/examples/panel-fixtures" "{{dir}}/examples/"

# Idle budget (RSS/PSS split, CPU, wakes/s; SDR/HDR, 0/5 windows, profiler on/off, pointer motion) plus the
# owner-desktop scenarios at scale 1.15 on the fake-clock KMS path; fails above thresholds and idle_limits.json.
[positional-arguments]
bench-idle *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-bench -p stilra-notifications-daemon --bins --example flow-client
    @scripts/dev/run --tail 40 bench-idle -- scripts/dev/sandbox --bench ./scripts/bench/bench-idle "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" "$@"

# Compare installed desktop processes in private sessions.
[positional-arguments]
bench-ram *args:
    @scripts/dev/run --tail 30 bench-ram -- scripts/dev/sandbox --bench python3 scripts/bench/bench_ram.py "$@"

# Print regressions against a saved Stage 2 run.
[no-exit-message]
[positional-arguments]
bench-gate +args:
    @python3 scripts/bench/bench_compare.py --sandbox gate "$@"

# Compute one optimization round's summed gain.
[positional-arguments]
bench-round +args:
    @python3 scripts/bench/bench_compare.py --sandbox round "$@"

# Report stripped bytes and analyze a separate profiling build with symbols.
size: build
    wc -c "${CARGO_TARGET_DIR:-.target}/release/wm"
    cargo bloat --profile profiling --crates

# Print a numbered file or inclusive line range.
[no-exit-message]
[positional-arguments]
read +args:
    @python3 scripts/dev/read.py "$@"

# Print session orientation: branch, HEAD, main tip, dirty files, CPUs, nix, render nodes.
start:
    @python3 scripts/dev/start.py

# Print architecture layout entries matching words, with parents and children.
[no-exit-message]
[positional-arguments]
layout +words:
    @python3 scripts/dev/layout.py "$@"

# Review branch changes against main, optionally scoped to paths.
[no-exit-message]
[positional-arguments]
review *paths:
    @python3 scripts/dev/review.py "$@"

# List declarations with line numbers.
[positional-arguments]
outline *files:
    @./scripts/dev/outline "$@"

# Print a cloud worker's final report from a saved list_events JSON file.
[positional-arguments]
last-report file *args:
    @python3 scripts/dev/last-report.py "$@"

# Run the Bash PreToolUse hooks against allowed and refused commands.
test-hooks:
    @python3 scripts/hooks/test-hooks.py

# Test the lead tools (watch.py, lead-event, merge) against throwaway repositories.
test-lead-tools:
    @python3 scripts/dev/test-lead-tools.py

# Print one section of a Markdown doc by heading text. `file` may be a path or a docs name.
[positional-arguments]
section file heading:
    @./scripts/dev/section "$@"

# Deterministic code retrieval: find, show, outline, impact, pack (see scripts/dev/ctx).
[no-exit-message]
[positional-arguments]
ctx +args:
    @python3 scripts/dev/ctx "$@"

# Print one fn/struct/impl by name, with line numbers.
[positional-arguments]
show file name:
    @./scripts/dev/show "$@"

# Measure panel startup, one widget redraw, PSS and idle wakeups.
bench-panel: build-bench
    @scripts/dev/run --tail 30 bench-panel -- scripts/dev/sandbox --bench ./scripts/bench/bench-panel "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" --services

# Measure rail blur: cold build, hover redraws, fading wallpaper behind it, neighbour window.
bench-panel-blur: build-bench
    @scripts/dev/run --tail 30 bench-panel-blur -- scripts/dev/sandbox --bench ./scripts/bench/bench-panel-blur "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}"

# Check portal streams against real PipeWire, xdg-desktop-portal and libpipewire consumers
# in a private sandbox. Manual: needs daemons, so not part of `check`. `--bench` adds rows.
share-real *args:
    @cargo build --quiet --locked --profile {{bench_profile}} -p wm -p wm-portal -p wm-bench --bins --example flow-client
    scripts/dev/sandbox ./scripts/bench/share-real "${CARGO_TARGET_DIR:-.target}/{{bench_profile}}" {{args}}

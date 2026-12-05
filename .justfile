# Build the stripped release binary.
build:
    cargo build --quiet --locked --release

# Build for development using mold.
build-dev:
    cargo rustc --locked -p wm -- -C link-arg=-fuse-ld=mold

# Run workspace tests.
[parallel]
test: smoke workspace-tests gpu-flow

[private]
workspace-tests: flow-tools
    cargo test --quiet --locked --workspace

# Check formatting, the dependency policy and lint all targets.
lint:
    ./scripts/shaders
    ./scripts/check-deps.py
    ./scripts/check-crates.py
    ./scripts/check-lines.py
    python3 scripts/check-quality.py
    python3 scripts/check-perf-doc.py
    python3 scripts/check-attribution.py
    python3 scripts/check-docs.py
    python3 scripts/check-python.py
    cargo fmt --all -- --check
    cargo clippy --quiet --locked --workspace --all-targets -- -D warnings

# Verify formatting, lints, tests and release compilation.
check: lint test build

# Run the whole desktop nested in a window on your session: owner only, never agents.
# Options: --size WxH, --config FILE, --private-bus.
[positional-arguments]
desktop *args:
    cargo build --locked --release -p wm -p panel -p wm-wallpaper -p wm-portal -p wm-calibrate --bins
    ./scripts/desktop --wm "${CARGO_TARGET_DIR:-.target}/release/wm" "$@"

alias run := desktop

# Start or operate a private headless compositor.
[positional-arguments]
session *args:
    cargo build --locked --release -p wm
    ./scripts/session "$@"

[private]
flow-tools:
    cargo build --locked -p wm -p wm-bench -p wm-portal -p wm-wallpaper -p panel -p wm-calibrate --bins --example flow-client --example panel-player

# Independent, event-driven compositor flows.
smoke: flow-tools
    ./scripts/session-smoke "${CARGO_TARGET_DIR:-.target}/debug"

# Run selected interaction flows.
[positional-arguments]
flow +names: flow-tools
    ./scripts/session-smoke "${CARGO_TARGET_DIR:-.target}/debug" "$@"

# Exercise Vulkan dma-buf import on lavapipe, or measure a render-node commit.
dmabuf-gpu mode="": flow-tools
    ./scripts/dmabuf-gpu "${CARGO_TARGET_DIR:-.target}/debug" {{mode}}

# Measure fullscreen tearing policy on private headless outputs.
bench-tearing *args:
    cargo build --quiet --locked --release -p wm -p wm-bench
    python3 scripts/bench-tearing "${CARGO_TARGET_DIR:-.target}/release" {{args}}

# Measure plane planner cost per frame on private headless outputs.
bench-planes *args:
    cargo build --quiet --locked --release -p wm -p wm-bench --bins --example flow-client
    python3 scripts/bench-planes "${CARGO_TARGET_DIR:-.target}/release" {{args}}

# Profile partial photo updates in a release compositor at both output sizes.
dmabuf-gpu-profile:
    cargo build --quiet --locked --release -p wm -p wm-bench --bins --example flow-client
    ./scripts/dmabuf-gpu "${CARGO_TARGET_DIR:-.target}/release" profile

# Compare complete headless Vulkan frames to software on lavapipe.
gpu-flow: flow-tools
    python3 scripts/gpu_flow.py "${CARGO_TARGET_DIR:-.target}/debug"

# Measure compositor latency and resource usage.
bench mode="":
    ./scripts/bench {{mode}}

# Report stripped bytes and analyze a separate profiling build with symbols.
size: build
    wc -c "${CARGO_TARGET_DIR:-.target}/release/wm"
    cargo bloat --profile profiling --crates

# List declarations with line numbers; read ranges with `sed -n` instead of whole files.
[positional-arguments]
outline *files:
    @./scripts/outline "$@"

# Print one section of a Markdown doc by heading text.
[positional-arguments]
section file heading:
    @./scripts/section "$@"

# Print one fn/struct/impl by name, with line numbers.
[positional-arguments]
show file name:
    @./scripts/show "$@"

# Measure panel startup, one widget redraw, PSS and idle wakeups.
bench-panel: build
    ./scripts/bench-panel "${CARGO_TARGET_DIR:-.target}/release" --services

# Measure rail blur: cold build, hover redraws, fading wallpaper behind it, neighbour window.
bench-panel-blur: build
    ./scripts/bench-panel-blur "${CARGO_TARGET_DIR:-.target}/release"

# Check portal streams against real PipeWire, xdg-desktop-portal and libpipewire consumers
# in a private sandbox. Manual: needs daemons, so not part of `check`. `--bench` adds rows.
share-real *args:
    cargo build --quiet --locked --release -p wm -p wm-portal -p wm-bench --bins --example flow-client
    ./scripts/share-real "${CARGO_TARGET_DIR:-.target}/release" {{args}}

# Build the stripped release binary.
build:
    cargo build --quiet --locked --release

# Build for development using mold.
build-dev:
    cargo rustc --locked -p wm -- -C link-arg=-fuse-ld=mold

# Run workspace tests.
[parallel]
test: smoke workspace-tests

[private]
workspace-tests: flow-tools
    cargo test --quiet --locked --workspace

# Check formatting, the dependency policy and lint all targets.
lint:
    ./scripts/check-deps.py
    ./scripts/check-lines.py
    cargo fmt --all -- --check
    cargo clippy --quiet --locked --workspace --all-targets -- -D warnings

# Verify formatting, lints, tests and release compilation.
check: lint test build

# Run a nested compositor with Alt shortcuts.
[positional-arguments]
run *args:
    cargo run --locked --release -p wm -- --backend nested --mod alt "$@"

# Start or operate a private headless compositor.
[positional-arguments]
session *args:
    cargo build --locked --release -p wm
    ./scripts/session "$@"

[private]
flow-tools:
    cargo build --locked -p wm -p wm-bench -p wallpaper --bins --example flow-client

# Independent, event-driven compositor flows.
[script("bash")]
smoke: flow-tools
    set -eu
    pids=()
    for flow in gaps floating layout terminals layouts invalid reopen signals pace nested neighbors overrides bench subsurface popup clipboard global-keys wallpaper-config wallpaper wallpaper-formats wallpaper-slideshow-{none,fade,slide,wipe} autostart; do
        ./scripts/session-smoke "${CARGO_TARGET_DIR:-target}/debug" "$flow" &
        pids+=("$!")
    done
    status=0
    for pid in "${pids[@]}"; do wait "$pid" || status=$?; done
    exit "$status"

# Measure compositor latency and resource usage.
bench mode="":
    ./scripts/bench {{mode}}

# Report stripped bytes and analyze a separate profiling build with symbols.
size: build
    wc -c "${CARGO_TARGET_DIR:-target}/release/wm"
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
